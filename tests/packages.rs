#![cfg(any(target_os = "linux", target_os = "macos"))]
//! The runner owns the disposable server and sets HOME to a private helper installation.
use radverk::storage::Environment;
use radverk::{
    db::provision::{self, compare, publish::Deployment},
    storage::{Profile, Secret, ServerCertificate, vault},
};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

// Each synthetic profile has a fresh UUID. Remove its session / Keychain
// entry on assertion failures as well as on success.
struct Login(Profile);

impl Drop for Login {
    fn drop(&mut self) {
        vault::remove(&self.0.account()).unwrap();
    }
}

fn login(cert: Option<&str>, local_bypass: bool) -> Login {
    let (mut profile, _) = Profile::import(
        "fixture".into(),
        Environment::Dev,
        String::new(),
        &format!(
            "Server=127.0.0.1,{};Database=radverk_source;User ID=radverk_probe;Pwd=placeholder",
            env::var("RADVERK_TEST_PORT").unwrap()
        ),
    )
    .unwrap();
    profile.trust_server_certificate = local_bypass;
    if let Some(var) = cert {
        profile.server_certificate =
            Some(ServerCertificate::from_file(&env::var(var).unwrap()).unwrap());
    }
    let password = Secret::new(env::var("RADVERK_TEST_PASSWORD").unwrap());
    vault::set(&profile.account(), &password).unwrap();
    Login(profile)
}

fn live(a: &Profile, b: &Profile) -> bool {
    let session = compare::Session::open([a.clone(), b.clone()], Default::default());
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        assert!(Instant::now() < deadline, "Live comparison timed out");
        match session.poll() {
            Some(Ok(compare::Event::Report { .. })) => return true,
            Some(Err(_)) => return false,
            _ => std::thread::sleep(Duration::from_millis(40)),
        }
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py --packages"]
fn package_round_trip() {
    // Keep the original loopback-only package round trip separate from the
    // verified comparison profiles. No pinned request may enable bypass.
    let local = &login(None, true).0;
    let profile = &login(Some("RADVERK_TEST_CERT"), false).0;
    let wrong = &login(Some("RADVERK_TEST_WRONG_CERT"), false).0;
    let dir = tempfile::tempdir().unwrap();
    let bacpac = dir.path().join("sample data.bacpac");
    let dacpac = dir.path().join("sample schema.dacpac");
    let (progress, _updates) = mpsc::sync_channel(256);
    let stop = CancellationToken::new();
    let source = &profile.database;
    let refused = |e: &str| assert!(e.contains("cannot enforce a certificate pin"));
    refused(
        provision::export(profile, source, &bacpac, stop.clone(), progress.clone()).unwrap_err(),
    );
    refused(
        provision::extract(profile, source, &dacpac, stop.clone(), progress.clone()).unwrap_err(),
    );
    assert!(!bacpac.exists() && !dacpac.exists());
    provision::export(local, source, &bacpac, stop.clone(), progress.clone()).unwrap();
    provision::extract(local, source, &dacpac, stop.clone(), progress.clone()).unwrap();
    for file in [&bacpac, &dacpac] {
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o077, 0);
    }
    let mut schema = zip::ZipArchive::new(fs::File::open(&dacpac).unwrap()).unwrap();
    assert!(schema.by_name("model.xml").is_ok());
    assert!(
        !schema
            .file_names()
            .any(|name| name.unwrap().to_ascii_lowercase().ends_with(".bcp"))
    );
    let compare = |p| provision::compare(p, None, source, &dacpac, stop.clone(), progress.clone());
    assert!(compare(wrong).is_err());
    assert_eq!(compare(profile).unwrap(), "No schema differences found.");
    let import = |p, name| provision::import(p, name, &bacpac, stop.clone(), progress.clone());
    refused(import(profile, "radverk_rejected").unwrap_err());
    import(local, "radverk_restored").unwrap();
    refused(
        Deployment::review(
            profile.clone(),
            "radverk_rejected".into(),
            None,
            dacpac,
            stop,
            progress,
        )
        .err()
        .expect("Pinned publication must be refused"),
    );
    let mut restored = profile.clone();
    restored.database = "radverk_restored".into();
    assert!(live(profile, &restored));
    assert!(!live(wrong, &restored));
    assert!(!live(&restored, wrong));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires scripts/test-mssql.py --packages with process-local CA trust"]
fn trusted_chain_still_requires_pin() {
    let dir = tempfile::tempdir().unwrap();
    let (progress, _) = mpsc::sync_channel(1);
    let trusted = &login(None, false).0;
    let wrong = &login(Some("RADVERK_TEST_WRONG_CERT"), false).0;
    let package = dir.path().join("trusted.dacpac");
    provision::extract(
        trusted,
        &trusted.database,
        &package,
        CancellationToken::new(),
        progress.clone(),
    )
    .unwrap();
    let compare = |p: &Profile| {
        provision::compare(
            p,
            None,
            &p.database,
            &package,
            CancellationToken::new(),
            progress.clone(),
        )
    };
    assert!(compare(trusted).is_ok());
    assert!(compare(wrong).is_err());
}
