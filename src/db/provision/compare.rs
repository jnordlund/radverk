//! A single private DacFx process owns both models for the lifetime of the review.
use super::{Endpoint, HELPER, HelperProfile, Profile, Result, save_package};
use crate::storage::IoContext;
use crate::{diagnostics::Diagnostics, helper::Helper, storage::Secret};
use serde::Deserialize;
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
    pub fn open(pair: [Profile; 2], diagnostics: Diagnostics) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let result = HelperProfile::pair([&pair[0], &pair[1]]).and_then(|prepared| {
                run(
                    || {
                        encode(
                            &prepared,
                            [pair[0].password()?, pair[1].password()?],
                            diagnostics.enabled(),
                        )
                    },
                    rx,
                    tx.clone(),
                    diagnostics.clone(),
                )
            });
            if let Err(e) = result {
                let _ = tx.send(Err(e));
            }
        });
        Self { commands, events }
    }
    pub fn package(path: std::path::PathBuf, target: Profile, diagnostics: Diagnostics) -> Self {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct PackageRequest<'a> {
            package: &'a Path,
            target: Endpoint<'a>,
        }
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let compare = || {
                if !path.is_absolute()
                    || !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("dacpac"))
                    || !path.symlink_metadata().is_ok_and(|m| m.is_file())
                {
                    return Err("Choose an existing .dacpac file.".into());
                }
                let prepared = HelperProfile::new(&target)?;
                run(
                    || {
                        let password = target.password()?;
                        let mut endpoint = Endpoint::new(&prepared, &target.database, &password);
                        endpoint.diagnostics = diagnostics.enabled();
                        let mut bytes = Zeroizing::new(Vec::new());
                        serde_json::to_writer(
                            &mut *bytes,
                            &PackageRequest {
                                package: &path,
                                target: endpoint,
                            },
                        )
                        .map_err(|_| FAILED)?;
                        bytes.push(b'\n');
                        Ok(bytes)
                    },
                    rx,
                    tx.clone(),
                    diagnostics.clone(),
                )
            };
            if let Err(e) = compare() {
                let _ = tx.send(Err(e));
            }
        });
        Self { commands, events }
    }
    pub fn request(&self, req: Request) -> Result<()> {
        self.commands.send(req).map_err(|_| FAILED.into())
    }
    pub fn poll(&self) -> Option<Result<Event>> {
        match self.events.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(FAILED.into())),
        }
    }
}

