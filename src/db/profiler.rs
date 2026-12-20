//! Each capture owns a fresh connection, a random session name and a rolling snapshot.
use super::{CHANGE_KEY, Database, Login, read_using, with_connection};
use crate::storage::{Profile, Result};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const PERMISSION: &str = "Check ALTER ANY EVENT SESSION and access to server performance views.";
const UNKNOWN: &str = "Cleanup unconfirmed. Check this event session on the server.";
const READ: &str = "Cannot read the event buffer.";
const EVENTS: &str = r#"
SELECT TOP (@P2)
 CONVERT(bigint,s.dropped_event_count), CONVERT(bigint,s.dropped_buffer_count),
 doc.value('(/RingBufferTarget/@totalEventsProcessed)[1]', 'bigint'),
 doc.value('(/RingBufferTarget/@droppedCount)[1]', 'bigint'),
 doc.value('(/RingBufferTarget/@truncated)[1]', 'int'),
 e.value('(@timestamp)[1]', 'nvarchar(40)'),
 e.value('(@name)[1]', 'nvarchar(64)'),
 e.value('(action[@name="session_id"]/value)[1]', 'int'),
 e.value('(data[@name="duration"]/value)[1]', 'bigint'),
 e.value('(data[@name="cpu_time"]/value)[1]', 'bigint'),
 e.value('(data[@name="logical_reads"]/value)[1]', 'bigint'),
 e.value('(action[@name="client_app_name"]/value)[1]', 'nvarchar(257)'),
 COALESCE(e.value('(data[@name="batch_text"]/value)[1]', 'nvarchar(401)'),
          e.value('(data[@name="statement"]/value)[1]', 'nvarchar(401)'))
FROM sys.dm_xe_sessions s
JOIN sys.dm_xe_session_targets t ON s.address=t.event_session_address
CROSS APPLY (SELECT CAST(t.target_data AS xml) AS doc) AS data
OUTER APPLY data.doc.nodes('/RingBufferTarget/event') AS events(e)
WHERE s.name=@P1 AND t.target_name=N'ring_buffer'
ORDER BY 6 DESC"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Template {
    #[default]
    Requests,
    Batches,
    Rpc,
    Statements,
}

