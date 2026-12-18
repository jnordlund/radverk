#![cfg(target_os = "linux")]
//! The runner owns the disposable server and sets HOME to a private helper installation.
use radverk::{
    db::provision,
    storage::{Profile, Secret, vault},
};
use std::{env, fs, os::unix::fs::PermissionsExt, sync::mpsc};
use tokio_util::sync::CancellationToken;

#[test]
#[ignore = "requires scripts/test-mssql.py --packages"]
fn package_round_trip() {
    let _session = vault::Session;
    let profile = Profile::import_settings(
        "fixture".into(),
        "LOCAL".into(),
        String::new(),
        &format!(
            "Server=127.0.0.1,{};Database=radverk_source;User ID=radverk_probe;TrustServerCertificate=True",
            env::var("RADVERK_TEST_PORT").unwrap()
        ),
    )
    .unwrap();
    let password = Secret::new(env::var("RADVERK_TEST_PASSWORD").unwrap());
    vault::set(&profile.account(), &password).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bacpac = dir.path().join("sample data.bacpac");
    let dacpac = dir.path().join("sample schema.dacpac");
    let (progress, _updates) = mpsc::sync_channel(256);
    let stop = CancellationToken::new();
    let source = &profile.database;
    provision::export(&profile, source, &bacpac, stop.clone(), progress.clone()).unwrap();
    provision::extract(&profile, source, &dacpac, stop.clone(), progress.clone()).unwrap();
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
    let report = provision::compare(
        &profile,
        None,
        source,
        &dacpac,
        stop.clone(),
        progress.clone(),
    )
    .unwrap();
    assert_eq!(report, "No schema differences found.");
    provision::import(&profile, "radverk_restored", &bacpac, stop, progress).unwrap();
}
