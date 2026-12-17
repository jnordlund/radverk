//! A bounded server-side trace. Only Radverk's randomly named session is removed.
use super::{CHANGE_KEY, Database, Login, read_using, with_connection};
use crate::storage::{Profile, Result};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const PERMISSION: &str = "Check ALTER ANY EVENT SESSION and access to server performance views.";
const UNKNOWN: &str = "Cleanup unconfirmed. Check this event session on the server.";
const READ: &str = "Cannot read the event buffer.";
const EVENTS: &str = r#"
SELECT TOP (100)
 e.value('(@timestamp)[1]', 'nvarchar(32)'),
 e.value('(@name)[1]', 'nvarchar(32)'),
 e.value('(action[@name="session_id"]/value)[1]', 'int'),
 e.value('(data[@name="duration"]/value)[1]', 'bigint'),
 e.value('(data[@name="cpu_time"]/value)[1]', 'bigint'),
 e.value('(data[@name="logical_reads"]/value)[1]', 'bigint'),
 COALESCE(e.value('(data[@name="batch_text"]/value)[1]', 'nvarchar(400)'),
          e.value('(data[@name="statement"]/value)[1]', 'nvarchar(400)'))
FROM sys.dm_xe_sessions s
JOIN sys.dm_xe_session_targets t ON s.address=t.event_session_address
CROSS APPLY (SELECT CAST(t.target_data AS xml) AS doc) AS data
CROSS APPLY data.doc.nodes('/RingBufferTarget/event') AS events(e)
WHERE s.name=@P1 AND t.target_name=N'ring_buffer'
ORDER BY 1 DESC"#;

pub struct Trace {
    name: String,
    database: Database,
}

impl Trace {
    pub fn new(database: &Database) -> Result<Self> {
        if !database.accessible || database.change_key.is_none() {
            return Err("Choose an accessible user database.");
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
        stop: CancellationToken,
        mut publish: impl FnMut(String) -> bool,
    ) -> Result<()> {
        profile.database.clone_from(&self.database.name);
        let name = &self.name;
        let key = self.database.change_key.as_ref().unwrap();
        let mut attempted = false;
        let result = with_connection(
            &profile,
            login,
            Duration::from_secs(85),
            "Trace timed out.",
            async |db| {
                // Check visibility and removal privileges before creating any server object.
                let check = format!(
                    "SELECT database_id, CAST(@@SPID AS int) FROM sys.databases
              WHERE database_id=DB_ID() AND {CHANGE_KEY}=@P1
              AND HAS_PERMS_BY_NAME(NULL,NULL,'ALTER ANY EVENT SESSION')=1
              AND NOT EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=@P2)"
                );
                let rows = db
                    .query(check, &[key, name])
                    .await
                    .map_err(|_| PERMISSION)?
                    .into_first_result();
                let row = rows.first().ok_or(PERMISSION)?;
                let id = row.get::<i32, _>(0).ok_or(PERMISSION)?;
                let spid = row.get::<i32, _>(1).ok_or(PERMISSION)?;
                db.query(EVENTS, &[name]).await.map_err(|_| PERMISSION)?;
                if stop.is_cancelled() {
                    return Ok(());
                }
                let options = format!(
                    "(ACTION(sqlserver.session_id)
                WHERE (sqlserver.database_id=({id}) AND sqlserver.session_id<>({spid})))"
                );
                let create = format!(
                    "CREATE EVENT SESSION [{name}] ON SERVER
                ADD EVENT sqlserver.sql_batch_completed{options},
                ADD EVENT sqlserver.rpc_completed{options}
                ADD TARGET package0.ring_buffer(SET max_memory=1024,max_events_limit=256)
                WITH (MAX_MEMORY=1024 KB, MAX_DISPATCH_LATENCY=1 SECONDS, STARTUP_STATE=OFF)"
                );
                attempted = true;
                db.simple_query(create)
                    .await
                    .map_err(|_| "Cannot create event session.")?;
                db.simple_query(format!(
                    "ALTER EVENT SESSION [{name}] ON SERVER STATE=START"
                ))
                .await
                .map_err(|_| "Cannot start event session.")?;
                let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
                while !stop.is_cancelled() && tokio::time::Instant::now() < deadline {
                    let rows = db
                        .query(EVENTS, &[name])
                        .await
                        .map_err(|_| READ)?
                        .into_first_result();
                    let mut text = String::new();
                    for row in rows {
                        use std::fmt::Write;
                        let stamp = row.get::<&str, _>(0).ok_or(READ)?;
                        let event = match row.get::<&str, _>(1) {
                            Some("sql_batch_completed") => "Batch",
                            Some("rpc_completed") => "RPC",
                            _ => return Err(READ),
                        };
                        let session = row.get::<i32, _>(2).ok_or(READ)?;
                        let duration = row.get::<i64, _>(3).ok_or(READ)? as f64 / 1000.;
                        let cpu = row.get::<i64, _>(4).ok_or(READ)? as f64 / 1000.;
                        let reads = row.get::<i64, _>(5).ok_or(READ)?;
                        let sql = row
                            .get::<&str, _>(6)
                            .unwrap_or("")
                            .replace(char::is_control, " ");
                        let time = stamp.get(11..23).unwrap_or(stamp);
                        writeln!(text,"{time} {event} #{session} · {duration:.2} ms · CPU {cpu:.2} ms · {reads} reads\n{sql}").unwrap();
                    }
                    if !publish(text) {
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
            // A failed poll may leave the connection unusable. Clean up from master.
            profile.database = "master".into();
            let drop_sql = format!(
                "IF EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=N'{name}')
                 DROP EVENT SESSION [{name}] ON SERVER;"
            );
            read_using(&profile, login, async |db| {
                db.simple_query(drop_sql).await.map_err(|_| UNKNOWN)?;
                Ok(())
            })
            .map_err(|_| UNKNOWN)?;
        }
        result
    }
}
