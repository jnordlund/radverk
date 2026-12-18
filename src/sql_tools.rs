//! Local SQL analysis. A pending dialog pins the tab and blocks edits, not the event loop.
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use radverk::storage::Result;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io::Write,
    ops::Range,
    process::{Command, Stdio},
};

const SETUP: &str = "Install the SQL helper. See README.";
const FAILED: &str = "SQL analysis failed. Check the SQL helper.";

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Output {
    Statement { start: usize, end: usize },
    Format { formatted: String, cursor: usize },
}

fn analyze(sql: &str, range: Range<usize>, format: bool) -> Result<Output> {
    invoke(sql, if format { "format" } else { "statement" }, range)
}

pub(super) fn diagnostics(sql: &str) -> Result<Vec<crate::syntax::Diagnostic>> {
    invoke(sql, "diagnostics", 0..0)
}

fn invoke<T: DeserializeOwned>(sql: &str, operation: &str, range: Range<usize>) -> Result<T> {
    let program = radverk::helper::Helper::Sql.executable().ok_or(SETUP)?;
    let mut child = Command::new(program)
        .arg(operation)
        .arg(range.start.to_string())
        .arg(range.end.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| SETUP)?;
    if child
        .stdin
        .take()
        .unwrap()
        .write_all(sql.as_bytes())
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(FAILED);
    }
    let result = child.wait_with_output().map_err(|_| FAILED)?;
    match result.status.code() {
        Some(0) => serde_json::from_slice(&result.stdout).map_err(|_| FAILED),
        Some(2) => Err("No SQL statement here."),
        Some(3) => Err("Cannot parse SQL. Check the syntax."),
        Some(4) => Err("Cannot format safely. SQL unchanged."),
        Some(5) => Err("Nested SQL. Select text and use F5."),
        _ => Err(FAILED),
    }
}

pub struct Pending {
    pub format: bool,
    pub job: Option<Job<Output>>,
}

impl App {
    pub fn sql_tool(&mut self, format: bool) {
        if self.tab().sqlcmd {
            self.notice = "F7/F8 unavailable in SQLCMD mode. Select SQL and use F5.".into();
            return;
        }
        let tab = self.active();
        tab.editor.choices.clear();
        if !format && tab.editor.has_selection() {
            self.notice = "Clear selection or run it with F5.".into();
            return;
        }
        if !format
            && (tab.query.run.is_some()
                || tab.read.is_some()
                || tab.cell.pending.is_some()
                || tab.job.is_some())
        {
            self.notice = "A request is still running".into();
            return;
        }
        let sql = tab.editor.text();
        if sql.trim().is_empty() {
            self.notice = "No SQL here.".into();
            return;
        }
        let range = tab.editor.range();
        self.dialog = Some(Dialog::Sql(Pending {
            format,
            job: Some(start(move || analyze(&sql, range, format))),
        }));
    }

    pub fn poll_sql_tool(&mut self) {
        let Some(Dialog::Sql(pending)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut pending.job) else {
            return;
        };
        let format = pending.format;
        self.dialog = None;
        match result {
            Err(message) => self.notice = message.into(),
            Ok(Output::Format { formatted, cursor }) if format => {
                self.notice = match self.active().editor.apply_format(&formatted, cursor) {
                    Ok(true) => "SQL formatted. Ctrl+Z in editor to undo.",
                    Ok(false) => "SQL already formatted.",
                    Err(message) => message,
                }
                .into();
            }
            // Only select original editor text. Reuse normal execution, review, history
            // and source line tracking. An invalid range must never fall back to F5.
            Ok(Output::Statement { start, end })
                if !format && self.active().editor.select_statement(start..end) =>
            {
                self.act(Action::Run)
            }
            _ => self.notice = FAILED.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the installed SQL helper"]
    fn scriptdom_boundaries_and_formatting() {
        let prefix = "SELECT N'🌲;''GO';\nGO\n/* ; /* GO */ */ SELECT 1\n";
        let statement = "select  2 as [a;b] from dbo.T where id=4;";
        let sql = format!("{prefix}{statement} SELECT 3;");
        let offset = prefix.chars().count();
        let pos = offset + 10;
        let Ok(Output::Statement { start, end }) = analyze(&sql, pos..pos, false) else {
            panic!()
        };
        assert_eq!(start..end, offset..offset + statement.len());
        let Ok(Output::Format { formatted, .. }) = analyze(&sql, start..end, true) else {
            panic!()
        };
        assert_eq!(formatted, "SELECT 2 AS [a;b]\nFROM dbo.T\nWHERE id = 4;");
        let Ok(Output::Format { formatted, cursor }) = analyze(&sql, pos..pos, true) else {
            panic!()
        };
        assert!(formatted.contains("N'🌲;''GO'") && formatted.contains("/* ; /* GO */ */"));
        assert!(
            matches!(analyze(&formatted,cursor..cursor,false),Ok(Output::Statement {start,end})
            if formatted.chars().skip(start).take(end-start).collect::<String>().starts_with("SELECT 2"))
        );
        for (text, marker) in [
            ("SELECT 1;\nGO\nSELECT 2;", "GO"),
            ("SELECT 1;\n-- SELECT 2;", "--"),
            ("SELECT (1;", "1"),
            ("IF 1=0 SELECT 1; ELSE SELECT 2;", "SELECT 2"),
            ("CREATE PROC dbo.p AS BEGIN SELECT 1; END;", "SELECT 1"),
        ] {
            let pos = text.find(marker).unwrap();
            assert!(analyze(text, pos..pos, false).is_err(), "{text}");
        }
        assert!(analyze("SELECT N'select 1';", 9..17, true).is_err());
    }
}
