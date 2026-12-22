//! Exercise the real binary with closed stdin, isolated profiles and no SQL server.
#[path = "support/grant.rs"]
mod grant;
use grant::grant;
use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Stdio},
};
use tempfile::TempDir;

struct Lab(TempDir);

impl Lab {
    fn new() -> Self {
        let lab = Self(tempfile::tempdir().unwrap());
        let mut settings = String::new();
        for (i, (name, env)) in [("billing", "DEV"), ("private", "PROD")].iter().enumerate() {
            settings.push_str(&format!(
                r#"
[[profiles]]
id = "20000000-0000-4000-8000-00000000000{i}"
name = "{name}"
environment = "{env}"
database = "Billing"
host = "private.invalid"
port = 1433
user = "private_login"
group = "private_group"
"#
            ));
        }
        fs::write(lab.0.path().join("config.toml"), settings).unwrap();
        lab
    }

    fn call(&self, args: &[&str], exit: i32) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("RADVERK_CONFIG_DIR", self.0.path())
            .env("HOME", self.0.path())
            .env_remove("XDG_CONFIG_HOME")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(exit), "{args:?} {out:?}");
        assert!(out.stderr.is_empty(), "{out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            !stdout.contains("private") && !stdout.contains("marker"),
            "{stdout}"
        );
        let reply: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(reply["version"], 1);
        assert_eq!(reply["ok"], exit == 0);
        reply
    }
}

#[test]
fn discovery_hides_private_targets_and_tracks_changes() {
    let lab = Lab::new();
    let list = ["profile", "list", "--json"];
    assert_eq!(lab.call(&list, 0)["data"], json!([]));
    let search = [
        "schema",
        "search",
        "Customer",
        "--profile",
        "billing",
        "--json",
    ];
    assert_eq!(
        lab.call(&search, 3),
        lab.call(
            &[
                "schema",
                "search",
                "Customer",
                "--profile",
                "unknown",
                "--json"
            ],
            3
        )
    );
    grant(lab.0.path(), "billing", "metadata");
    assert_eq!(
        lab.call(&list, 0)["data"],
        json!([{"profile":"billing","environment":"DEV","database":"Billing","access":"metadata"}])
    );
    let status = lab.call(&["profile", "access", "billing"], 0);
    assert_eq!(status["target"]["database"], "Billing");
    assert_eq!(status["data"]["access"], "metadata");
    assert_eq!(
        lab.call(
            &["context", "invoice", "--profile", "billing", "-d", "Other"],
            3
        )["error"]["code"],
        "forbidden"
    );
    lab.call(&["profile", "access", "billing", "off"], 0);
    assert_eq!(lab.call(&list, 0)["data"], json!([]));
    lab.call(&search, 3);
}

#[test]
fn reads_require_a_separate_grant_and_never_log_sql() {
    let lab = Lab::new();
    lab.call(&["profile", "access", "billing", "read"], 3);
    lab.call(
        &["profile", "access", "private", "read", "--dedicated-reader"],
        3,
    );
    grant(lab.0.path(), "billing", "metadata");
    for cmd in ["query", "explain"] {
        assert_eq!(
            lab.call(&[cmd, "--profile", "billing", "--stdin"], 3)["error"]["code"],
            "forbidden"
        );
    }
    grant(lab.0.path(), "billing", "read");
    lab.call(&["query", "--profile", "billing", "--stdin"], 2);
    lab.call(
        &[
            "query",
            "--profile",
            "billing",
            "--file",
            "/no/such/radverk.sql",
        ],
        2,
    );
    let path = lab.0.path().join("read.sql");
    fs::write(&path, "SELECT 'marker';").unwrap();
    #[cfg(target_os = "linux")]
    for cmd in [
        vec!["overview"],
        vec!["describe", "dbo.Test"],
        vec!["relations", "dbo.Test"],
        vec!["context", "--between", "A", "B", "--budget", "2"],
        vec![
            "query",
            "--file",
            path.to_str().unwrap(),
            "--limit",
            "1",
            "--timeout",
            "3",
            "--summary",
        ],
        vec!["explain", "SELECT 'marker'"],
    ] {
        let args = [cmd.as_slice(), &["--profile", "billing", "--json"]].concat();
        assert_eq!(lab.call(&args, 3)["error"]["code"], "authentication");
    }
    let log = fs::read_to_string(lab.0.path().join("agent-audit.jsonl")).unwrap();
    assert!(
        !log.contains("marker")
            && !log.contains("private_login")
            && !log.contains("private.invalid")
    );
    assert!(
        log.lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .any(|v| v["operation"] == "query"
                && v["outcome"] == "forbidden"
                && v["database"] == "Billing")
    );
}

