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

#[cfg(target_os = "linux")]
#[test]
fn linux_config_directory_precedence() {
    let home = tempfile::tempdir().unwrap();
    let xdg = home.path().join("custom settings");
    let explicit = home.path().join("override");
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_radverk"));
        cmd.current_dir(home.path())
            .env("HOME", home.path())
            .env_remove("RADVERK_CONFIG_DIR")
            .env_remove("XDG_CONFIG_HOME")
            .arg("profile");
        cmd
    };
    let add = |cmd: &mut Command, name: &str| {
        let output = cmd
            .args(["add", name, "DEV", "localhost", "db", "tester"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    add(&mut cli(), "original");
    let original = home.path().join(".config/radverk/config.toml");
    let before = fs::read(&original).unwrap();
    add(
        cli().env_remove("HOME").env("XDG_CONFIG_HOME", &xdg),
        "custom",
    );
    add(
        cli()
            .env("XDG_CONFIG_HOME", &xdg)
            .env("RADVERK_CONFIG_DIR", &explicit),
        "explicit",
    );
    assert_eq!(fs::read(original).unwrap(), before);
    for (path, expected) in [
        (xdg.join("radverk/config.toml"), "custom"),
        (explicit.join("config.toml"), "explicit"),
    ] {
        let saved: Profiles = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(saved.profiles.len(), 1);
        assert_eq!(saved.profiles[0].name, expected);
    }
    for invalid in ["", "relative"] {
        let list = cli()
            .env("XDG_CONFIG_HOME", invalid)
            .arg("list")
            .output()
            .unwrap();
        assert!(list.status.success());
        assert!(String::from_utf8(list.stdout).unwrap().contains("original"));
    }
    let invalid = cli()
        .env("XDG_CONFIG_HOME", &xdg)
        .env("RADVERK_CONFIG_DIR", "relative")
        .arg("list")
        .output()
        .unwrap();
    assert!(!invalid.status.success());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_cli_manages_settings_without_a_terminal_or_keyring() {
    let dir = tempfile::tempdir().unwrap();
    let cli = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .arg("profile")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let read = || {
        let data = fs::read_to_string(dir.path().join("config.toml")).unwrap();
        assert!(!data.contains("password"));
        toml::from_str::<Profiles>(&data).unwrap().profiles
    };
    assert!(
        cli(&["add", "lab", "DEV", "localhost", "db", "tester"]).contains("Password not saved")
    );
    let original = read().remove(0);
    cli(&["edit", "lab", "DEV", "other.invalid", "other", "tester"]);
    let edited = read().remove(0);
    assert_ne!(original.id, edited.id);
    assert_eq!(edited.host, "other.invalid");
    assert!(edited.password().is_err());
    cli(&["remove", "lab"]);
    assert!(read().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn named_instances_are_listed_and_ambiguous_edits_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    for (command, host) in [("add", r"db\SQLEXPRESS"), ("edit", r"db\ANALYTICS")] {
        assert!(
            cli(&[command, "lab", "DEV", host, "db", "tester"])
                .status
                .success()
        );
        let listed = cli(&["list"]);
        assert!(String::from_utf8_lossy(&listed.stdout).contains(&format!("{host} / db")));
    }
    assert!(
        !cli(&["edit", "lab", "DEV", r"db\OTHER,1433", "db", "tester"])
            .status
            .success()
    );
    assert!(String::from_utf8_lossy(&cli(&["list"]).stdout).contains(r"db\ANALYTICS"));
}

#[cfg(target_os = "linux")]
#[test]
fn unavailable_secret_service_preserves_the_saved_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}/missing", dir.path().display()),
            )
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        cli(&["add", "lab", "DEV", "localhost", "db", "tester"])
            .status
            .success()
    );
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("secret_service"));
    let persistent = format!("{saved}secret_service = true\n");
    fs::write(&path, &persistent).unwrap();
    let list = cli(&["list"]);
    assert!(
        String::from_utf8(list.stdout)
            .unwrap()
            .contains("[Secret Service]")
    );
    for args in [
        &["test", "lab"][..],
        &["remove", "lab"],
        &["edit", "lab", "--session-only"],
    ] {
        let out = cli(args);
        assert!(!out.status.success());
        assert!(
            String::from_utf8(out.stderr)
                .unwrap()
                .contains("Secret Service unavailable")
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), persistent);
    }
}

