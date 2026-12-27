use super::*;
use crate::entra::{
    CLOUDS, Method, WRONG, cutoff, save,
    tests::{SUB, TENANT, USER, profile},
    token,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{EncodingKey, Header, encode};
use rsa::{PrivateKey, pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

async fn mock() -> (Device, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cloud = Cloud {
        authority: "http://login.test",
        ..CLOUDS[0]
    };
    (
        Device {
            diagnostics: Diagnostics::default(),
            http: Client::builder()
                .no_proxy()
                .resolve("login.test", listener.local_addr().unwrap())
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
            cloud,
            tenant: TENANT.into(),
            client_id: SUB.into(),
        },
        listener,
    )
}

async fn reply(listener: &TcpListener, path: &str, body: Value) {
    let (stream, _) = tokio::time::timeout(Duration::from_secs(4), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    let mut length = 0;
    let get = path == "keys";
    if get {
        assert_eq!(
            line,
            format!("GET /{TENANT}/discovery/v2.0/keys HTTP/1.1\r\n")
        );
    } else {
        assert_eq!(
            line,
            format!("POST /{TENANT}/oauth2/v2.0/{path} HTTP/1.1\r\n")
        );
    }
    loop {
        line.clear();
        assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            length = size.trim().parse().unwrap();
        }
    }
    if !get {
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes).await.unwrap();
        let fields: std::collections::HashMap<String, String> =
            serde_urlencoded::from_bytes(&bytes).unwrap();
        assert_eq!(fields["client_id"], SUB);
        if path == "devicecode" {
            assert_eq!(
                fields["scope"],
                "https://database.windows.net/.default openid profile"
            );
        } else {
            assert_eq!(fields["device_code"], "device+/=");
            assert_eq!(
                fields["grant_type"],
                "urn:ietf:params:oauth:grant-type:device_code"
            );
        }
    }
    let status = if body.get("error").is_some() {
        "400 Bad Request"
    } else {
        "200 OK"
    };
    let data = body.to_string();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
        data.len()
    );
    stream.write_all(response.as_bytes()).await.unwrap();
}

fn grant() -> Value {
    json!({"user_code":"DEMO1234","device_code":"device+/=","interval":1,"expires_in":60})
}

fn signing_fixture() -> (Header, EncodingKey, Value) {
    let key = PrivateKey::new(&mut rand::rng(), 2048).unwrap();
    let signing = EncodingKey::from_rsa_der(key.to_pkcs1_der().unwrap().as_bytes());
    let keys = json!({"keys":[{"kid":"test","kty":"RSA","use":"sig","issuer":CLOUDS[0].issuer,
        "n":URL_SAFE_NO_PAD.encode(key.n().to_be_bytes()),"e":"AQAB"}]});
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("test".into());
    (header, signing, keys)
}

#[tokio::test]
async fn signed_identity_is_required_before_caching() {
    let (header, signing, keys) = signing_fixture();
    let p = profile(Method::DeviceCode);
    for (tenant, user, expected) in [
        (SUB, USER, Err(WRONG)),
        (TENANT, "other@example.test", Err(WRONG)),
        (TENANT, USER, Ok(())),
    ] {
        let (device, listener) = mock().await;
        let claims = json!({"tid":tenant,"preferred_username":user,"upn":USER,
            "iss":CLOUDS[0].issuer.replace("{tenantid}",TENANT),"aud":SUB,"exp":cutoff()+600});
        let jwt = encode(&header, &claims, &signing).unwrap();
        let server = async {
            reply(&listener, "devicecode", grant()).await;
            reply(&listener, "token", json!({"id_token":jwt,"access_token":"opaque","token_type":"Bearer","expires_in":600})).await;
            reply(&listener, "keys", keys.clone()).await;
        };
        let stop = CancellationToken::new();
        let (result, ()) = tokio::join!(
            device.acquire(&stop, |code, _| assert_eq!(*code, "DEMO1234")),
            server
        );
        assert_eq!(result.and_then(|t| save(&p, CLOUDS[0], t)), expected);
        assert_eq!(token(&p).is_ok(), expected.is_ok());
    }
    crate::entra::forget(&p.id);
}

#[tokio::test]
async fn tenant_keys_verify_only_id_tokens_within_clock_skew() {
    let (mut header, signing, mut keys) = signing_fixture();
    header.jku = Some("https://other.example.test/keys".into());
    let issuer = CLOUDS[0].issuer.replace("{tenantid}", TENANT);
    keys["keys"][0]["issuer"] = json!(issuer);
    let (device, listener) = mock().await;
    for (nbf, exp, expected) in [
        (30, 600, Ok(())),
        (-600, -30, Ok(())),
        (90, 600, Err(DEVICE)),
        (-600, -90, Err(DEVICE)),
    ] {
        let now = jsonwebtoken::get_current_timestamp() as i64;
        let claims = json!({"tid":TENANT, "iss":issuer, "aud":SUB, "upn":USER,
            "nbf":now + nbf, "exp":now + exp});
        let issued = Issued {
            token_type: "Bearer".into(),
            access_token: Secret::new("opaque".into()),
            expires_in: 600,
            id_token: Secret::new(encode(&header, &claims, &signing).unwrap()),
        };
        let (result, ()) = tokio::join!(
            device.verify(issued),
            reply(&listener, "keys", keys.clone())
        );
        assert_eq!(result.map(|_| ()), expected, "nbf={nbf}, exp={exp}");
    }
}

