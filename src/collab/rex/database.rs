//! Rex-only capabilities. Saved policy and operator consent are both required.
//! SQL runs independently of the editor connection and its transaction.
use super::{
    Hub,
    access::{DRAFT, EDIT, EXPLAIN, Grant, META, QUERY, SELECTION, SQL, Scope},
    delivery::Link,
    workspace,
};
use crate::{
    agent_cli::{self, Command, Input, Operation, Session},
    workspace::Source,
};
use crate::{
    app::{App, Tab},
    collab::Edit,
};
use radverk::agent::{
    Error, Result,
    cache::Cache,
    metadata::Request,
    policy::{self, FORBIDDEN},
    query::Limits,
};
use serde_json::{Value, json};
use std::{sync::mpsc, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const INVALID: Error = Error::new("invalid_input", "Check Rex method arguments.");
const CANCELLED: Error = Error::new("cancelled", "Request cancelled.");
const TIMEOUT: Error = Error::new("timeout", "Rex request timed out.");
const MAX_BYTES: usize = 128 * 1024;
const METHODS: &[&str] = &[
    "list_databases",
    "list_tables",
    "overview",
    "search_schema",
    "describe",
    "relations",
    "find_join_path",
    "query",
    "explain",
];

pub(in crate::collab) fn method(name: &str) -> bool {
    METHODS.contains(&name)
}

#[derive(Default)]
pub(in crate::collab) struct Permissions {
    pub(super) link: Link,
    grants: Vec<Grant>,
    job: Option<Job>,
    edit: Option<Edit>,
}

enum Task {
    Database(Option<String>),
    Read,
    Replace(Value),
}

struct Job {
    id: String,
    stop: CancellationToken,
    until: Instant,
    reply: mpsc::Receiver<Result<(Value, Option<policy::EditWatch>)>>,
    task: Task,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Drop for Permissions {
    fn drop(&mut self) {
        self.link.cancel(None);
    }
}

impl Permissions {
    pub(in crate::collab) fn invalidate(&mut self) {
        self.link.cancel(None);
        self.cancel_edit();
        if let Some(job) = &self.job {
            job.stop.cancel();
        }
    }

    pub(in crate::collab) fn can_apply_edit(&self, msg: &Value) -> bool {
        msg["request"]
            .as_str()
            .is_some_and(|id| self.link.can_apply_edit(id))
    }

    pub(super) fn for_scope(&self, scope: &Scope) -> Option<&Grant> {
        self.grants.iter().find(|g| g.scope == *scope)
    }
    pub(super) fn grants(&self) -> impl Iterator<Item = &Grant> {
        self.grants.iter()
    }
    pub(in crate::collab) fn has_sql(&self) -> bool {
        self.grants.iter().any(|g| g.bits & (SQL | SELECTION) != 0)
    }
    pub(in crate::collab) fn draft_scope(&self, sources: &[Source], tab: &Tab) -> Option<Scope> {
        Scope::current(sources, tab).filter(|s| self.for_scope(s).is_some_and(|g| g.allows(DRAFT)))
    }
    pub(in crate::collab) fn cancel_edit(&mut self) {
        self.edit = None;
    }
    pub(super) fn apply(&mut self, grant: Grant) {
        self.invalidate();
        self.grants.retain(|g| g.scope != grant.scope);
        if grant.bits != 0 {
            self.grants.push(grant);
        }
    }
    pub(in crate::collab) fn revoke(&mut self) {
        self.invalidate();
        self.grants.clear();
    }

    pub(in crate::collab) fn delivery_pending(&self, id: &str) -> bool {
        self.link.delivering(id)
    }
    pub fn cancel(&self, id: &str) -> bool {
        let cancelled = self.link.cancel(Some(id));
        if let Some(job) = &self.job
            && job.id == id
        {
            job.stop.cancel();
            return true;
        }
        cancelled
    }

    pub fn label(&self) -> String {
        if self.grants.is_empty() {
            return String::new();
        }
        let labels: Vec<_> = self
            .grants
            .iter()
            .map(|g| format!("{} · {}", g.label(), g.scope.description()))
            .collect();
        format!(" · {}", labels.join(" · "))
    }
}

fn required(name: &str) -> u16 {
    match name {
        "query" => QUERY,
        "explain" => EXPLAIN,
        _ => META,
    }
}

fn target<'a>(grants: &'a [Grant], args: &Value, right: u16) -> Result<&'a Grant> {
    let mut matches = grants.iter().filter(|g| {
        g.allows(right)
            && g.scope.profile().is_some_and(|p| {
                args.get("profile").is_none_or(|v| v == &p.name)
                    && args.get("database").is_none_or(|v| v == &p.database)
            })
    });
    let selected = matches.next().ok_or(FORBIDDEN)?;
    if matches.next().is_some() {
        return Err(Error::new("ambiguous", "Specify one approved profile."));
    }
    Ok(selected)
}

