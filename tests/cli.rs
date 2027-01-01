#[path = "support/cli.rs"]
mod cli;
use std::io;

#[test]
fn help_and_version_allow_a_pipe_reader_to_exit_early() {
    let dir = tempfile::tempdir().unwrap();
    for flag in ["--help", "--version"] {
        let (reader, writer) = io::pipe().unwrap();
        drop(reader);
        let output = cli::isolated(&dir)
            .arg(flag)
            .stdout(writer)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flag}: {output:?}");
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn redirected_diagnostics_stop_before_profile_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let out = cli::isolated(&dir)
        .args(["profile", "test", "private", "--diagnostics"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains("interactive terminal"));
    assert!(!error.contains("private"));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

fn invoke(dir: &tempfile::TempDir, args: &[&str]) -> std::process::Output {
    cli::isolated(dir).args(args).output().unwrap()
}

#[test]
fn invalid_arguments_show_a_short_hint_without_printing_values() {
    let dir = tempfile::tempdir().unwrap();
    for (args, hint) in [
        (
            &["profile", "add", "x", "DEV"][..],
            "radverk profile add --help",
        ),
        (
            &["profile", "add", "x", "DEV", "--password", "private"],
            "radverk profile add --help",
        ),
        (
            &[
                "profile", "edit", "x", "DEV", "--host", "private", "--port", "0",
            ],
            "radverk profile edit --help",
        ),
        (&["profile", "test"], "radverk profile test --help"),
        (&["--unknown"], "radverk --help"),
        (&["--recover"], "radverk --help"),
        (&["--recover", "private.sql"], "radverk --help"),
        (&["private", "--recover", "query.sql"], "radverk --help"),
        (&["private", "--recover", "-d", "other"], "radverk --help"),
        #[cfg(target_os = "linux")]
        (
            &["private", "--recover", "--session-only"],
            "radverk --help",
        ),
        (&["mcp", "private"], "radverk mcp --help"),
    ] {
        let out = invoke(&dir, args);
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}: {error}");
        assert!(out.stdout.is_empty());
        assert!(
            error.contains(hint) && error.lines().count() == 1,
            "{error}"
        );
        assert!(
            !error.contains("Custom {") && !error.contains("private") && !error.contains("Usage:"),
            "{error}"
        );
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn explicit_help_is_local_and_successful_for_every_command() {
    let dir = tempfile::tempdir().unwrap();
    for path in [
        "doctor",
        "profile",
        "profile add",
        "profile edit",
        "profile list",
        "profile import",
        "profile color",
        "profile test",
        "profile repin",
        "profile remove",
        "profile access",
        "mcp",
        "skill",
        "skill install",
        "skill upgrade",
        "skill status",
        "skill remove",
        "skill print",
        "skill guide",
        "schema",
        "schema search",
        "modules",
        "modules search",
        "describe",
        "relations",
        "context",
        "definition",
        "dependencies",
        "compare-schema",
        "query",
        "explain",
    ] {
        for flag in ["--help", "-h"] {
            let args: Vec<_> = path.split_whitespace().chain([flag]).collect();
            let out = invoke(&dir, &args);
            assert!(
                out.status.success() && out.stderr.is_empty(),
                "{path}: {out:?}"
            );
            let help = String::from_utf8(out.stdout).unwrap();
            assert!(help.contains(&format!("Usage: radverk {path}")), "{help}");
            if matches!(path, "profile add" | "profile edit") {
                for option in ["--host", "--port", "--database", "--user", "--group"] {
                    assert!(help.contains(option), "{help}");
                }
            }
        }
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[test]
fn command_suggestions_only_apply_to_unknown_positional_profiles() {
    let dir = tempfile::tempdir().unwrap();
    for (typo, command) in [
        ("qurey", "query"),
        ("desribe", "describe"),
        ("profiel", "profile"),
    ] {
        let out = invoke(&dir, &[typo]);
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(
            error.contains(&format!("Did you mean '{command}'?")),
            "{error}"
        );
    }
    let out = invoke(&dir, &["qurey", "--profile", "lab", "--stdin", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Did you mean 'query'?"));
    let out = invoke(&dir, &["--profile", "qurey"]);
    let error = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        error.contains("Unknown profile")
            && !error.contains("Did you mean")
            && !error.contains("Custom {")
    );
}

#[test]
fn named_profile_options_keep_the_login_and_database_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let tenant = "11111111-2222-4333-8444-555555555555";
    let path = dir.path().join("config.toml");
    for (verb, database) in [("add", "Reports"), ("edit", "Billing")] {
        let out = invoke(
            &dir,
            &[
                "profile",
                verb,
                "lab",
                "dev",
                "--user",
                "dev@example.test",
                "--group",
                "Team One",
                "--port",
                "1444",
                "--azure-cli",
                tenant,
                "--database",
                database,
                "--host",
                "lab.database.windows.net",
            ],
        );
        assert!(out.status.success(), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("deprecated"));
        let settings = std::fs::read_to_string(&path).unwrap();
        let profiles: radverk::storage::Profiles = toml::from_str(&settings).unwrap();
        let p = &profiles.profiles[0];
        assert_eq!(p.user, "dev@example.test");
        assert_eq!(p.database, database);
        assert_eq!(p.group, "Team One");
        assert_eq!(p.port, Some(1444));
        assert_eq!(p.host, "lab.database.windows.net");
    }
    let original = std::fs::read(&path).unwrap();
    for flags in [
        &[
            "--host",
            "lab.example.test,1444",
            "--port",
            "1444",
            "--database",
            "db",
            "--kerberos",
        ][..],
        &["lab.example.test", "db", "--kerberos", "--group", "mixed"],
        &[
            "--host",
            "lab.example.test",
            "--kerberos",
            "--database",
            "db",
            "--user",
            "extra",
        ],
    ] {
        let out = invoke(
            &dir,
            &[&["profile", "edit", "lab", "DEV"][..], flags].concat(),
        );
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
    let out = invoke(
        &dir,
        &[
            "profile",
            "edit",
            "lab",
            "DEV",
            "sql.example.test",
            "Sample",
            "--kerberos",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("deprecated"));
}

#[test]
fn search_accepts_options_on_either_side_of_the_verb() {
    let dir = tempfile::tempdir().unwrap();
    for command in ["schema", "modules"] {
        let before = invoke(
            &dir,
            &[command, "--profile", "unknown", "search", "term", "--json"],
        );
        let after = invoke(
            &dir,
            &[command, "search", "term", "--profile", "unknown", "--json"],
        );
        assert_eq!(before.status.code(), Some(3), "{before:?}");
        assert_eq!(before, after);
        let duplicate = invoke(
            &dir,
            &[
                command,
                "--profile",
                "unknown",
                "search",
                "term",
                "--profile",
                "other",
            ],
        );
        assert_eq!(duplicate.status.code(), Some(2));
        assert!(duplicate.stderr.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&duplicate.stdout).unwrap();
        assert_eq!(error["error"]["code"], "invalid_input");
    }
    cli::assert_mirrored_audit(&dir);
}

#[cfg(target_os = "linux")]
#[test]
fn explicit_config_still_mirrors_audit_to_the_xdg_root() {
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("xdg");
    let output = cli::isolated(&dir)
        .env("XDG_CONFIG_HOME", &xdg)
        .args([
            "modules",
            "search",
            "term",
            "--profile",
            "unknown",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let audit = std::fs::read(dir.path().join("agent-audit.jsonl")).unwrap();
    assert!(!audit.is_empty());
    assert_eq!(
        std::fs::read(xdg.join("radverk/agent-audit.jsonl")).unwrap(),
        audit
    );
    assert!(
        !dir.path()
            .join(".config/radverk/agent-audit.jsonl")
            .exists()
    );
}
