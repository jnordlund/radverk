//! Database administration is isolated from editor sessions and their transactions.
pub mod backup;
pub mod compare;
mod diagnose;
pub mod progress;
pub mod publish;
use super::{CHANGE_KEY, Database, Login, quote, server_host, with_connection};
use crate::diagnostics::Diagnostics;
use crate::storage::IoContext;
use crate::storage::{Profile, Result};
use progress::Progress;
use serde::Serialize;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

pub struct PackageProgress {
    pub progress: Progress,
    pub diagnostics: Diagnostics,
}

impl From<Progress> for PackageProgress {
    fn from(progress: Progress) -> Self {
        Self {
            progress,
            diagnostics: Diagnostics::default(),
        }
    }
}

const EXISTS: &str = "Database already exists. Choose a new name.";
const DENIED: &str = "CREATE DATABASE permission denied.";
const UNKNOWN: &str = "Outcome unknown. Check the server before retrying.";
const CANCELLED: &str = "Import cancelled. Check for a partially created database.";
const EXPORT_CANCELLED: &str = "Export cancelled. No BACPAC saved.";
const FILE_EXISTS: crate::storage::Error = crate::storage::Error::Io {
    operation: "Cannot save package.",
    kind: std::io::ErrorKind::AlreadyExists,
};
const HELPER: &str = "Cannot start the BACPAC helper. Reinstall Radverk or see README.";

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.trim() != name
        || name.encode_utf16().count() > 128
        || name.chars().any(char::is_control)
    {
        return Err("Use 1–128 characters without surrounding whitespace.".into());
    }
    Ok(())
}

pub fn create_sql(name: &str) -> Result<String> {
    validate_name(name)?;
    Ok(format!("CREATE DATABASE {};", quote(name)))
}

pub const BUSY: crate::storage::Error = crate::storage::Error::DatabaseBusy;
const CHECK_ACCESS: &str = "Drop failed. Check the database access mode before retrying.";

#[derive(Default, Clone, Copy)]
pub struct DeleteOptions {
    pub disconnect: bool,
    pub history: bool,
}

pub enum ChangeOutcome {
    Complete,
    HistoryUnconfirmed,
}

pub struct Change {
    statement: String,
    guard: String,
    forced_batch: Option<String>,
    history: Option<String>,
}

impl Change {
    pub fn rename(db: &Database, new_name: &str) -> Result<Self> {
        validate_name(new_name)?;
        if new_name == db.name {
            return Err("Choose a different database name.".into());
        }
        Self::new(
            db,
            format!(
                "ALTER DATABASE {} MODIFY NAME = {};",
                quote(&db.name),
                quote(new_name)
            ),
        )
    }

