//! Native SQL Server disk backups. Every path here belongs to the server.
use super::progress::{Progress, phase};
use super::{
    Change, Database, EXISTS, Login, Profile, Result, UNKNOWN, quote, validate_name,
    with_connection,
};
use crate::db::read_using;
use mssql_rs::{Client, FromSql, Row};
use mssql_tds::{
    connection::tds_client::{ExecuteOptions, StatementResult},
    core::CancelHandle,
    error::Error,
};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PATH: &str = "Use an absolute .bak path on SQL Server's local disk.";
const READ: &str = "Cannot read backup. Check the server path, format and permissions.";
const FULL: &str = "Use one complete full database backup in a single .bak file.";
const FILES: &str = "Restore requires ordinary data and log files in the backup.";
const CHANGED: &str = "Backup changed. Reopen Restore and inspect the file again.";
const VERIFY: &str = "Verification failed. Check the backup, permissions and disk space.";
const UNVERIFIED: &str =
    "Backup written but not verified. Check the file and VERIFYONLY permission.";
const CANCEL: crate::storage::Error = crate::storage::Error::BackupCancelled;
const JOB_LIMIT: Duration = Duration::from_secs(24 * 60 * 60);

fn literal(value: &str) -> String {
    format!("N'{}'", value.replace('\'', "''"))
}

fn disk(path: &str) -> Result<String> {
    // Do not allow relative paths, UNC, device paths, URLs or alternate streams.
    let windows = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && matches!(path.as_bytes().get(1..3), Some(b":\\" | b":/"));
    let rest = if windows {
        &path[3..]
    } else {
        path.strip_prefix('/').ok_or(PATH)?
    };
    if path.encode_utf16().count() > 259
        || !path.to_ascii_lowercase().ends_with(".bak")
        || path.chars().any(char::is_control)
        || rest.contains(':')
        || (!windows && rest.contains('\\'))
        || rest
            .split(['/', '\\'])
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(PATH.into());
    }
    Ok(literal(path))
}

/// Match both the current database identity and the backup lineage. Do not
/// expose media paths, credentials or other databases from msdb.
pub fn history(
    mut p: Profile,
    login: Login,
    source: Database,
    stop: CancellationToken,
) -> Result<String> {
    const DENIED: &str =
        "History unavailable. Check access to msdb.dbo.backupset and database metadata.";
    let guard = Change::guard(&source)?;
    p.database = "master".into();
    crate::db::read_cancellable(&p, login, stop, async |db| {
        let sql = format!(
            r"{guard}
DECLARE @guid uniqueidentifier = (SELECT database_guid FROM sys.database_recovery_status WHERE database_id=DB_ID(@P1));
IF @guid IS NULL THROW 51031, 'Identity unavailable', 1;
SELECT TOP (50) CONVERT(varchar(19), backup_finish_date, 120) AS finished,
    CASE type WHEN 'D' THEN 'Full' WHEN 'I' THEN 'Differential' WHEN 'L' THEN 'Log' ELSE 'Other' END AS kind,
    CONVERT(bigint, backup_size / 1024) AS kib, is_copy_only, has_backup_checksums
FROM msdb.dbo.backupset
WHERE database_name = @P1 AND database_guid = @guid AND backup_finish_date IS NOT NULL
ORDER BY backup_finish_date DESC, backup_set_id DESC;"
        );
        let rows = db
            .query(&sql, &[&source.name])
            .await
            .map_err(|_| DENIED)?
            .into_first_result();
        let mut lines = vec![format!("{} · Latest 50 · Server time", source.name)];
        if rows.is_empty() {
            lines.push("No matching backups visible in msdb.".into())
        }
        for r in rows {
            let time = r.get::<&str, _>(0).ok_or(DENIED)?;
            let kind = r.get::<&str, _>(1).ok_or(DENIED)?;
            let size = r.get::<i64, _>(2).ok_or(DENIED)?;
            let copy = if r.get::<bool, _>(3) == Some(true) {
                " · Copy only"
            } else {
                ""
            };
            let checks = if r.get::<bool, _>(4) == Some(true) {
                " · Checksums"
            } else {
                ""
            };
            lines.push(format!("{time}  {kind}  {size} KiB{copy}{checks}"));
        }
        Ok(lines.join("\n"))
    })
}

