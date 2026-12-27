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
        #[cfg(target_os = "macos")]
        if self.0.session_only {
            radverk::storage::session::remove(&self.0.account()).unwrap();
            return;
        }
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
    #[cfg(target_os = "macos")]
    if env::var("RADVERK_TEST_SESSION_ONLY").as_deref() == Ok("1") {
        profile.session_only = true;
        radverk::storage::session::set(&profile.account(), &password).unwrap();
        return Login(profile);
    }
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
    let profile = &login(Some("RADVERK_TEST_CERT"), false).0;
    let wrong = &login(Some("RADVERK_TEST_WRONG_CERT"), false).0;
    let dir = tempfile::tempdir().unwrap();
    let bacpac = dir.path().join("sample data.bacpac");
    let dacpac = dir.path().join("sample schema.dacpac");
    let (progress, _) = mpsc::sync_channel(1);
    let stop = CancellationToken::new();
    let source = &profile.database;
    assert!(provision::export(wrong, source, &bacpac, stop.clone(), progress.clone()).is_err());
    assert!(provision::extract(wrong, source, &dacpac, stop.clone(), progress.clone()).is_err());
    assert!(!bacpac.exists() && !dacpac.exists());
    provision::export(profile, source, &bacpac, stop.clone(), progress.clone()).unwrap();
    provision::extract(profile, source, &dacpac, stop.clone(), progress.clone()).unwrap();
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
    assert!(import(wrong, "radverk_rejected").is_err());
    import(profile, "radverk_restored").unwrap();
    let review = |p: &Profile, name: &str| {
        Deployment::review(
            p.clone(),
            name.into(),
            None,
            dacpac.clone(),
            stop.clone(),
            progress.clone(),
        )
    };
    assert!(review(wrong, "radverk_rejected").is_err());
    let deployment = review(profile, "radverk_published").unwrap();
    assert!(
        deployment
            .preview_sql()
            .is_some_and(|sql| sql.contains("radverk_published"))
    );
    assert!(deployment.filtered_report("SqlTable").contains("SqlTable"));
    deployment.publish(stop, progress).unwrap();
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
    let data = dir.path().join("trusted.bacpac");
    let stop = CancellationToken::new();
    let source = &trusted.database;
    assert!(provision::extract(wrong, source, &package, stop.clone(), progress.clone()).is_err());
    assert!(provision::export(wrong, source, &data, stop.clone(), progress.clone()).is_err());
    assert!(!package.exists() && !data.exists());
    // Keep a loopback-only transfer as a control for the unpinned path.
    let local = &login(None, true).0;
    provision::export(local, source, &data, stop.clone(), progress.clone()).unwrap();
    assert!(
        provision::import(
            wrong,
            "radverk_rejected",
            &data,
            stop.clone(),
            progress.clone()
        )
        .is_err()
    );
    provision::import(
        local,
        "radverk_local",
        &data,
        stop.clone(),
        progress.clone(),
    )
    .unwrap();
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
    assert!(
        Deployment::review(
            wrong.clone(),
            "radverk_rejected".into(),
            None,
            package,
            stop,
            progress,
        )
        .is_err()
    );
}