#[test]
fn overview_uses_metadata_grants_and_validates_the_budget() {
    let lab = Lab::new();
    let overview = |extra: &[&str], exit| {
        let args = [&["overview", "--profile", "billing", "--json"][..], extra].concat();
        lab.call(&args, exit)["error"]["code"].clone()
    };
    for value in ["1", "1048577", "bad"] {
        assert_eq!(overview(&["--budget", value], 2), "invalid_input");
    }
    assert_eq!(overview(&["--budget", "2"], 3), "forbidden");
    grant(lab.0.path(), "billing", "metadata");
    assert_eq!(overview(&["--database", "Other"], 3), "forbidden");
}

#[test]
fn describe_validates_batches_before_access_and_requires_one_authorized_target() {
    let lab = Lab::new();
    let describe = |args: &[&str], exit| {
        let args = [&["describe"][..], args, &["--profile", "billing", "--json"]].concat();
        lab.call(&args, exit)["error"]["code"].clone()
    };
    for args in [
        &[][..],
        &["dbo.Test"; 17],
        &["A", "B", "--fields", "indexes,marker"],
        &["A", "--fields", "indexes,indexes"],
        &["A", "--fields", "columns,"],
        &["A", "--fields", ""],
        &["A", "--budget", "1"],
        &["A", "--budget", "65537"],
    ] {
        assert_eq!(describe(args, 2), "invalid_input");
    }
    for args in [
        &["dbo.Test"; 16][..],
        &[
            "A",
            "B",
            "--fields",
            "indexes,foreign_keys",
            "--budget",
            "65536",
        ],
        &["A", "--fields", "columns,row_count"],
        &["A", "--budget", "2"],
    ] {
        assert_eq!(describe(args, 3), "forbidden");
    }
    grant(lab.0.path(), "billing", "metadata");
    assert_eq!(describe(&["A", "B", "-d", "Other"], 3), "forbidden");
}

#[test]
fn malformed_commands_fail_before_contacting_a_server() {
    let lab = Lab::new();
    for args in [
        &["query", "--stdin", "--json"][..],
        &[
            "compare-schema",
            "--profile",
            "billing",
            "--target",
            "private",
            "--diagnostics",
            "--json",
        ],
        &[
            "query",
            "--profile",
            "billing",
            "--stdin",
            "--diagnostics",
            "--json",
        ],
        &[
            "query",
            "--profile",
            "billing",
            "SELECT 1",
            "--file",
            "extra",
        ],
        &["query", "--profile", "billing", "--limit", "0", "SELECT 1"],
        &[
            "query",
            "--profile",
            "billing",
            "--summary",
            "--summary",
            "SELECT 1",
        ],
        &[
            "describe",
            "dbo.Test",
            "--profile",
            "billing",
            "--profile",
            "billing",
        ],
        &["schema", "search", "--profile", "billing", "--json"],
        &["relations", "dbo.Test", "--profile", "billing", "--stdin"],
        &["context", "--between", "dbo.One", "--profile", "billing"],
        &[
            "context",
            "invoice",
            "--budget",
            "1",
            "--profile",
            "billing",
        ],
        &["profile", "list", "--json", "--all"],
    ] {
        assert_eq!(lab.call(args, 2)["error"]["code"], "invalid_input");
    }
}

