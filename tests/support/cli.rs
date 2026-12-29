use std::process::Command;
use tempfile::TempDir;

// Audited commands also write to the default config root, even with an override.
pub fn isolated(dir: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_radverk"));
    cmd.env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .env("RADVERK_CONFIG_DIR", dir.path());
    cmd
}

pub fn assert_mirrored_audit(dir: &TempDir) {
    let audit = std::fs::read(dir.path().join("agent-audit.jsonl")).unwrap();
    assert!(!audit.is_empty());
    assert_eq!(
        std::fs::read(dir.path().join(".config/radverk/agent-audit.jsonl")).unwrap(),
        audit
    );
}
