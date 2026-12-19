//! A single private DacFx process owns both models for the lifetime of the review.
use super::{HELPER, Profile, Result, save_package, server_host};
use crate::{helper::Helper, storage::Secret};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

const FAILED: &str = "Comparison failed. Check logins, TLS, permissions and helper version.";

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Endpoint<'a> {
    host: &'a str,
    port: u16,
    database: &'a str,
    user: &'a str,
    password: &'a str,
    trust: bool,
}

impl<'a> Endpoint<'a> {
    fn new(p: &'a Profile, password: &'a str) -> Self {
        Self {
            host: server_host(p),
            port: p.port,
            database: &p.database,
            user: &p.user,
            password,
            trust: p.trust_server_certificate,
        }
    }
}

#[derive(Deserialize)]
pub struct Change {
    pub action: String,
    pub kind: String,
    pub name: String,
    pub included: bool,
    pub selectable: bool,
}

impl Change {
    pub fn risk(&self) -> bool {
        self.action == "Delete"
            || self.action == "Change"
                && matches!(self.kind.as_str(), "Table" | "Column" | "DataType")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Event {
    Phase { phase: String },
    Report { changes: Vec<Change> },
    Selection { states: Vec<bool>, ok: bool },
    Detail { source: String, target: String },
    Script { script: String, destructive: bool },
    Error { error: String },
}

pub enum Request {
    Toggle(usize),
    Detail(usize),
    Script,
}

pub struct Session {
    commands: Sender<Request>,
    events: Receiver<Result<Event>>,
}

impl Session {
    pub fn open(pair: [Profile; 2]) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let result = pair
                .iter()
                .try_for_each(super::check_helper_tls)
                .and_then(|()| run(|| credentials(&pair), rx, tx.clone()));
            if let Err(e) = result {
                let _ = tx.send(Err(e));
            }
        });
        Self { commands, events }
    }
    pub fn request(&self, req: Request) -> Result<()> {
        self.commands.send(req).map_err(|_| FAILED)
    }
    pub fn poll(&self) -> Option<Result<Event>> {
        match self.events.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(FAILED)),
        }
    }
}

fn credentials(pair: &[Profile; 2]) -> Result<Zeroizing<Vec<u8>>> {
    encode(
        [&pair[0], &pair[1]],
        [pair[0].password()?, pair[1].password()?],
    )
}

fn encode([a, b]: [&Profile; 2], [source, target]: [Secret; 2]) -> Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    serde_json::to_writer(
        &mut *bytes,
        &[Endpoint::new(a, &source), Endpoint::new(b, &target)],
    )
    .map_err(|_| FAILED)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Agent comparisons use already authorized credentials and never expose
/// the review channel. Disconnect it after the first report and reap the helper.
pub(crate) fn report(
    pair: [&Profile; 2],
    secrets: [Secret; 2],
    stop: &CancellationToken,
) -> Result<Vec<Change>> {
    pair.into_iter().try_for_each(super::check_helper_tls)?;
    let (commands, rx) = mpsc::channel();
    let (tx, events) = mpsc::sync_channel(4);
    std::thread::scope(|scope| {
        let task = scope.spawn(move || {
            // Keep the receiver connected until the helper exit code is known.
            let result = run(|| encode(pair, secrets), rx, tx.clone());
            drop(tx);
            result
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        let result = loop {
            if stop.is_cancelled() {
                break Err("cancelled");
            }
            if std::time::Instant::now() >= deadline {
                break Err("timeout");
            }
            match events.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(Event::Report { changes })) => break Ok(changes),
                Ok(Ok(Event::Phase { .. })) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => break Err(FAILED),
            }
        };
        drop(commands);
        drop(events);
        task.join().map_err(|_| FAILED)??;
        result
    })
}

fn run(
    credentials: impl FnOnce() -> Result<Zeroizing<Vec<u8>>>,
    rx: Receiver<Request>,
    tx: mpsc::SyncSender<Result<Event>>,
) -> Result<()> {
    let executable = Helper::Bacpac.executable().ok_or(HELPER)?;
    let bytes = credentials()?;
    if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
        return Ok(());
    }
    let mut child = Command::new(executable)
        .arg("--live-schema")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| HELPER)?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    // Drain stdout independently. Dropping the command sender cancels even a blocked Compare.
    let reader = std::thread::spawn(move || {
        loop {
            let mut line = Vec::new();
            let read = output
                .by_ref()
                .take(32 * 1024 * 1024 + 2)
                .read_until(b'\n', &mut line);
            if !matches!(read, Ok(n) if n > 0) {
                break;
            }
            let Ok(event) = serde_json::from_slice::<Event>(&line) else {
                let _ = tx.send(Err(FAILED));
                break;
            };
            if tx.send(Ok(event)).is_err() {
                break;
            }
        }
    });
    let outcome = (|| {
        input.write_all(&bytes).map_err(|_| FAILED)?;
        drop(bytes);
        loop {
            let req = match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(req) => req,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
                        return Err(match status.code() {
                            Some(23) => {
                                "Comparison exceeds 10,000 changes or 32 MiB. No script saved."
                            }
                            Some(22) => "VIEW DEFINITION required on both databases.",
                            Some(10) => "Update the DacFx helper for live schema comparison.",
                            _ => FAILED,
                        });
                    }
                    continue;
                }
            };
            let (action, index) = match req {
                Request::Toggle(i) => ("toggle", i),
                Request::Detail(i) => ("detail", i),
                Request::Script => ("script", 0),
            };
            writeln!(
                input,
                "{}",
                serde_json::json!({"Action":action,"Index":index})
            )
            .map_err(|_| FAILED)?;
        }
    })();
    drop(input);
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    outcome
}

pub fn save(path: &Path, script: &str, stop: &CancellationToken) -> Result<()> {
    let path = crate::expand_home(path.into())?;
    save_package(&path, ".sql", stop, |temp| {
        std::fs::write(temp, script).map_err(|_| "Cannot write SQL script.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_complete_sql_script_can_be_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review.sql");
        let stop = CancellationToken::new();
        assert!(save(&path.with_extension("txt"), "SELECT 1", &stop).is_err());
        assert!(save(&path, "", &stop).is_err());
        stop.cancel();
        assert!(save(&path, "SELECT 1", &stop).is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);

        let stop = CancellationToken::new();
        let sql = "-- Åland\r\nSELECT 1\r\nGO\r\n";
        save(&path, sql, &stop).unwrap();
        assert!(save(&path, "SELECT 2", &stop).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), sql);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
    }

    #[test]
    fn report_distinguishes_grouped_changes_from_drops_and_additions() {
        let Event::Report { changes } = serde_json::from_str(r#"{"changes":[
            {"action":"Add","kind":"Table","name":"[dbo].[A]","included":true,"selectable":true},
            {"action":"Change","kind":"Column","name":"[dbo].[A].[B]","included":false,"selectable":false},
            {"action":"Delete","kind":"Procedure","name":"[dbo].[C]","included":true,"selectable":true}
        ]}"#).unwrap() else { panic!("Expected a report") };
        assert!(!changes[0].risk());
        assert!(!changes[1].selectable && !changes[1].included && changes[1].risk());
        assert!(changes[2].risk());
    }
}
