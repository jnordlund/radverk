//! MCP-only discovery. A session is inseparable from its immutable snapshot.
//! No caller can check out a Client or run arbitrary SQL through this cache.
use super::{
    Error, Output, Result,
    metadata::{self, Request, Snapshot},
    policy,
};
use crate::{
    db,
    storage::{Profile, Secret},
};
use mssql_rs::Client;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Mutex};
use tokio_util::sync::CancellationToken;

const CAPACITY: usize = 4;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(20);
const CANCELLED: Error = Error::new("cancelled", "Metadata request cancelled.");
const DISCONNECTED: Error = Error::new(
    "disconnected",
    "Metadata session lost. Request a fresh catalog.",
);
const STALE: Error = Error::new(
    "stale_metadata",
    "Catalog visibility or identity changed. Request a fresh catalog.",
);

#[derive(PartialEq, Eq)]
struct Key {
    id: String,
    target: String,
    revisions: [Option<policy::Revision>; 2],
    credential: [u8; 32],
}

impl Key {
    fn new(
        profile: &Profile,
        password: &Secret,
        revisions: [Option<policy::Revision>; 2],
        salt: &uuid::Uuid,
    ) -> Result<Self> {
        Ok(Self {
            id: profile.id.clone(),
            target: policy::target(profile)?,
            revisions,
            credential: Sha256::new()
                .chain_update(salt.as_bytes())
                .chain_update(password.as_bytes())
                .finalize()
                .into(),
        })
    }
}

struct Entry<C> {
    key: Key,
    created: Instant,
    identity: String,
    connection_id: uuid::Uuid,
    client: C,
    snapshot: Snapshot,
    heap_bytes: usize,
}

struct Pool<C>(VecDeque<Entry<C>>);

impl<C> Pool<C> {
    fn take(&mut self, id: &str) -> Option<Entry<C>> {
        let i = self.0.iter().position(|e| e.key.id == id)?;
        self.0.remove(i)
    }

    fn put(&mut self, entry: Entry<C>) {
        if entry.created.elapsed() >= TTL || entry.heap_bytes > MAX_BYTES {
            return;
        }
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(entry);
    }
}

impl<C> Entry<C> {
    fn reusable(&self, key: &Key, refresh: bool) -> bool {
        !refresh && self.created.elapsed() < TTL && self.key == *key
    }
}

#[derive(Default)]
pub struct Cache {
    worker: OnceLock<Option<Runtime>>,
    salt: OnceLock<uuid::Uuid>,
    sessions: Arc<Mutex<Pool<Client>>>,
}

impl Drop for Cache {
    fn drop(&mut self) {
        // A pending desktop credential lookup must not block MCP shutdown.
        if let Some(Some(runtime)) = self.worker.take() {
            runtime.shutdown_background();
        }
    }
}

impl<C> Default for Pool<C> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl Cache {
    // All cached sockets stay on the same runtime. Reap idle sessions even
    // when the MCP transport is blocked waiting for the next command.
    fn runtime(&self) -> Result<&Runtime> {
        self.worker
            .get_or_init(|| {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .max_blocking_threads(4)
                    .enable_all()
                    .build()
                    .ok()?;
                let sessions = Arc::downgrade(&self.sessions);
                runtime.spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        let Some(sessions) = sessions.upgrade() else {
                            break;
                        };
                        sessions
                            .lock()
                            .await
                            .0
                            .retain(|entry| entry.created.elapsed() < TTL);
                    }
                });
                Some(runtime)
            })
            .as_ref()
            .ok_or(DISCONNECTED)
    }

    pub fn discover(
        &self,
        profile: &Profile,
        database: Option<&str>,
        request: Request<'_>,
        refresh: bool,
        stop: CancellationToken,
    ) -> Result<(Output, Value)> {
        self.runtime()?.block_on(async {
            let work = self.read(profile, database, request, refresh, &stop);
            tokio::select! {
                biased;
                _ = stop.cancelled() => Err(CANCELLED),
                result = tokio::time::timeout(TIMEOUT, work) => result.map_err(|_| Error::new("timeout","Metadata request timed out."))?,
            }
        })
    }

    async fn read(
        &self,
        profile: &Profile,
        database: Option<&str>,
        request: Request<'_>,
        refresh: bool,
        stop: &CancellationToken,
    ) -> Result<(Output, Value)> {
        // Serialize checkout and publication. Take ownership first: errors,
        // timeout, cancellation and unwinding all drop the session by default.
        let mut pool = self.sessions.lock().await;
        let old = pool.take(&profile.id);
        // A locked desktop keyring may take longer than the SQL deadline.
        // Keep the worker cancellable while doing blocking credential I/O.
        let target = profile.clone();
        let assertion = database.map(str::to_owned);
        let (revisions, password) = tokio::task::spawn_blocking(move || {
            let revisions = policy::revisions()?;
            let password = policy::authorize(&target, assertion.as_deref(), false)?;
            Ok::<_, Error>((revisions, password))
        })
        .await
        .map_err(|_| policy::FORBIDDEN)??;
        if policy::revisions()? != revisions {
            return Err(policy::FORBIDDEN);
        }
        let key = Key::new(
            profile,
            &password,
            revisions,
            self.salt.get_or_init(uuid::Uuid::new_v4),
        )?;
        let old = old.filter(|entry| entry.reusable(&key, refresh));
        let hit = old.is_some();
        let mut reads = metadata::Reads::default();
        let mut entry = match old {
            Some(mut entry) => {
                healthy(&mut entry.client, profile, entry.connection_id)?;
                entry
                    .client
                    .reset_session()
                    .await
                    .map_err(|_| DISCONNECTED)?;
                reads.round_trips += 1;
                if identity(&mut entry.client, profile, entry.connection_id).await?
                    != entry.identity
                {
                    return Err(STALE);
                }
                reads.round_trips += 1;
                entry
            }
            None => {
                let cfg = db::config(profile, &password).map_err(|_| policy::FORBIDDEN)?;
                let mut client = Client::connect(&cfg).await.map_err(|_| {
                    Error::new("connection_failed", "Check the target, TLS and SQL login.")
                })?;
                let connection_id = client.inner_mut().client_connection_id();
                let identity = identity(&mut client, profile, connection_id).await?;
                let created = Instant::now();
                let snapshot = Snapshot::load(&mut client, false).await?;
                // Identity, object/column catalog, foreign keys.
                reads.round_trips += 3;
                Entry {
                    key,
                    client,
                    identity,
                    connection_id,
                    heap_bytes: snapshot.heap_bytes(),
                    snapshot,
                    created,
                }
            }
        };
        drop(password);
        let output =
            metadata::answer(&mut entry.client, &entry.snapshot, request, &mut reads).await?;
        policy::check(profile, database, false)?;
        if policy::revisions()? != entry.key.revisions {
            return Err(policy::FORBIDDEN);
        }
        if stop.is_cancelled() {
            return Err(CANCELLED);
        }
        let age = entry.created.elapsed();
        if age >= TTL {
            return Err(STALE);
        }
        if !reads.failed {
            healthy(&mut entry.client, profile, entry.connection_id)?;
            pool.put(entry);
        }
        Ok((
            output,
            json!({
                "hit":hit, "age_ms":age.as_millis(), "ttl_ms":TTL.as_millis(),
                "logins":usize::from(!hit), "sql_round_trips":reads.round_trips,
            }),
        ))
    }
}