fn encode(
    [a, b]: &[HelperProfile<'_>; 2],
    [source, target]: [Secret; 2],
    diagnostics: bool,
) -> Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    let mut endpoints = [
        Endpoint::new(a, &a.profile.database, &source),
        Endpoint::new(b, &b.profile.database, &target),
    ];
    for endpoint in &mut endpoints {
        endpoint.diagnostics = diagnostics;
    }
    serde_json::to_writer(&mut *bytes, &endpoints).map_err(|_| FAILED)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Agent comparisons use already authorized credentials and never expose
/// the review channel. Disconnect it after the first report and reap the helper.
pub(crate) fn report(
    pair: [HelperProfile<'_>; 2],
    secrets: [Secret; 2],
    stop: &CancellationToken,
) -> Result<Vec<Change>> {
    let (commands, rx) = mpsc::channel();
    let (tx, events) = mpsc::sync_channel(4);
    std::thread::scope(|scope| {
        let task = scope.spawn(move || {
            // Keep the receiver connected until the helper exit code is known.
            let result = run(
                || encode(&pair, secrets, false),
                rx,
                tx.clone(),
                Diagnostics::default(),
            );
            drop(tx);
            result
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        let result = loop {
            if stop.is_cancelled() {
                break Err(crate::storage::Error::ComparisonCancelled);
            }
            if std::time::Instant::now() >= deadline {
                break Err(crate::storage::Error::Timeout("timeout"));
            }
            match events.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(Event::Report { changes })) => break Ok(changes),
                Ok(Ok(Event::Phase { .. })) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => break Err(FAILED.into()),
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
    diagnostics: Diagnostics,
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
    let details = diagnostics.clone();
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
            if details.enabled()
                && let Some(raw) = line.strip_prefix(b"diagnostic ")
            {
                if let Ok(reason) = std::str::from_utf8(raw) {
                    super::diagnose::parse(&details, reason.trim_end());
                }
                continue;
            }
            let Ok(event) = serde_json::from_slice::<Event>(&line) else {
                let _ = tx.send(Err(FAILED.into()));
                break;
            };
            if tx.send(Ok(event)).is_err() {
                break;
            }
        }
    });
    let mut exit = None;
    let outcome: Result<()> = (|| {
        input.write_all(&bytes).map_err(|_| FAILED)?;
        drop(bytes);
        loop {
            let req = match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(req) => req,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
                        exit = status.code();
                        return Err(match status.code() {
                            Some(23) => {
                                "Comparison exceeds 10,000 changes or 32 MiB. No script saved."
                                    .into()
                            }
                            Some(22) => crate::storage::Error::ViewDefinitionRequired,
                            Some(10) => {
                                "Update the DacFx helper for live schema comparison.".into()
                            }
                            _ => FAILED.into(),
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
    if let Some(code) = exit {
        super::diagnose::exit(&diagnostics, code);
    }
    outcome
}

pub fn save(path: &Path, script: &str, stop: &CancellationToken) -> Result<()> {
    let path = crate::expand_home(path.into())?;
    save_package(&path, ".sql", stop, |temp| {
        std::fs::write(temp, script).io_context("Cannot write SQL script.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Environment;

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
    fn helper_receives_the_instance_and_explicit_null_port() {
        let (a, secret) = Profile::import(
            "lab".into(),
            Environment::Dev,
            String::new(),
            r"Server=localhost\SQL;Database=One;UID=test;Pwd=x;TrustServerCertificate=True",
        )
        .unwrap();
        let mut b = a.clone();
        b.instance = None;
        b.port = Some(1544);
        let pair = HelperProfile::pair([&a, &b]).unwrap();
        let wire = encode(&pair, [secret.clone(), secret], false).unwrap();
        let pair: serde_json::Value = serde_json::from_slice(&wire).unwrap();
        assert!(
            pair.as_array()
                .unwrap()
                .iter()
                .all(|e| e.get("Diagnostics").is_none())
        );
        assert_eq!(pair[0]["Host"], "127.0.0.1");
        assert_eq!(pair[0]["Trust"], true);
        assert_eq!(pair[0]["Instance"], "SQL");
        assert!(pair[0].get("Port").unwrap().is_null());
        assert_eq!(pair[1]["Port"], 1544);
        assert!(pair[1]["Instance"].is_null());
    }

    #[test]
    fn each_pinned_endpoint_owns_its_snapshot_until_the_review_ends() {
        let (mut profile, secret) = Profile::import(
            "lab".into(),
            Environment::Dev,
            String::new(),
            "Server=sql.example.test;Database=One;UID=test;Pwd=synthetic",
        )
        .unwrap();
        let path = std::path::absolute("tests/fixtures/server.pem").unwrap();
        profile.server_certificate =
            Some(crate::storage::ServerCertificate::from_file(path.to_str().unwrap()).unwrap());
        let pair = HelperProfile::pair([&profile, &profile]).unwrap();
        let wire = encode(&pair, [secret.clone(), secret], true).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&wire).unwrap();
        drop(wire);
        let paths = [0, 1].map(|i: usize| Path::new(json[i]["Trust"].as_str().unwrap()));
        assert_ne!(paths[0], paths[1]);
        assert!(paths.iter().all(|p| p.is_file() && *p != path));
        drop(pair);
        assert!(paths.iter().all(|p| !p.exists()));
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
