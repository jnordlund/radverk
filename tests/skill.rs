use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const SKILL: &[u8] = include_bytes!("../.agents/skills/radverk/SKILL.md");
const METADATA: &[u8] = include_bytes!("../.agents/skills/radverk/agents/openai.yaml");
const MANIFEST: &str = ".radverk-skill.json";

fn run(root: &Path, args: &[&str], code: i32) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_radverk"))
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("RADVERK_CONFIG_DIR", root.join("config"))
        .arg("skill")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    assert!(!root.join("config").exists());
    String::from_utf8(if code == 0 || args.contains(&"--json") {
        output.stdout
    } else {
        output.stderr
    })
    .unwrap()
}

fn outdated(path: &Path) {
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(path.join(MANIFEST)).unwrap()).unwrap();
    manifest["version"] = "0.0.1".into();
    manifest["files"]["SKILL.md"] = format!("{:x}", Sha256::digest(b"older")).into();
    fs::write(path.join("SKILL.md"), b"older").unwrap();
    fs::write(path.join(MANIFEST), manifest.to_string()).unwrap();
}

#[test]
fn install_defaults_to_user_and_updates_the_same_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("home/.agents/skills/radverk");
    assert_eq!(run(root, &["print"], 0).as_bytes(), SKILL);
    run(root, &["upgrade"], 0);
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    assert!(run(root, &["install"], 0).contains(".agents/skills/radverk"));
    assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), SKILL);
    assert_eq!(fs::read(path.join("agents/openai.yaml")).unwrap(), METADATA);
    assert!(run(root, &["install", "--user"], 0).contains("current"));
    outdated(&path);
    let status: Value = serde_json::from_str(&run(root, &["status", "--json"], 0)).unwrap();
    assert_eq!(status["installations"].as_array().unwrap().len(), 4);
    assert_eq!(status["installations"][0]["installed_version"], "0.0.1");
    assert!(run(root, &["install"], 0).contains("updated"));
    assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), SKILL);
    run(root, &["remove"], 0);
    assert!(!path.exists());
}

#[test]
fn upgrade_finds_both_scopes_and_harnesses_but_never_creates_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let user = root.join("home/.agents/skills/radverk");
    let project = root.join(".claude/skills/radverk");
    run(root, &["install"], 0);
    run(root, &["install", "--project", "--harness", "claude"], 0);
    outdated(&user);
    outdated(&project);
    run(root, &["upgrade"], 0);
    for path in [user, project] {
        assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), SKILL);
    }
    assert!(!root.join(".agents").exists());
    assert!(!root.join("home/.claude").exists());
}

#[test]
fn local_edits_block_all_writes_in_a_copy_and_extra_files_survive() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("custom skills/radverk");
    let args = ["--dir", "custom skills"];
    run(root, &["install", args[0], args[1]], 0);
    outdated(&path);
    let metadata = path.join("agents/openai.yaml");
    fs::write(&metadata, "mine").unwrap();
    fs::write(path.join("agents/notes"), "keep").unwrap();
    for action in ["install", "upgrade", "remove"] {
        assert!(run(root, &[action, args[0], args[1]], 1).contains("agents/openai.yaml"));
        assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), b"older");
        assert_eq!(fs::read(&metadata).unwrap(), b"mine");
    }
    run(root, &["upgrade", "--force", args[0], args[1]], 0);
    assert_eq!(fs::read(metadata).unwrap(), METADATA);
    run(root, &["remove", args[0], args[1]], 0);
    assert_eq!(fs::read(path.join("agents/notes")).unwrap(), b"keep");
    assert!(!path.join(MANIFEST).exists());
    assert!(!path.join("SKILL.md").exists());
}

#[test]
fn never_claim_an_unknown_directory_or_follow_a_manifest_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join(".agents/skills/radverk");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("SKILL.md"), "manual").unwrap();
    for manifest in [None, Some(r#"{"version":"1","files":{"../other":"abc"}}"#)] {
        if let Some(text) = manifest {
            fs::write(path.join(MANIFEST), text).unwrap();
        }
        run(root, &["install", "--project"], 1);
        run(root, &["upgrade", "--project", "--force"], 1);
        run(root, &["remove", "--project"], 1);
        assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), b"manual");
    }
    run(root, &["install", "--project", "--user"], 2);
    run(root, &["install", "--dir", "test", "--user"], 2);
}

#[cfg(unix)]
#[test]
fn even_forced_upgrades_refuse_symlinked_directories() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(root, &["install"], 0);
    let path = root.join("home/.agents/skills/radverk");
    fs::rename(path.join("agents"), root.join("elsewhere")).unwrap();
    symlink(root.join("elsewhere"), path.join("agents")).unwrap();
    fs::write(root.join("elsewhere/openai.yaml"), "outside").unwrap();
    run(root, &["upgrade", "--user", "--force"], 1);
    run(root, &["remove"], 1);
    assert_eq!(
        fs::read(root.join("elsewhere/openai.yaml")).unwrap(),
        b"outside"
    );
    symlink(root.join("home/.agents"), root.join(".agents")).unwrap();
    run(root, &["install", "--project"], 1);
}

#[test]
fn status_and_upgrade_report_a_missing_file_without_overwriting_other_edits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(root, &["install", "--harness", "claude"], 0);
    run(root, &["install", "--project"], 0);
    let user = root.join("home/.claude/skills/radverk");
    let project = root.join(".agents/skills/radverk");
    fs::remove_file(user.join("SKILL.md")).unwrap();
    fs::write(user.join("agents/openai.yaml"), "edited").unwrap();
    outdated(&project);
    let status: Value =
        serde_json::from_str(&run(root, &["status", "--harness", "claude", "--json"], 0)).unwrap();
    let copies = status["installations"].as_array().unwrap();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0]["status"], "modified");
    assert_eq!(
        copies[0]["modified"],
        serde_json::json!(["SKILL.md", "agents/openai.yaml"])
    );
    let result: Value = serde_json::from_str(&run(root, &["upgrade", "--json"], 1)).unwrap();
    assert_eq!(result["installations"][1]["status"], "error");
    assert!(!user.join("SKILL.md").exists());
    assert_eq!(
        fs::read(user.join("agents/openai.yaml")).unwrap(),
        b"edited"
    );
    assert_eq!(fs::read(project.join("SKILL.md")).unwrap(), SKILL);
    run(root, &["upgrade", "--harness", "claude", "--force"], 0);
    assert_eq!(fs::read(user.join("SKILL.md")).unwrap(), SKILL);
}

#[test]
fn a_busy_installation_stays_intact() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run(root, &["install"], 0);
    let path = root.join("home/.agents/skills/radverk");
    outdated(&path);
    let lock = fs::File::open(path.join(MANIFEST)).unwrap();
    lock.try_lock().unwrap();
    run(root, &["upgrade", "--force"], 1);
    run(root, &["remove"], 1);
    assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), b"older");
    drop(lock);
    run(root, &["upgrade"], 0);
    assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), SKILL);
}
