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
