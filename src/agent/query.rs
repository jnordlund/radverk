//! A single, disposable SQL Server session for an authorized read or SHOWPLAN.
use super::{Error, Output, Result};
use crate::{
    db::{
        self,
        execution::{self, Mode, Transaction},
    },
    grid::{Column, Value},
    storage::Profile,
};
use mssql_rs::{ColumnValues, TdsClient, row::RowSchema};
use mssql_tds::{
    connection::tds_client::{ExecuteOptions, ResultSet, StatementResult},
    core::CancelHandle,
    error::{Error as TdsError, SqlErrorInfo},
};
use serde_json::{Value as Json, json};
use std::{io, path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};
use tokio_util::sync::CancellationToken;

pub struct Limits {
    pub rows: usize,
    pub bytes: usize,
    pub timeout: Duration,
    pub summary: bool,
}

const INVALID: Error = Error::new("invalid_input", "Supply a complete SELECT batch.");
const FORBIDDEN: Error = Error::new(
    "forbidden",
    "Only a single batch of SELECT statements is allowed.",
);
const TIMEOUT: Error = Error::new("timeout", "SQL time limit reached.");
const CANCELLED: Error = Error::new("cancelled", "SQL request cancelled.");
const DISCONNECTED: Error = Error::new("disconnected", "SQL connection failed or was lost.");
const AUTH: Error = Error::new("authentication", "SQL authentication failed.");
const SERVER: Error = Error::new("server_error", "SQL request failed.");

#[rustfmt::skip]
const BLOCKED: &[&str] = &[
    "GO", "INTO", "INSERT", "UPDATE", "DELETE", "MERGE", "TRUNCATE", "CREATE", "DROP", "ALTER",
    "GRANT", "DENY", "REVOKE", "EXEC", "EXECUTE", "SET", "SETUSER", "USE", "DBCC", "BACKUP",
    "RESTORE", "KILL", "OPENQUERY", "OPENROWSET", "OPENDATASOURCE", "BULK", "WAITFOR", "BEGIN",
    "COMMIT", "ROLLBACK", "DECLARE", "OPEN", "CLOSE", "SEND", "RECEIVE", "PRINT", "THROW",
    "RAISERROR", "CHECKPOINT", "RECONFIGURE", "SHUTDOWN", "UPDLOCK", "XLOCK", "TABLOCKX",
    "WRITETEXT", "UPDATETEXT", "READTEXT", "DISABLE", "ENABLE", "REVERT", "BREAK", "CONTINUE",
    "WHILE", "IF", "GOTO", "RETURN", "MOVE", "DEALLOCATE", "AI_GENERATE_EMBEDDINGS",
];

/// Conservative guard against mistakes. SQL permissions on the dedicated login
/// must enforce read-only, object and database access even for valid SELECTs.
fn validate(sql: &str) -> Result<()> {
    let mut start = true;
    let mut select = false;
    let mut next = false;
    let mut denied = false;
    let complete = execution::scan_sql(sql, |token| {
        let word = token.to_ascii_uppercase();
        if word == ";" {
            start = true;
            return;
        }
        // T-SQL doesn't require semicolons. Check inside statements too.
        denied |= (start && !matches!(word.as_str(), "SELECT" | "WITH"))
            || (next && word == "VALUE")
            || BLOCKED.contains(&word.as_str());
        start = false;
        select |= word == "SELECT";
        next = word == "NEXT";
    });
    if !complete || sql.contains('\0') {
        return Err(INVALID);
    }
    if denied {
        return Err(FORBIDDEN);
    }
    if !select {
        return Err(INVALID);
    }
    Ok(())
}

// The optional helper gets SQL on stdin only. A broken or outdated helper
// must not silently downgrade an installed parser to the keyword check.
async fn check_script(path: &Path, sql: &str) -> Result<()> {
    const FAILED: Error = Error::new(
        "config_error",
        "Cannot validate SQL. Check or update the SQL helper.",
    );
    let mut child = Command::new(path)
        .arg("agent-read")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| FAILED)?;
    let mut input = child.stdin.take().ok_or(FAILED)?;
    input.write_all(sql.as_bytes()).await.map_err(|_| FAILED)?;
    drop(input);
    match child.wait().await.map_err(|_| FAILED)?.code() {
        Some(0) => Ok(()),
        Some(3) => Err(INVALID),
        Some(4) => Err(FORBIDDEN),
        _ => Err(FAILED),
    }
}