    pub fn delete(db: &Database, confirmation: &str, options: DeleteOptions) -> Result<Self> {
        if confirmation != db.name {
            return Err("Database name changed. Start again.".into());
        }
        let quoted = quote(&db.name);
        let mut change = Self::new(db, format!("DROP DATABASE {quoted};"))?;
        let name = db.name.replace('\'', "''");
        if options.disconnect {
            let alter = format!("ALTER DATABASE {quoted} SET SINGLE_USER WITH ROLLBACK IMMEDIATE;");
            let drop = &change.statement;
            // Keep ALTER and DROP together on master. Only undo a mode change
            // made by this attempt and only on the original database.
            change.forced_batch = Some(format!(
                "SET LOCK_TIMEOUT 5000;
DECLARE @previous tinyint, @changed bit=0, @id int, @created datetime, @broker uniqueidentifier;
SELECT @previous=user_access, @id=database_id, @created=create_date, @broker=service_broker_guid
FROM sys.databases WHERE name=N'{name}' AND {CHANGE_KEY}=N'{key}';
IF @id IS NULL THROW 51031, 'Database changed', 1;
BEGIN TRY
    {alter}
    SET @changed=1;
    IF NOT EXISTS (SELECT 1 FROM sys.databases WHERE database_id=@id AND create_date=@created
        AND service_broker_guid=@broker AND name=N'{name}' AND user_access=1)
        THROW 51031, 'Database changed', 1;
    {drop}
END TRY
BEGIN CATCH
    IF @changed=1 AND @previous<>1
    BEGIN
        BEGIN TRY
            IF NOT EXISTS (SELECT 1 FROM sys.databases WHERE database_id=@id AND create_date=@created
                AND service_broker_guid=@broker AND name=N'{name}' AND user_access=1)
                THROW 51034, 'Check database access', 1;
            IF @previous=2 ALTER DATABASE {quoted} SET RESTRICTED_USER;
            ELSE ALTER DATABASE {quoted} SET MULTI_USER;
        END TRY
        BEGIN CATCH
            THROW 51034, 'Check database access', 1;
        END CATCH
    END;
    THROW;
END CATCH;", key=db.change_key.as_deref().unwrap()));
            change.statement = format!("{alter}\n{drop}");
        }
        if options.history {
            change.history = Some(format!(
                "DECLARE @name sysname=N'{name}', @rc int;
IF DB_ID(@name) IS NOT NULL THROW 51035, 'Name reused', 1;
EXEC @rc = msdb.dbo.sp_delete_database_backuphistory @database_name=@name;
IF @rc<>0 THROW 51036, 'History cleanup failed', 1;"
            ));
        }
        Ok(change)
    }

    fn new(db: &Database, statement: String) -> Result<Self> {
        Ok(Self {
            statement,
            guard: Self::guard(db)?,
            forced_batch: None,
            history: None,
        })
    }

    fn guard(db: &Database) -> Result<String> {
        let key = db
            .change_key
            .as_deref()
            .filter(|key| {
                db.accessible && key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or("This database cannot be renamed or deleted.")?;
        // Both the name and catalog identity must still match on this server.
        let name = db.name.replace('\'', "''");
        let guard = format!(
            "SET LOCK_TIMEOUT 5000;
IF NOT EXISTS (SELECT 1 FROM sys.databases WHERE name=N'{name}' AND {CHANGE_KEY}=N'{key}')
    THROW 51031, 'Database changed', 1;"
        );
        Ok(guard)
    }

    pub fn statement(&self) -> &str {
        &self.statement
    }

    pub fn history_statement(&self) -> Option<&str> {
        self.history.as_deref()
    }

    pub fn execute(
        self,
        profile: Profile,
        login: Login,
        progress: &Progress,
    ) -> Result<ChangeOutcome> {
        let sql = if let Some(batch) = self.forced_batch {
            progress::phase(progress, "Disconnecting sessions and dropping database…");
            batch
        } else {
            format!("{}\n{}", self.guard, self.statement)
        };
        execute(profile.clone(), login, sql, false)?;
        if let Some(history) = self.history {
            // DROP has been acknowledged. A later error must not suggest the
            // database still exists, or cause DROP to be retried.
            progress::phase(progress, "Deleting backup and restore history…");
            let mut msdb = profile;
            msdb.database = "msdb".into();
            let cleaned = super::read_using(&msdb, login, async |db| {
                db.simple_query(history)
                    .await
                    .map_err(|_| "History cleanup failed.")?;
                Ok(())
            });
            if cleaned.is_err() {
                return Ok(ChangeOutcome::HistoryUnconfirmed);
            }
        }
        Ok(ChangeOutcome::Complete)
    }
}

pub fn create(profile: Profile, login: Login, name: &str) -> Result<()> {
    execute(profile, login, create_sql(name)?, true)
}

fn execute(mut profile: Profile, login: Login, sql: String, creating: bool) -> Result<()> {
    profile.database = "master".into();
    with_connection(
        &profile,
        login,
        Duration::from_secs(90),
        UNKNOWN,
        async |db| match db.simple_query(sql).await {
            Ok(_) => Ok(()),
            Err(mssql_rs::Error::Tds(mssql_tds::error::Error::SqlServerError { diagnostics })) => {
                Err(match diagnostics.errors.first().map(|e| e.number) {
                    Some(3702 | 5030 | 5061 | 924 | 1222) => BUSY,
                    Some(1801) => EXISTS.into(),
                    Some(262) if creating => DENIED.into(),
                    Some(51031) => {
                        "Database changed or access lost. Review the refreshed list.".into()
                    }
                    Some(51034) => CHECK_ACCESS.into(),
                    Some(3701 | 5011 | 262 | 229) => {
                        "Database unavailable or permission denied.".into()
                    }
                    _ if creating => {
                        "SQL Server rejected CREATE DATABASE. Check the name and permissions."
                            .into()
                    }
                    _ => "SQL Server rejected the change. Check access and active sessions.".into(),
                })
            }
            Err(_) => Err(UNKNOWN.into()),
        },
    )
}

// SqlClient reopens the certificate for each connection, including those
// DacFx creates internally. Keep the snapshot until the child is reaped.
pub(crate) struct HelperProfile<'a> {
    profile: &'a Profile,
    certificate: Option<tempfile::NamedTempFile>,
}

impl<'a> HelperProfile<'a> {
    fn new(profile: &'a Profile) -> Result<Self> {
        profile.validate()?;
        let certificate = profile
            .server_certificate
            .as_ref()
            .map(|pin| pin.snapshot())
            .transpose()?;
        Ok(Self {
            profile,
            certificate,
        })
    }

    pub(crate) fn pair([a, b]: [&'a Profile; 2]) -> Result<[Self; 2]> {
        Ok([Self::new(a)?, Self::new(b)?])
    }
}

// Older helpers require a boolean Trust. A path in that same field makes
// them reject the entire request instead of silently ignoring a new field.
#[derive(Serialize)]
#[serde(untagged)]
enum Trust<'a> {
    Bypass(bool),
    Pin(&'a Path),
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Endpoint<'a> {
    host: &'a str,
    // Serialize null explicitly so older helpers with a required integer fail closed.
    port: Option<u16>,
    instance: Option<&'a str>,
    database: &'a str,
    user: &'a str,
    password: &'a str,
    trust: Trust<'a>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    diagnostics: bool,
}

impl<'a> Endpoint<'a> {
    fn new(prepared: &'a HelperProfile<'_>, database: &'a str, password: &'a str) -> Self {
        let p = prepared.profile;
        Self {
            host: server_host(p),
            port: p.port,
            instance: p.instance.as_deref(),
            database,
            user: &p.user,
            password,
            trust: match &prepared.certificate {
                Some(file) => Trust::Pin(file.path()),
                None => Trust::Bypass(p.trust_server_certificate),
            },
            diagnostics: false,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Request<'a> {
    path: Option<&'a Path>,
    export_path: Option<&'a Path>,
    extract_path: Option<&'a Path>,
    compare_path: Option<&'a Path>,
    script_path: Option<&'a Path>,
    publication: Option<publish::Publication<'a>>,
    #[serde(flatten)]
    endpoint: Endpoint<'a>,
}

pub fn import(
    profile: &Profile,
    name: &str,
    path: &Path,
    stop: CancellationToken,
    progress: impl Into<PackageProgress>,
) -> Result<()> {
    validate_name(name)?;
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("bacpac"))
        || !path
            .metadata()
            .io_context("Choose an existing .bacpac file.")?
            .is_file()
    {
        return Err("Choose an existing .bacpac file.".into());
    }
    run_helper(profile, name, Package::Import(path), stop, progress).map(|_| ())
}

pub fn export(
    profile: &Profile,
    name: &str,
    path: &Path,
    stop: CancellationToken,
    progress: impl Into<PackageProgress>,
) -> Result<()> {
    save_package(path, ".bacpac", &stop, |temp| {
        run_helper(profile, name, Package::Export(temp), stop.clone(), progress).map(|_| ())
    })
}

pub fn extract(
    profile: &Profile,
    name: &str,
    path: &Path,
    stop: CancellationToken,
    progress: impl Into<PackageProgress>,
) -> Result<()> {
    save_package(path, ".dacpac", &stop, |temp| {
        run_helper(
            profile,
            name,
            Package::Extract(temp),
            stop.clone(),
            progress,
        )
        .map(|_| ())
    })
}

pub fn compare(
    profile: &Profile,
    script: Option<&Path>,
    name: &str,
    path: &Path,
    stop: CancellationToken,
    progress: impl Into<PackageProgress>,
) -> Result<String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dacpac"))
        || !path
            .symlink_metadata()
            .io_context("Choose an existing .dacpac file.")?
            .is_file()
    {
        return Err("Choose an existing .dacpac file.".into());
    }
    let run = |output: Option<&Path>| {
        run_helper(
            profile,
            name,
            Package::Compare(path, output),
            stop.clone(),
            progress,
        )
        .and_then(|r| r.ok_or("Missing schema comparison report.".into()))
    };
    match script {
        Some(dest) => save_package(dest, ".sql", &stop, |temp| run(Some(temp))),
        None => run(None),
    }
}

// Only publish a finished package. A destination created while DacFx is
// running must survive, including a dangling symlink.
fn save_package<T>(
    path: &Path,
    suffix: &str,
    stop: &CancellationToken,
    write: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(&suffix[1..]))
    {
        return Err("Choose the requested package extension.".into());
    }
    match path.symlink_metadata() {
        Ok(_) => return Err(FILE_EXISTS),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(crate::storage::Error::io(
                "Cannot check export destination.",
                e,
            ));
        }
    }
    let parent = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut builder = tempfile::Builder::new();
    builder.prefix(".radverk-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir_in(parent)
        .io_context("Choose an existing, writable export folder.")?;
    let temp = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(dir.path())
        .io_context("Cannot create temporary package.")?;
    let cancelled = match suffix {
        ".dacpac" => "Export cancelled. No DACPAC saved.",
        ".sql" => "Comparison cancelled. No script saved.",
        _ => EXPORT_CANCELLED,
    };
    let result = write(temp.path());
    if stop.is_cancelled() {
        return Err(cancelled.into());
    }
    let result = result?;
    if temp
        .as_file()
        .metadata()
        .io_context("Cannot check package.")?
        .len()
        == 0
    {
        return Err("No output received. Update the DacFx helper.".into());
    }
    temp.as_file()
        .sync_all()
        .io_context("Cannot flush package to disk.")?;
    if stop.is_cancelled() {
        return Err(cancelled.into());
    }
    temp.persist_noclobber(path)
        .io_context("Cannot save package.")?;
    Ok(result)
}

enum Package<'a> {
    Import(&'a Path),
    Export(&'a Path),
    Extract(&'a Path),
    Compare(&'a Path, Option<&'a Path>),
    Publish(publish::Publication<'a>),
}

fn run_helper(
    profile: &Profile,
    name: &str,
    package: Package<'_>,
    stop: CancellationToken,
    progress: impl Into<PackageProgress>,
) -> Result<Option<String>> {
    let PackageProgress {
        progress,
        diagnostics,
    } = progress.into();
    let compare = matches!(package, Package::Compare(..));
    let prepared = HelperProfile::new(profile)?;
    let missing = || {
        diagnostics.record(
            "DacFx",
            "Start helper",
            "Helper unavailable",
            "Install the matching Radverk DacFx helper and runtime.",
        );
        HELPER
    };
    let executable = crate::helper::Helper::Bacpac
        .executable()
        .ok_or_else(missing)?;
    let password = profile.password()?;
    let publishing = matches!(&package, Package::Publish(req) if req.approval.is_some());
    let deployment = matches!(package, Package::Publish(_));
    let dacpac = deployment || compare || matches!(package, Package::Extract(_));
    // Both legacy paths are null for schema-only operations. An old helper
    // must reject the request before it can connect or create a database.
    let mut request = Request {
        path: None,
        export_path: None,
        extract_path: None,
        compare_path: None,
        script_path: None,
        publication: None,
        endpoint: Endpoint::new(&prepared, name, &password),
    };
    request.endpoint.diagnostics = diagnostics.enabled();
    match package {
        Package::Publish(req) => request.publication = Some(req),
        Package::Import(file) => request.path = Some(file),
        Package::Export(file) => request.export_path = Some(file),
        Package::Extract(file) => request.extract_path = Some(file),
        Package::Compare(file, script) => {
            request.compare_path = Some(file);
            request.script_path = script;
        }
    }
    let mut bytes = Zeroizing::new(Vec::new());
    serde_json::to_writer(&mut *bytes, &request).map_err(|_| "Invalid package path.")?;
    bytes.push(b'\n');
    drop(password);
    if stop.is_cancelled() {
        return Err(if dacpac {
            "Schema operation cancelled.".into()
        } else {
            CANCELLED.into()
        });
    }
    let mut child = Command::new(executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| missing())?;
    let mut input = child.stdin.take();
    let output = child.stdout.take().unwrap();
    if input.as_mut().unwrap().write_all(&bytes).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(HELPER.into());
    }
    drop(bytes);
    // Only relay known messages. Never surface provider diagnostics or raw stdout.
    let details = diagnostics.clone();
    let reader = std::thread::spawn(move || {
        let mut changes = Vec::new();
        let mut report = None;
        for line in BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            let phase = match line.trim_start_matches('\u{feff}') {
                line if line.starts_with("diagnostic ") => {
                    diagnose::parse(&details, &line[11..]);
                    continue;
                }
                "exporting" => "Exporting schema and data…",
                "checking" => "Checking BACPAC…",
                "loading" => "Reading BACPAC…",
                "target" => "Checking database name…",
                "creating" => "Creating database…",
                "importing" => "Importing schema and data…",
                "extracting" => "Extracting schema…",
                "deployreport" => "Checking deployment report…",
                "publishing" => "Publishing DACPAC…",
                line if deployment && line.starts_with("deployment ") => {
                    report = Some(line[11..].to_owned());
                    continue;
                }
                "comparing" => "Comparing schemas…",
                "checkschema" => "Checking DACPAC…",
                "report" => "Collecting schema differences…",
                "script" => "Generating SQL script…",
                "complete" => return Some(report),
                line if line.starts_with("activity ") => {
                    if let Some(event) = progress::parse(&line[9..]) {
                        let _ = progress.send(event);
                    }
                    continue;
                }
                line if compare && line.starts_with("difference ") => {
                    if changes.len() >= 500 || line.len() > 32768 {
                        return None;
                    }
                    let [action, kind, name] =
                        serde_json::from_str::<[String; 3]>(&line[11..]).ok()?;
                    changes
                        .push(format!("{action:8} {kind}  {name}").replace(char::is_control, " "));
                    continue;
                }
                line if compare && line.starts_with("differences ") => {
                    let count = line[12..].parse::<usize>().ok()?;
                    if changes.len() != count.min(500) {
                        return None;
                    }
                    report = Some(if count == 0 {
                        "No schema differences found.".into()
                    } else {
                        let limit = if count > changes.len() {
                            " · First 500 shown"
                        } else {
                            ""
                        };
                        format!("Differences: {count}{limit}\n{}", changes.join("\n"))
                    });
                    continue;
                }
                _ => continue,
            };
            progress::phase(&progress, phase);
        }
        None
    });
    let mut cancelled = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if stop.is_cancelled() {
            // EOF requests cooperative cancellation. Bound the wait even during package loading.
            input.take();
            if cancelled.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(10) {
                break None;
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let complete = reader.join().ok().flatten();
    if !stop.is_cancelled()
        && let Some(code) = status.and_then(|s| s.code())
    {
        diagnose::exit(&diagnostics, code);
    }
    if status.is_some_and(|s| s.code() == Some(10)) && prepared.certificate.is_some() {
        return Err(
            "Check the package and update the DacFx helper for certificate pinning.".into(),
        );
    }
    if deployment {
        return match status.and_then(|s| s.code()) {
            Some(0) if complete.is_some() && (publishing || !stop.is_cancelled()) => {
                Ok(complete.flatten())
            }
            _ if stop.is_cancelled() && publishing => {
                Err("Publish cancelled. Changes may have been applied. Check the target.".into())
            }
            _ if stop.is_cancelled() => Err("Review cancelled. No changes applied.".into()),
            Some(10) => Err("Update the DacFx helper for DACPAC publishing.".into()),
            Some(30) => Err("Cannot read DACPAC. Choose a valid package up to 128 MiB.".into()),
            Some(31) => Err("Packages with scripts or table data are blocked.".into()),
            Some(32) => {
                Err("Cannot open target. Check database, login, TLS and permissions.".into())
            }
            Some(33) => {
                Err("Package or target changed. Check the database and review again.".into())
            }
            Some(34) => {
                Err("Cannot generate deployment report. Check package and permissions.".into())
            }
            Some(35) => Err("Deployment report too large. No changes applied.".into()),
            _ if publishing => {
                Err("Publish failed. Changes may have been applied. Check the target.".into())
            }
            _ => Err("Review failed. No changes applied. Check the DacFx helper.".into()),
        };
    }
    if dacpac && stop.is_cancelled() {
        return Err("Schema operation cancelled.".into());
    }
    match status.and_then(|s| s.code()) {
        Some(0) if complete.is_some() => Ok(complete.flatten()),
        Some(10) if dacpac => Err("Update the DacFx helper for DACPAC support. See README.".into()),
        Some(19) => Err("Extraction failed. Check access and schema. No DACPAC saved.".into()),
        Some(21) => Err("Cannot create a single script. Compare without saving SQL.".into()),
        Some(20) => Err("Comparison failed. Check the package, connection and permissions.".into()),
        Some(14) => Err(CANCELLED.into()),
        None if stop.is_cancelled() => Err(UNKNOWN.into()),
        Some(10) if matches!(package, Package::Export(_)) => {
            Err("Update the BACPAC helper for export. See README.".into())
        }
        Some(10) => Err("Cannot read BACPAC. Check the file and format.".into()),
        Some(11) => Err("Connection failed. Check host, TLS and login.".into()),
        Some(12) => Err("Cannot verify the target. Check the server before retrying.".into()),
        Some(13) => Err("Import failed. Check permissions and look for a partial database.".into()),
        Some(15) => Err(EXISTS.into()),
        Some(16) => Err(DENIED.into()),
        Some(17) => {
            Err("Export failed. Check login, TLS, permissions, schema and disk space.".into())
        }
        Some(18) => Err("Cannot reopen the exported BACPAC. No file saved.".into()),
        _ => Err("BACPAC helper stopped. Check .NET 10 and the target database.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Environment;

    #[test]
    fn dacfx_checks_the_pin_before_opening_a_helper_or_requesting_passwords() {
        let (plain, _) = Profile::import(
            "lab".into(),
            Environment::Dev,
            String::new(),
            "Server=sql.example.test;Database=Lab;UID=reader;Pwd=synthetic",
        )
        .unwrap();
        let mut pinned = plain.clone();
        let path = std::path::absolute("tests/fixtures/server.pem").unwrap();
        let pin = crate::storage::ServerCertificate::from_file(path.to_str().unwrap()).unwrap();
        pinned.server_certificate = Some(pin);
        let prepared = HelperProfile::new(&pinned).unwrap();
        let wire = serde_json::to_value(Endpoint::new(&prepared, "Lab", "synthetic")).unwrap();
        let snapshot = Path::new(wire["Trust"].as_str().unwrap());
        assert_ne!(snapshot, path);
        let der = x509_parser::pem::parse_x509_pem(&std::fs::read(path).unwrap())
            .unwrap()
            .1
            .contents;
        assert_eq!(std::fs::read(snapshot).unwrap(), der);
        drop(prepared);
        assert!(!snapshot.exists());
        pinned.trust_server_certificate = true;
        assert!(HelperProfile::new(&pinned).is_err());
        pinned.trust_server_certificate = false;
        pinned.server_certificate.as_mut().unwrap().sha256 = "1".repeat(64);
        let stop = CancellationToken::new();
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let err = run_helper(
            &pinned,
            "Lab",
            Package::Compare(Path::new("example.dacpac"), None),
            stop.clone(),
            tx,
        )
        .unwrap_err();
        assert!(err.to_string().contains("changed"));
        for package in [
            Package::Import(Path::new("sample.bacpac")),
            Package::Export(Path::new("sample.bacpac")),
            Package::Extract(Path::new("sample.dacpac")),
        ] {
            let (tx, _) = std::sync::mpsc::sync_channel(1);
            assert_eq!(
                run_helper(&pinned, "Lab", package, stop.clone(), tx),
                Err(err)
            );
        }
        for pair in [[&plain, &pinned], [&pinned, &plain]] {
            assert!(matches!(HelperProfile::pair(pair), Err(e) if e == err));
        }
    }

    #[test]
    fn export_publishes_only_complete_files_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Malmö sample.BACPAC");
        let stop = CancellationToken::new();
        let write = |file: &Path| {
            std::fs::write(file, b"fixture").unwrap();
            Ok(())
        };
        assert_eq!(
            save_package(&path, ".bacpac", &stop, |file| {
                write(file)?;
                Err::<(), _>("provider failed".into())
            }),
            Err("provider failed".into())
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        assert_eq!(
            save_package(&path, ".bacpac", &stop, |file| {
                write(file)?;
                stop.cancel();
                Ok(())
            }),
            Err(EXPORT_CANCELLED.into())
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        let stop = CancellationToken::new();
        assert_eq!(
            save_package(&path, ".bacpac", &stop, |file| {
                std::fs::write(&path, b"original").unwrap();
                write(file)
            }),
            Err(FILE_EXISTS)
        );
        assert_eq!(
            save_package(&path, ".bacpac", &stop, |_| -> Result<()> { panic!() }),
            Err(FILE_EXISTS)
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        let new = dir.path().join("new.bacpac");
        save_package(&new, ".bacpac", &stop, write).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"fixture");
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    }

    #[test]
    fn database_names_are_single_quoted_identifiers() {
        assert_eq!(
            create_sql("db]; SELECT 1;--").unwrap(),
            "CREATE DATABASE [db]]; SELECT 1;--];"
        );
        for bad in ["", " x", "x ", "x\ny", &"a".repeat(129), &"🦀".repeat(65)] {
            assert!(create_sql(bad).is_err());
        }
        assert!(create_sql(&"å".repeat(128)).is_ok());
    }
}

#[cfg(test)]
mod change_tests {
    use super::*;

    #[test]
    fn drop_options_are_independent_and_bound_to_an_exact_target() {
        let db = Database {
            name: "O'Brien]".into(),
            accessible: true,
            change_key: Some("b".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        };
        for disconnect in [false, true] {
            for history in [false, true] {
                let options = DeleteOptions {
                    disconnect,
                    history,
                };
                assert!(Change::delete(&db, "wrong", options).is_err());
                let plan = Change::delete(&db, &db.name, options).unwrap();
                assert_eq!(plan.statement().contains("SINGLE_USER"), disconnect);
                assert_eq!(plan.history_statement().is_some(), history);
                if let Some(batch) = plan.forced_batch {
                    assert!(batch.contains("WHERE name=N'O''Brien]'"));
                    assert!(batch.find("THROW 51031") < batch.find("SET SINGLE_USER"));
                    assert!(batch.contains(
                        "ALTER DATABASE [O'Brien]]] SET SINGLE_USER WITH ROLLBACK IMMEDIATE;"
                    ));
                    assert!(batch.contains("DROP DATABASE [O'Brien]]];"));
                    assert!(
                        batch.contains("SET MULTI_USER") && batch.contains("SET RESTRICTED_USER")
                    );
                    assert!(!batch.contains("backuphistory"));
                }
                if let Some(history) = plan.history {
                    assert!(history.contains("sysname=N'O''Brien]'"));
                    assert!(history.contains("sp_delete_database_backuphistory"));
                    assert!(history.contains("DB_ID(@name) IS NOT NULL"));
                    assert!(!history.contains("SINGLE_USER"));
                }
            }
        }
        let protected = Database {
            change_key: None,
            ..db
        };
        assert!(
            Change::delete(
                &protected,
                &protected.name,
                DeleteOptions {
                    disconnect: true,
                    history: true
                }
            )
            .is_err()
        );
    }

    #[test]
    fn database_change_checks_names_and_quotes_the_guard_and_ddl_separately() {
        let mut db = Database {
            name: "O'Brien]".into(),
            accessible: true,
            change_key: Some("A".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        };
        let change = Change::rename(&db, "new]; DROP DATABASE [other").unwrap();
        assert!(change.guard.contains("name=N'O''Brien]'"));
        assert_eq!(
            change.statement(),
            "ALTER DATABASE [O'Brien]]] MODIFY NAME = [new]]; DROP DATABASE [other];"
        );
        assert!(Change::rename(&db, &db.name).is_err());
        assert!(Change::delete(&db, "o'brien]", DeleteOptions::default()).is_err());
        assert_eq!(
            Change::delete(&db, &db.name, DeleteOptions::default())
                .unwrap()
                .statement(),
            "DROP DATABASE [O'Brien]]];"
        );
        db.change_key = None;
        assert!(Change::delete(&db, &db.name, DeleteOptions::default()).is_err());
        assert!(Change::rename(&db, "new").is_err());
    }
}
