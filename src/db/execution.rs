//! A tab owns one worker. Each submission has a separate bounded reply channel.
use super::parameters::Parameter;
use super::{LoginWait, batches, config, value};
use crate::{
    grid::{Column, Row, Value},
    storage::{Profile, Result, Secret},
};
use mssql_rs::{TdsClient, row::RowSchema};
use mssql_tds::{
    connection::tds_client::{BatchErrorMode, ExecuteOptions, ResultSet, StatementResult},
    connection_provider::tds_connection_provider::TdsConnectionProvider,
    core::{CancelHandle, TdsResult},
    error::Error,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{sync::mpsc as std_channel, time::Duration};
use tokio::{sync::mpsc, time::timeout};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RowLimit {
    #[default]
    Standard,
    Large,
}

impl RowLimit {
    fn rows(self) -> usize {
        match self {
            Self::Standard => 10_000,
            Self::Large => 100_000,
        }
    }
}
const BYTE_LIMIT: usize = 64 * 1024 * 1024;
pub(crate) const MAX_RESULTS: usize = 128;
const CANCEL_SECS: u32 = 8;

pub(crate) fn scan_sql(sql: &str, mut token: impl FnMut(&str)) -> bool {
    let mut lexer = batches::Lexer::default();
    for line in sql.split_inclusive(['\r', '\n']) {
        lexer.scan(line, &mut token);
    }
    lexer.outside_token()
}

#[rustfmt::skip]
pub(crate) const NON_READ_KEYWORDS: &[&str] = &[
    "GO", "INTO", "INSERT", "UPDATE", "DELETE", "MERGE", "TRUNCATE", "CREATE", "DROP", "ALTER",
    "GRANT", "DENY", "REVOKE", "EXEC", "EXECUTE", "SET", "SETUSER", "USE", "DBCC", "BACKUP",
    "RESTORE", "KILL", "OPENQUERY", "OPENROWSET", "OPENDATASOURCE", "BULK", "WAITFOR", "BEGIN",
    "COMMIT", "ROLLBACK", "DECLARE", "OPEN", "CLOSE", "SEND", "RECEIVE", "PRINT", "THROW",
    "RAISERROR", "CHECKPOINT", "RECONFIGURE", "SHUTDOWN", "UPDLOCK", "XLOCK", "TABLOCKX",
    "WRITETEXT", "UPDATETEXT", "READTEXT", "DISABLE", "ENABLE", "REVERT", "BREAK", "CONTINUE",
    "WHILE", "IF", "GOTO", "RETURN", "MOVE", "DEALLOCATE", "AI_GENERATE_EMBEDDINGS",
];

// Abandoning a response can also stop later statements in the same batch.
// Require one outer SELECT and reject possible statement starts even when
// the author omitted semicolons. Uncertain scripts keep draining as before.
fn single_select(sql: &str) -> bool {
    let mut started = false;
    let mut outer_select = false;
    let mut ended = false;
    let mut depth = 0usize;
    let mut valid = !sql.contains('\0');
    let complete = scan_sql(sql, |token| {
        if !valid {
            return;
        }
        let word = token.to_ascii_uppercase();
        match word.as_str() {
            ";" if depth == 0 => ended = started,
            _ if ended => valid = false,
            "WITH" if !started => started = true,
            "SELECT" if depth == 0 => {
                valid = !outer_select;
                started = true;
                outer_select = true;
            }
            _ if !started => valid = false,
            "(" => depth += 1,
            ")" if depth > 0 => depth -= 1,
            ")" | ";" | "NEXT" | "SAVE" | "FETCH" | "DUMP" | "LOAD" => valid = false,
            other => valid = !NON_READ_KEYWORDS.contains(&other),
        }
    });
    complete && outer_select && valid && depth == 0
}

#[test]
fn only_unambiguous_single_reads_can_stop_at_the_limit() {
    for sql in [
        "SELECT * FROM dbo.t",
        ";WITH q AS (SELECT * FROM t) SELECT * FROM q;",
        "; select [update], 'DELETE; ' FROM #t /* INSERT */; -- GO",
        "SELECT x FROM (SELECT x FROM t WHERE y = 1) q ORDER BY x",
    ] {
        assert!(single_select(sql), "{sql}");
    }
    for sql in [
        "SELECT * FROM t; UPDATE t SET x=1",
        "SELECT * FROM t INSERT t VALUES (1)",
        "SELECT * FROM t\nGO\nDELETE FROM t",
        "SELECT 1 SELECT 2",
        "SELECT 1; SELECT 2",
        "SELECT * INTO #tmp FROM t",
        "WITH q AS (SELECT * FROM t) DELETE FROM q",
        "WITH q AS (SELECT * FROM t) SELECT * FROM q UPDATE t SET x=1",
        "SELECT NEXT VALUE FOR s FROM t",
        "SELECT * FROM t EXEC p",
        "SELECT 1 COMMIT",
        "SELECT 1 /*",
        "SELECT ('x'",
        "SELECT * FROM t WAITFOR DELAY '00:00:02'",
        "UPDATE t SET x=1 OUTPUT inserted.x",
    ] {
        assert!(!single_select(sql), "{sql}");
    }
}

// A three-part name can read another database without changing the session.
// Be conservative for automatic sharing, including dynamic or remote SQL.
// This is a context check, not a substitute for SQL Server permissions.
pub fn local_context(sql: &str) -> bool {
    let mut distance = 2;
    let mut local = true;
    let complete = scan_sql(sql, |token| {
        if token == "." {
            local &= distance >= 2;
            distance = 0;
        } else if token == "@" {
            // The keyword scanner can split a single unquoted identifier
            // into several tokens. Require brackets in ambiguous positions.
            local &= distance >= 2;
        } else {
            distance = (distance + 1).min(2);
            local &= ![
                "USE",
                "EXEC",
                "EXECUTE",
                "OPENQUERY",
                "OPENROWSET",
                "OPENDATASOURCE",
            ]
            .iter()
            .any(|word| token.eq_ignore_ascii_case(word));
        }
    });
    complete && local
}

#[derive(Default)]
pub struct WriteWarnings {
    pub unfiltered: bool,
    pub destructive: bool,
}

/// Conservative review hints only. The server still determines the affected rows.
pub fn write_warnings(sql: &str) -> WriteWarnings {
    let mut warnings = WriteWarnings::default();
    let mut depth = 0usize;
    let mut pending = None;
    let mut identifier_prefix = false;
    scan_sql(sql, |word| {
        // The shared lexer splits variable names such as @where.
        let prefixed = identifier_prefix;
        identifier_prefix = word == "@";
        if word == "(" {
            depth += 1;
        } else if word == ")" {
            if pending == Some(depth) {
                warnings.unfiltered = true;
                pending = None;
            }
            depth = depth.saturating_sub(1);
        } else if word.eq_ignore_ascii_case("DROP") || word.eq_ignore_ascii_case("TRUNCATE") {
            warnings.destructive = true;
        } else if word.eq_ignore_ascii_case("UPDATE") || word.eq_ignore_ascii_case("DELETE") {
            warnings.unfiltered |= pending.replace(depth).is_some();
        } else if pending == Some(depth) {
            // A nested WHERE cannot limit the outer write. A subsequent
            // SELECT can start a new statement even without a semicolon.
            if !prefixed && word.eq_ignore_ascii_case("WHERE") {
                pending = None;
            } else if word == ";"
                || word.eq_ignore_ascii_case("GO")
                || word.eq_ignore_ascii_case("SELECT")
            {
                warnings.unfiltered = true;
                pending = None;
            }
        }
    });
    warnings.unfiltered |= pending.is_some();
    warnings
}

pub fn broad_write(sql: &str) -> bool {
    let warnings = write_warnings(sql);
    warnings.unfiltered || warnings.destructive
}

pub enum Event {
    Columns(Vec<Column>),
    Rows(Vec<Row>),
    Partial,
    Finished(Report),
}
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Failed,
    Cancelled,
    TimedOut,
    Disconnected,
}
/// A run has one message stream and an ordered sequence of row sets (plans
/// included). A session's final database alone cannot identify any of them.
pub struct Origin {
    profile: Profile,
    pub database: String,
    pub sets: Vec<String>,
    pub mixed: bool,
    pub retained_bytes: usize,
}