pub fn suggested_name(source: &str, suffix: &str) -> String {
    let mut stem = source.trim().to_owned();
    while stem.encode_utf16().count() + suffix.len() > 128 && !stem.is_empty() {
        stem.pop();
    }
    format!("{stem}{suffix}")
}

pub struct Backup {
    guard: String,
    verify: String,
    statement: String,
}

impl Backup {
    pub fn new(db: &Database, path: &str) -> Result<Self> {
        let path = disk(path)?;
        let guard = Change::guard(db)?;
        // A fresh media name also guards against appending to a different
        // backup that appears after checking the destination.
        let media = format!("N'radverk-{}'", Uuid::new_v4());
        let statement = format!(
            "BACKUP DATABASE {} TO DISK = {path}\nWITH COPY_ONLY, CHECKSUM, NOINIT, NOFORMAT, MEDIANAME = {media};",
            quote(&db.name)
        );
        let guard = format!(
            "IF NOT EXISTS (SELECT 1 FROM sys.dm_os_file_exists({path})
                 WHERE file_exists=0 AND file_is_a_directory=0 AND parent_directory_exists=1)
                 THROW 51032, 'Invalid backup destination', 1;
             {guard}"
        );
        let verify = format!(
            "RESTORE VERIFYONLY FROM DISK = {path} WITH FILE = 1, CHECKSUM, MEDIANAME = {media};"
        );
        Ok(Self {
            guard,
            verify,
            statement,
        })
    }

    pub fn statement(&self) -> &str {
        &self.statement
    }

    pub fn run(
        self,
        mut p: Profile,
        login: Login,
        stop: CancellationToken,
        progress: Progress,
    ) -> Result<()> {
        p.database = "master".into();
        with_connection(&p, login, JOB_LIMIT, UNKNOWN, async |db| {
            phase(&progress, "Backing up database…");
            let sql = format!("{}\n{}", self.guard, self.statement);
            execute(db, sql, &stop).await?;
            phase(&progress, "Verifying backup…");
            execute(db, self.verify, &stop)
                .await
                .map_err(|_| UNVERIFIED.into())
        })
    }
}

pub struct RestoreRequest {
    name: String,
    path: String,
}

impl RestoreRequest {
    pub fn new(name: &str, path: &str) -> Result<Self> {
        if !name.is_empty() {
            validate_name(name)?;
        }
        Ok(Self {
            name: name.into(),
            path: disk(path)?,
        })
    }

    pub fn inspect(self, mut p: Profile, login: Login) -> Result<Restore> {
        p.database = "master".into();
        read_using(&p, login, async |db| {
            let header = header(db, &self.path).await?;
            Ok(Restore {
                request: self,
                header,
            })
        })
    }
}

#[derive(PartialEq, Eq)]
struct Header {
    id: Uuid,
    database: String,
    finished: chrono::NaiveDateTime,
    checksums: bool,
}

fn value<'a, T: FromSql<'a>>(row: &'a Row, field: &str) -> Result<T> {
    row.try_get_ci(field).ok().flatten().ok_or(READ.into())
}

async fn header(db: &mut Client, path: &str) -> Result<Header> {
    let rows = db
        .simple_query(format!("RESTORE HEADERONLY FROM DISK = {path};"))
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let [row] = rows.as_slice() else {
        return Err(FULL.into());
    };
    if value::<i32>(row, "BackupType")? != 1
        || value::<i32>(row, "Position")? != 1
        || value::<bool>(row, "IsDamaged")?
        || value::<bool>(row, "IsSnapshot")?
    {
        return Err(FULL.into());
    }
    let database = value::<&str>(row, "DatabaseName")?;
    if database.chars().any(char::is_control) {
        return Err(READ.into());
    }
    Ok(Header {
        id: value(row, "BackupSetGUID")?,
        database: database.into(),
        finished: value(row, "BackupFinishDate")?,
        checksums: value(row, "HasBackupChecksums")?,
    })
}

pub struct Restore {
    request: RestoreRequest,
    header: Header,
}

impl Restore {
    pub fn source_database(&self) -> &str {
        &self.header.database
    }

    pub fn description(&self) -> String {
        format!(
            "{} · {} · {}",
            self.header.database,
            self.header.finished.format("%Y-%m-%d %H:%M:%S"),
            if self.header.checksums {
                "Checksums"
            } else {
                "No backup checksums"
            }
        )
    }

