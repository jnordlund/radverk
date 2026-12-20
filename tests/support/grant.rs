//! Run the real grant command with a terminal on all three streams.
use std::{fs::File, io::Write, os::fd::FromRawFd, path::Path, process::Command, ptr};

pub fn confirm(config: &Path, name: &str, level: &str, reply: &str) -> i32 {
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty initializes both descriptors on success. Each is
    // transferred once to a File. Null optional arguments select defaults.
    let (mut master, slave) = unsafe {
        assert_eq!(
            libc::openpty(
                &mut master,
                &mut slave,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            ),
            0
        );
        (File::from_raw_fd(master), File::from_raw_fd(slave))
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_radverk"))
        .env("RADVERK_CONFIG_DIR", config)
        .env("HOME", config)
        .env_remove("XDG_CONFIG_HOME")
        .args(["profile", "access", name, level])
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(slave)
        .spawn()
        .unwrap();
    writeln!(master, "{reply}").unwrap();
    child.wait().unwrap().code().unwrap()
}

pub fn grant(config: &Path, name: &str, level: &str) {
    assert_eq!(confirm(config, name, level, name), 0);
}
