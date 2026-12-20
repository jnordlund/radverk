//! Opt-in sampling on a separate connection. The editor never waits for a sample.
use super::{Client, Login};
use crate::storage::{Profile, Result};
use std::time::Duration;
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;

const ACCESS: &str = "Check VIEW SERVER STATE or VIEW SERVER PERFORMANCE STATE (2022+).";
const READ: &str = "Cannot read live profiles. Check server and database performance permissions.";
const BAD: &str = "Unexpected live statistics data.";
const LIMIT: usize = 256;

pub(super) fn application(id: uuid::Uuid) -> String {
    format!("Radverk {id}")
}

#[derive(Debug)]
pub struct Operator {
    pub node: i32,
    pub name: String,
    pub observed: Option<i64>,
    pub estimated: Option<i64>,
    pub delta: Option<i64>,
}

#[derive(Debug)]
pub struct Snapshot {
    pub session: i32,
    pub request: i32,
    pub status: String,
    started: String,
    handle: Option<String>,
    pub offset: Option<i32>,
    pub statement: String,
    pub operators: Vec<Operator>,
    pub clipped: bool,
}

impl Snapshot {
    fn compare(&mut self, prev: &Self) {
        if self.session != prev.session
            || self.request != prev.request
            || self.started != prev.started
            || self.offset.is_none()
            || self.offset != prev.offset
            || self.handle.is_none()
            || self.handle != prev.handle
            || self.statement != prev.statement
        {
            return;
        }
        for op in &mut self.operators {
            if let Ok(i) = prev.operators.binary_search_by_key(&op.node, |o| o.node)
                && op.name == prev.operators[i].name
                && let (Some(a), Some(b)) = (prev.operators[i].observed, op.observed)
                && b >= a
            {
                op.delta = Some(b - a);
            }
        }
    }
}

pub struct Monitor {
    stop: CancellationToken,
    updates: mpsc::Receiver<Result<Option<Snapshot>>>,
    pub latest: Result<Option<Snapshot>>,
}