impl std::fmt::Debug for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Origin")
            .field("sets", &self.sets.len())
            .field("mixed", &self.mixed)
            .finish_non_exhaustive()
    }
}

impl Origin {
    /// Profile captured by the executing session, independent of the current UI selection.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn new(profile: &Profile, database: &str) -> Self {
        Self {
            profile: profile.clone(),
            database: database.to_owned(),
            sets: Vec::new(),
            mixed: false,
            retained_bytes: 0,
        }
    }

    pub fn matches(&self, profile: &Profile, sets: usize) -> bool {
        !self.mixed
            && !self.database.is_empty()
            && self.profile == *profile
            && self.database == profile.database
            && self.sets.len() == sets
            && self.sets.iter().all(|db| *db == self.database)
    }
}

/// Byte ranges from individual driver events, independent of message text.
/// Unmarked text is informational, including PRINT output.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub range: std::ops::Range<usize>,
    pub warning: bool,
}

#[derive(Debug)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    /// Absent when a connection was never established.
    pub origin: Option<Box<Origin>>,
    pub outcome: Outcome,
    /// Login failed or was cancelled before this worker could send SQL.
    pub login_failed: bool,
    pub database: String,
    pub transaction: bool,
    pub messages: String,
    /// Byte offset in messages and one-based source line for each direct batch error.
    pub errors: Vec<(usize, usize)>,
    pub partial: bool,
}
impl Report {
    fn new(database: String) -> Self {
        Self {
            origin: None,
            outcome: Outcome::Complete,
            login_failed: false,
            database,
            transaction: false,
            messages: String::new(),
            errors: Vec::new(),
            diagnostics: Vec::new(),
            partial: false,
        }
    }
    fn diagnostic(&mut self, warning: bool, msg: impl AsRef<str>) {
        let start = self.messages.len();
        self.log(msg);
        if self.messages.len() > start {
            self.diagnostics.push(Diagnostic {
                range: start..self.messages.len(),
                warning,
            });
        }
    }

    fn info(&mut self, class: i32, msg: String) {
        if class > 0 {
            self.diagnostic(true, msg);
        } else {
            self.log(msg);
        }
    }

