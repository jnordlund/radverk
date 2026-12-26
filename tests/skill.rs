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
fn guide_is_versioned_offline_and_separate_from_the_installed_entry_point() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let guide = run(root, &["guide"], 0);
    let rex = include_str!("../.agents/skills/radverk/references/rex.md");
    let other = include_str!("../.agents/skills/radverk/references/mcp-cli.md");
    assert_eq!(guide, other);
    assert!(!guide.to_lowercase().contains("rex block"));
    assert_eq!(run(root, &["guide", "--blocks"], 0), rex);
    let blocks: Value =
        serde_json::from_str(&run(root, &["guide", "--blocks", "--json"], 0)).unwrap();
    assert_eq!(blocks["instructions"], rex);
    let entry = run(root, &["print"], 0);
    assert!(entry.contains("radverk skill guide"));
    assert!(entry.contains("rex block call"));
    for (command, text) in [("print", entry), ("guide", guide)] {
        let json: Value = serde_json::from_str(&run(root, &[command, "--json"], 0)).unwrap();
        assert_eq!(json["instructions"], text);
        assert!(json["version"].as_str().is_some_and(|v| !v.is_empty()));
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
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

const GUIDES: [(&str, &[u8]); 2] = [
    (
        "references/mcp-cli.md",
        include_bytes!("../.agents/skills/radverk/references/mcp-cli.md"),
    ),
    (
        "references/rex.md",
        include_bytes!("../.agents/skills/radverk/references/rex.md"),
    ),
];

fn legacy(root: &Path) -> std::path::PathBuf {
    run(root, &["install"], 0);
    let path = root.join("home/.agents/skills/radverk");
    outdated(&path);
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(path.join(MANIFEST)).unwrap()).unwrap();
    for (name, _) in GUIDES {
        manifest["files"].as_object_mut().unwrap().remove(name);
        fs::remove_file(path.join(name)).unwrap();
    }
    fs::remove_dir(path.join("references")).unwrap();
    fs::write(path.join(MANIFEST), manifest.to_string()).unwrap();
    path
}

#[test]
fn legacy_upgrade_adds_both_guides_without_claiming_unmanaged_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = legacy(root);
    assert!(run(root, &["status", "--user"], 0).contains("outdated"));
    fs::create_dir(path.join("references")).unwrap();
    let own = path.join("references/rex.md");
    fs::write(&own, "my guide").unwrap();
    for args in [&["install"][..], &["upgrade", "--user", "--force"]] {
        assert!(run(root, args, 1).contains("Unmanaged references/rex.md"));
        assert_eq!(fs::read(&own).unwrap(), b"my guide");
        assert_eq!(fs::read(path.join("SKILL.md")).unwrap(), b"older");
        assert!(!path.join("references/mcp-cli.md").exists());
    }
    fs::rename(&own, path.join("references/notes")).unwrap();
    run(root, &["upgrade"], 0);
    for (name, bytes) in GUIDES {
        assert_eq!(fs::read(path.join(name)).unwrap(), bytes);
    }
    run(root, &["remove"], 0);
    assert_eq!(
        fs::read(path.join("references/notes")).unwrap(),
        b"my guide"
    );
    assert!(!own.exists());
}

#[test]
fn legacy_removal_leaves_manually_added_guides_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = legacy(root);
    fs::create_dir(path.join("references")).unwrap();
    fs::write(path.join("references/rex.md"), "mine").unwrap();
    run(root, &["remove"], 0);
    assert_eq!(fs::read(path.join("references/rex.md")).unwrap(), b"mine");
    assert!(!path.join(MANIFEST).exists());
}

#[test]
fn both_harnesses_manage_and_verify_the_offline_guides() {
    for harness in ["agents", "claude"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join(format!("home/.{harness}/skills/radverk"));
        run(root, &["install", "--harness", harness], 0);
        let manifest: Value =
            serde_json::from_slice(&fs::read(path.join(MANIFEST)).unwrap()).unwrap();
        assert_eq!(manifest["files"].as_object().unwrap().len(), 4);
        for (name, body) in GUIDES {
            assert_eq!(fs::read(path.join(name)).unwrap(), body);
            assert_eq!(
                manifest["files"][name],
                format!("{:x}", Sha256::digest(body))
            );
        }
        fs::write(path.join(GUIDES[0].0), "mine").unwrap();
        fs::remove_file(path.join(GUIDES[1].0)).unwrap();
        for action in ["install", "upgrade", "remove"] {
            let error = run(root, &[action, "--harness", harness], 1);
            assert!(error.contains("references/mcp-cli.md, references/rex.md"));
            assert_eq!(fs::read(path.join(GUIDES[0].0)).unwrap(), b"mine");
        }
        run(root, &["upgrade", "--harness", harness, "--force"], 0);
        run(root, &["remove", "--harness", harness], 0);
        assert!(!path.exists());
    }
}

#[cfg(unix)]
#[test]
fn linked_references_are_never_replaced_or_removed() {
    use std::os::unix::fs::symlink;
    for name in ["references", "references/rex.md", "references/mcp-cli.md"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run(root, &["install"], 0);
        let path = root.join("home/.agents/skills/radverk").join(name);
        let outside = root.join("outside");
        fs::rename(&path, &outside).unwrap();
        symlink(&outside, &path).unwrap();
        run(root, &["upgrade", "--user", "--force"], 1);
        run(root, &["remove"], 1);
        assert!(path.is_symlink() && outside.exists());
    }
}

#[test]
fn rex_plugin_matches_the_build_and_leaves_configuration_alone() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = run(dir.path(), &["rex-plugin"], 0);
    assert_eq!(plugin, include_str!("../scripts/rex/radverk.lua"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
