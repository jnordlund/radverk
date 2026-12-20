#![cfg(target_os = "linux")]
//! Run the same test binary on private buses to verify persistence across logins.
#[path = "support/grant.rs"]
mod grant;
use grant::grant;
use radverk::agent::policy::{self, Access};
use radverk::storage::Environment;
use radverk::storage::{Profile, Profiles, SaveError, Secret, vault};
use secret_service::{EncryptionType, blocking::SecretService};
use std::{env, fs, os::unix::fs::PermissionsExt, process::Command};
use uuid::Uuid;

#[test]
#[ignore = "requires dbus-run-session and gnome-keyring-daemon"]
fn desktop_credentials() {
    match env::var("RADVERK_PRIVATE_KEYRING_TEST").as_deref() {
        Ok("save") => return save(),
        Ok("reload") => return reload(),
        Ok("remove") => return remove(),
        _ => {}
    }
    let private_dir = || {
        tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap()
    };
    let home = private_dir();
    let dir = home.path();
    for phase in ["save", "reload", "remove"] {
        let runtime = private_dir();
        let status = Command::new("dbus-run-session")
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap())
            .env(
                "LD_LIBRARY_PATH",
                env::var_os("LD_LIBRARY_PATH").unwrap_or_default(),
            )
            .env("HOME", dir)
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("GNOME_KEYRING_CONTROL", runtime.path().join("keyring"))
            .env("RADVERK_CONFIG_DIR", dir.join("config"))
            .env("RADVERK_PRIVATE_KEYRING_TEST", phase)
            .args([
                "--",
                "sh",
                "-ec",
                r#"
                printf temporary | gnome-keyring-daemon --unlock --components=secrets \
                    --control-directory="$GNOME_KEYRING_CONTROL" >/dev/null
                exec "$1" --ignored --exact desktop_credentials
            "#,
                "keyring-test",
            ])
            .arg(env::current_exe().unwrap())
            .status()
            .unwrap();
        assert!(status.success(), "Secret Service {phase} failed");
    }
}

fn save() {
    let _lock = Profiles::lock().unwrap();
    let mut settings = Profiles::load().unwrap();
    assert!(settings.profiles.is_empty());
    let (mut p, secret) = Profile::import(
        "lab".into(),
        Environment::Dev,
        String::new(),
        "Server=localhost;Database=One;UID=test;Pwd='Å;original  '",
    )
    .unwrap();
    p.secret_service = true;
    assert!(settings.put(None, p.clone(), None).is_err());
    settings.put(None, p.clone(), Some(&secret)).unwrap();
    assert!(!vault::contains(&p.account()));
    assert!(p.password().is_ok_and(|s| *s == *secret));
    assert!(
        !fs::read_to_string(Profiles::path().unwrap())
            .unwrap()
            .contains("original")
    );
}