    fn log(&mut self, msg: impl AsRef<str>) {
        if self.messages.len() >= 65536 {
            return;
        }
        self.messages.extend(
            msg.as_ref()
                .chars()
                .take(8192)
                .map(|c| if c.is_control() && c != '\n' { ' ' } else { c }),
        );
        self.messages.push('\n');
        if self.messages.len() >= 65536 {
            self.messages.push_str("Further messages omitted.\n")
        }
    }
    fn disconnected(&mut self) {
        self.outcome = Outcome::Disconnected;
        self.errors.clear();
        let notice = "Session lost · Outcome unknown. Check changes and transactions before retrying in a new tab.\n";
        self.messages.insert_str(0, notice);
        for d in &mut self.diagnostics {
            d.range.start += notice.len();
            d.range.end += notice.len();
        }
        self.diagnostics.insert(
            0,
            Diagnostic {
                range: 0..notice.len(),
                warning: false,
            },
        );
    }
}

#[derive(Default)]
struct Progress {
    finished: std::sync::OnceLock<std::time::Instant>,
    batch: AtomicUsize,
    total: AtomicUsize,
    connecting: std::sync::atomic::AtomicBool,
}

pub struct Run {
    progress: Arc<Progress>,
    login: LoginWait,
    session: uuid::Uuid,
    pub events: mpsc::Receiver<Event>,
    stop: CancellationToken,
}
impl Run {
    /// Time on the worker, independent of when the UI drains the last rows.
    pub fn finished_at(&self) -> Option<std::time::Instant> {
        self.progress.finished.get().copied()
    }

    pub fn batch(&self) -> usize {
        self.progress.batch.load(Ordering::Relaxed)
    }
    pub fn total_batches(&self) -> usize {
        self.progress.total.load(Ordering::Relaxed)
    }
    pub fn connecting(&self) -> bool {
        self.progress.connecting.load(Ordering::Relaxed)
    }
    pub fn waiting_for_keychain(&self) -> bool {
        self.login.waiting_for_keychain()
    }

    pub fn credential_wait(&self) -> Option<Duration> {
        self.login.elapsed()
    }
    pub fn credential_failed(&self) -> bool {
        self.login.failed()
    }

    pub fn monitor(&self, profile: Profile, login: super::Login) -> super::live::Monitor {
        super::live::start(profile, login, self.session, self.stop.child_token())
    }

