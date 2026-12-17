use radverk::storage::Profiles;
use std::{fs, process::Command};

#[test]
fn profile_color_preserves_existing_settings_and_requires_no_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let original = r#"[[profiles]]
id = "c86bc24e-7bfd-442e-9ac6-10a4ce430447"
name = "fixture"
environment = "PROD"
group = "Example"
host = "sql.example.test"
port = 1433
database = "Sample"
user = "reader"
"#;
    fs::write(&path, original).unwrap();
    let read = || {
        toml::from_str::<Profiles>(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .profiles
            .remove(0)
    };
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    let old = read();
    assert!(old.color.is_none());
    assert!(cli(&["color", "fixture", "a78bFa"]).status.success());
    assert_eq!(read().account(), old.account());
    let listed = cli(&["list"]);
    assert!(
        String::from_utf8(listed.stdout)
            .unwrap()
            .contains("Sample  #A78BFA")
    );
    let saved = fs::read(&path).unwrap();
    for invalid in [
        "",
        "red",
        "++1122",
        "12345",
        "ZZZZZZ",
        "11223344",
        "#1122😶",
    ] {
        assert!(!cli(&["color", "fixture", invalid]).status.success());
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
    assert!(!cli(&["color", "missing", "123456"]).status.success());
    assert!(cli(&["color", "fixture", "#001122"]).status.success());
    assert_eq!(String::from(read().color.unwrap()), "#001122");
    assert!(cli(&["color", "fixture", "default"]).status.success());
    assert!(read() == old);
}
