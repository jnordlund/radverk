//! Only structured, non-sensitive activity crosses the helper boundary.
use std::{
    sync::mpsc::SyncSender,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Phase,
    Info,
    Started,
    Server,
    Completed,
    Warning,
    Error,
}

pub struct Update {
    pub at: Instant,
    pub duration: Option<Duration>,
    pub kind: Kind,
    pub text: String,
}

impl Update {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            at: Instant::now(),
            duration: None,
            kind,
            text: text.into(),
        }
    }
}

pub type Progress = SyncSender<Update>;

pub(super) fn phase(tx: &Progress, text: &'static str) {
    let _ = tx.send(Update::new(Kind::Phase, text));
}

// The helper classifies DacFx events. Never display a provider diagnostic,
// SQL text, or an arbitrary line from the child process.
pub(super) fn parse(line: &str) -> Option<Update> {
    if let Some(sample) = line.strip_prefix("server ") {
        return server(sample);
    }
    let mut fields = line.split(' ');
    let mut kind = match fields.next()? {
        "start" => Kind::Started,
        "done" => Kind::Completed,
        "warning" => Kind::Warning,
        "error" => Kind::Error,
        _ => return None,
    };
    let code = fields.next()?;
    let label = match code {
        "initialize" => "Initialize deployment",
        "model" => "Initialize schema model",
        "plan" => "Create deployment plan",
        "analyze" => "Analyze deployment plan",
        "verify" => "Verify deployment plan",
        "package" => "Apply package schema and data",
        "load" => "Load table data",
        "save" => "Write table data",
        "schemas" => "Read schemas",
        "functions" => "Read functions",
        "procedures" => "Read procedures",
        "readtables" => "Read table definitions",
        "references" => "Read foreign keys",
        "views" => "Read views",
        "indexes" => "Read indexes",
        "catalog" => "Read database catalog",
        "validatemodel" => "Validate schema model",
        "validatepackage" => "Validate package model",
        "database" => "Export database contents",
        "deploy" => "Deploy schema",
        "update" => "Update database",
        "objects" => "Export database objects",
        "schema" => "Extract schema",
        "resolve" => "Resolve schema references",
        "validate" => "Validate schema",
        "tables" => "Prepare tables for export",
        "extract" => "Extract table data",
        "import" => "Import data",
        "export" => "Export data",
        "disable" => "Disable indexes",
        "enable" => "Enable indexes",
        "disableindex" => "Disable index",
        "enableindex" => "Enable index",
        "table" => "Process table",
        "create" => "Create table",
        "step" => "DacFx step",
        "provider" => "DacFx reported an issue",
        _ => return None,
    };
    // Catalog messages and table creation notices have no matching end.
    // Do not guess a duration for an unclassified or unnamed object.
    let name = fields.next();
    if kind == Kind::Started
        && (matches!(
            code,
            "schemas"
                | "functions"
                | "procedures"
                | "readtables"
                | "references"
                | "views"
                | "indexes"
                | "create"
                | "step"
                | "provider"
        ) || (code == "table" && name.is_none()))
    {
        kind = Kind::Info;
    }
    let mut text = label.to_owned();
    if let Some(name) = name {
        let identifier = |s: &str| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        let valid = match code {
            "table" | "create" | "extract" => name
                .split_once('.')
                .is_some_and(|(schema, table)| identifier(schema) && identifier(table)),
            "enableindex" | "disableindex" => identifier(name),
            _ => false,
        };
        if !valid || fields.next().is_some() {
            return None;
        }
        text.push_str(" · ");
        text.push_str(name);
    }
    Some(Update::new(kind, text))
}

// Samples replace the live status. They are never log events.
fn server(sample: &str) -> Option<Update> {
    if sample == "unavailable" {
        return Some(Update::new(Kind::Server, "Unavailable"));
    }
    let (op, wait) = sample.split_once(' ')?;
    let op = match op {
        "bulk" => "Bulk insert",
        "alter" => "Alter table",
        "create" => "Create table",
        "index" => "Build/alter index",
        "database" => "Database change",
        "read" => "Select",
        "insert" => "Insert",
        "statistics" => "Update statistics",
        "other" => "Other operation",
        _ => return None,
    };
    let wait = match wait {
        "lock" => "Lock wait",
        "io" => "I/O wait",
        "memory" => "Memory wait",
        "network" => "Network wait",
        "other" => "Other wait",
        "none" => "No wait",
        _ => return None,
    };
    Some(Update::new(Kind::Server, format!("{op} · {wait}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn index_actions_and_server_samples_have_a_closed_vocabulary() {
        let index = parse("start enableindex IX_A").unwrap();
        assert_eq!(index.kind, Kind::Started);
        assert_eq!(index.text, "Enable index · IX_A");
        assert_eq!(
            parse("done disableindex IX_2").unwrap().text,
            "Disable index · IX_2"
        );
        assert_eq!(parse("start step").unwrap().kind, Kind::Info);
        assert_eq!(parse("start create dbo.Sample").unwrap().kind, Kind::Info);
        let lock = parse("server alter lock").unwrap();
        assert_eq!(lock.kind, Kind::Server);
        assert_eq!(lock.text, "Alter table · Lock wait");
        assert_eq!(
            parse("server bulk io").unwrap().text,
            "Bulk insert · I/O wait"
        );
        assert_eq!(parse("server unavailable").unwrap().text, "Unavailable");
        for bad in [
            "server read none SQL",
            "server read Password=abc",
            "server query lock",
            "done enableindex dbo.IX_A",
            "done enableindex IX_A extra",
            "start disableindex IX_\x1b",
        ] {
            assert!(parse(bad).is_none());
        }
    }

    #[test]
    fn only_known_events_and_simple_table_identifiers_cross_the_pipe() {
        let update = parse("done table dbo.Order_42").unwrap();
        assert_eq!(update.kind, Kind::Completed);
        assert_eq!(update.text, "Process table · dbo.Order_42");
        for bad in [
            "warning provider Password=abc",
            "done table dbo.x extra",
            "start table x.\x1b[31m",
            "done table .x",
            "done unknown",
            "done deploy a.b",
        ] {
            assert!(parse(bad).is_none());
        }
    }
}