    pub fn cancel(&self) {
        self.stop.cancel()
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.cancel()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Run,
    Estimate,
    Profile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transaction {
    Begin,
    Commit,
    Rollback,
}

impl Transaction {
    // A TDS transaction flag cannot tell us the nesting level or whether
    // the transaction can commit. Check in the very batch being reviewed.
    pub fn sql(self) -> &'static str {
        match self {
            Self::Begin => {
                "IF @@TRANCOUNT = 0 AND (2 & @@OPTIONS) = 0
    BEGIN TRANSACTION;
ELSE
    RAISERROR('Check open or implicit transactions.', 16, 1);"
            }
            Self::Commit => {
                "IF @@TRANCOUNT = 1 AND XACT_STATE() = 1
    COMMIT TRANSACTION;
ELSE
    RAISERROR('Expected one committable transaction.', 16, 1);"
            }
            Self::Rollback => "ROLLBACK TRANSACTION;",
        }
    }
}

struct Request {
    progress: Arc<Progress>,
    params: Vec<Parameter>,
    login: LoginWait,
    limit: RowLimit,
    mode: Mode,
    sql: String,
    first_line: usize,
    deadline: Duration,
    tx: mpsc::Sender<Event>,
    stop: CancellationToken,
}

pub struct Session {
    principal: std::sync::Arc<std::sync::OnceLock<String>>,
    tx: std_channel::Sender<Request>,
    id: uuid::Uuid,
}

// Neither editor nor one-shot requests may be replayed on a new session.
pub(crate) async fn connect_once(
    cfg: crate::db::Config,
    handle: Option<&CancelHandle>,
) -> TdsResult<TdsClient> {
    let mut context = cfg.to_client_context();
    context.connect_retry_count = 0;
    TdsConnectionProvider::new()
        .create_client(context, &cfg.datasource_string(), handle)
        .await
}

impl Session {
    pub fn ticket_at_login(&self) -> Option<&str> {
        self.principal.get().map(String::as_str)
    }
    pub fn id(&self) -> uuid::Uuid {
        self.id
    }
    pub fn open(profile: Profile) -> Self {
        Self::with_config(profile, super::login)
    }
    pub fn with_login(
        profile: Profile,
        login: impl FnOnce(&Profile) -> Result<Secret> + Send + 'static,
    ) -> Self {
        Self::with_config(profile, move |p| config(p, &login(p)?))
    }
    pub fn with_config(
        profile: Profile,
        login: impl FnOnce(&Profile) -> Result<crate::db::Config> + Send + 'static,
    ) -> Self {
        let (tx, rx) = std_channel::channel::<Request>();
        let id = uuid::Uuid::new_v4();
        let principal = std::sync::Arc::new(std::sync::OnceLock::new());
        let observed = principal.clone();
        std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let mut login = Some(login);
            let mut client = None;
            for request in rx {
                let mut report = Report::new(profile.database.clone());
                if profile.editor.read_only && let Err(reason) = runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = request.stop.cancelled() => Err("Cancelled before checking SQL."),
                        result = timeout(request.deadline, crate::agent::query::check_editor(&request.sql)) =>
                            result.unwrap_or(Err("Read-only editor validation timed out.")),
                    }
                }) {
                    report.outcome = if request.stop.is_cancelled() { Outcome::Cancelled } else { Outcome::Failed };
                    report.diagnostic(false, reason);
                    report.log("No SQL sent.");
                    request.finish(report);
                    continue;
                }
                if let Some(get) = login.take() {
                    let identity = profile.kerberos.then(super::kerberos::ticket).flatten();
                    let config = request.login.resolve(&profile, get, &request.stop);
                    request.progress.connecting.store(true, Ordering::Relaxed);
                    let connected = config.and_then(|mut cfg| {
                        // The driver client ID differs from dm_exec_requests.connection_id.
                        // Mark the physical session without injecting SQL into user batches.
                        cfg.application_name(super::live::application(id));
                        runtime.block_on(async {
                            let connect = connect_once(cfg, None);
                            tokio::select! {
                                biased;
                                _ = request.stop.cancelled() => Err("Cancelled before sending SQL.".into()),
                                result = timeout(profile.editor.connect_timeout(), connect) =>
                                    result.map_err(|_| "Connection timed out.")?
                                        .map_err(|e| {
                                            if profile.uses_password() && let Some(message) = super::password::reason(&e) {
                                                return message;
                                            }
                                            super::kerberos::tds_error(profile.kerberos, &e, "Cannot connect. Check login, TLS and database.").into()
                                        }),
                            }
                        })
                    });
                    match connected {
                        Ok(db) if !db.database().eq_ignore_ascii_case(&profile.database) => {
                            report.login_failed = true;
                            report.outcome = Outcome::Failed;
                            report.diagnostic(false, "Unexpected database after login. No SQL sent. Check the profile and open a new tab.");
                            request.finish(report);
                            break;
                        }
                        Ok(db) => {
                            if let Some(ticket) = identity {
                                let _ = observed.set(ticket.principal);
                            }
                            client = Some(db)
                        }
                        Err(e) => {
                            report.login_failed = true;
                            report.outcome = if request.stop.is_cancelled() {
                                Outcome::Cancelled
                            } else if matches!(e, crate::storage::Error::Timeout(_)) {
                                Outcome::TimedOut
                            } else {
                                Outcome::Failed
                            };
                            report.diagnostic(false, e.to_string());
                            report.log("No SQL sent. Open a new tab to reconnect.");
                            request.finish(report);
                            break;
                        }
                    }
                }
                let db = client.as_mut().unwrap();
                let generation = db.database_change_count();
                let mut origin = Box::new(Origin::new(&profile, db.database()));
                // TDS tracks even a switch away and back within one batch.
                origin.mixed = !local_context(&request.sql);
                report.origin = Some(origin);
                runtime.block_on(execute(db, &request, &mut report));
                let origin = report.origin.as_mut().unwrap();
                origin.mixed |= db.database_change_count() != generation
                    || report.database != origin.database
                    || report.outcome == Outcome::Disconnected;
                // Stop observers before this connection can accept another submission.
                request.stop.cancel();
                let lost = report.outcome == Outcome::Disconnected;
                if !request.finish(report) || lost {
                    break;
                }
            }
        });
        Self { tx, id, principal }
    }

    pub fn submit(&self, sql: String, first_line: usize, deadline: Duration) -> Result<Run> {
        self.submit_with_limit(sql, first_line, deadline, RowLimit::Standard)
    }

    pub fn submit_with_limit(
        &self,
        sql: String,
        first_line: usize,
        deadline: Duration,
        limit: RowLimit,
    ) -> Result<Run> {
        self.enqueue(Mode::Run, sql, first_line, deadline, limit, vec![])
    }
    pub fn submit_bound(
        &self,
        sql: String,
        params: Vec<Parameter>,
        deadline: Duration,
    ) -> Result<Run> {
        self.enqueue(Mode::Run, sql, 1, deadline, RowLimit::Standard, params)
    }

    // Never share SHOWPLAN or STATISTICS settings with the editor connection.
    // The sender is dropped after this one request, even on cancellation.
    pub fn analyze(
        profile: Profile,
        login: super::Login,
        mode: Mode,
        sql: String,
        first_line: usize,
    ) -> Result<Run> {
        if mode == Mode::Run {
            return Err("Choose a diagnostic mode.".into());
        }
        let deadline = profile.editor.query_timeout();
        Self::with_config(profile, login).enqueue(
            mode,
            sql,
            first_line,
            deadline,
            RowLimit::Standard,
            vec![],
        )
    }

    fn enqueue(
        &self,
        mode: Mode,
        sql: String,
        first_line: usize,
        deadline: Duration,
        limit: RowLimit,
        params: Vec<Parameter>,
    ) -> Result<Run> {
        let progress = Arc::new(Progress::default());
        // Let a burst of small result sets finish between UI ticks. Rows
        // still share the per-run byte budget, independent of queue depth.
        let (tx, events) = mpsc::channel(2 * MAX_RESULTS);
        let stop = CancellationToken::new();
        let login = LoginWait::default();
        self.tx
            .send(Request {
                params,
                progress: progress.clone(),
                login: login.clone(),
                limit,
                mode,
                sql,
                first_line,
                deadline,
                tx,
                stop: stop.clone(),
            })
            .map_err(|_| "Session closed. Open a new tab.")?;
        Ok(Run {
            progress,
            login,
            session: self.id,
            events,
            stop,
        })
    }
}