impl Monitor {
    pub fn poll(&mut self) {
        if let Ok(mut sample) = self.updates.try_recv() {
            if let (Ok(Some(prev)), Ok(Some(now))) = (&self.latest, &mut sample) {
                now.compare(prev);
            }
            self.latest = sample;
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

pub(super) fn start(
    profile: Profile,
    login: Login,
    id: uuid::Uuid,
    stop: CancellationToken,
) -> Monitor {
    let (tx, updates) = mpsc::channel(1);
    let monitor = Monitor {
        stop: stop.clone(),
        updates,
        latest: Ok(None),
    };
    std::thread::spawn(move || {
        if stop.is_cancelled() {
            return;
        }
        let result = (|| {
            let mut cfg = login(&profile)?;
            cfg.application_name("Radverk Live Stats");
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Cannot start statistics worker.")?;
            runtime.block_on(async {
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => Ok(()),
                    result = observe(cfg,profile.kerberos, application(id), &tx) => result,
                }
            })
        })();
        if let Err(message) = result {
            let _ = tx.blocking_send(Err(message));
        }
    });
    monitor
}

async fn observe(
    cfg: crate::db::Config,
    kerberos: bool,
    tag: String,
    tx: &mpsc::Sender<Result<Option<Snapshot>>>,
) -> Result<()> {
    let mut db = timeout(Duration::from_secs(10), Client::connect(&cfg))
        .await
        .map_err(|_| "Statistics connection timed out.")?
        .map_err(|e| {
            super::kerberos::connection_error(
                kerberos,
                e,
                "Cannot connect for live statistics. Check TLS, database and login.",
            )
        })?;
    let probe = timeout(
        Duration::from_secs(5),
        db.simple_query(
            "SELECT OBJECT_ID('sys.dm_exec_query_profiles'),
        HAS_PERMS_BY_NAME(NULL,NULL,'VIEW SERVER STATE'),
        HAS_PERMS_BY_NAME(NULL,NULL,'VIEW SERVER PERFORMANCE STATE')",
        ),
    )
    .await
    .map_err(|_| "Statistics check timed out.")?
    .map_err(|_| READ)?
    .into_first_result();
    let row = probe.first().ok_or(BAD)?;
    if row.get::<i32, _>(0).is_none() {
        return Err(
            "Live profiles unavailable. Requires SQL Server 2014+ and access to query profiles."
                .into(),
        );
    }
    if !(1..=2).any(|i| row.get::<i32, _>(i) == Some(1)) {
        return Err(ACCESS.into());
    }
    loop {
        let sample = timeout(Duration::from_secs(5), sample(&mut db, &tag))
            .await
            .map_err(|_| "Live statistics read timed out.")??;
        if tx.send(Ok(sample)).await.is_err() {
            return Ok(());
        }
        sleep(Duration::from_secs(1)).await;
    }
}

async fn sample(db: &mut Client, tag: &str) -> Result<Option<Snapshot>> {
    let rows = db
        .query(include_str!("live.sql"), &[&tag])
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let mut snapshot = Snapshot {
        session: first.get(0).ok_or(BAD)?,
        request: first.get(1).ok_or(BAD)?,
        status: first.get::<&str, _>(2).unwrap_or("unknown").into(),
        started: first.get::<&str, _>(9).ok_or(BAD)?.into(),
        handle: first.get::<&str, _>(10).map(str::to_owned),
        offset: first.get(3),
        statement: first
            .get::<&str, _>(4)
            .unwrap_or("Statement unavailable")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        operators: vec![],
        clipped: rows.len() > LIMIT,
    };
    for row in rows.iter().take(LIMIT) {
        if row.get(0) != Some(snapshot.session) || row.get(1) != Some(snapshot.request) {
            return Err("Cannot uniquely identify the running request.".into());
        }
        let Some(node) = row.get(5) else {
            continue;
        };
        snapshot.operators.push(Operator {
            node,
            name: row.get::<&str, _>(6).unwrap_or("Unknown").into(),
            observed: row.get(7),
            estimated: row.get(8),
            delta: None,
        });
    }
    Ok(Some(snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(observed: Option<i64>) -> Snapshot {
        Snapshot {
            session: 55,
            request: 0,
            status: "running".into(),
            started: "2026-12-18".into(),
            handle: Some("plan".into()),
            offset: Some(0),
            statement: "SELECT 1".into(),
            operators: vec![Operator {
                node: 2,
                name: "Scan".into(),
                observed,
                estimated: Some(1),
                delta: None,
            }],
            clipped: false,
        }
    }

    #[test]
    fn deltas_require_the_same_execution_statement_operator_and_monotonic_counts() {
        let prev = snapshot(Some(2));
        for (now, expected) in [
            (Some(6), Some(4)),
            (Some(2), Some(0)),
            (Some(1), None),
            (None, None),
        ] {
            let mut next = snapshot(now);
            next.compare(&prev);
            assert_eq!(next.operators[0].delta, expected);
        }
        for change in [
            |s: &mut Snapshot| s.session += 1,
            |s: &mut Snapshot| s.request += 1,
            |s: &mut Snapshot| s.started.clear(),
            |s: &mut Snapshot| s.offset = Some(22),
            |s: &mut Snapshot| s.handle = None,
            |s: &mut Snapshot| s.operators[0].node = 3,
            |s: &mut Snapshot| s.operators[0].name.clear(),
        ] {
            let mut next = snapshot(Some(7));
            change(&mut next);
            next.compare(&prev);
            assert_eq!(next.operators[0].delta, None);
        }
    }

    #[test]
    fn dropping_the_view_cancels_only_its_observer() {
        let run = CancellationToken::new();
        let stop = run.child_token();
        let (_tx, updates) = mpsc::channel(1);
        drop(Monitor {
            stop: stop.clone(),
            updates,
            latest: Ok(None),
        });
        assert!(stop.is_cancelled());
        assert!(!run.is_cancelled());
    }
}