impl Template {
    pub fn label(self) -> &'static str {
        match self {
            Self::Requests => "Batch + RPC",
            Self::Batches => "Batch",
            Self::Rpc => "RPC",
            Self::Statements => "Statements",
        }
    }
    fn events(self) -> &'static [&'static str] {
        match self {
            Self::Requests => &["sql_batch_completed", "rpc_completed"],
            Self::Batches => &["sql_batch_completed"],
            Self::Rpc => &["rpc_completed"],
            Self::Statements => &["sql_statement_completed", "sp_statement_completed"],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub template: Template,
    pub seconds: u64,
    pub limit: i32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            template: Template::Requests,
            seconds: 60,
            limit: 100,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
pub struct Event {
    pub utc: String,
    pub name: String,
    pub session: Option<i32>,
    pub application: String,
    pub duration_us: Option<i64>,
    pub cpu_us: Option<i64>,
    pub reads: Option<i64>,
    pub sql: String,
    pub clipped: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub events: Vec<Event>,
    pub dropped: i64,
    pub dropped_buffers: i64,
    pub omitted: i64,
    pub truncated: bool,
}

async fn snapshot(db: &mut super::Client, name: &str, limit: i32) -> Result<Snapshot> {
    let rows = db
        .query(EVENTS, &[&name, &limit])
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let first = rows.first().ok_or("Session or event target unavailable.")?;
    let total = first.get::<i64, _>(2).unwrap_or_default();
    let mut snapshot = Snapshot {
        dropped: first.get::<i64, _>(0).unwrap_or_default()
            + first.get::<i64, _>(3).unwrap_or_default(),
        dropped_buffers: first.get::<i64, _>(1).unwrap_or_default(),
        truncated: first.get::<i32, _>(4) == Some(1),
        ..Default::default()
    };
    for row in rows {
        let Some(stamp) = row.get::<&str, _>(5) else {
            continue;
        };
        let application = row.get::<&str, _>(11).unwrap_or("");
        let sql = row.get::<&str, _>(12).unwrap_or("");
        snapshot.events.push(Event {
            utc: stamp.into(),
            name: row.get::<&str, _>(6).ok_or(READ)?.into(),
            session: row.get(7),
            duration_us: row.get(8),
            cpu_us: row.get(9),
            reads: row.get(10),
            application: application.chars().take(256).collect(),
            sql: sql.chars().take(400).collect(),
            clipped: sql.encode_utf16().count() > 400 || application.encode_utf16().count() > 256,
        });
    }
    snapshot.omitted = (total - snapshot.events.len() as i64).max(0);
    Ok(snapshot)
}

pub struct Trace {
    name: String,
    database: Database,
}

impl Trace {
    pub fn new(database: &Database) -> Result<Self> {
        if !database.accessible || database.change_key.is_none() {
            return Err("Choose an accessible user database.".into());
        }
        Ok(Self {
            name: format!("Radverk_{}", uuid::Uuid::new_v4().simple()),
            database: database.clone(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn run(
        self,
        mut profile: Profile,
        login: Login,
        settings: Settings,
        stop: CancellationToken,
        mut publish: impl FnMut(Snapshot) -> bool,
    ) -> Result<()> {
        if !(1..=900).contains(&settings.seconds) || !(1..=1000).contains(&settings.limit) {
            return Err("Invalid capture limits.".into());
        }
        profile.database.clone_from(&self.database.name);
        let name = &self.name;
        let key = self.database.change_key.as_ref().unwrap();
        let mut attempted = false;
        let mut owned = None;
        let result = with_connection(
            &profile,
            |p| {
                let mut cfg = login(p)?;
                cfg.application_name("Radverk XE");
                Ok(cfg)
            },
            Duration::from_secs(settings.seconds + 25),
            "Trace timed out.",
            async |db| {
                let check = format!(
                    "SELECT database_id FROM sys.databases
              WHERE database_id=DB_ID() AND {CHANGE_KEY}=@P1
              AND HAS_PERMS_BY_NAME(NULL,NULL,'ALTER ANY EVENT SESSION')=1
              AND NOT EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=@P2)"
                );
                let rows = db
                    .query(check, &[key, name])
                    .await
                    .map_err(|_| PERMISSION)?
                    .into_first_result();
                let id = rows
                    .first()
                    .and_then(|r| r.get::<i32, _>(0))
                    .ok_or(PERMISSION)?;
                db.query(EVENTS, &[name, &settings.limit])
                    .await
                    .map_err(|_| PERMISSION)?;
                if stop.is_cancelled() {
                    return Ok(());
                }
                let options = format!(
                    "(ACTION(sqlserver.session_id,sqlserver.client_app_name)
                      WHERE (sqlserver.database_id=({id}) AND sqlserver.client_app_name<>N'Radverk XE'))"
                );
                let events = settings
                    .template
                    .events()
                    .iter()
                    .map(|event| format!("ADD EVENT sqlserver.{event}{options}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let create = format!(
                    "CREATE EVENT SESSION [{name}] ON SERVER {events}
                    ADD TARGET package0.ring_buffer(SET max_memory=1024,max_events_limit={})
                    WITH (MAX_MEMORY=1024 KB, MAX_DISPATCH_LATENCY=1 SECONDS, STARTUP_STATE=OFF);
                    SELECT event_session_id FROM sys.server_event_sessions WHERE name=N'{name}';",
                    settings.limit
                );
                attempted = true;
                owned = db
                    .simple_query(create)
                    .await
                    .map_err(|_| "Cannot create event session.")?
                    .into_first_result()
                    .first()
                    .and_then(|row| row.get::<i32, _>(0));
                if owned.is_none() {
                    return Err(UNKNOWN.into());
                }
                if stop.is_cancelled() {
                    return Ok(());
                }
                db.simple_query(format!(
                    "ALTER EVENT SESSION [{name}] ON SERVER STATE=START"
                ))
                .await
                .map_err(|_| "Cannot start event session.")?;
                let deadline = tokio::time::Instant::now() + Duration::from_secs(settings.seconds);
                loop {
                    let batch = tokio::select! {
                        _ = stop.cancelled() => break,
                        _ = tokio::time::sleep_until(deadline) => break,
                        result = tokio::time::timeout(Duration::from_secs(8), snapshot(db, name, settings.limit))
                            => result.map_err(|_| READ)??,
                    };
                    if !publish(batch) {
                        break;
                    }
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    }
                }
                Ok(())
            },
        );
        if attempted {
            // A lost CREATE reply is not proof of ownership. Never drop on a name collision.
            profile.database = "master".into();
            read_using(&profile, login, async |db| {
                if let Some(id) = owned {
                    db.simple_query(format!(
                        "IF EXISTS (SELECT 1 FROM sys.server_event_sessions
                            WHERE name=N'{name}' AND event_session_id={id})
                         DROP EVENT SESSION [{name}] ON SERVER;"
                    ))
                    .await
                    .map_err(|_| UNKNOWN)?;
                }
                let check = db
                    .query(
                        "SELECT 1 WHERE COALESCE(HAS_PERMS_BY_NAME(NULL,NULL,'ALTER ANY EVENT SESSION'),0)<>1
                         OR EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=@P1)",
                        &[name],
                    )
                    .await
                    .map_err(|_| UNKNOWN)?
                    .into_first_result();
                if !check.is_empty() {
                    return Err(UNKNOWN.into());
                }
                Ok(())
            })
            .map_err(|_| UNKNOWN)?;
        }
        result
    }
}
