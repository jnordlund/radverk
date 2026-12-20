use super::{Filter, Snapshot};
use radverk::storage::IoContext;
use radverk::{helper::Helper, storage::Result};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub fn save(path: &Path, snapshot: &Snapshot, filter: &Filter) -> Result<()> {
    let path = radverk::expand_home(path.into())?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file =
        tempfile::NamedTempFile::new_in(parent).io_context("Cannot create export file.")?;
    let events = snapshot
        .events
        .iter()
        .filter(|e| filter.matches(e))
        .collect::<Vec<_>>();
    let data = serde_json::json!({"events":events,"dropped":snapshot.dropped,"dropped_buffers":snapshot.dropped_buffers,
        "omitted":snapshot.omitted,"truncated":snapshot.truncated});
    serde_json::to_writer_pretty(&mut file, &data)
        .map_err(|e| radverk::storage::Error::io("Cannot write events.", e.into()))?;
    file.persist_noclobber(path)
        .io_context("Cannot save. Choose a new writable path.")?;
    Ok(())
}

pub fn open(path: &Path, stop: CancellationToken) -> Result<Snapshot> {
    const FAILED: &str = "Cannot read XEL. Check the file and update the BACPAC helper.";
    let path = radverk::expand_home(path.into())?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xel"))
    {
        return Err("Choose a local .xel file up to 64 MiB.".into());
    }
    let meta = path.metadata().io_context("Cannot open XEL file.")?;
    if !meta.is_file() || !(1..=64 * 1024 * 1024).contains(&meta.len()) {
        return Err("Choose a local .xel file up to 64 MiB.".into());
    }
    let program = Helper::Bacpac
        .executable()
        .ok_or("Install the matching BACPAC helper to open XEL.")?;
    let mut input = serde_json::to_vec(&path).map_err(|_| FAILED)?;
    input.push(b'\n');
    let mut child = Command::new(program)
        .arg("--xel")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let mut stdout = child.stdout.take().unwrap().take(8 * 1024 * 1024);
    let output = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let sent = child.stdin.take().unwrap().write_all(&input).is_ok();
    let success = loop {
        if !sent || stop.is_cancelled() || Instant::now() >= deadline {
            break false;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => break false,
        }
    };
    if !success {
        let _ = child.kill();
        let _ = child.wait();
        return Err(if stop.is_cancelled() {
            "XEL read cancelled.".into()
        } else {
            FAILED.into()
        });
    }
    let bytes = output.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
    serde_json::from_slice(&bytes).map_err(|_| FAILED.into())
}