    pub fn run(
        self,
        mut p: Profile,
        login: Login,
        stop: CancellationToken,
        progress: Progress,
    ) -> Result<()> {
        p.database = "master".into();
        let RestoreRequest { name, path } = self.request;
        validate_name(&name)?;
        with_connection(&p, login, JOB_LIMIT, UNKNOWN, async |db| {
            let guard = format!(
                "IF DB_ID({}) IS NOT NULL THROW 51033, 'Target exists', 1;",
                literal(&name)
            );
            execute(db, guard.clone(), &stop).await?;
            let check = async |db: &mut Client| -> Result<()> {
                if self.header != header(db, &path).await? {
                    return Err(CHANGED.into());
                }
                Ok(())
            };
            // No more requests are issued on this connection if the read is cancelled.
            phase(&progress, "Reading backup header and file list…");
            let moves = tokio::select! {
                _ = stop.cancelled() => return Err(CANCEL),
                result = async {
                    check(db).await?;
                    file_moves(db, &path).await
                } => result?,
            };
            let checksum = if self.header.checksums {
                "CHECKSUM, "
            } else {
                ""
            };
            let options = format!("FROM DISK = {path} WITH FILE = 1, {checksum}{moves};");
            phase(&progress, "Verifying backup…");
            execute(db, format!("RESTORE VERIFYONLY {options}"), &stop)
                .await
                .map_err(|e| if e == CANCEL { CANCEL } else { VERIFY.into() })?;
            phase(&progress, "Rechecking backup identity…");
            tokio::select! {
                _ = stop.cancelled() => return Err(CANCEL),
                result = check(db) => result?,
            }
            phase(&progress, "Restoring database…");
            execute(
                db,
                format!("{guard}\nRESTORE DATABASE {} {options}", quote(&name)),
                &stop,
            )
            .await
        })
    }
}

// Never use the original physical filenames, even when the source is offline.
async fn file_moves(db: &mut Client, path: &str) -> Result<String> {
    let dirs = db
        .simple_query(
            "SELECT CONVERT(nvarchar(4000),SERVERPROPERTY('InstanceDefaultDataPath')) AS DataDir,
       CONVERT(nvarchar(4000),SERVERPROPERTY('InstanceDefaultLogPath')) AS LogDir;",
        )
        .await
        .map_err(|_| FILES)?
        .into_first_result();
    let row = dirs.first().ok_or(FILES)?;
    let data = value::<&str>(row, "DataDir")?;
    let log = value::<&str>(row, "LogDir")?;
    let rows = db
        .simple_query(format!(
            "RESTORE FILELISTONLY FROM DISK = {path} WITH FILE = 1;"
        ))
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let mut files = Vec::new();
    for row in &rows {
        if !value::<bool>(row, "IsPresent")? {
            return Err(FILES.into());
        }
        files.push((
            value::<&str>(row, "LogicalName")?,
            value::<&str>(row, "Type")?,
        ));
    }
    moves(&files, data, log)
}

fn moves(files: &[(&str, &str)], data: &str, log: &str) -> Result<String> {
    let id = Uuid::new_v4().simple();
    let (mut has_data, mut has_log) = (false, false);
    let mut moves = Vec::new();
    for (i, &(name, kind)) in files.iter().enumerate() {
        let (dir, ext) = match kind {
            "D" => {
                let ext = if has_data { "ndf" } else { "mdf" };
                has_data = true;
                (data, ext)
            }
            "L" => {
                has_log = true;
                (log, "ldf")
            }
            _ => return Err(FILES.into()),
        };
        let sep = if dir.starts_with('/') { '/' } else { '\\' };
        if !dir.ends_with(sep) || dir.is_empty() || name.is_empty() {
            return Err(FILES.into());
        }
        let dest = format!("{dir}radverk_{id}_{i}.{ext}");
        if dest.encode_utf16().count() > 259 {
            return Err(FILES.into());
        }
        moves.push(format!("MOVE {} TO {}", literal(name), literal(&dest)));
    }
    if !has_data || !has_log {
        return Err(FILES.into());
    }
    Ok(moves.join(", "))
}