fn list(grants: &[Grant], checks: &mut Vec<(Grant, u16)>) -> Result<Value> {
    policy::audit("list_databases", None, "requested")?;
    let mut items = vec![];
    for g in grants {
        let Some(p) = g.scope.profile() else { continue };
        let rights = [META, QUERY, EXPLAIN]
            .into_iter()
            .filter(|&bit| g.check(bit).is_ok())
            .fold(0, |bits, bit| bits | bit);
        if rights != 0 {
            checks.push((g.clone(), rights));
            items.push(
                json!({"profile":p.name,"database":p.database,"environment":p.environment,
                               "metadata":rights & META != 0,"read":rights & QUERY != 0,"explain":rights & EXPLAIN != 0}),
            );
        }
    }
    policy::audit("list_databases", None, "complete")?;
    Ok(json!({"version":1,"ok":true,"target":null,"partial":false,"data":items}))
}

fn operation<'a>(name: &str, args: &'a Value) -> Result<Operation<'a>> {
    let fields: &[&str] = match name {
        "list_tables" => &["offset", "limit"],
        "overview" => &["budget"],
        "search_schema" => &["term", "budget"],
        "describe" | "relations" => &["name"],
        "find_join_path" => &["from", "to", "budget"],
        "query" | "explain" => &["sql", "limit", "max_bytes", "timeout", "summary"],
        _ => return Err(INVALID),
    };
    if args
        .as_object()
        .ok_or(INVALID)?
        .keys()
        .any(|k| !matches!(k.as_str(), "profile" | "database") && !fields.contains(&k.as_str()))
    {
        return Err(INVALID);
    }
    let text = |k: &str| {
        args[k]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 65536 && !s.contains('\0'))
            .ok_or(INVALID)
    };
    let number = |k: &str, default: usize, min: usize, max: usize| match args.get(k) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (min..=max).contains(n))
            .ok_or(INVALID),
    };
    let budget = || number("budget", 16384, 2, MAX_BYTES);
    Ok(Operation::Discover(match name {
        "list_tables" => Request::Tables {
            offset: number("offset", 0, 0, u32::MAX as usize)?,
            limit: number("limit", 100, 1, 100)?,
        },
        "overview" => Request::Overview { budget: budget()? },
        "search_schema" => Request::Search {
            term: text("term")?,
            budget: Some(budget()?),
        },
        "describe" => Request::Describe(text("name")?),
        "relations" => Request::Relations(text("name")?),
        "find_join_path" => Request::Context {
            terms: "",
            between: Some((text("from")?, text("to")?)),
            budget: budget()?,
            text: false,
        },
        "query" | "explain" => {
            let sql = text("sql")?;
            if !radverk::db::execution::local_context(sql) {
                return Err(FORBIDDEN);
            }
            return Ok(Operation::Sql {
                source: Input::Inline(sql),
                estimate: name == "explain",
                limits: Limits {
                    rows: number("limit", 100, 1, 10000)?,
                    bytes: number("max_bytes", MAX_BYTES, 1, MAX_BYTES)?,
                    timeout: Duration::from_secs(number("timeout", 4, 1, 4)? as u64),
                    summary: args
                        .get("summary")
                        .map_or(Ok(false), |v| v.as_bool().ok_or(INVALID))?,
                },
            });
        }
        _ => return Err(INVALID),
    }))
}