#[test]
fn entra_cli_add_edit_and_remove_never_require_password_storage() {
    let dir = tempfile::tempdir().unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .env("PATH", dir.path())
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    let tenant = "11111111-2222-4333-8444-555555555555";
    let path = dir.path().join("config.toml");
    for (verb, flag, label) in [
        ("add", "--entra-mfa", "Entra MFA"),
        ("edit", "--azure-cli", "Azure CLI"),
    ] {
        assert!(
            cli(&[
                verb,
                "lab",
                "DEV",
                "sample.database.windows.net",
                "Sample",
                "dev@example.test",
                flag,
                tenant
            ])
            .status
            .success()
        );
        let list = String::from_utf8(cli(&["list"]).stdout).unwrap();
        assert!(list.contains(label) && list.contains(tenant) && list.contains("dev@example.test"));
        let saved = fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("password") && !saved.contains("token"));
        assert!(
            toml::from_str::<Profiles>(&saved).unwrap().profiles[0]
                .entra
                .is_some()
        );
    }
    let client = "22222222-2222-4333-8444-555555555555";
    let edit = [
        "edit",
        "lab",
        "DEV",
        "sample.database.windows.net",
        "Sample",
        "dev@example.test",
    ];
    for invalid in [
        &["--client-id", client][..],
        &["--azure-cli", tenant, "--client-id", client],
        &["--client-id", "invalid", "--entra-mfa", tenant],
        &[
            "--entra-mfa",
            tenant,
            "--client-id",
            client,
            "--client-id",
            client,
        ],
    ] {
        assert!(!cli(&[&edit[..], invalid].concat()).status.success());
    }
    assert!(
        cli(&[&edit[..], &["--client-id", client, "--entra-mfa", tenant]].concat())
            .status
            .success()
    );
    assert!(fs::read_to_string(&path).unwrap().contains(client));
    assert!(String::from_utf8_lossy(&cli(&["list"]).stdout).contains(client));
    assert!(
        cli(&[&edit[..], &["--azure-cli", tenant]].concat())
            .status
            .success()
    );
    assert!(!fs::read_to_string(&path).unwrap().contains(client));
    let missing = cli(&["test", "lab"]);
    assert!(
        !missing.status.success()
            && String::from_utf8_lossy(&missing.stderr).contains("Install Azure CLI")
    );
    assert!(cli(&["remove", "lab"]).status.success());
}

#[test]
fn kerberos_profiles_round_trip_without_sql_credentials_or_a_domain() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .env(
                "KRB5CCNAME",
                format!("FILE:{}/missing", dir.path().display()),
            )
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        cli(&[
            "add",
            "lab",
            "DEV",
            "sql.example.test",
            "Sample",
            "--kerberos"
        ])
        .status
        .success()
    );
    assert!(
        cli(&[
            "edit",
            "lab",
            "DEV",
            "sql.example.test,1444",
            "Sample",
            "Team",
            "--kerberos"
        ])
        .status
        .success()
    );
    let saved = fs::read_to_string(&path).unwrap();
    let profile = toml::from_str::<Profiles>(&saved)
        .unwrap()
        .profiles
        .remove(0);
    assert!(
        profile.kerberos
            && profile.user.is_empty()
            && profile.group == "Team"
            && profile.port == Some(1444)
    );
    assert!(!saved.contains("user") && !saved.contains("password") && !saved.contains("entra"));
    assert!(String::from_utf8_lossy(&cli(&["list"]).stdout).contains("[Kerberos]"));
    for flags in [
        ["--kerberos", "--trust-server-certificate"],
        ["--kerberos", "--secret-service"],
        ["--kerberos", "--kerberos"],
    ] {
        assert!(
            !cli(&[
                "edit",
                "lab",
                "DEV",
                "sql.example.test",
                "Sample",
                flags[0],
                flags[1]
            ])
            .status
            .success()
        );
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    let test = cli(&["test", "lab"]);
    let message = String::from_utf8_lossy(&test.stderr);
    assert!(
        !test.status.success()
            && (message.contains("kinit") || message.contains("Cannot run klist"))
    );
    assert!(!message.contains("SQL password"));
    assert!(cli(&["remove", "lab"]).status.success());
}

