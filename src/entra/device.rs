//! RFC 8628 on a sign-in worker. Only fixed messages cross the provider boundary.
use super::{CANCELLED, Cloud, DEVICE, EXPIRED, Entra, Result, Secret, Token};
use crate::diagnostics::Diagnostics;
use bytes::Bytes;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use std::time::Duration;
use tokio::time::{Instant, sleep, timeout_at};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

const DENIED: super::AppError = super::AppError::Entra(super::Failure::Denied);
const CODE_EXPIRED: super::AppError = super::AppError::Entra(super::Failure::DeviceCodeExpired);
const MAX_BODY: usize = 256 * 1024;
const MAX_DEVICE_SECS: u64 = 960;
const ID_TOKEN_LEEWAY_SECS: u64 = 60;

#[derive(Deserialize)]
struct Grant {
    user_code: Secret,
    device_code: Secret,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Deserialize)]
struct Issued {
    token_type: String,
    access_token: Secret,
    expires_in: u64,
    id_token: Secret,
}

#[derive(Deserialize)]
struct Claims {
    tid: String,
    preferred_username: Option<String>,
    upn: Option<String>,
}

#[derive(Deserialize)]
struct Keys {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kid: String,
    kty: String,
    #[serde(rename = "use")]
    usage: String,
    issuer: String,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct Failure {
    error: String,
    #[serde(default)]
    error_codes: Vec<u32>,
}

struct Device {
    diagnostics: Diagnostics,
    http: Client,
    cloud: Cloud,
    tenant: String,
    client_id: String,
}

pub(super) fn sign_in(
    auth: &Entra,
    cloud: Cloud,
    stop: &CancellationToken,
    diagnostics: &Diagnostics,
    show: impl FnOnce(Secret, std::time::Instant),
) -> Result<Token> {
    let client = match auth.client_id {
        Some(id) => id,
        None => Entra::parse_client_id(
            &std::env::var("RADVERK_ENTRA_CLIENT_ID")
                .map_err(|_| "Enter a Client ID in Profiles or set RADVERK_ENTRA_CLIENT_ID.")?,
        )?,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| DEVICE)?;
    let result = runtime.block_on(async {
        let device = Device {
            diagnostics: diagnostics.clone(),
            http: Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| DEVICE)?,
            cloud,
            tenant: Uuid::parse_str(&auth.tenant)
                .map_err(|_| DEVICE)?
                .to_string(),
            client_id: client.to_string(),
        };
        device.acquire(stop, show).await
    });
    // Do not wait for a blocking DNS lookup on cancellation.
    runtime.shutdown_background();
    result
}

impl Device {
    async fn acquire(
        &self,
        stop: &CancellationToken,
        show: impl FnOnce(Secret, std::time::Instant),
    ) -> Result<Token> {
        tokio::select! {
            biased;
            _ = stop.cancelled() => Err(CANCELLED),
            result = self.authorize(show) => result,
        }
    }