fn execute(
    name: &'static str,
    args: &Value,
    grants: &[Grant],
    stop: CancellationToken,
    checks: &mut Vec<(Grant, u16)>,
) -> Result<Value> {
    if name == "list_databases" {
        if args != &json!({}) {
            return Err(INVALID);
        }
        return list(grants, checks);
    }
    let selected = target(grants, args, required(name)).inspect_err(|_| {
        let _ = policy::audit(name, None, "forbidden");
    })?;
    let profile = selected.scope.profile().ok_or(FORBIDDEN)?;
    checks.push((selected.clone(), required(name)));
    let cmd = Command {
        name,
        profile: Some(&profile.name),
        database: Some(&profile.database),
        // A rejected block argument never reaches the shared runner's audit.
        op: operation(name, args).inspect_err(|error| {
            let _ = policy::audit(name, Some(profile), error.code);
        })?,
    };
    // Only the shared in-process operation runner is used. It checks grants,
    // audits the request and opens its own SQL session. Pin the full profile
    // before it opens a connection, even if a saved name was reused.
    let response = agent_cli::run(
        cmd,
        Session {
            on_start: Some(&mut |current| {
                if current == Some(profile) {
                    Ok(())
                } else {
                    Err(FORBIDDEN)
                }
            }),
            cache: Some(&Cache::default()),
            stop,
            ..Default::default()
        },
    )?;
    selected.check(required(name))?;
    if response.to_string().len() > 256 * 1024 {
        return Err(Error::new(
            "response_too_large",
            "Request a smaller result.",
        ));
    }
    Ok(response)
}

