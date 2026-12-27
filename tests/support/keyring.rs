use std::{env, fs, os::unix::fs::PermissionsExt, process::Command};

// Run this test in a fresh desktop session for each phase, sharing only its private home.
pub fn run(phases: &[&str]) {
    let private_dir = || {
        tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap()
    };
    let home = private_dir();
    let dir = home.path();
    for phase in phases {
        let runtime = private_dir();
        let status = Command::new("dbus-run-session")
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap())
            .env(
                "LD_LIBRARY_PATH",
                env::var_os("LD_LIBRARY_PATH").unwrap_or_default(),
            )
            .env("HOME", dir)
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("GNOME_KEYRING_CONTROL", runtime.path().join("keyring"))
            .env("RADVERK_CONFIG_DIR", dir.join("config"))
            .env("RADVERK_PRIVATE_KEYRING_TEST", phase)
            .args([
                "--",
                "sh",
                "-ec",
                r#"
                printf temporary | gnome-keyring-daemon --unlock --components=secrets \
                    --control-directory="$GNOME_KEYRING_CONTROL" >/dev/null
                exec "$1" --ignored --exact "$2"
            "#,
                "keyring-test",
            ])
            .arg(env::current_exe().unwrap())
            .arg(std::thread::current().name().unwrap())
            .status()
            .unwrap();
        assert!(status.success(), "Secret Service {phase} failed");
    }
}