impl Request {
    fn finish(&self, report: Report) -> bool {
        let _ = self.progress.finished.set(std::time::Instant::now());
        self.tx.blocking_send(Event::Finished(report)).is_ok()
    }

    async fn send(&self, event: Event) -> bool {
        tokio::select! {
            biased;
            _=self.stop.cancelled()=>false,
            sent=self.tx.send(event)=>sent.is_ok()
        }
    }
}

async fn execute(db: &mut TdsClient, request: &Request, report: &mut Report) {
    let mut handle = CancelHandle::new();
    handle.set_cancel_timeout_secs(CANCEL_SECS);
    let mut timed_out = false;
    let parts = batches::split(&request.sql, request.first_line);
    let read =
        request.mode == Mode::Run && matches!(parts.as_slice(), [(_, sql)] if single_select(sql));
    let result = {
        let run = script(
            db,
            request,
            &handle,
            report,
            parts,
            read && !db.has_active_transaction(),
        );
        tokio::pin!(run);
        tokio::select! {
            result=&mut run=>Some(result),
            _=async{
                tokio::select!{
                    _=request.stop.cancelled()=>{},
                    _=tokio::time::sleep(request.deadline)=>{timed_out=true;request.stop.cancel();}
                }
            }=>{
                // Keep polling the original I/O until ATTENTION settles.
                handle.cancel();
                timeout(Duration::from_secs(u64::from(CANCEL_SECS)+1),run).await.ok()
            }
        }
    };
    match result {
        Some(Ok(true)) => {}
        Some(Ok(false)) | Some(Err(Error::OperationCancelledError(_))) => {
            report.outcome = if timed_out {
                Outcome::TimedOut
            } else {
                Outcome::Cancelled
            };
            if !read {
                report.diagnostic(true, "Earlier changes may have committed.");
            }
            report.diagnostic(
                false,
                if timed_out {
                    "Time limit reached."
                } else {
                    "Run cancelled."
                },
            );
        }
        Some(Err(Error::SqlServerError { .. })) => report.outcome = Outcome::Failed,
        Some(Err(Error::UsageError(reason)))
            if reason == "Too many Done tokens with has_more=true without ColMetadata" =>
        {
            report.diagnostic(false, format!("SQL driver · {reason}"));
            report.disconnected();
        }
        _ => report.disconnected(),
    }
    if report.outcome != Outcome::Disconnected && (db.is_connection_dead() || db.has_open_batch()) {
        report.disconnected();
    }
    if report.outcome != Outcome::Disconnected {
        report.database = db.database().to_owned();
        report.transaction = db.has_active_transaction();
        if report.database.is_empty() {
            report.disconnected()
        }
        if report.transaction && request.mode != Mode::Run {
            report.transaction = false;
            report.diagnostic(
                true,
                "Diagnostic session closing. Uncommitted work will roll back.",
            );
        } else if report.transaction {
            report.diagnostic(true, "Open transaction. Review before COMMIT or ROLLBACK.")
        }
    }
}

/// Settings must succeed in their own batch before any supplied SQL is sent.
/// Call only on a disposable connection. Never reuse a diagnostic session.
pub(crate) async fn setup(db: &mut TdsClient, mode: Mode, handle: &CancelHandle) -> TdsResult<()> {
    let sql = match mode {
        Mode::Run => return Ok(()),
        Mode::Estimate => "SET SHOWPLAN_ALL ON",
        Mode::Profile => "SET STATISTICS IO ON; SET STATISTICS TIME ON; SET STATISTICS PROFILE ON;",
    };
    control_batch(db, sql, handle).await
}

/// Run a fixed session command separately and require a complete, rowless response.
pub(crate) async fn control_batch(
    db: &mut TdsClient,
    sql: &'static str,
    handle: &CancelHandle,
) -> TdsResult<()> {
    let mut result = db
        .execute(sql.into(), ExecuteOptions::new().cancel(handle))
        .await?;
    while let StatementResult::NoRows { .. } = result {
        result = db.advance().await?;
    }
    if !matches!(result, StatementResult::End) || db.has_open_batch() {
        return Err(Error::ProtocolError(
            "Unexpected session command result.".into(),
        ));
    }
    db.take_info_messages();
    Ok(())
}