// Long operations use the driver's ATTENTION mechanism on a dedicated connection.
async fn execute(db: &mut Client, sql: String, stop: &CancellationToken) -> Result<()> {
    if stop.is_cancelled() {
        return Err(CANCEL);
    }
    let mut handle = CancelHandle::new();
    handle.set_cancel_timeout_secs(5);
    let operation = async {
        let client = db.inner_mut();
        let mut state = client
            .execute(sql, ExecuteOptions::new().cancel(&handle))
            .await
            .map_err(failure)?;
        loop {
            match state {
                StatementResult::End => return Ok(()),
                StatementResult::NoRows { .. } => {
                    state = client.advance().await.map_err(failure)?
                }
                StatementResult::Rows => return Err(UNKNOWN.into()),
            }
        }
    };
    tokio::pin!(operation);
    tokio::select! {
        result = &mut operation => result,
        _ = stop.cancelled() => {
            handle.cancel();
            tokio::time::timeout(Duration::from_secs(6),operation).await.unwrap_or(Err(UNKNOWN.into()))
        }
    }
}

fn failure(error: Error) -> crate::storage::Error {
    match error {
        Error::SqlServerError { diagnostics } => match diagnostics.errors.first().map(|e| e.number)
        {
            Some(51031) => "Database changed or access lost. Refresh the list.",
            Some(51032) => "File exists or folder unavailable. Choose a new server path.",
            Some(51033 | 1801) => EXISTS,
            Some(262 | 229 | 916 | 3110 | 3201) => {
                "Check backup permissions and SQL Server's access to the path."
            }
            _ => "SQL Server rejected the operation. Check for partial files or a database.",
        }
        .into(),
        Error::OperationCancelledError(_) => CANCEL,
        _ => UNKNOWN.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_paths_are_absolute_and_quoted_as_unicode_strings() {
        assert_eq!(
            disk("/mnt/db/O'Brien Malmö.BAK").unwrap(),
            "N'/mnt/db/O''Brien Malmö.BAK'"
        );
        assert!(disk(r"C:\SQL Server\demo.bak").is_ok());
        for path in [
            "",
            "~/test.bak",
            "relative.bak",
            "../a.bak",
            "/a/../b.bak",
            "https://example.invalid/d.bak",
            "//host/a.bak",
            r"\\host\a.bak",
            r"C:folder\a.bak",
            r"C:\db\test:stream.bak",
            "/a.bacpac",
            "/a\nb.bak",
        ] {
            assert_eq!(disk(path), Err(PATH.into()), "{path}");
        }
        assert!(RestoreRequest::new(" ", "/mnt/test.bak").is_err());
    }

    #[test]
    fn suggested_restore_name_keeps_the_suffix_inside_the_identifier_limit() {
        let s = suggested_name(&"🦀".repeat(64), "_restored_2");
        assert!(s.ends_with("_restored_2") && validate_name(&s).is_ok());
    }
    #[test]
    fn backup_uses_the_selected_identity_and_never_requests_reinitialization() {
        let mut db = Database {
            name: "O'Brien]".into(),
            accessible: true,
            change_key: Some("F".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        };
        let plan = Backup::new(&db, "/mnt/db.bak").unwrap();
        assert!(plan.guard.contains("O''Brien]"));
        assert!(
            plan.statement()
                .starts_with("BACKUP DATABASE [O'Brien]]] TO DISK = N'/mnt/db.bak'")
        );
        assert!(
            plan.statement()
                .contains("COPY_ONLY, CHECKSUM, NOINIT, NOFORMAT")
        );
        db.change_key = None;
        assert!(Backup::new(&db, "/mnt/db.bak").is_err());
    }

    #[test]
    fn new_data_and_log_paths_are_unique_and_independent_of_logical_names() {
        let files = [("d'b", "D"), ("../other", "D"), ("log", "L"), ("log2", "L")];
        let sql = moves(&files, "/data/", "/log/").unwrap();
        assert_ne!(sql, moves(&files, "/data/", "/log/").unwrap());
        assert!(sql.starts_with("MOVE N'd''b' TO N'/data/radverk_"));
        assert_eq!(sql.matches("TO N'/log/radverk_").count(), 2);
        for suffix in ["_0.mdf", "_1.ndf", "_2.ldf", "_3.ldf"] {
            assert!(sql.contains(suffix));
        }
        assert!(moves(&files[..2], "/data/", "/log/").is_err());
        assert!(moves(&[("store", "S")], "/data/", "/log/").is_err());
    }
}
