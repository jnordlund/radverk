//! Send a selection to the desktop clipboard without passing its contents as arguments.
use radverk::{export::View, storage::Result};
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

#[cfg(target_os = "linux")]
fn linux_helper<T>(
    wayland: bool,
    x11: bool,
    mut launch: impl FnMut(&str, &[&str]) -> io::Result<T>,
) -> Result<T> {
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
        let child = {
            let present = |name| std::env::var_os(name).is_some_and(|s| !s.is_empty());
            linux_helper(present("WAYLAND_DISPLAY"), present("DISPLAY"), spawn)?
        };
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
    fn chooses_an_installed_helper_for_an_available_display() {
        let select = |wayland, x11, installed: &[&str]| {
            linux_helper(wayland, x11, |program, args| {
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
        let result = linux_helper(true, true, |program, _| {
            assert_eq!(program, "wl-copy");
            Err::<(), _>(io::ErrorKind::PermissionDenied.into())
        });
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