#[test]
fn unavailable_audit_log_blocks_new_grants_but_allows_revocation() {
    let lab = Lab::new();
    let log = lab.0.path().join("agent-audit.jsonl");
    let grant = ["profile", "access", "billing", "metadata"];
    let list = ["profile", "list", "--json"];
    fs::create_dir(&log).unwrap();
    assert_eq!(lab.call(&grant, 1)["error"]["code"], "audit_error");
    fs::remove_dir(&log).unwrap();
    assert_eq!(lab.call(&list, 0)["data"], json!([]));
    grant::grant(lab.0.path(), "billing", "metadata");
    fs::remove_file(&log).unwrap();
    fs::create_dir(&log).unwrap();
    assert_eq!(
        lab.call(&["profile", "access", "billing", "off"], 1)["error"]["code"],
        "audit_error"
    );
    fs::remove_dir(&log).unwrap();
    assert_eq!(lab.call(&list, 0)["data"], json!([]));
}

#[test]
fn inspection_requires_access_and_comparison_checks_both_grants_before_credentials() {
    let lab = Lab::new();
    for mut args in [
        vec!["definition", "dbo.marker"],
        vec!["dependencies", "dbo.marker"],
        vec!["modules", "search", "marker", "--snippets"],
        vec!["schema", "search", "marker", "--budget", "128"],
    ] {
        args.extend(["--profile", "billing", "--json"]);
        assert_eq!(lab.call(&args, 3)["error"]["code"], "forbidden");
    }
    grant(lab.0.path(), "billing", "metadata");
    for (source, target) in [
        ("billing", "private"),
        ("private", "billing"),
        ("billing", "missing"),
    ] {
        assert_eq!(
            lab.call(
                &[
                    "compare-schema",
                    "--profile",
                    source,
                    "--target",
                    target,
                    "--json"
                ],
                3
            )["error"]["code"],
            "forbidden"
        );
    }
    for mut args in [
        vec!["compare-schema"],
        vec!["compare-schema", "--target", "private", "--budget", "63"],
        vec!["definition", "dbo.marker", "--snippets"],
        vec!["modules", "marker"],
        vec!["dependencies", "dbo.marker", "--budget", "0"],
    ] {
        args.extend(["--profile", "billing", "--json"]);
        assert_eq!(lab.call(&args, 2)["error"]["code"], "invalid_input");
    }
    assert!(
        !fs::read_to_string(lab.0.path().join("agent-audit.jsonl"))
            .unwrap()
            .contains("marker")
    );
}

#[test]
fn grants_require_a_terminal_and_the_exact_profile_name() {
    let lab = Lab::new();
    for level in ["read", "metadata"] {
        let denied = lab.call(&["profile", "access", "billing", level], 3);
        assert_eq!(denied["error"]["code"], "forbidden");
        assert!(!denied.to_string().contains("--dedicated-reader"));
        assert_eq!(grant::confirm(lab.0.path(), "billing", level, "Billing"), 3);
        assert_eq!(
            lab.call(&["profile", "access", "billing"], 0)["data"]["access"],
            "off"
        );
    }
}

#[test]
fn shadow_config_cannot_grant_silently_and_appears_in_default_audit() {
    let lab = Lab::new();
    let dir = lab.0.path();
    let shadow = dir.join("shadow");
    fs::create_dir(&shadow).unwrap();
    let path = shadow.join("config.toml");
    let original = fs::read_to_string(dir.join("config.toml")).unwrap();
    fs::write(&path, original.replace("PROD", "DEV")).unwrap();
    for args in [
        &["profile", "access", "private", "read", "--dedicated-reader"][..],
        &["query", "--profile", "private", "SELECT 1"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_radverk"))
            .env("HOME", dir)
            .env_remove("XDG_CONFIG_HOME")
            .env("RADVERK_CONFIG_DIR", &shadow)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3));
    }
    assert!(!shadow.join("agent-access.toml").exists());
    let log = fs::read_to_string(dir.join(".config/radverk/agent-audit.jsonl")).unwrap();
    assert_eq!(
        log,
        fs::read_to_string(shadow.join("agent-audit.jsonl")).unwrap()
    );
    assert!(!log.contains("SELECT"));
    for op in ["grant_read", "query"] {
        assert!(
            log.lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .any(|v| v["operation"] == op
                    && v["outcome"] == "forbidden"
                    && v["config_path"] == path.to_str().unwrap())
        );
    }
}
