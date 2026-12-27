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

pub struct Batch {
    pub data: Snapshot,
    pub completed: usize,
    pub total: usize,
}

pub fn batch(input: &str, stop: CancellationToken) -> Result<Batch> {
    read_batch(input, |path| open(path, stop.clone()))
}

fn read_batch(input: &str, mut read: impl FnMut(&Path) -> Result<Snapshot>) -> Result<Batch> {
    let paths = input
        .strip_prefix("multi:")
        .map_or_else(|| vec![input], |s| s.split('|').collect());
    if paths.len() > 8 || paths.iter().any(|s| s.is_empty()) {
        return Err("Choose one to eight local XEL files.".into());
    }
    let mut batch = Batch {
        data: Snapshot::default(),
        completed: 0,
        total: paths.len(),
    };
    for path in paths {
        match read(Path::new(path)) {
            Ok(mut data) => {
                batch.completed += 1;
                batch.data.events.append(&mut data.events);
                batch.data.truncated |= data.truncated;
            }
            Err(e) if batch.completed == 0 => return Err(e),
            Err(_) => {
                batch.data.truncated = true;
                break;
            }
        }
    }
    // XELite emits fixed-width round-trip UTC timestamps. Preserve ties in input order.
    batch.data.events.sort_by(|a, b| b.utc.cmp(&a.utc));
    Ok(batch)
}
#[cfg(test)]
mod tests {
    use super::*;
    use radverk::db::profiler::Event;
    #[test]
    fn overlapping_files_keep_equal_events_and_report_interrupted_input() {
        let batch = read_batch("multi:a|b|c", |p| {
            let stamps = match p.to_str().unwrap() {
                "a" => ["03", "01"],
                "b" => ["04", "03"],
                _ => return Err("Cancelled".into()),
            };
            Ok(Snapshot {
                events: stamps
                    .into_iter()
                    .map(|utc| Event {
                        utc: utc.into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        })
        .unwrap();
        assert_eq!((batch.completed, batch.total), (2, 3));
        assert!(batch.data.truncated);
        assert_eq!(
            batch
                .data
                .events
                .iter()
                .map(|e| e.utc.as_str())
                .collect::<Vec<_>>(),
            ["04", "03", "03", "01"]
        );
    }
}