async fn script(
    db: &mut TdsClient,
    req: &Request,
    handle: &CancelHandle,
    report: &mut Report,
    parts: Vec<(usize, &str)>,
    stop_at_limit: bool,
) -> std::result::Result<bool, Error> {
    let mut budget = Budget {
        stop_at_limit,
        remaining: BYTE_LIMIT,
        results: 0,
    };
    req.progress.connecting.store(false, Ordering::Relaxed);
    req.progress.total.store(parts.len(), Ordering::Relaxed);
    if req.mode == Mode::Estimate && parts.len() != 1 {
        report.outcome = Outcome::Failed;
        report.diagnostic(
            false,
            "Select one batch for an estimated plan. No SQL sent.",
        );
        return Ok(true);
    }
    if req.stop.is_cancelled() {
        return Ok(false);
    }
    if let Err(e) = setup(db, req.mode, handle).await {
        report.diagnostic(false, "Cannot enable diagnostics. Editor SQL was not sent.");
        return Err(e);
    }
    if parts.is_empty() {
        report.log("No SQL batches to run.")
    }
    for (n, (line, sql)) in parts.into_iter().enumerate() {
        tokio::task::yield_now().await;
        if req.stop.is_cancelled() {
            return Ok(false);
        }
        let started = std::time::Instant::now();
        req.progress.batch.store(n + 1, Ordering::Relaxed);
        let first = budget.results;
        let before = budget.remaining;
        let result = batch(
            db,
            req,
            Batch {
                sql,
                line,
                number: n + 1,
                lines: Default::default(),
            },
            handle,
            report,
            &mut budget,
        )
        .await;
        if let Some(origin) = &mut report.origin {
            origin.retained_bytes = BYTE_LIMIT - budget.remaining;
        }
        report.log(format!(
            "Batch {}/{} · {} ms · {} result sets · {} bytes retained",
            n + 1,
            req.progress.total.load(Ordering::Relaxed),
            started.elapsed().as_millis(),
            budget.results - first,
            before - budget.remaining
        ));
        if req.mode == Mode::Profile {
            let duration = started.elapsed();
            let time = if duration.as_secs() == 0 {
                format!("{:.2} ms", duration.as_secs_f64() * 1000.0)
            } else {
                crate::elapsed::elapsed(duration.as_secs())
            };
            report.log(format!(
                "Batch {} · line {line} · {time} elapsed · {} result sets (including plans)",
                n + 1,
                budget.results - first
            ));
        }
        if !result? {
            if db.has_open_batch() {
                db.cancel_query(CANCEL_SECS).await?
            }
            return Ok(false);
        }
        // Never send the following GO batch after a statement error.
        if report.outcome == Outcome::Failed {
            break;
        }
    }
    Ok(true)
}

struct Budget {
    stop_at_limit: bool,
    remaining: usize,
    results: usize,
}

struct Batch<'a> {
    sql: &'a str,
    line: usize,
    number: usize,
    lines: std::cell::OnceCell<usize>,
}

impl Batch<'_> {
    fn record_error(&self, report: &mut Report, error: Error) -> TdsResult<()> {
        let Error::SqlServerError { diagnostics } = error else {
            return Err(error);
        };
        report.outcome = Outcome::Failed;
        let line = self.line;
        let batch_lines = *self.lines.get_or_init(|| self.sql.lines().count());
        for error in &diagnostics.errors {
            if report.messages.len() >= 65536 {
                report.messages.clear();
                report.errors.clear();
                report.diagnostics.clear();
                report.log("Previous messages omitted.");
            }
            let location = match (&error.proc_name, error.line_number) {
                (Some(name), Some(l)) if !name.is_empty() => format!("{name}, line {l}"),
                (_, Some(l)) if l > 0 => {
                    let source_line = line + l as usize - 1;
                    if (l as usize) <= batch_lines {
                        report.errors.push((report.messages.len(), source_line));
                    }
                    format!("line {source_line}")
                }
                _ => "line unknown".into(),
            };
            report.diagnostic(
                false,
                format!(
                    "Batch {} · {location} · SQL {} · {}",
                    self.number, error.number, error.message
                ),
            );
        }

        Ok(())
    }
}

async fn batch(
    db: &mut TdsClient,
    req: &Request,
    batch: Batch<'_>,
    handle: &CancelHandle,
    report: &mut Report,
    budget: &mut Budget,
) -> TdsResult<bool> {
    let options = ExecuteOptions::new().cancel(handle);
    let mut result = if req.params.is_empty() {
        db.execute(batch.sql.into(), options.on_error(BatchErrorMode::Continue))
            .await
    } else {
        db.execute_sp_executesql(
            batch.sql.into(),
            req.params.iter().map(Parameter::rpc).collect(),
            options,
        )
        .await
    };
    loop {
        // Only walk replies to the submitted batch. Never replay a statement.
        for info in db.take_info_messages() {
            report.info(info.class, info.message);
        }
        match result {
            Ok(StatementResult::End) => return Ok(true),
            Ok(StatementResult::NoRows { rows_affected }) => {
                if let Some(n) = rows_affected {
                    let unit = if n == 1 { "row" } else { "rows" };
                    report.log(format!("{n} {unit} affected"))
                }
            }
            Ok(StatementResult::Rows) => {
                let read = rows(db, req, budget, report).await;
                for info in db.take_info_messages() {
                    report.info(info.class, info.message);
                }
                match read {
                    Ok(false) => return Ok(false),
                    Ok(true) => (),
                    Err(error) => batch.record_error(report, error)?,
                }
            }
            Err(error) => batch.record_error(report, error)?,
        }
        if req.stop.is_cancelled() {
            return Ok(false);
        }
        if !db.has_open_batch() {
            return Ok(true);
        }
        result = db.advance().await;
    }
}

const INVALID_DOCUMENT: &str = "Invalid UTF-16 in a JSON or XML result.";

// SQL Server can split a surrogate pair between two NVARCHAR/NTEXT rows.
// Keep only the unfinished code unit. Decoding the rows separately via Row::get
// would already have replaced both halves with U+FFFD.
#[derive(Default)]
struct DocumentDecoder {
    high: Option<u16>,
}

