use super::*;
use std::{
    fs, io::Write, os::unix::fs::PermissionsExt, process::Command as StdCommand, time::Instant,
};

// Exercise real pipes, including process exit, without requiring .NET.
fn fixture(deadline: Duration) -> (tempfile::TempDir, Worker) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("helper");
    fs::write(
        &path,
        r#"#!/usr/bin/env python3
import json, os, sys, time
assert sys.argv[1:] == ['worker']
events = open(__file__ + '.events', 'a', buffering=1)
print(os.getpid(), file=events)
src, dst = sys.stdin.buffer, sys.stdout.buffer
while True:
    header = src.read(4)
    if not header:
        print('EOF', file=events)
        break
    request = json.loads(src.read(int.from_bytes(header, 'big')))
    action = request['sql']
    if action == 'crash': sys.exit(1)
    if action == 'stall': time.sleep(60)
    if action == 'oversized':
        dst.write(b'\xff' * 4)
        dst.flush()
        continue
    data = {'diagnostics': [], 'statement': {'start': 0, 'end': 1},
            'format': {'formatted': 'X', 'cursor': 0},
            'styled': {'formatted': 'X', 'cursor': 0}}[request['operation']]
    if action == 'mismatch':
        data['style'] = dict(request['style'], lower=True)
    reply = dict(id=request['id'], status=0, data=data)
    if action == 'stale': reply['id'] -= 1
    if action == 'wrong': reply['data'] = []
    body = b'?' if action == 'invalid' else json.dumps(reply).encode()
    dst.write(len(body).to_bytes(4, 'big') + body)
    dst.flush()
"#,
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let worker = Worker(Some(Running::start(move || Some(path.clone()), deadline)));
    (dir, worker)
}

fn ask(worker: &mut Worker, operation: Operation, sql: &str) -> Result<Output> {
    worker
        .submit(operation, sql.into(), 0..0)
        .blocking_recv()
        .unwrap()
}

#[test]
fn starts_lazily_reuses_all_three_operations_and_closes_stdin() {
    let (dir, mut worker) = fixture(DEADLINE);
    let events = dir.path().join("helper.events");
    assert!(!events.exists());
    assert!(matches!(
        ask(&mut worker, Operation::Diagnostics, "x"),
        Ok(Output::Diagnostics(_))
    ));
    assert!(matches!(
        ask(&mut worker, Operation::Format, "x"),
        Ok(Output::Format { .. })
    ));
    assert!(matches!(
        ask(&mut worker, Operation::Statement, "x"),
        Ok(Output::Statement { .. })
    ));
    drop(worker);
    let log = fs::read_to_string(events).unwrap();
    assert_eq!(log.lines().count(), 2);
    assert!(log.ends_with("EOF\n"));
}

#[test]
fn older_worker_keeps_diagnostics_without_highlights() {
    let (_dir, mut worker) = fixture(DEADLINE);
    let response = worker
        .analyze("SELECT 1".into(), Default::default())
        .blocking_recv()
        .unwrap()
        .unwrap();
    assert_eq!(response, Output::Diagnostics(vec![]));
}

#[test]
fn discards_broken_streams_and_recovers_on_the_next_request() {
    let (_dir, mut worker) = fixture(Duration::from_secs(1));
    for action in ["crash", "invalid", "oversized", "stale", "wrong", "stall"] {
        assert_eq!(
            ask(&mut worker, Operation::Statement, action).unwrap_err(),
            FAILED.into()
        );
        assert!(ask(&mut worker, Operation::Diagnostics, "x").is_ok());
    }
}

#[test]
fn quitting_interrupts_a_stalled_request_and_reaps_the_child() {
    let (dir, mut worker) = fixture(DEADLINE);
    let events = dir.path().join("helper.events");
    let job = worker.submit(Operation::Diagnostics, "stall".into(), 0..0);
    let start = Instant::now();
    let pid = loop {
        if let Ok(log) = fs::read_to_string(&events)
            && let Ok(pid) = log.trim().parse::<i32>()
        {
            break pid;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(10));
    };
    let start = Instant::now();
    drop(worker);
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(job.blocking_recv().is_err());
    // Signal zero checks for a process (including an unreaped zombie).
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[test]
fn rejects_oversized_sql_and_escaped_frames_before_launch() {
    let (dir, mut worker) = fixture(DEADLINE);
    for sql in ["x".repeat(MAX_FRAME + 1), "\n".repeat(MAX_FRAME / 2)] {
        assert_eq!(
            ask(&mut worker, Operation::Format, &sql).unwrap_err(),
            TOO_LARGE.into()
        );
    }
    assert!(!dir.path().join("helper.events").exists());
}

#[test]
#[ignore = "requires the installed SQL helper"]
fn scriptdom_clean_eof_and_invalid_frames() {
    let path = radverk::helper::Helper::Sql.executable().unwrap();
    for frame in [
        vec![],
        vec![0, 0],
        vec![0, 0, 0, 2, b'{'],
        vec![0, 0, 0, 1, b'?'],
        ((MAX_FRAME + 1) as u32).to_be_bytes().to_vec(),
    ] {
        let mut child = StdCommand::new(&path)
            .arg("worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&frame).unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.success(), frame.is_empty());
        assert!(result.stdout.is_empty());
    }
}

#[test]
#[ignore = "requires the installed SQL helper"]
fn scriptdom_one_shot_parity_and_latency() {
    let path = radverk::helper::Helper::Sql.executable().unwrap();
    let mut worker = Worker::default();
    for (op, name, sql) in [
        (
            Operation::Diagnostics,
            "diagnostics",
            "SELECT N'🌲', FROM t;",
        ),
        (Operation::Format, "format", "select  1 as x;"),
        (Operation::Statement, "statement", "SELECT 1; SELECT 2;"),
    ] {
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        let _ = ask(&mut worker, op, sql).unwrap();
        for _ in 0..7 {
            let start = Instant::now();
            let mut child = StdCommand::new(&path)
                .args([name, "0", "0"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(sql.as_bytes())
                .unwrap();
            let result = child.wait_with_output().unwrap();
            cold.push(start.elapsed());
            assert!(result.status.success());
            let expected: Output = serde_json::from_slice(&result.stdout).unwrap();
            let start = Instant::now();
            let actual = ask(&mut worker, op, sql).unwrap();
            warm.push(start.elapsed());
            assert_eq!(actual, expected);
        }
        cold.sort();
        warm.sort();
        eprintln!(
            "{name} median of 7: one-shot {:?}, warm {:?}",
            cold[3], warm[3]
        );
    }
}

#[test]
fn older_worker_cannot_silently_substitute_standard_for_requested_style() {
    let (_dir, mut worker) = fixture(DEADLINE);
    let style = crate::sql_tools::styles::BUILTINS[1].1;
    for action in ["legacy", "mismatch"] {
        let err = worker
            .styled(action.into(), 0..0, 0, style)
            .blocking_recv()
            .unwrap()
            .unwrap_err();
        assert_eq!(err, SETUP.into());
        assert!(matches!(
            ask(&mut worker, Operation::Format, "x"),
            Ok(Output::Format { .. })
        ));
    }
}