// The editor guard runs on the SQL worker, on the final expanded batch.
// It does not grant agent access or fall back to a keyword check alone.
pub(crate) async fn check_editor(sql: &str) -> std::result::Result<(), &'static str> {
    const DENIED: &str = "Read-only editor. Only a single batch of SELECT statements is allowed.";
    const MISSING: &str = "Read-only editor. Install or update the Radverk SQL helper.";
    validate(sql).map_err(|_| DENIED)?;
    let path = crate::helper::Helper::Sql.executable().ok_or(MISSING)?;
    check_script(&path, sql).await.map_err(|e| {
        if e.code == "config_error" {
            MISSING
        } else {
            DENIED
        }
    })
}

// Only the caller's batch can receive authoring guidance. Never interpolate
// diagnostic text, even for conversion errors that quote an input value.
fn authoring_error(e: &SqlErrorInfo, lines: usize) -> Option<Error> {
    let message = match e.number {
        102 | 156 => "SQL syntax error. Check keywords, commas and parentheses.",
        105 => {
            "Unclosed string literal. Check closing quotes and escape embedded single quotes by doubling them."
        }
        195 => "Unrecognized built-in function. Check the function name and SQL Server version.",
        207 => "Invalid column name. Check column names and aliases.",
        208 => "Invalid object name. Check the database, schema and object name.",
        209 => "Ambiguous column name. Qualify the column with a table alias.",
        241 => "Date or time conversion failed. Check the input format and conversion style.",
        242 => "Date or time value out of range. Check the date order and the target type's range.",
        245 | 8114 => "Data type conversion failed. Check casts and implicit conversions.",
        4104 => "Unbound identifier. Check table aliases and their scope.",
        8115 => {
            "Arithmetic overflow. Check the numeric range, precision and scale of the expression and target type."
        }
        8120 => "Invalid aggregation. Group by the selected column or use an aggregate.",
        8134 => "Division by zero. Check the denominator.",
        _ => return None,
    };
    let batch_line = e
        .line_number
        .filter(|&line| line > 0 && line as usize <= lines)
        .filter(|_| e.proc_name.as_deref().unwrap_or_default().is_empty())
        .map(|line| line as u32);
    Some(Error {
        message,
        sql_number: Some(e.number),
        batch_line,
        ..SERVER
    })
}

fn failure(error: TdsError) -> Error {
    classify(error, None)
}

fn classify(error: TdsError, batch_lines: Option<usize>) -> Error {
    if let Some(message) = db::password::reason(&error) {
        return Error::new("authentication", message.message());
    }
    match error {
        TdsError::TimeoutError(_) => TIMEOUT,
        TdsError::OperationCancelledError(_) => CANCELLED,
        TdsError::Security(_) => AUTH,
        TdsError::SqlServerError { diagnostics } => {
            // Access failures take precedence over any earlier authoring error.
            for e in &diagnostics.errors {
                match e.number {
                    18452 | 18456 | 18470 => return AUTH,
                    229 | 230 | 262 | 297 | 300 | 916 | 4060 | 15151 | 15247 => {
                        return Error::new(
                            "permission_denied",
                            "SQL permission denied. Check SELECT and, for estimates, SHOWPLAN.",
                        );
                    }
                    _ => {}
                }
            }
            batch_lines
                .and_then(|lines| {
                    diagnostics
                        .errors
                        .iter()
                        .find_map(|e| authoring_error(e, lines))
                })
                .unwrap_or(SERVER)
        }
        TdsError::TypeConversionError(_)
        | TdsError::UnsupportedEncoding { .. }
        | TdsError::UnimplementedFeature { .. } => SERVER,
        _ => DISCONNECTED,
    }
}

pub fn run(
    profile: &Profile,
    database: Option<&str>,
    sql: String,
    estimate: bool,
    limits: Limits,
) -> Result<Output> {
    run_cancellable(profile, database, sql, estimate, limits, None)
}