impl DocumentDecoder {
    fn chunk(&mut self, bytes: &[u8], remaining: &mut usize) -> Result<Row> {
        let (pairs, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(INVALID_DOCUMENT.into());
        }
        let available = remaining
            .checked_sub(std::mem::size_of::<Value>())
            .ok_or(super::LIMIT)?;
        let mut text = String::with_capacity(pairs.len().min(available));
        let mut units = self
            .high
            .take()
            .into_iter()
            .chain(pairs.iter().copied().map(u16::from_le_bytes));
        let tail = match units.next_back() {
            Some(unit @ 0xd800..=0xdbff) => {
                self.high = Some(unit);
                None
            }
            other => other,
        };
        for decoded in char::decode_utf16(units.chain(tail)) {
            let ch = decoded.map_err(|_| INVALID_DOCUMENT)?;
            if text.len() + ch.len_utf8() > available {
                return Err(super::LIMIT);
            }
            text.push(ch);
        }
        *remaining = available - text.len();
        Ok(vec![Value::Text(text)])
    }
}

fn convert(row: &mssql_rs::Row, remaining: &mut usize) -> Result<Row> {
    let mut values = Vec::with_capacity(row.len());
    let mut left = *remaining;
    for i in 0..row.len() {
        let v = value(row, i, left)?;
        let size = v.stored_text().map_or(8, str::len);
        left = left
            .checked_sub(size + std::mem::size_of::<Value>())
            .ok_or(super::LIMIT)?;
        values.push(v);
    }
    *remaining = left;
    Ok(values)
}

pub(crate) fn columns(db: &TdsClient) -> Vec<Column> {
    db.get_metadata()
        .iter()
        .map(|meta| {
            let c = mssql_rs::Column::from_tds(meta);
            Column::new(c.name(), &format!("{:?}", c.column_type()), 16)
        })
        .collect()
}

async fn rows(
    db: &mut TdsClient,
    req: &Request,
    budget: &mut Budget,
    report: &mut Report,
) -> std::result::Result<bool, Error> {
    budget.results += 1;
    let schema = RowSchema::from_metadata(db.get_metadata());
    let mut keep = budget.results <= MAX_RESULTS;
    // FOR JSON and untyped FOR XML split one document across wire rows.
    // Ordinary projections, including named XML columns, still stream by row.
    let document = matches!(db.get_metadata().as_slice(), [col]
        if matches!(col.column_name.as_str(),
            "JSON_F52E2B61-18A1-11d1-B105-00805F49916B" |
            "XML_F52E2B61-18A1-11d1-B105-00805F49916B")
            && matches!(mssql_rs::Column::from_tds(col).column_type(),
                mssql_rs::ColumnType::NVarchar | mssql_rs::ColumnType::NText));
    if keep {
        report
            .origin
            .as_mut()
            .unwrap()
            .sets
            .push(db.database().to_owned());
        let mut cols = columns(db);
        // Lead with SQL Server's indented operator tree and row estimates.
        // Keep the server's original values for inspection and export.
        if req.mode != Mode::Run
            && ["StmtText", "PhysicalOp", "EstimateRows", "TotalSubtreeCost"]
                .iter()
                .all(|name| cols.iter().any(|c| c.name == *name))
        {
            report.log(format!(
                "Result {} · {} plan · Enter for operator details",
                budget.results,
                if req.mode == Mode::Estimate {
                    "Estimated"
                } else {
                    "Actual"
                }
            ));
            for col in &mut cols {
                col.set_width(match col.name.as_str() {
                    "StmtText" => 26,
                    "PhysicalOp" => 17,
                    "Rows" => 8,
                    "EstimateRows" => 14,
                    "TotalSubtreeCost" => 18,
                    _ => continue,
                });
                col.pinned = col.name != "TotalSubtreeCost";
            }
        }
        if cols.is_empty() || !req.send(Event::Columns(cols)).await {
            return Ok(false);
        }
    } else if budget.results == MAX_RESULTS + 1 {
        report.partial = true;
        report.diagnostic(
            true,
            "Result set limit reached. Additional results omitted.",
        );
    }
    let group_size = if req.limit == RowLimit::Large {
        1024
    } else {
        128
    };
    let mut group = Vec::new();
    let mut group_start = budget.remaining;
    let mut count = 0usize;
    let mut decoder = DocumentDecoder::default();
    loop {
        if req.stop.is_cancelled() {
            return Ok(false);
        }
        let next = db.next_row().await;
        let values = match next {
            Ok(Some(v)) => v,
            other => {
                if !group.is_empty() && !req.send(Event::Rows(group)).await {
                    return Ok(false);
                }
                other?;
                if keep && decoder.high.is_some() {
                    report.diagnostic(
                        true,
                        format!("Result {} · {INVALID_DOCUMENT} · Partial", budget.results),
                    );
                    report.partial = true;
                    if !req.send(Event::Partial).await {
                        return Ok(false);
                    }
                }
                break;
            }
        };
        if !keep {
            tokio::task::consume_budget().await;
            continue;
        }
        count += 1;
        let row = if count > req.limit.rows() {
            Err(match req.limit {
                RowLimit::Standard => "10,000 row limit reached",
                RowLimit::Large => "100,000 row limit reached",
            }
            .into())
        } else if document && let [mssql_rs::ColumnValues::String(chunk)] = values.as_slice() {
            decoder.chunk(&chunk.bytes, &mut budget.remaining)
        } else if decoder.high.is_some() {
            Err(INVALID_DOCUMENT.into())
        } else {
            convert(
                &mssql_rs::Row::from_schema(schema.clone(), values),
                &mut budget.remaining,
            )
        };
        match row {
            Ok(row) => {
                // Charge every chunk against both limits before joining it.
                if document
                    && let (Some(previous), [Value::Text(chunk)]) =
                        (group.last_mut(), row.as_slice())
                    && let [Value::Text(text)] = previous.as_mut_slice()
                {
                    text.push_str(chunk);
                } else {
                    group.push(row);
                }
            }
            Err(reason) => {
                // A streamed result keeps every complete row before the one that did not fit.
                let reached_limit = count > req.limit.rows() || reason == super::LIMIT;
                let reason = if reason == super::LIMIT {
                    let retained = count - 1;
                    let unit = match (document, retained) {
                        (true, 1) => "chunk",
                        (true, _) => "chunks",
                        (false, 1) => "row",
                        (false, _) => "rows",
                    };
                    format!("64 MiB limit reached · {retained} {unit} retained")
                } else {
                    reason.to_string()
                };
                report.diagnostic(
                    true,
                    format!("Result {} · {reason} · Partial", budget.results),
                );
                report.partial = true;
                keep = false;
                if !group.is_empty() && !req.send(Event::Rows(std::mem::take(&mut group))).await {
                    return Ok(false);
                }
                if !req.send(Event::Partial).await {
                    return Ok(false);
                }
                if reached_limit
                    && budget.stop_at_limit
                    && budget.results == 1
                    && !db.has_active_transaction()
                {
                    db.abandon_query(CANCEL_SECS).await?;
                    return Ok(true);
                }
            }
        }
        if !document
            && (count == 1
                || group.len() >= group_size
                || group_start - budget.remaining >= 256 * 1024)
            && !group.is_empty()
        {
            if !req.send(Event::Rows(std::mem::take(&mut group))).await {
                return Ok(false);
            }
            group_start = budget.remaining;
        }
    }
    Ok(true)
}