#[tokio::test]
async fn json_accepts_exactly_the_body_limit_and_rejects_one_more_byte() {
    let (device, listener) = mock().await;
    for (size, expected) in [(MAX_BODY, Ok(MAX_BODY - 2)), (MAX_BODY + 1, Err(DEVICE))] {
        let request = device.http.get(format!(
            "{}/{TENANT}/discovery/v2.0/keys",
            device.cloud.authority
        ));
        let (result, ()) = tokio::join!(
            async { json::<String>(request.send().await.unwrap()).await },
            reply(&listener, "keys", json!("x".repeat(size - 2)))
        );
        assert_eq!(result.map(|s| s.len()), expected);
    }
}

#[tokio::test]
async fn cancellation_interrupts_a_stalled_request_and_the_poll_delay() {
    for before_code in [true, false] {
        let (device, listener) = mock().await;
        let stop = CancellationToken::new();
        let server = async {
            if before_code {
                let (_socket, _) = listener.accept().await.unwrap();
                stop.cancel();
            } else {
                let mut challenge = grant();
                challenge["interval"] = json!(60);
                reply(&listener, "devicecode", challenge).await;
            }
        };
        let work = device.acquire(&stop, |_, _| {
            assert!(!before_code);
            stop.cancel();
        });
        let (result, ()) = tokio::join!(tokio::time::timeout(Duration::from_secs(2), work), server);
        assert!(matches!(result, Ok(Err(CANCELLED))));
    }
}

#[test]
fn timeout_backoff_stops_at_one_minute_and_respects_longer_server_delays() {
    let mut interval = 5;
    for expected in [10, 20, 40, 60, 60] {
        interval = timeout_interval(interval);
        assert_eq!(interval, expected);
    }
    assert_eq!(
        timeout_interval(next_interval(interval, "slow_down").unwrap()),
        65
    );
    assert_eq!(timeout_interval(u64::MAX), MAX_DEVICE_SECS);
    assert_eq!(next_interval(u64::MAX, "slow_down"), Ok(MAX_DEVICE_SECS));
}

#[test]
fn polling_slows_permanently_and_only_retries_known_errors() {
    let mut interval = 3;
    for (response, expected) in [
        ("authorization_pending", 3),
        ("slow_down", 8),
        ("authorization_pending", 8),
        ("slow_down", 13),
    ] {
        interval = next_interval(interval, response).unwrap();
        assert_eq!(interval, expected);
    }
    for (response, expected) in [
        ("authorization_declined", DENIED),
        ("access_denied", DENIED),
        ("expired_token", CODE_EXPIRED),
        ("private provider diagnostic", DEVICE),
    ] {
        assert_eq!(next_interval(interval, response), Err(expected));
    }
}

#[tokio::test]
async fn device_deadline_precedes_default_poll_interval() {
    let (device, listener) = mock().await;
    let mut challenge = grant();
    challenge.as_object_mut().unwrap().remove("interval");
    challenge["expires_in"] = json!(1);
    let stop = CancellationToken::new();
    let (result, ()) = tokio::join!(
        device.acquire(&stop, |_, _| {}),
        reply(&listener, "devicecode", challenge)
    );
    assert!(matches!(result, Err(CODE_EXPIRED)));

    let mut next = grant();
    next["user_code"] = json!("NEW-CODE");
    let (result, ()) = tokio::join!(
        device.acquire(&stop, |code, _| {
            assert!(code.as_str() == "NEW-CODE");
            stop.cancel();
        }),
        reply(&listener, "devicecode", next)
    );
    assert!(matches!(result, Err(CANCELLED)));
    assert!(device.diagnostics.detail().is_none());
}

#[tokio::test]
async fn expired_access_token_and_unsafe_challenges_are_rejected() {
    let (device, listener) = mock().await;
    let mut challenge = grant();
    challenge["user_code"] = json!("BAD\u{1b}CODE");
    let stop = CancellationToken::new();
    let (result, ()) = tokio::join!(
        device.acquire(&stop, |_, _| panic!()),
        reply(&listener, "devicecode", challenge)
    );
    assert!(matches!(result, Err(DEVICE)));
    let server = async {
        reply(&listener, "devicecode", grant()).await;
        reply(&listener, "token", json!({"access_token":"opaque","expires_in":0,"id_token":"unused","token_type":"Bearer"})).await;
    };
    let (result, ()) = tokio::join!(device.acquire(&stop, |_, _| {}), server);
    assert!(matches!(result, Err(EXPIRED)));
}

#[tokio::test]
async fn diagnostic_device_failure_retains_only_recognized_codes() {
    for enabled in [false, true] {
        let (mut device, listener) = mock().await;
        device.diagnostics = Diagnostics::new(enabled);
        let response = json!({
            "error": "invalid_client",
            "error_codes": [700016],
            "error_description": "private-user",
            "device_code": "private-code",
            "access_token": "private-token"
        });
        let (result, ()) = tokio::join!(
            device.authorize(|_, _| panic!()),
            reply(&listener, "devicecode", response)
        );
        assert!(matches!(result, Err(DEVICE)));
        assert_eq!(device.diagnostics.detail().is_some(), enabled);
        if let Some(d) = device.diagnostics.detail() {
            assert!(d.code.starts_with("AADSTS700016"));
            assert_eq!(d.stage, "Device authorization");
            assert!(!format!("{d:?}").contains("private"));
        }
    }
}