    async fn authorize(&self, show: impl FnOnce(Secret, std::time::Instant)) -> Result<Token> {
        let base = format!("{}/{}/oauth2/v2.0", self.cloud.authority, self.tenant);
        let scope = format!("{}.default openid profile", self.cloud.resource);
        let response = self
            .http
            .post(format!("{base}/devicecode"))
            .form(&[("client_id", &self.client_id), ("scope", &scope)])
            .send()
            .await
            .map_err(|_| DEVICE)?;
        let grant: Grant = self.authorized(response, "Device authorization").await?;
        if !(4..=24).contains(&grant.user_code.len())
            || !grant
                .user_code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || grant.device_code.is_empty()
        {
            return Err(DEVICE);
        }
        let deadline = Instant::now() + Duration::from_secs(grant.expires_in.min(MAX_DEVICE_SECS));
        if grant.expires_in == 0 {
            return Err(CODE_EXPIRED);
        }
        let form = serde_urlencoded::to_string([
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", &self.client_id),
            ("device_code", grant.device_code.as_str()),
        ])
        .map_err(|_| DEVICE)?;
        let body = Bytes::from_owner(Zeroizing::new(form.into_bytes()));
        let poll = self
            .http
            .post(format!("{base}/token"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body);
        show(grant.user_code, deadline.into_std());
        let interval = grant.interval.unwrap_or(5).clamp(1, MAX_DEVICE_SECS);
        let issued = timeout_at(deadline, self.poll(poll, interval))
            .await
            .unwrap_or(Err(CODE_EXPIRED))
            .inspect_err(|error| {
                let (code, next) = if *error == CODE_EXPIRED {
                    (
                        "Device code expired",
                        "Start a new test and complete sign-in before expiry.",
                    )
                } else {
                    (
                        "Token request failed",
                        "Check network access, device flow and sign-in policy.",
                    )
                };
                self.diagnostics
                    .record("Microsoft Entra ID", "Token request", code, next);
            })?;
        self.verify(issued).await.inspect_err(|error| {
            if *error == EXPIRED {
                return;
            }
            self.diagnostics.record(
                "Microsoft Entra ID",
                "Token validation",
                "Cannot verify identity",
                "Check the tenant, client ID, clock and signing key access.",
            )
        })
    }

    async fn authorized<T: serde::de::DeserializeOwned>(
        &self,
        response: Response,
        stage: &'static str,
    ) -> Result<T> {
        if self.diagnostics.enabled() && response.status() != StatusCode::OK {
            if let Ok(failure) = json::<Failure>(response).await {
                super::diagnose::device(&self.diagnostics, stage, &failure.error_codes);
            }
            return Err(DEVICE);
        }
        success(response).await
    }

    async fn poll(&self, request: RequestBuilder, mut interval: u64) -> Result<Issued> {
        loop {
            sleep(Duration::from_secs(interval)).await;
            let response = match request.try_clone().ok_or(DEVICE)?.send().await {
                Err(e) if e.is_timeout() => {
                    interval = timeout_interval(interval);
                    continue;
                }
                result => result.map_err(|_| DEVICE)?,
            };
            if !matches!(
                response.status(),
                StatusCode::BAD_REQUEST | StatusCode::TOO_MANY_REQUESTS
            ) {
                return self.authorized(response, "Token request").await;
            }
            let failure: Failure = json(response).await?;
            interval = next_interval(interval, &failure.error).inspect_err(|_| {
                super::diagnose::device(&self.diagnostics, "Token request", &failure.error_codes);
            })?;
        }
    }

    async fn verify(&self, issued: Issued) -> Result<Token> {
        // Azure SQL owns the opaque access token. Use the lifetime in the TLS response.
        if !issued.token_type.eq_ignore_ascii_case("Bearer")
            || issued.access_token.trim().is_empty()
        {
            return Err(DEVICE);
        }
        let expires_on = jsonwebtoken::get_current_timestamp()
            .checked_add(issued.expires_in)
            .ok_or(EXPIRED)?;
        if expires_on <= super::cutoff() {
            return Err(EXPIRED);
        }
        let header = decode_header(issued.id_token.as_bytes()).map_err(|_| DEVICE)?;
        if header.alg != Algorithm::RS256 {
            return Err(DEVICE);
        }
        let kid = header.kid.ok_or(DEVICE)?;
        // Never follow a key URL supplied in a JWT. Bind both issuer and key to this cloud.
        let issuer = self.cloud.issuer.replace("{tenantid}", &self.tenant);
        let response = self
            .http
            .get(format!(
                "{}/{}/discovery/v2.0/keys",
                self.cloud.authority, self.tenant
            ))
            .send()
            .await
            .map_err(|_| DEVICE)?;
        let keys: Keys = success(response).await?;
        let key = keys
            .keys
            .iter()
            .find(|k| {
                k.kid == kid
                    && k.kty == "RSA"
                    && k.usage == "sig"
                    && (k.issuer == self.cloud.issuer || k.issuer == issuer)
            })
            .ok_or(DEVICE)?;
        let key = DecodingKey::from_rsa_components(&key.n, &key.e).map_err(|_| DEVICE)?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_required_spec_claims(&["exp", "iss", "aud"]);
        validation.set_audience(&[&self.client_id]);
        validation.set_issuer(&[issuer]);
        validation.leeway = ID_TOKEN_LEEWAY_SECS;
        validation.reject_tokens_expiring_in_less_than = 1;
        validation.validate_nbf = true;
        let claims = decode::<Claims>(issued.id_token.as_bytes(), &key, &validation)
            .map_err(|_| DEVICE)?
            .claims;
        Ok(Token {
            value: issued.access_token,
            expires_on,
            tenant: claims.tid,
            account: claims
                .preferred_username
                .filter(|s| !s.is_empty())
                .or(claims.upn),
        })
    }
}

fn timeout_interval(interval: u64) -> u64 {
    // A timeout must never shorten a longer interval required by the provider.
    let ceiling = interval.clamp(60, MAX_DEVICE_SECS);
    interval.saturating_mul(2).min(ceiling)
}

fn next_interval(interval: u64, error: &str) -> Result<u64> {
    match error {
        "authorization_pending" => Ok(interval),
        "slow_down" => Ok(interval.saturating_add(5).min(MAX_DEVICE_SECS)),
        "authorization_declined" | "access_denied" => Err(DENIED),
        "expired_token" => Err(CODE_EXPIRED),
        _ => Err(DEVICE),
    }
}

async fn success<T: serde::de::DeserializeOwned>(response: Response) -> Result<T> {
    if response.status() != StatusCode::OK {
        return Err(DEVICE);
    }
    json(response).await
}

async fn json<T: serde::de::DeserializeOwned>(mut response: Response) -> Result<T> {
    let mut body = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| DEVICE)? {
        if chunk.len() > MAX_BODY - body.len() {
            return Err(DEVICE);
        }
        let needed = body.len() + chunk.len();
        if needed > body.capacity() {
            // Vec growth could release the old allocation without wiping it.
            let capacity = needed.max(body.capacity() * 2).min(MAX_BODY);
            let mut larger = Zeroizing::new(Vec::with_capacity(capacity));
            larger.extend_from_slice(&body);
            body = larger;
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| DEVICE)
}

#[cfg(test)]
mod tests;