#[test]
fn document_chunks_preserve_every_utf16_boundary_and_charge_utf8_bytes() {
    let source = "Å東京🦀🚀a�";
    let mut decoder = DocumentDecoder::default();
    let chunks = 2 * source.encode_utf16().count();
    let mut remaining = source.len() + chunks * std::mem::size_of::<Value>();
    let mut result = String::new();
    for pair in source.encode_utf16().map(u16::to_le_bytes) {
        result.push_str(&decoder.chunk(&pair, &mut remaining).unwrap()[0].raw());
        // An empty wire row must preserve a pending high surrogate.
        assert_eq!(decoder.chunk(&[], &mut remaining).unwrap()[0].raw(), "");
    }
    assert_eq!(result, source);
    assert_eq!(decoder.high, None);
    assert_eq!(remaining, 0);
}

#[test]
fn document_chunk_cannot_commit_a_partial_character_or_exceed_the_budget() {
    let mut decoder = DocumentDecoder::default();
    let crab: Vec<_> = "🦀".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut remaining = 2 * std::mem::size_of::<Value>() + 3;
    assert_eq!(
        decoder.chunk(&crab[..2], &mut remaining).unwrap()[0].raw(),
        ""
    );
    let before = remaining;
    assert_eq!(decoder.chunk(&crab[2..], &mut remaining), Err(super::LIMIT));
    assert_eq!(remaining, before);
    for invalid in [&crab[2..], &[0][..]] {
        assert_eq!(
            DocumentDecoder::default().chunk(invalid, &mut remaining),
            Err(INVALID_DOCUMENT.into())
        );
        assert_eq!(remaining, before);
    }
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod editor_guard_tests {
    use super::*;
    #[test]
    fn read_only_editor_rejects_writes_before_login_in_every_mode() {
        let (mut p, _) = Profile::import(
            "lab".into(),
            crate::storage::Environment::Dev,
            String::new(),
            "Server=localhost;Database=Lab;UID=fixture;Pwd=placeholder",
        )
        .unwrap();
        p.editor.read_only = true;
        for mode in [Mode::Run, Mode::Estimate, Mode::Profile] {
            let session = Session::with_config(p.clone(), |_| panic!("unexpected login"));
            let mut run = session
                .enqueue(
                    mode,
                    "SELECT 1; DELETE FROM t".into(),
                    1,
                    Duration::from_secs(5),
                    RowLimit::Standard,
                    vec![],
                )
                .unwrap();
            let Some(Event::Finished(report)) = run.events.blocking_recv() else {
                panic!()
            };
            assert_eq!(report.outcome, Outcome::Failed);
            assert!(
                report.messages.contains("Read-only editor")
                    && report.messages.contains("No SQL sent")
            );
        }
    }
}

#[cfg(test)]
mod message_tests {
    use super::*;
    #[test]
    fn diagnostic_ranges_follow_driver_events_even_after_a_disconnect() {
        let mut r = Report::new("test".into());
        r.info(0, "SQL 1234 · not an error".into());
        r.info(10, "warning".into());
        r.diagnostic(false, "server error\ncontinued");
        r.disconnected();
        let events: Vec<_> = r
            .diagnostics
            .iter()
            .map(|d| (d.warning, &r.messages[d.range.clone()]))
            .collect();
        assert_eq!(events.len(), 3);
        assert!(events[0].1.starts_with("Session lost"));
        assert_eq!(events[1], (true, "warning\n"));
        assert_eq!(events[2], (false, "server error\ncontinued\n"));
    }
}