/// MCP cancellation is scoped to one request. Only the standalone CLI installs
/// a process-wide Ctrl+C handler.
pub fn run_cancellable(
    profile: &Profile,
    database: Option<&str>,
    sql: String,
    estimate: bool,
    limits: Limits,
    cancellation: Option<CancellationToken>,
) -> Result<Output> {
    validate(&sql)?;
    let password = super::policy::authorize(profile, database, true)?;
    let cfg = db::config(profile, &password).map_err(|_| AUTH)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| SERVER)?;
    let mut handle = CancelHandle::new();
    handle.set_cancel_timeout_secs(1);
    let result = runtime.block_on(async {
        let deadline = tokio::time::Instant::now() + limits.timeout;
        let interrupt = async {
            match cancellation {
                Some(token) => {
                    token.cancelled().await;
                    CANCELLED
                }
                None => {
                    if tokio::signal::ctrl_c().await.is_ok() {
                        CANCELLED
                    } else {
                        SERVER
                    }
                }
            }
        };
        let stop = async {
            tokio::select! {
                reason = interrupt => reason,
                _ = tokio::time::sleep_until(deadline) => TIMEOUT,
            }
        };
        tokio::pin!(stop);
        // Parsing shares the deadline and must succeed before connecting.
        let prepare_read = async {
            if let Some(path) = crate::helper::Helper::Sql.executable() {
                check_script(&path, &sql).await?;
            }
            prepare(cfg, &profile.database, estimate, &handle).await
        };
        let db = tokio::select! {
            biased;
            error = &mut stop => return Err(error),
            result = prepare_read => result?,
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(TIMEOUT);
        }
        let work = read(db, sql, estimate, limits, &handle);
        tokio::pin!(work);
        let error = tokio::select! {
            biased;
            error = &mut stop => error,
            result = &mut work => return result,
        };
        // Give the driver a bounded chance to send ATTENTION. Discard this
        // connection regardless of whether the server acknowledges it.
        handle.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), work).await;
        Err(error)
    });
    runtime.shutdown_background();
    result
}

// Catch broad privileges, including inherited ones. Object-level grants and
// cross-database permissions still require a separately provisioned login.
// Any unknown permission (NULL) must fail this conjunction.
const PREFLIGHT: &str = "
SELECT CASE WHEN USER_NAME() <> N'dbo'
    AND IS_SRVROLEMEMBER('sysadmin') = 0
    AND IS_SRVROLEMEMBER('securityadmin') = 0
    AND HAS_PERMS_BY_NAME(NULL, NULL, 'CONTROL SERVER') = 0
    AND IS_ROLEMEMBER('db_owner') = 0
    AND IS_ROLEMEMBER('db_datawriter') = 0
    AND IS_ROLEMEMBER('db_ddladmin') = 0
    AND IS_ROLEMEMBER('db_securityadmin') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'CONTROL') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'ALTER') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'INSERT') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'UPDATE') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'DELETE') = 0
    AND HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'EXECUTE') = 0
    THEN 1 ELSE 0 END;";

async fn prepare(
    cfg: crate::db::Config,
    database: &str,
    estimate: bool,
    handle: &CancelHandle,
) -> Result<TdsClient> {
    let mut db = execution::connect_once(cfg, Some(handle))
        .await
        .map_err(failure)?;
    if db.database() != database {
        return Err(Error::new("forbidden", "Unexpected database after login."));
    }
    let status = db
        .execute(PREFLIGHT.into(), ExecuteOptions::new().cancel(handle))
        .await
        .map_err(failure)?;
    if !matches!(status, StatementResult::Rows)
        || !matches!(
            db.next_row().await.map_err(failure)?.as_deref(),
            Some([ColumnValues::Int(1)])
        )
        || db.next_row().await.map_err(failure)?.is_some()
        || !matches!(db.advance().await.map_err(failure)?, StatementResult::End)
        || db.has_open_batch()
    {
        return Err(Error::new(
            "forbidden",
            "Cannot confirm a restricted SQL identity.",
        ));
    }
    if estimate {
        execution::setup(&mut db, Mode::Estimate, handle)
            .await
            .map_err(failure)?;
    } else {
        execution::control_batch(&mut db, Transaction::Begin.sql(), handle)
            .await
            .map_err(failure)?;
        if !db.has_active_transaction() {
            return Err(SERVER);
        }
    }
    Ok(db)
}

