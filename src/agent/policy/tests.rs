use super::*;
use crate::storage::Environment;

fn effective(path: &Path, profile: &Profile) -> Result<Access> {
    super::effective(&load(path)?, profile)
}

fn fixture() -> Profile {
    Profile::import(
        "lab".into(),
        Environment::Dev,
        "Local".into(),
        "Server=localhost;Database=Sample;UID=fixture_reader;Pwd=discard-me",
    )
    .unwrap()
    .0
}

#[test]
fn permissions_are_private_by_default_and_rechecked_after_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(GRANTS);
    let p = fixture();
    let mut other = fixture();
    other.name = "another".into();
    let check = |database, read| allowed(effective(&path, &p).unwrap(), &p, database, read);
    assert_eq!(check(None, false).unwrap_err().code, "forbidden");

    update(&path, &p, Access::Metadata).unwrap();
    assert!(check(None, false).is_ok());
    assert!(check(None, true).is_err());
    assert!(check(Some("master"), false).is_err());
    assert_eq!(effective(&path, &other).unwrap(), Access::Off);

    update(&path, &p, Access::Read).unwrap();
    update(&path, &other, Access::Metadata).unwrap();
    assert!(check(None, false).is_ok());
    assert!(check(Some("Sample"), true).is_ok());
    for name in ["sample", "Sample ", "", "master"] {
        assert!(check(Some(name), true).is_err());
    }
    update(&path, &p, Access::Off).unwrap();
    assert!(check(None, false).is_err());
    assert!(check(None, true).is_err());
    assert_eq!(effective(&path, &other).unwrap(), Access::Metadata);
    update(&path, &other, Access::Off).unwrap();
    assert_eq!(effective(&path, &other).unwrap(), Access::Off);
}

#[test]
fn edits_to_the_target_or_identity_invalidate_grants() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(GRANTS);
    let p = fixture();
    update(&path, &p, Access::Read).unwrap();
    let changes: &[fn(&mut Profile)] = &[
        |p| p.id = uuid::Uuid::new_v4().to_string(),
        |p| p.name.push('2'),
        |p| p.environment = Environment::Stage,
        |p| p.host = "other.invalid".into(),
        |p| p.port = Some(1444),
        |p| p.user = "other".into(),
        |p| p.database = "master".into(),
        |p| p.editor.read_only = true,
        #[cfg(target_os = "macos")]
        |p| p.session_only = true,
        |p| p.trust_server_certificate = true,
        |p| {
            p.server_certificate = Some(crate::storage::ServerCertificate {
                path: "/certs/server.pem".into(),
                sha256: "1".repeat(64),
            })
        },
        #[cfg(target_os = "linux")]
        |p| p.secret_service = true,
    ];
    for change in changes {
        let mut edited = p.clone();
        change(&mut edited);
        assert_eq!(effective(&path, &edited).unwrap(), Access::Off);
    }
    let mut pinned = p.clone();
    pinned.server_certificate = Some(crate::storage::ServerCertificate {
        path: "/certs/server.pem".into(),
        sha256: "1".repeat(64),
    });
    update(&path, &pinned, Access::Read).unwrap();
    assert_eq!(effective(&path, &pinned).unwrap(), Access::Read);
    pinned.server_certificate.as_mut().unwrap().sha256 = "2".repeat(64);
    assert_eq!(effective(&path, &pinned).unwrap(), Access::Off);
    update(&path, &p, Access::Read).unwrap();
    let mut moved = p.clone();
    moved.group.clear();
    moved.color = Some(crate::storage::ProfileColor(1, 2, 3));
    assert_eq!(effective(&path, &moved).unwrap(), Access::Read);
}

#[test]
fn permissions_do_not_follow_a_change_of_instance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(GRANTS);
    let mut p = fixture();
    p.port = None;
    p.instance = Some("REPORTS".into());
    update(&path, &p, Access::Read).unwrap();
    assert_eq!(effective(&path, &p).unwrap(), Access::Read);
    p.instance = Some("PAYROLL".into());
    assert_eq!(effective(&path, &p).unwrap(), Access::Off);
}

#[test]
fn restricted_targets_cannot_be_granted_read_even_via_a_hand_edited_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(GRANTS);
    for (environment, user) in [
        (Environment::Prod, "reader"),
        (Environment::Dev, "SA "),
        (Environment::Dev, "sa"),
    ] {
        let mut p = fixture();
        p.environment = environment;
        p.user = user.into();
        update(&path, &p, Access::Metadata).unwrap();
        assert_eq!(
            update(&path, &p, Access::Read).unwrap_err().code,
            "forbidden"
        );
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("metadata", "read")).unwrap();
        assert_eq!(effective(&path, &p).unwrap(), Access::Off);
    }
    let mut p = fixture();
    p.kerberos = true;
    assert_eq!(
        update(&path, &p, Access::Metadata).unwrap_err().code,
        "authentication"
    );
    fs::write(&path, "invalid").unwrap();
    assert_eq!(effective(&path, &p).unwrap_err().code, "config_error");
}

#[test]
fn agents_cannot_reuse_session_only_passwords() {
    use crate::storage::session as vault;
    let p = fixture();
    #[cfg(target_os = "macos")]
    let p = Profile {
        session_only: true,
        ..p
    };
    let secret = Secret::new("temporary".into());
    vault::set(&p.account(), &secret).unwrap();
    assert!(p.password().is_ok());
    assert!(p.saved_password().is_err());
    vault::remove(&p.account()).unwrap();
}

#[test]
fn audit_records_only_the_operation_target_time_and_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(AUDIT_LOG);
    let p = fixture();
    append(&path, &event("query", Some(&p), "forbidden")).unwrap();
    append(&path, &event("list", None, "ok")).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let events: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].as_object().unwrap().len(), 6);
    assert!(chrono::DateTime::parse_from_rfc3339(events[0]["time"].as_str().unwrap()).is_ok());
    assert_eq!(events[0]["operation"], "query");
    assert_eq!(events[0]["outcome"], "forbidden");
    assert_eq!(events[0]["profile"], "lab");
    assert_eq!(events[0]["database"], "Sample");
    assert_eq!(events[0]["environment"], "DEV");
    assert!(events[1]["profile"].is_null());
    assert!(!text.contains(&p.user));
}

#[cfg(unix)]
#[test]
fn audit_fails_closed_for_an_unsafe_destination() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(AUDIT_LOG);
    append(&path, &event("list", None, "ok")).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o077, 0);
    let link = dir.path().join("link");
    symlink(&path, &link).unwrap();
    assert_eq!(
        append(&link, &event("list", None, "ok")).unwrap_err().code,
        "audit_error"
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        append(&path, &event("list", None, "ok")).unwrap_err().code,
        "audit_error"
    );
}
