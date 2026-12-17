//! Only structured, non-sensitive activity crosses the helper boundary.
use std::{sync::mpsc::SyncSender, time::Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Phase,
    Info,
    Completed,
    Warning,
    Error,
}

pub struct Update {
    pub at: Instant,
    pub kind: Kind,
    pub text: String,
}

impl Update {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            at: Instant::now(),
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
    let mut fields = line.split(' ');
    let kind = match fields.next()? {
        "start" => Kind::Info,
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
        "table" => "Process table",
        "create" => "Create table",
        "step" => "DacFx step",
        "provider" => "DacFx reported an issue",
        _ => return None,
    };
    let mut text = label.to_owned();
    if let Some(name) = fields.next() {
        let (schema, table) = name.split_once('.')?;
        if !matches!(code, "table" | "create" | "extract")
            || fields.next().is_some()
            || ![schema, table].iter().all(|s| {
                !s.is_empty()
                    && s.len() <= 128
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            return None;
        }
        text.push_str(" · ");
        text.push_str(name);
    }
    Some(Update::new(kind, text))
}

#[cfg(test)]
mod tests {
    use super::*;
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