async fn read(
    mut db: TdsClient,
    sql: String,
    estimate: bool,
    limits: Limits,
    handle: &CancelHandle,
) -> Result<Output> {
    // Early returns (including limits, errors and cancellation) drop the
    // unpooled session. Never drain an unbounded response just to roll back.
    let lines = sql.lines().count();
    let batch_failure = |error| classify(error, Some(lines));
    let mut results = Results::new(limits);
    let mut statement = db
        .execute(sql, ExecuteOptions::new().cancel(handle))
        .await
        .map_err(batch_failure)?;
    loop {
        if matches!(statement, StatementResult::End) {
            if db.has_open_batch() || db.is_connection_dead() {
                return Err(DISCONNECTED);
            }
            if results.sets.is_empty() {
                return Err(SERVER);
            }
            if !estimate {
                execution::control_batch(&mut db, Transaction::Rollback.sql(), handle)
                    .await
                    .map_err(failure)?;
                if db.has_active_transaction() {
                    return Err(SERVER);
                }
            }
            return Ok(results.finish(None));
        }
        if matches!(statement, StatementResult::Rows) {
            let columns = execution::columns(&db);
            if columns.is_empty() || (estimate && !db::plan::is_plan(&columns)) {
                return Err(SERVER);
            }
            if let Some(reason) = results.begin(columns) {
                return Ok(results.finish(Some(reason)));
            }
            let schema = RowSchema::from_metadata(db.get_metadata());
            loop {
                if results.rows == 0 {
                    // Detect one extra row without decoding its values.
                    if db.next_row_cursor().await.map_err(batch_failure)? {
                        return Ok(results.finish(Some("rows")));
                    }
                    break;
                }
                let Some(cells) = db.next_row().await.map_err(batch_failure)? else {
                    break;
                };
                if cells.len() != db.get_metadata().len() {
                    return Err(SERVER);
                }
                tokio::task::consume_budget().await;
                let row = mssql_rs::Row::from_schema(schema.clone(), cells);
                let cap = results.bytes.0;
                if let Some(reason) =
                    results.push((0..row.len()).map(|i| db::value(&row, i, cap)))?
                {
                    // A partial result ends this one-shot connection immediately.
                    return Ok(results.finish(Some(reason)));
                }
            }
        }
        statement = db.advance().await.map_err(batch_failure)?;
    }
}

// Measure compact JSON including escapes without allocating a serialized copy.
// Summary mode spends the same budget as a read that actually returns the rows.
struct Bytes(usize);

impl io::Write for Bytes {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(buf.len())
            .ok_or(io::ErrorKind::WriteZero)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Results {
    sets: Vec<Json>,
    rows: usize,
    bytes: Bytes,
    summary: bool,
}

impl Results {
    fn new(limits: Limits) -> Self {
        Self {
            sets: vec![],
            rows: limits.rows,
            bytes: Bytes(limits.bytes),
            summary: limits.summary,
        }
    }

    fn begin(&mut self, columns: Vec<Column>) -> Option<&'static str> {
        if self.sets.len() == execution::MAX_RESULTS {
            return Some("result_sets");
        }
        let columns = Json::Array(
            columns
                .into_iter()
                .map(|c| json!({"name":c.name,"type":c.kind}))
                .collect(),
        );
        if serde_json::to_writer(&mut self.bytes, &columns).is_err()
            || serde_json::to_writer(&mut self.bytes, &json!([])).is_err()
        {
            return Some("bytes");
        }
        let mut set = json!({"row_count":0});
        set["columns"] = columns;
        if !self.summary {
            set["rows"] = json!([]);
        }
        self.sets.push(set);
        None
    }