fn healthy(client: &mut Client, profile: &Profile, connection_id: uuid::Uuid) -> Result<()> {
    let tds = client.inner_mut();
    if tds.database() != profile.database {
        return Err(policy::FORBIDDEN);
    }
    if tds.has_active_transaction()
        || tds.is_connection_dead()
        || tds.reset_pending()
        || tds.client_connection_id() != connection_id
    {
        return Err(DISCONNECTED);
    }
    Ok(())
}

// Re-evaluate visibility under the actual SQL principal even on a hit. Return
// only a compact digest. Include schema names (schema changes need not touch
// objects), role membership and column permissions, including DENY via roles.
// A change never silently replays the operation against a different snapshot.
const IDENTITY: &str = r#"
SELECT DB_NAME(), @@TRANCOUNT, HAS_DBACCESS(DB_NAME()),
       CONVERT(varchar(64), HASHBYTES('SHA2_256', (
         SELECT DB_ID() AS db_id, ORIGINAL_LOGIN() AS original_login,
                SUSER_SNAME() AS login_name, USER_NAME() AS user_name,
                CONVERT(varchar(172), SUSER_SID(), 2) AS login_sid,
                HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION') AS visibility,
                (SELECT schema_id, name FROM sys.schemas ORDER BY schema_id FOR XML RAW) AS schemas,
                (SELECT role_principal_id, member_principal_id
                 FROM sys.database_role_members
                 WHERE member_principal_id IN (SELECT principal_id FROM sys.user_token)
                 ORDER BY role_principal_id, member_principal_id FOR XML RAW) AS roles,
                (SELECT grantee_principal_id, class, major_id, minor_id, permission_name, state
                 FROM sys.database_permissions
                 WHERE grantee_principal_id IN (SELECT principal_id FROM sys.user_token)
                 ORDER BY grantee_principal_id, class, major_id, minor_id, permission_name FOR XML RAW) AS grants,
                (SELECT object_id, schema_id, modify_date
                 FROM sys.objects WHERE is_ms_shipped=0
                 ORDER BY object_id FOR XML RAW) AS objects
         FOR XML RAW)), 2)
WHERE SUSER_SNAME() = ORIGINAL_LOGIN() AND USER_NAME() IS NOT NULL
      AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'CONNECT')=1;"#;

async fn identity(
    client: &mut Client,
    profile: &Profile,
    connection_id: uuid::Uuid,
) -> Result<String> {
    healthy(client, profile, connection_id)?;
    let rows = client
        .simple_query(IDENTITY)
        .await
        .map_err(|_| DISCONNECTED)?
        .into_first_result();
    healthy(client, profile, connection_id)?;
    verified_identity(&rows, &profile.database)
}

fn verified_identity(rows: &[mssql_rs::Row], database: &str) -> Result<String> {
    let [row] = rows else {
        return Err(policy::FORBIDDEN);
    };
    if row.get::<&str, _>(0) != Some(database)
        || row.get::<i32, _>(1) != Some(0)
        || row.get::<i32, _>(2) != Some(1)
    {
        return Err(policy::FORBIDDEN);
    }
    row.get::<&str, _>(3)
        .filter(|value| value.len() == 64)
        .map(str::to_owned)
        .ok_or(policy::FORBIDDEN)
}

#[cfg(test)]
mod tests;