fn reload() {
    let _lock = Profiles::lock().unwrap();
    let mut settings = Profiles::load().unwrap();
    let old = settings.profiles[0].clone();
    assert!(old.password().is_ok_and(|s| *s == "Å;original  "));
    // Simulate an existing pre-upgrade item with no environment binding.
    let service = SecretService::connect(EncryptionType::Dh).unwrap();
    let account = old.account();
    let legacy = account.strip_prefix("v2|DEV|").unwrap();
    let attrs = |account| {
        std::collections::HashMap::from([("service", "radverk.sql-login"), ("account", account)])
    };
    let item = service
        .search_items(attrs(&account))
        .unwrap()
        .unlocked
        .pop()
        .unwrap();
    item.set_attributes(attrs(legacy)).unwrap();
    assert!(old.password().is_ok_and(|s| *s == "Å;original  "));
    drop(_lock);
    grant(
        Profiles::path().unwrap().parent().unwrap(),
        "lab",
        "metadata",
    );
    assert!(policy::authorize(&old, None, false).is_err_and(|e| e.code == "authentication"));
    let _lock = Profiles::lock().unwrap();
    let mut redirected = old.clone();
    redirected.host = "another.invalid".into();
    assert!(redirected.password().is_err());
    let mut next = old.clone();
    next.id = Uuid::new_v4().to_string();
    let replacement = Secret::new("new password".into());

    // Force the atomic config rename to fail after creating the new item.
    let path = Profiles::path().unwrap();
    let backup = path.with_extension("before");
    fs::rename(&path, &backup).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        settings.put_checked(Some(0), next.clone(), Some(&replacement)),
        Err(SaveError::Write(_))
    ));
    fs::remove_dir(&path).unwrap();
    fs::rename(&backup, &path).unwrap();
    assert!(next.password().is_err());
    assert!(settings.profiles[0] == old && old.password().is_ok());

    settings
        .put(Some(0), next.clone(), Some(&replacement))
        .unwrap();
    assert!(old.password().is_err());
    assert!(next.password().is_ok_and(|s| *s == *replacement));
    drop(_lock);
    grant(path.parent().unwrap(), "lab", "metadata");
    vault::set(&next.account(), &Secret::new("override".into())).unwrap();
    assert!(next.password().is_ok_and(|s| *s == "override"));
    assert!(policy::authorize(&next, None, false).is_ok_and(|s| *s == *replacement));
    comparison_report();
    policy::set(&next, Access::Off).unwrap();
    assert!(policy::authorize(&next, None, false).is_err_and(|e| e.code == "forbidden"));
    grant(path.parent().unwrap(), "lab", "metadata");
    vault::remove(&next.account()).unwrap();
    assert!(next.password().is_ok_and(|s| *s == *replacement));

    // Lock the collection used by Radverk. Debian 12's secret-tool can crash on lock.
    let service = SecretService::connect(EncryptionType::Dh).unwrap();
    let collection = service.get_default_collection().unwrap();
    collection.lock().unwrap();
    assert!(collection.is_locked().unwrap());
    assert!(
        next.password()
            .is_err_and(|e| e.to_string().contains("locked"))
    );
    assert!(policy::authorize(&next, None, false).is_err_and(|e| e.code == "authentication"));
    let _lock = Profiles::lock().unwrap();
    let mut session = next.clone();
    session.id = Uuid::new_v4().to_string();
    assert!(matches!(
        settings.put_checked(Some(0), session.clone(), Some(&replacement)),
        Err(SaveError::Credential(_))
    ));
    session.secret_service = false;
    assert!(matches!(
        settings.put_checked(Some(0), session.clone(), Some(&replacement)),
        Err(SaveError::Previous(_))
    ));
    assert!(!vault::contains(&session.account()));
    assert!(settings.profiles[0] == next && Profiles::load().unwrap().profiles[0] == next);
    assert!(settings.remove(0).is_err());
    assert!(Profiles::load().unwrap().profiles[0] == next);
}

fn remove() {
    let settings = Profiles::load().unwrap();
    let p = &settings.profiles[0];
    assert!(p.password().is_ok_and(|s| *s == "new password"));
    let out = Command::new(env!("CARGO_BIN_EXE_radverk"))
        .args(["profile", "remove", "lab"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(Profiles::load().unwrap().profiles.is_empty());
    assert!(
        p.password()
            .is_err_and(|e| e.to_string().contains("missing"))
    );
}

// Exercise the real keyring and private helper pipe without a SQL Server.
// The synthetic helper fails on any attempt to request a script or details.
fn comparison_report() {
    let home = tempfile::tempdir().unwrap();
    let helper = home
        .path()
        .join(".local/share/radverk/bacpac/radverk-bacpac");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&helper, r#"#!/bin/sh
set -eu
test "$1" = "--live-schema"
IFS= read -r endpoints
case "$endpoints" in
  *'"Password":"new password"'*'"Password":"new password"'*) ;;
  *) exit 20 ;;
esac
if test "$DENY" = yes; then exit 22; fi
echo '{"phase":"comparing"}'
echo '{"changes":[{"action":"Add","kind":"Index","name":"IX_One","selectable":true,"included":true}]}'
if IFS= read -r command; then touch "$HOME/unexpected"; fi
"#).unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    for (deny, exit) in [("no", 0), ("yes", 3)] {
        let out = Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("HOME", home.path())
            .env("DENY", deny)
            .args([
                "compare-schema",
                "--profile",
                "lab",
                "--target",
                "lab",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(exit));
        assert!(out.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("new password"));
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        if exit == 0 {
            assert_eq!(value["data"]["difference"]["changes"][0]["action"], "add");
        } else {
            assert_eq!(value["error"]["code"], "permission_denied");
        }
        assert!(!home.path().join("unexpected").exists());
    }
}