    fn push(
        &mut self,
        cells: impl Iterator<Item = crate::storage::Result<Value>>,
    ) -> Result<Option<&'static str>> {
        if self.rows == 0 {
            return Ok(Some("rows"));
        }
        let set = self.sets.last_mut().ok_or(SERVER)?;
        let count = set["row_count"].as_u64().ok_or(SERVER)?;
        let mut row = vec![];
        // The surrounding row array was charged in begin(). Each new row
        // adds brackets and, except for the first, a comma.
        let mut punctuation = 2 + usize::from(count > 0);
        for cell in cells {
            let cell = match cell {
                Ok(Value::Null) => Json::Null,
                Ok(Value::Text(s)) => Json::String(s),
                Ok(v) => Json::String(v.raw()),
                Err(db::LIMIT) => return Ok(Some("bytes")),
                Err(_) => return Err(Error::new("server_error", "Cannot encode this SQL type.")),
            };
            if self.bytes.0 < punctuation {
                return Ok(Some("bytes"));
            }
            self.bytes.0 -= punctuation;
            punctuation = 1;
            if serde_json::to_writer(&mut self.bytes, &cell).is_err() {
                return Ok(Some("bytes"));
            }
            if !self.summary {
                row.push(cell);
            }
        }
        if !self.summary {
            set["rows"]
                .as_array_mut()
                .ok_or(SERVER)?
                .push(Json::Array(row));
        }
        set["row_count"] = Json::from(count + 1);
        self.rows -= 1;
        Ok(None)
    }

    fn finish(self, reason: Option<&'static str>) -> Output {
        let partial = reason.is_some();
        let mut data = json!({
            "scope": if partial { "prefix" } else { "complete" },
            "truncated_by": reason,
        });
        data["result_sets"] = Json::Array(self.sets);
        Output { data, partial }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the current ScriptDom helper"]
    async fn scriptdom_requires_a_read_only_select_batch() {
        let path = crate::helper::Helper::Sql.executable().unwrap();
        check_script(
            &path,
            "WITH c AS (SELECT 1 n) SELECT n FROM c; SELECT N'EXEC', 0x, .5e1",
        )
        .await
        .unwrap();
        for sql in [
            "SELECT * FROM dbo.T WHERE REGEXP_LIKE(n, '^a');",
            "SELECT JSON_OBJECTAGG(n:v) FROM dbo.T;",
            "SELECT JSON_ARRAYAGG(n ORDER BY n) FROM dbo.T;",
        ] {
            validate(sql).unwrap();
            check_script(&path, sql).await.unwrap();
        }
        for (sql, code) in [
            (
                "SELECT AI_GENERATE_EMBEDDINGS(N'text' USE MODEL model1);",
                "forbidden",
            ),
            (
                "SELECT (SELECT AI_GENERATE_EMBEDDINGS(n USE MODEL [m])) FROM dbo.T;",
                "forbidden",
            ),
            ("SELECT FROM t", "invalid_input"),
            ("SELECT 1; EXEC p", "forbidden"),
            ("SELECT 1 INTO #t", "forbidden"),
            ("SELECT 1\nGO\nSELECT 2", "forbidden"),
            ("SELECT @x = 1", "forbidden"),
            ("SELECT NEXT VALUE FOR dbo.seq", "forbidden"),
            (
                "SELECT * FROM (DELETE FROM t OUTPUT deleted.id) AS d",
                "invalid_input",
            ),
        ] {
            assert_eq!(
                check_script(&path, sql).await.unwrap_err().code,
                code,
                "{sql}"
            );
        }
    }

    #[test]
    fn numeric_literals_do_not_hide_statement_keywords() {
        for sql in [
            "SELECT 0xINSERT dbo.t VALUES(1)",
            "SELECT 1e0EXEC('UPDATE dbo.t SET x = 1')",
            "SELECT 0xTRUNCATE TABLE dbo.t",
            "SELECT 0x1INSERT dbo.t VALUES(1)",
            "SELECT .5e1EXEC('UPDATE dbo.t SET x = 1')",
            "SELECT 1e0EXECUTE AS LOGIN = 'x'",
            "SELECT 1EXEC('SELECT 1')",
            "SELECT 1.2E-3eXeC('SELECT 1')",
        ] {
            assert_eq!(validate(sql).unwrap_err().code, "forbidden", "{sql}");
        }
        validate("SELECT 0x, 0xDeAd, 12.5E+2, .5e1, 1e0, col1e0EXEC FROM t").unwrap();
    }

    #[test]
    fn read_guard_observes_statement_and_quote_boundaries() {
        for sql in [
            "select 1; select 2",
            "/* outer /* nested */ */; WITH source AS (SELECT 1 n) SELECT n FROM source",
            "select N'GO;'' SET SHOWPLAN_ALL OFF', [a]];DROP], \"x\"\";EXEC\" -- DELETE",
            "select * from [åäö] order by x offset 1 rows fetch next 2 rows only",
        ] {
            validate(sql).unwrap();
        }
        for sql in [
            "delete from t",
            "select 1; drop table t",
            "select 1\r\ngO\r\nselect 2",
            "select 1\nGO",
            "select 1 --comment\rSET SHOWPLAN_ALL OFF",
            "select 1/* nested /* */ */exec('update t set x=1')",
            "select * into #t from t",
            "select next /* skip */ value for s",
            "with c as (select 1 n) update t set n = 1",
            "select * from openquery(server, 'x')",
            "select ai_generate_embeddings(N'text' use model [m])",
        ] {
            assert_eq!(validate(sql).unwrap_err().code, "forbidden", "{sql}");
        }
        for sql in ["", "-- SELECT 1", "SELECT '", "select /*", "select 1\0"] {
            assert_eq!(validate(sql).unwrap_err().code, "invalid_input");
        }
    }

    fn results(bytes: usize, summary: bool) -> Results {
        Results::new(Limits {
            rows: 2,
            bytes,
            timeout: Duration::from_secs(3),
            summary,
        })
    }

    fn columns() -> Vec<Column> {
        vec![
            Column::new("x", "NVarchar", 10),
            Column::new("x", "NVarchar", 10),
        ]
    }

    #[test]
    fn row_limit_spans_sets_and_preserves_ordinals_and_nulls() {
        for summary in [true, false] {
            let mut r = results(4096, summary);
            assert_eq!(r.begin(columns()), None);
            assert_eq!(
                r.push([Ok(Value::Text("NULL".into())), Ok(Value::Null)].into_iter())
                    .unwrap(),
                None
            );
            assert_eq!(r.begin(vec![Column::new("", "Int8", 10)]), None);
            assert_eq!(
                r.push([Ok(Value::Number(i64::MAX))].into_iter()).unwrap(),
                None
            );
            let reason = r
                .push(std::iter::once_with(|| {
                    panic!("must not convert omitted row")
                }))
                .unwrap();
            let out = r.finish(reason);
            assert!(out.partial);
            assert_eq!(out.data["scope"], "prefix");
            assert_eq!(out.data["truncated_by"], "rows");
            let sets = &out.data["result_sets"];
            assert_eq!(sets[0]["columns"][0], sets[0]["columns"][1]);
            assert_eq!(sets[1]["columns"][0]["name"], "");
            assert_eq!(sets[0]["row_count"], 1);
            assert_eq!(sets[1]["row_count"], 1);
            if summary {
                assert!(sets[0].get("rows").is_none());
                assert!(sets[1].get("rows").is_none());
            } else {
                assert_eq!(sets[0]["rows"], json!([["NULL", null]]));
                assert_eq!(sets[1]["rows"], json!([["9223372036854775807"]]));
            }
        }
    }

    #[test]
    fn escaped_bytes_include_metadata_and_only_whole_rows_are_retained() {
        let cols = json!([{"name":"x","type":"NVarchar"},{"name":"x","type":"NVarchar"}]);
        let text = "\n\0\"å";
        let size = cols.to_string().len() + json!([[text, null], [text, null]]).to_string().len();
        for summary in [true, false] {
            assert_eq!(results(1, summary).begin(columns()), Some("bytes"));
            for cap in [size, size - 1] {
                let mut r = results(cap, summary);
                assert_eq!(r.begin(columns()), None);
                let cells = || [Ok(Value::Text(text.into())), Ok(Value::Null)].into_iter();
                assert_eq!(r.push(cells()).unwrap(), None);
                let reason = r.push(cells()).unwrap();
                assert_eq!(reason, (cap < size).then_some("bytes"));
                let out = r.finish(reason);
                assert_eq!(out.partial, cap < size);
                let set = &out.data["result_sets"][0];
                assert_eq!(set["row_count"], if cap == size { 2 } else { 1 });
                if !summary {
                    assert_eq!(
                        set["rows"].as_array().unwrap().len(),
                        if cap == size { 2 } else { 1 }
                    );
                }
            }
        }
    }

    fn diagnostic(number: u32) -> SqlErrorInfo {
        SqlErrorInfo {
            number,
            message: "private literal or row value".into(),
            server_name: Some("private server".into()),
            line_number: Some(2),
            ..Default::default()
        }
    }

    #[test]
    fn authoring_errors_only_return_fixed_guidance_and_safe_numbers() {
        for (number, guidance) in [
            (102, "syntax"),
            (105, "Unclosed string literal"),
            (156, "syntax"),
            (195, "Unrecognized built-in function"),
            (207, "Invalid column"),
            (208, "Invalid object"),
            (209, "Ambiguous column"),
            (241, "Date or time conversion failed"),
            (242, "Date or time value out of range"),
            (245, "conversion"),
            (8114, "conversion"),
            (4104, "Unbound identifier"),
            (8115, "Arithmetic overflow"),
            (8120, "aggregation"),
            (8134, "Division by zero"),
        ] {
            let err = classify(TdsError::from_sql_errors(vec![diagnostic(number)]), Some(2));
            assert!(err.message.contains(guidance), "SQL {number}: {err:?}");
            let response = json!(err);
            assert!(!response.to_string().contains("private"));
            assert_eq!(
                response,
                json!({
                    "code":"server_error","message":err.message,"sql_number":number,"batch_line":2
                })
            );
        }
    }

    #[test]
    fn only_direct_in_range_lines_are_reported() {
        for (proc_name, line_number, expected) in [
            (Some("private procedure"), Some(1), None),
            (None, None, None),
            (None, Some(0), None),
            (None, Some(-1), None),
            (None, Some(3), None),
            (Some(""), Some(1), Some(1)),
        ] {
            let e = SqlErrorInfo {
                proc_name: proc_name.map(String::from),
                line_number,
                ..diagnostic(245)
            };
            let err = classify(TdsError::from_sql_errors(vec![e]), Some(2));
            let output = json!(err);
            assert_eq!(output["sql_number"], 245);
            assert_eq!(output.get("batch_line").cloned(), expected.map(Json::from));
            assert!(!output.to_string().contains("private"));
        }
    }

    #[test]
    fn setup_and_unknown_errors_stay_generic() {
        for err in [
            failure(TdsError::from_sql_errors(vec![diagnostic(207)])),
            classify(TdsError::from_sql_errors(vec![diagnostic(50000)]), Some(2)),
        ] {
            assert_eq!(
                json!(err),
                json!({"code":"server_error","message":"SQL request failed."})
            );
        }
    }

    #[test]
    fn server_diagnostics_never_reach_the_caller() {
        for (number, code) in [
            (229, "permission_denied"),
            (262, "permission_denied"),
            (18456, "authentication"),
            (18487, "authentication"),
            (18488, "authentication"),
        ] {
            let err = classify(
                TdsError::from_sql_errors(vec![diagnostic(207), diagnostic(number)]),
                Some(2),
            );
            assert_eq!(err.code, code);
            assert_eq!(
                json!(err),
                json!(failure(TdsError::from_sql_errors(vec![diagnostic(number)])))
            );
            assert!(!json!(err).to_string().contains("private"));
        }
        assert_eq!(
            failure(TdsError::ConnectionClosed("private".into())).code,
            "disconnected"
        );
        assert_eq!(
            failure(TdsError::OperationCancelledError("private".into())).code,
            "cancelled"
        );
        let timeout = mssql_tds::error::TimeoutErrorType::String("private".into());
        assert_eq!(failure(TdsError::TimeoutError(timeout)).code, "timeout");
    }
}

#[cfg(test)]
mod isolated;