impl Hub {
    pub(in crate::collab) fn start_database(
        &mut self,
        i: usize,
        msg: &Value,
        app: &App,
    ) -> std::io::Result<bool> {
        let sources = &app.sources;
        let client = &mut self.clients[i];
        let Some(agent) = &client.rex else {
            return Ok(false);
        };
        // The approved process may have exited after routing but before the
        // UI drains a queued one-time replacement.
        if !agent.alive() {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        let Some(id) = msg["request"].as_str() else {
            return Ok(true);
        };
        let Some(permit) = client.database.link.admit(id) else {
            // The caller left while the request was waiting for the UI.
            if msg["type"] == "replace" {
                for pending in [&mut self.edit, &mut client.database.edit] {
                    if pending
                        .as_ref()
                        .is_some_and(|e| e.matches_request(client.number, msg))
                    {
                        *pending = None;
                    }
                }
            }
            return Ok(true);
        };
        if client.paused {
            client
                .peer
                .send(json!({"type":"reply","request":id,"error":"forbidden"}))?;
            return Ok(true);
        }
        let Some(name) = msg["type"].as_str() else {
            return Ok(false);
        };
        if name == "context"
            && let Some(access) = client.shared.as_ref().and_then(|s| s.access.as_ref())
        {
            let Some(check) = client.database.check_snapshot(access, sources, app.tab()) else {
                client.shared = None;
                client
                    .peer
                    .send(json!({"type":"reply","request":id,"error":"not_shared"}))?;
                return Ok(true);
            };
            // The transport rechecks saved policy off the UI thread before each write.
            if permit.policy.set(vec![check]).is_err() {
                return Ok(true);
            }
        }
        if client.database.job.is_some() {
            client
                .peer
                .send(json!({"type":"reply","request":id,"error":"busy"}))?;
            return Ok(true);
        }
        // A separately confirmed single edit takes priority over a session grant.
        if (name == "selection" && self.live == Some(client.number))
            || (matches!(name, "selection" | "replace") && self.edit.is_some())
            || (name == "replace" && client.database.edit.is_none())
        {
            return Ok(false);
        }
        let Some(name) = METHODS
            .iter()
            .copied()
            .chain(workspace::METHODS.iter().map(|&(method, _)| method))
            .find(|&method| method == name)
        else {
            return Ok(false);
        };
        let work = if let Some(right) = workspace::right(name) {
            let Some(grant) = Scope::current(sources, app.tab())
                .and_then(|s| client.database.for_scope(&s))
                .filter(|g| g.allows(right))
            else {
                client
                    .peer
                    .send(json!({"type":"reply","request":id,"error":"not_shared"}))?;
                return Ok(true);
            };
            let grant = grant.clone();
            let value = if name == "replace" {
                // Keep replacement SQL on the UI thread until the policy check succeeds.
                Ok(Value::Null)
            } else {
                let mut value = workspace::read(app, &grant, name);
                if matches!(right, SQL | SELECTION) {
                    client.database.edit = None;
                    if grant.allows(EDIT)
                        && self.edit.is_none()
                        && let Ok(data) = &mut value
                    {
                        client.database.edit =
                            workspace::prepare_edit(app, client.number, name, data);
                    }
                }
                value
            };
            Some((grant, right, value))
        } else {
            None
        };
        let args = msg["args"].clone();
        let grants = client.database.grants.clone();
        let id = id.to_owned();
        let (tx, reply) = mpsc::channel();
        let stop = permit.stop.child_token();
        let until = permit.until;
        client.database.job = Some(Job {
            id: id.clone(),
            until,
            stop: stop.clone(),
            reply,
            task: if name == "replace" {
                Task::Replace(msg.clone())
            } else if work.is_some() {
                Task::Read
            } else {
                Task::Database(
                    args["sql"]
                        .as_str()
                        .filter(|s| matches!(name, "query" | "explain") && s.len() <= 65536)
                        .map(str::to_owned),
                )
            },
        });
        let number = client.number;
        let profile = if let Some((g, _, _)) = &work {
            g.scope.profile()
        } else {
            target(&grants, &args, required(name))
                .ok()
                .filter(|_| name != "list_databases")
                .and_then(|g| g.scope.profile())
        }
        .map(|p| &p.name);
        self.telemetry(
            number,
            &json!({"type":"start","operation":id,"tool":name,"profile":profile}),
            sources,
        );
        std::thread::Builder::new()
            .name("rex-database".into())
            .spawn(move || {
                let mut checks = vec![];
                let mut watch = None;
                let result = if stop.is_cancelled() {
                    Err(CANCELLED)
                } else if Instant::now() >= until {
                    Err(TIMEOUT)
                } else if let Some((g, right, value)) = work {
                    if g.scope.profile().is_some() {
                        checks.push((g.clone(), right));
                    }
                    let mut check = || {
                        if name == "replace" && g.scope.profile().is_some() {
                            watch = Some(policy::EditWatch::start().map_err(|_| FORBIDDEN)?);
                        }
                        g.check(right)
                    };
                    check().and_then(|_| {
                        value.map_err(|code| Error::new(code, "Workspace content unavailable."))
                    })
                } else {
                    execute(name, &args, &grants, stop, &mut checks)
                };
                let _ = permit.policy.set(checks);
                let _ = tx.send(result.map(|data| (data, watch)));
            })?;
        Ok(true)
    }

    pub(in crate::collab) fn finish_database(
        &mut self,
        i: usize,
        app: &mut App,
    ) -> std::io::Result<()> {
        let sources = &app.sources;
        let client = &mut self.clients[i];
        let db = &mut client.database;
        let previous = db.grants.len();
        db.grants.retain(|a| match &a.scope {
            Scope::Profile(p) => sources.iter().any(|s| !s.retired && s.profile == **p),
            Scope::Demo(_) => sources.is_empty(),
        });
        if db.grants.len() != previous {
            db.invalidate();
            if let Some(scope) = client.draft.as_ref().and_then(|d| d.scope.as_ref())
                && db.for_scope(scope).is_none()
            {
                client.draft = None;
            }
        } else if db
            .edit
            .as_ref()
            .is_some_and(|e| !e.current(sources, app.tab()))
        {
            db.cancel_edit();
        }
        let Some(job) = db.job.as_ref() else {
            return Ok(());
        };
        let result = if Instant::now() >= job.until {
            Err(TIMEOUT)
        } else if job.stop.is_cancelled() || !db.link.valid(&job.id) {
            Err(CANCELLED)
        } else {
            match job.reply.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => Err(CANCELLED),
                Ok(result) => result,
            }
        };
        let job = db.job.take().unwrap();
        let revision = app.tab().editor.revision;
        let result = result.and_then(|(data, watch)| {
            let Task::Replace(msg) = &job.task else {
                return Ok(data);
            };
            if !client.rex.as_ref().is_some_and(|p| p.alive())
                || client.peer.closed()
                || app.dialog.is_some()
                || app.too_small
                || !Scope::current(sources, &app.tabs[app.current])
                    .and_then(|s| db.for_scope(&s))
                    .is_some_and(|g| g.allows(EDIT | SQL))
            {
                return Err(CANCELLED);
            }
            Edit::replace(
                &mut db.edit,
                client.number,
                msg,
                sources,
                &mut app.tabs[app.current],
                || {
                    if watch.as_ref().is_some_and(|guard| !guard.unchanged()) {
                        return Err("forbidden");
                    }
                    if job.stop.is_cancelled()
                        || Instant::now() >= job.until
                        || !db.link.can_apply_edit(&job.id)
                    {
                        return Err("cancelled");
                    }
                    Ok(())
                },
            )
            .map_err(|code| Error::new(code, "Editor replacement unavailable."))
        });
        // A cancelled or timed-out replacement must not leave a usable ID
        // behind. A mismatched ID cannot consume a newer read.
        if matches!(job.task, Task::Replace(_))
            && result.as_ref().is_err_and(|e| e.code != "edit_unavailable")
        {
            db.cancel_edit();
        }
        let status = match &result {
            Ok(v) if v["partial"] == true => "partial",
            Ok(_) => "complete",
            Err(e) => e.code,
        };
        let number = client.number;
        if let Some(op) = self
            .activity
            .iter_mut()
            .find(|o| o.client == number && o.id == job.id && o.duration.is_none())
        {
            if app.tab().editor.revision != revision {
                op.detail = super::super::activity::Detail::edit(app.tab());
            } else if let (Task::Database(Some(sql)), Ok(value)) = (&job.task, &result) {
                let rows = value["data"]["result_sets"]
                    .as_array()
                    .map(|sets| sets.iter().filter_map(|s| s["row_count"].as_u64()).sum());
                op.detail = Some(super::super::activity::Detail::Query {
                    sql: sql.clone(),
                    rows,
                });
            } else if let (Task::Database(None), Ok(value)) = (&job.task, &result) {
                op.detail = metadata_evidence(&op.tool, value)
                    .map(super::super::activity::Detail::Metadata);
            }
        }
        let reply = match result {
            Err(e) if !matches!(job.task, Task::Database(_)) => {
                json!({"type":"reply","request":job.id,"error":e.code})
            }
            other => {
                json!({"type":"reply","request":job.id,"data":other.unwrap_or_else(agent_cli::error_response)})
            }
        };
        client.peer.send(reply)?;
        self.telemetry(
            number,
            &json!({"type":"finish","operation":job.id,"status":status}),
            sources,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
impl Permissions {
    // Let the worker complete without giving the editor a chance to apply its reply.
    pub(super) fn pause_before_apply(&mut self) {
        let job = self.job.as_mut().unwrap();
        let reply = job.reply.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(reply.is_ok());
        let (tx, rx) = mpsc::channel();
        tx.send(reply).unwrap();
        job.reply = rx;
    }
}

// Use only the successful local response. Never retain arbitrary request
// arguments, column defaults, table data, error messages or MCP telemetry.
fn metadata_evidence(method: &str, response: &Value) -> Option<String> {
    if response["ok"] != true
        || !matches!(
            method,
            "list_tables"
                | "describe"
                | "search_schema"
                | "relations"
                | "find_join_path"
                | "overview"
        )
    {
        return None;
    }
    fn visit(value: &Value, key: &str, text: &mut String) {
        if text.len() >= 8192 {
            return;
        }
        match value {
            Value::Array(entries) => {
                for item in entries {
                    visit(item, key, text);
                    if text.len() >= 8192 {
                        break;
                    }
                }
            }
            Value::Object(map) => {
                for k in [
                    "qualified_name",
                    "constraint",
                    "from",
                    "to",
                    "name",
                    "column",
                    "columns",
                    "tables",
                    "objects",
                    "joins",
                ] {
                    if let Some(v) = map.get(k) {
                        visit(v, k, text);
                    }
                }
                if key == "overview" || key == "section" {
                    for (k, v) in map {
                        if k == "items" || v.is_object() {
                            visit(v, "section", text);
                        }
                    }
                }
            }
            Value::String(s)
                if matches!(
                    key,
                    "qualified_name" | "constraint" | "from" | "to" | "name" | "tables" | "joins"
                ) =>
            {
                use std::fmt::Write;
                let _ = writeln!(text, "{key}  {s:?}");
            }
            _ => {}
        }
    }
    let mut text = String::new();
    visit(&response["data"], method, &mut text);
    if text.is_empty() {
        text.push_str("No object names returned.\n");
    }
    if text.len() >= 8192 || response["partial"] == true {
        text.truncate(text.floor_char_boundary(8192));
        text.push_str("\nPartial metadata");
    }
    Some(text)
}

#[test]
fn metadata_evidence_keeps_only_returned_identifiers() {
    let response = json!({"ok":true,"partial":true,"data":{"qualified_name":"dbo.Products","columns":[{"name":"ProductId","default":"private"}],"sql":"private","rows":["private"]}});
    let shown = metadata_evidence("describe", &response).unwrap();
    assert!(shown.contains("Products") && shown.contains("ProductId") && shown.contains("Partial"));
    assert!(!shown.contains("private") && metadata_evidence("query", &response).is_none());
    let relation = json!({"ok":true,"data":[{"from":"parent","to":"child","columns":[{"from":"a","to":"b"}]}]});
    let text = metadata_evidence("relations", &relation).unwrap();
    assert!(text.contains("parent") && text.contains("child") && text.contains("\"b\""));
    assert!(metadata_evidence("describe", &json!({"ok":false})).is_none());
}
