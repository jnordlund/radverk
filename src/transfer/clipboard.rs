//! Send a selection to the desktop clipboard without passing its contents as arguments.
use radverk::{export::View, storage::Result};
#[cfg(target_os = "linux")]
use std::{ffi::OsString, path::PathBuf};
use std::{
    io::{self, BufWriter, Write},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const FAILED: &str = "Clipboard unavailable";

pub(super) enum Clipboard {
    Sql(String),
    Secret(radverk::storage::Secret),
    Cells(View),
}

fn spawn(program: &str, args: &[&str]) -> io::Result<Child> {
    let mut command = Command::new(program);
    // The selection owner (e.g. xclip) must survive the terminal's hangup.
    #[cfg(target_os = "linux")]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

// Check the socket before launching a helper. Once a helper has received any
// part of the selection, never send it to a second display.
#[cfg(target_os = "linux")]
fn stale_wayland(path: PathBuf) -> bool {
    // This runs in the clipboard worker. A full listen queue must not block quit.
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    let probe = runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_millis(100),
            tokio::net::UnixStream::connect(path),
        )
        .await
    });
    // Stay on Wayland for ambiguous failures, including permission errors.
    match probe {
        Ok(Err(e)) => matches!(
            e.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        ),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn linux_helper<T>(
    env: impl Fn(&str) -> Option<OsString>,
    mut launch: impl FnMut(&str, &[&str]) -> io::Result<T>,
) -> Result<T> {
    let value = |name| env(name).filter(|s| !s.is_empty());
    let x11 = value("DISPLAY").is_some();
    // An inherited connection takes precedence over the socket name.
    let wayland = value("WAYLAND_SOCKET").is_some()
        || value("WAYLAND_DISPLAY").is_some_and(|display| {
            let path = PathBuf::from(display);
            if !x11 {
                true
            } else if path.is_absolute() {
                !stale_wayland(path)
            } else {
                value("XDG_RUNTIME_DIR")
                    .map(PathBuf::from)
                    .is_some_and(|dir| dir.is_absolute() && !stale_wayland(dir.join(path)))
            }
        });
    let helpers = [
        (
            wayland,
            "wl-copy",
            &["--type", "text/plain;charset=utf-8"][..],
        ),
        (x11, "xclip", &["-selection", "clipboard", "-in"]),
        (
            x11,
            "xsel",
            &["--clipboard", "--input", "--logfile", "/dev/null"],
        ),
    ];
    for (enabled, program, args) in helpers {
        if enabled {
            match launch(program, args) {
                Ok(child) => return Ok(child),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(FAILED.into()),
            }
        }
    }
    Err(if wayland {
        "Install wl-clipboard to copy"
    } else if x11 {
        "Install xclip or xsel to copy"
    } else {
        "Clipboard needs Wayland or X11"
    }
    .into())
}

impl Clipboard {
    pub(super) fn copy(self) -> Result<()> {
        #[cfg(target_os = "linux")]
        let child = linux_helper(|name| std::env::var_os(name), spawn)?;
        #[cfg(not(target_os = "linux"))]
        let child = spawn("pbcopy", &[]).map_err(|_| FAILED)?;

        self.send(child, Duration::from_secs(10))
    }

    fn send(self, mut child: Child, timeout: Duration) -> Result<()> {
        // A stalled display can block either the pipe write or the helper's exit.
        // Quit waits for this job, so keep the deadline independent of both.
        let mut out = BufWriter::new(child.stdin.take().unwrap());
        let writer = thread::spawn(move || {
            match self {
                Self::Sql(sql) => out.write_all(sql.as_bytes())?,
                Self::Secret(s) => out.write_all(s.as_bytes())?,
                Self::Cells(view) => view.clipboard(&mut out)?,
            }
            out.flush()
        });
        let start = Instant::now();
        let error = loop {
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => return Err(FAILED.into()),
                Ok(Some(_)) if writer.is_finished() => {
                    return writer
                        .join()
                        .map_err(|_| FAILED)?
                        .map_err(|_| FAILED.into());
                }
                Err(_) => break FAILED,
                _ if start.elapsed() >= timeout => break "Clipboard timed out",
                _ => thread::sleep(Duration::from_millis(10)),
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        Err(error.into())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn skips_missing_and_abandoned_wayland_sockets_before_copying() {
        let dir = tempfile::tempdir().unwrap();
        let display = std::path::Path::new("wayland-7");
        let path = dir.path().join(display);
        let select = |name: &std::path::Path, socket: bool| {
            linux_helper(
                |key| match key {
                    "WAYLAND_DISPLAY" => Some(name.into()),
                    "XDG_RUNTIME_DIR" => Some(dir.path().into()),
                    "WAYLAND_SOCKET" if socket => Some("3".into()),
                    "DISPLAY" => Some(":42".into()),
                    _ => None,
                },
                |program, _| Ok(program.to_owned()),
            )
            .unwrap()
        };
        assert_eq!(select(display, false), "xclip");
        assert_eq!(select(display, true), "wl-copy");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert_eq!(select(display, false), "wl-copy");
        assert_eq!(select(&path, false), "wl-copy");
        drop(listener);
        assert!(path.exists());
        assert_eq!(select(&path, false), "xclip");
    }

    #[test]
    fn chooses_an_installed_helper_for_an_available_display() {
        let select = |wayland, x11, installed: &[&str]| {
            let env = |key: &str| match key {
                "WAYLAND_SOCKET" if wayland => Some("3".into()),
                "DISPLAY" if x11 => Some(":42".into()),
                _ => None,
            };
            linux_helper(env, |program, args| {
                if installed.contains(&program) {
                    Ok(format!("{program} {}", args.join(" ")))
                } else {
                    Err(io::ErrorKind::NotFound.into())
                }
            })
        };
        let all = &["wl-copy", "xclip", "xsel"];
        assert_eq!(
            select(true, true, all).unwrap(),
            "wl-copy --type text/plain;charset=utf-8"
        );
        assert_eq!(
            select(false, true, all).unwrap(),
            "xclip -selection clipboard -in"
        );
        assert_eq!(
            select(true, true, &["xsel"]).unwrap(),
            "xsel --clipboard --input --logfile /dev/null"
        );
        assert!(
            select(true, false, &["xclip"])
                .unwrap_err()
                .to_string()
                .contains("wl-clipboard")
        );
        assert!(
            select(false, true, &["wl-copy"])
                .unwrap_err()
                .to_string()
                .contains("xclip or xsel")
        );
        assert!(select(false, false, all).is_err());
    }

    #[test]
    fn launch_errors_do_not_redirect_the_selection_to_another_display() {
        let result = linux_helper(
            |_| Some("3".into()),
            |program, _| {
                assert_eq!(program, "wl-copy");
                Err::<(), _>(io::ErrorKind::PermissionDenied.into())
            },
        );
        assert_eq!(result, Err(FAILED.into()));
    }

    #[test]
    fn streams_exact_sql_and_checks_helper_exit_status() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let sql = "SELECT N'Åby 🦀';\nSELECT 2;\n";
        let child = spawn("tee", &[file.path().to_str().unwrap()]).unwrap();
        Clipboard::Sql(sql.into())
            .send(child, Duration::from_secs(5))
            .unwrap();
        assert_eq!(std::fs::read_to_string(file.path()).unwrap(), sql);

        let child = spawn("false", &[]).unwrap();
        assert_eq!(
            Clipboard::Sql(sql.into()).send(child, Duration::from_secs(5)),
            Err(FAILED.into())
        );
    }

    #[test]
    fn timeout_also_covers_a_blocked_write() {
        let child = spawn("sleep", &["5"]).unwrap();
        let data = Clipboard::Sql("x".repeat(2 * 1024 * 1024));
        assert_eq!(
            data.send(child, Duration::from_millis(50)),
            Err("Clipboard timed out".into())
        );
    }
}