#[test]
fn pin_profiles_without_disabling_tls_or_prompting_for_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let cert = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/server.pem");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .arg("profile")
            .args(args)
            .output()
            .unwrap()
    };
    let flag = "--server-certificate";
    let args = [
        "add",
        "lab",
        "PROD",
        "sql.example.test",
        "Sample",
        "--kerberos",
        flag,
        cert,
    ];
    assert!(cli(&args).status.success());
    let saved = fs::read_to_string(dir.path().join("config.toml")).unwrap();
    let p = toml::from_str::<Profiles>(&saved)
        .unwrap()
        .profiles
        .remove(0);
    let pin = p.server_certificate.unwrap();
    assert!(p.kerberos && !p.trust_server_certificate);
    assert_eq!(pin.path, cert);
    let list = String::from_utf8(cli(&["list"]).stdout).unwrap();
    assert!(list.contains(&pin.sha256) && list.contains(cert));
    let edit = [
        "edit",
        "lab",
        "DEV",
        "sample.database.windows.net",
        "Sample",
        "dev@example.test",
        flag,
        cert,
        "--entra-mfa",
        "11111111-2222-4333-8444-555555555555",
    ];
    assert!(cli(&edit).status.success());
    let list = String::from_utf8(cli(&["list"]).stdout).unwrap();
    assert!(list.contains("Entra MFA") && list.contains(&pin.sha256));
    for flags in [
        &[flag, "relative.pem"][..],
        &[flag, cert, flag, cert],
        &[flag, cert, "--trust-server-certificate"],
    ] {
        assert!(
            !cli(&[
                &[
                    "edit",
                    "lab",
                    "DEV",
                    "sql.example.test",
                    "Sample",
                    "--kerberos"
                ][..],
                flags
            ]
            .concat())
            .status
            .success()
        );
    }
    assert!(String::from_utf8_lossy(&cli(&["list"]).stdout).contains("Entra MFA"));
}

#[test]
fn closing_profile_output_early_preserves_the_command_result() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut profile = String::from(
        r#"[[profiles]]
id = "c86bc24e-7bfd-442e-9ac6-10a4ce430447"
name = "fixture"
environment = "DEV"
group = "Example"
host = "sql.example.test"
port = 1433
database = "Sample"
user = "reader"
"#,
    );
    if cfg!(target_os = "macos") {
        profile.push_str("session_only = true\n");
    }
    fs::write(&path, profile).unwrap();
    let cli = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_radverk"));
        cmd.env("RADVERK_CONFIG_DIR", dir.path())
            .arg("profile")
            .args(args);
        cmd
    };
    for args in [&["list"][..], &["list", "--json"]] {
        let output = cli(args)
            .stdout(fs::File::open(&path).unwrap())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
    }
    for args in [&["list"][..], &["list", "--json"], &["remove", "fixture"]] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = cli(args).stdout(writer).output().unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    assert!(cli(&["list"]).output().unwrap().stdout.is_empty());
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    assert_eq!(
        cli(&["remove", "missing"])
            .stdout(writer)
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn local_config_errors_are_located_and_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", dir.path())
            .args(["profile", "list"])
            .args(args)
            .output()
            .unwrap()
    };
    for (source, reason) in [
        ("host =\n", "line 3 col 7: Missing value."),
        ("host =", "line 3 col 7: Missing value."),
        ("host = 'Malmö' ?", "line 3 col 16: Invalid TOML syntax."),
        (
            "color = 'private_marker'",
            "line 3 col 9: Invalid hex color.",
        ),
        (
            "[profiles.entra]\nclient_id = 'private_marker'",
            "line 4 col 13: Invalid UUID.",
        ),
        ("name = 'private_marker'", "line 3 col 1: Duplicate key."),
        ("private_marker = 1", "line 3 col 1: Unknown field."),
        ("port = 'private_marker'", "line 3 col 8: Wrong type."),
        ("host = 'private_marker'", "line 1 col 1: Missing 'id'."),
        (
            "environment = 'private_marker'",
            "line 3 col 15: Invalid value.",
        ),
    ] {
        let text = format!("[[profiles]]\nname = 'å_private_marker'\n{source}");
        fs::write(&path, &text).unwrap();
        let out = cli(&[]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert_eq!(
            String::from_utf8(out.stderr).unwrap(),
            format!("Error: config.toml {reason}\n")
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    let out = cli(&["--json"]);
    assert!(!out.status.success());
    assert!(out.stderr.is_empty());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["error"]["code"], "config_error");
    assert_eq!(json["error"]["message"], "Cannot load Radverk profiles.");
    assert!(!json.to_string().contains("private_marker"));
    // Successful deserialization must still run regular profile validation.
    let text = "[[profiles]]\nid='private_marker'\nname='demo'\nenvironment='DEV'\ngroup=''\nhost='x'\ndatabase='db'";
    fs::write(&path, text).unwrap();
    let out = cli(&[]);
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "Error: Invalid profile. Check name, environment, host, port, database and user.\n"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), text);
}
