//! Translate only known provider codes. Never use provider text as UI text.
use super::{CLI, DEVICE, EXPIRED, MISSING, WRONG};
use crate::diagnostics::Diagnostics;
use std::{io::Read, process::ChildStderr, sync::mpsc, time::Duration};

const PROVIDER: &str = "Microsoft Entra ID";
type Advice = (&'static str, &'static str);

fn aadsts(code: &str) -> Option<Advice> {
    Some(match code {
        "AADSTS53003" => (
            "AADSTS53003 · Blocked by Conditional Access",
            "Ask your admin to check the applied sign-in policy.",
        ),
        "AADSTS700016" => (
            "AADSTS700016 · Application not found",
            "Verify the client ID and app registration in this tenant.",
        ),
        "AADSTS65001" => (
            "AADSTS65001 · Consent required",
            "Check consent for Azure SQL in this tenant.",
        ),
        "AADSTS90002" => (
            "AADSTS90002 · Tenant not found",
            "Check the tenant ID and Azure cloud.",
        ),
        "AADSTS50020" => (
            "AADSTS50020 · Account mismatch",
            "Sign in with an account in the requested tenant.",
        ),
        "AADSTS50076" => (
            "AADSTS50076 · MFA required",
            "Sign in again and complete multifactor authentication.",
        ),
        "AADSTS7000218" => (
            "AADSTS7000218 · Client authentication required",
            "Check public client flows in the app registration.",
        ),
        _ => return None,
    })
}

// A descendant may inherit stderr. Never wait indefinitely for its EOF.
// Drain large responses but retain at most 32 KiB on the reader thread.
pub(super) fn azure_reader(mut pipe: ChildStderr) -> mpsc::Receiver<Option<Advice>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        let _ = pipe.by_ref().take(32768).read_to_end(&mut bytes);
        let advice = std::str::from_utf8(&bytes).ok().and_then(|text| {
            text.split(|c: char| !c.is_ascii_alphanumeric())
                .find_map(aadsts)
        });
        let _ = tx.send(advice);
        let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    });
    rx
}

pub(super) fn azure(diag: &Diagnostics, token: bool, rx: mpsc::Receiver<Option<Advice>>) {
    let (code, next) = rx
        .recv_timeout(Duration::from_millis(150))
        .ok()
        .flatten()
        .unwrap_or((
            "Azure CLI command failed",
            "Check az version, az login and the active subscription.",
        ));
    diag.record(
        PROVIDER,
        if token {
            "Azure CLI token request"
        } else {
            "Azure CLI account check"
        },
        code,
        next,
    );
}

pub(super) fn device(diag: &Diagnostics, stage: &'static str, codes: &[u32]) {
    if !diag.enabled() {
        return;
    }
    let (code, next) = codes
        .iter()
        .find_map(|n| aadsts(&format!("AADSTS{n}")))
        .unwrap_or((
            "Authorization failed",
            "Check device flow, consent and the sign-in policy.",
        ));
    diag.record(PROVIDER, stage, code, next);
}

pub(super) fn fallback(diag: &Diagnostics, error: &crate::storage::Error) {
    let (stage, code, next) = match *error {
        MISSING => (
            "Azure CLI startup",
            "Cannot start az",
            "Check PATH and install Azure CLI 2.54 or later.",
        ),
        WRONG => (
            "Identity verification",
            "Account or tenant mismatch",
            "Verify the active account and tenant against the profile.",
        ),
        EXPIRED => (
            "Token validation",
            "Expired or empty token",
            "Sign in again and check the system clock.",
        ),
        CLI => (
            "Azure CLI response",
            "Invalid account or token response",
            "Check az version and the active subscription.",
        ),
        DEVICE => (
            "Device authorization",
            "Device sign-in failed",
            "Verify the tenant, client ID and public client settings.",
        ),
        _ => return,
    };
    diag.record(PROVIDER, stage, code, next);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entra::{SignIn, run_cli};
    use std::process::Command;

    #[test]
    fn azure_cli_never_echoes_the_response_or_unknown_codes() {
        for enabled in [false, true] {
            let flow = SignIn::with_diagnostics(Diagnostics::new(enabled));
            let mut cmd = Command::new("sh");
            cmd.args([
                "-c",
                "echo 'private-access-token'; echo 'Password=private AADSTS53003: private' >&2; exit 1",
                "get-access-token",
            ]);
            assert!(matches!(run_cli(cmd, &flow), Err(CLI)));
            let detail = flow.diagnostics.detail();
            assert_eq!(detail.is_some(), enabled);
            if let Some(d) = detail {
                assert!(d.code.starts_with("AADSTS53003"));
                assert_eq!(d.stage, "Azure CLI token request");
                assert!(!format!("{d:?}").contains("private"));
            }
        }
        assert!(aadsts("AADSTS999999").is_none());
    }
}
