use std::{io, process::Command};

#[test]
fn help_and_version_allow_a_pipe_reader_to_exit_early() {
    for flag in ["--help", "--version"] {
        let (reader, writer) = io::pipe().unwrap();
        drop(reader);
        let output = Command::new(env!("CARGO_BIN_EXE_radverk"))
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
    let out = Command::new(env!("CARGO_BIN_EXE_radverk"))
        .env("RADVERK_CONFIG_DIR", dir.path())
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
