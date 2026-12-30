//! Local SQL analysis. A pending dialog pins the tab and blocks edits, not the event loop.
pub mod review;
pub mod styles;
mod worker;

use crate::app::{Action, App, Dialog};
use serde::Deserialize;
pub(crate) use worker::{Job, Operation, Worker, poll};

const SETUP: &str = "Install or update the SQL helper. See README.";
const FAILED: &str = "SQL analysis failed. Check the SQL helper.";

#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Output {
    Fix {
        comma: usize,
    },
    Styled {
        formatted: String,
        cursor: usize,
        style: styles::Style,
    },
    Diagnostics(Vec<crate::syntax::Diagnostic>),
    Analysis {
        diagnostics: Vec<crate::syntax::Diagnostic>,
        highlights: Vec<crate::editor::highlight::Span>,
    },
    Completion {
        completion: crate::editor::Names,
    },
    Statement {
        start: usize,
        end: usize,
    },
    Format {
        formatted: String,
        cursor: usize,
    },
}

pub struct Pending {
    pub format: bool,
    pub select_only: bool,
    pub job: Job,
    pub source: review::Source,
    pub style: Option<styles::Style>,
}

impl App {
    pub fn sql_tool(&mut self, action: Action) {
        let format = action == Action::FormatSql;
        if self.tab().sqlcmd {
            self.notice = "F7/F8 unavailable in SQLCMD mode. Select SQL and use F5.".into();
            return;
        }
        if format && self.styles.unavailable {
            self.notice = "Cannot read formatter.json. Review with Shift+F7.".into();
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
        let source = review::Source::new(self);
        let range = source.range.clone();
        let style = format
            .then(|| self.styles.chosen(source.profile()).1)
            .filter(|s| *s != styles::Style::STANDARD);
        let operation = if format {
            Operation::Format
        } else {
            Operation::Statement
        };
        self.dialog = Some(Dialog::Sql(Pending {
            format,
            select_only: action == Action::SelectStatement,
            job: if let Some(s) = style {
                self.sql_worker.styled(sql, range, source.caret, s)
            } else {
                self.sql_worker.submit(operation, sql, range)
            },
            source,
            style,
        }));
    }

    pub fn poll_sql_tool(&mut self) {
        let Some(Dialog::Sql(pending)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut pending.job) else {
            return;
        };
        let Some(Dialog::Sql(pending)) = self.dialog.take() else {
            unreachable!()
        };
        let format = pending.format;
        let current = pending.source.current(self);
        let style = pending.style;
        if !current {
            self.notice = "SQL changed. Try again.".into();
            return;
        }
        let result = match result {
            Ok(Output::Styled {
                style: s,
                formatted,
                cursor,
            }) if Some(s) == style => Ok(Output::Format { formatted, cursor }),
            Ok(Output::Format { .. }) if style.is_some() => Err(SETUP.into()),
            other => other,
        };
        match result {
            Err(message) => self.notice = message.into(),
            Ok(Output::Format { formatted, cursor }) if format => {
                self.notice = match self.active().editor.apply_format(&formatted, cursor) {
                    Ok(true) => "SQL formatted. Ctrl+Z in editor to undo.",
                    Ok(false) => "SQL already formatted.",
                    Err(message) => message.message(),
                }
                .into();
            }
            // Only select original editor text. Reuse normal execution, review, history
            // and source line tracking. An invalid range must never fall back to F5.
            Ok(Output::Statement { start, end })
                if !format && self.active().editor.select_statement(start..end) =>
            {
                if pending.select_only {
                    self.notice = "Statement selected · F5 to run selection".into();
                } else {
                    self.act(Action::Run)
                }
            }
            _ => self.notice = FAILED.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the current ScriptDom helper"]
    fn scriptdom_2025_syntax_formatting_and_statement_boundaries() {
        let mut worker = Worker::default();
        for statement in [
            "SELECT * FROM dbo.T WHERE REGEXP_LIKE(n, '^a');",
            "SELECT JSON_OBJECTAGG(n:v) FROM dbo.T;",
            "SELECT JSON_ARRAYAGG(n ORDER BY n) FROM dbo.T;",
            "CREATE JSON INDEX ix ON dbo.T (j);",
            "CREATE VECTOR INDEX ix ON dbo.T (v) WITH (METRIC = 'cosine', TYPE = 'DiskANN');",
            "SELECT * FROM VECTOR_SEARCH(TABLE = dbo.T AS t, COLUMN = v, SIMILAR_TO = @v, METRIC = 'cosine', TOP_N = 5) AS s;",
            "SELECT AI_GENERATE_EMBEDDINGS(N'text' USE MODEL model1);",
        ] {
            let prefix = "SELECT N'🌳';\n";
            let sql = format!("{prefix}{statement}\nSELECT 2;");
            let mut analyze = |op, pos| {
                worker
                    .submit(op, sql.clone(), pos..pos)
                    .blocking_recv()
                    .unwrap()
                    .unwrap()
            };
            assert_eq!(
                analyze(Operation::Diagnostics, 0),
                Output::Diagnostics(vec![]),
                "{statement}"
            );
            let start = prefix.chars().count();
            assert_eq!(
                analyze(Operation::Statement, start + 3),
                Output::Statement {
                    start,
                    end: start + statement.len()
                }
            );
            assert_eq!(
                analyze(Operation::Statement, 2),
                Output::Statement {
                    start: 0,
                    end: start - 1
                }
            );
            let Output::Format { formatted, .. } = analyze(Operation::Format, 0) else {
                panic!("{statement}")
            };
            if statement.starts_with("CREATE VECTOR") {
                assert!(formatted.contains("'cosine'") && formatted.contains("'DiskANN'"));
            }
        }
    }

    #[test]
    #[ignore = "requires the current ScriptDom helper"]
    fn scriptdom_common_statements_keep_spelling_and_format_idempotently() {
        let mut worker = Worker::default();
        let mut format = |sql: &str| {
            let Ok(Output::Format { formatted, .. }) = worker
                .submit(Operation::Format, sql.into(), 0..0)
                .blocking_recv()
                .unwrap()
            else {
                panic!("format refused: {sql}")
            };
            formatted
        };
        for input in [
            "set nocount on;",
            "declare @i int = 0;",
            "select cast(1 as int);",
            "begin tran; rollback tran;",
            "exec dbo.p;",
            "delete from dbo.T where id=2;",
            "create table dbo.T (i int not null, name nvarchar(10));",
            "create proc dbo.p as select 1;",
            "select * from dbo.A a join dbo.B b on a.id=b.id",
            "select * from dbo.A a left join dbo.B b on a.id=b.id;",
            "select sysutcdatetime(),dbo.f();",
            "sp_who2",
        ] {
            for sql in [input.to_owned(), input.to_uppercase()] {
                let out = format(&sql);
                assert_eq!(out, format(&out), "{sql}");
                let upper = out.to_uppercase();
                if upper.contains("JOIN") {
                    assert!(upper.contains("JOIN DBO.B B"));
                }
                if upper.contains("EXEC") {
                    assert!(upper.contains("EXEC DBO.P;"));
                }
                if upper.contains("DBO.F") {
                    assert!(upper.contains("DBO.F()"));
                }
            }
        }
        let sql =
            "set nocount on; /* Keep MyCase */ select cast(N'MiXeD' as nvarchar(20)) as MiXeD;";
        let out = format(sql);
        assert!(
            out.contains("/* Keep MyCase */")
                && out.contains("N'MiXeD'")
                && out.contains("AS MiXeD;")
        );
        assert_eq!(out, format(&out));
    }

    #[test]
    #[ignore = "requires the installed SQL helper"]
    fn scriptdom_boundaries_and_formatting() {
        let mut worker = Worker::default();
        let mut analyze = |sql: &str, range, format: bool| {
            let operation = if format {
                Operation::Format
            } else {
                Operation::Statement
            };
            worker
                .submit(operation, sql.into(), range)
                .blocking_recv()
                .unwrap()
        };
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
        for comments in [
            "-- hi\n",
            "-- hi\n-- second\r\n",
            "-- hi\r\n /* retained */",
            "/* block */ -- hi\n /* mixed\n lines */ ",
        ] {
            let commented = format!("select 1 as id {comments},\nN'A\r\nB' as [Payload]");
            let Ok(Output::Format { formatted, .. }) = analyze(&commented, 0..0, true) else {
                panic!("a line comment before the comma should be preserved")
            };
            assert!(formatted.contains(&format!("SELECT 1 AS id {comments},")));
            assert!(formatted.contains("N'A\r\nB' AS [Payload]"));
        }
        let missing = "No SQL statement here.";
        let nested = "Nested SQL. Select text and use F5.";
        for (text, marker, expected) in [
            ("SELECT 1;\nGO\nSELECT 2;", "GO", missing),
            ("SELECT 1;\n-- SELECT 2;", "--", missing),
            ("SELECT (1;", "1", "Cannot parse SQL. Check the syntax."),
            ("IF 1=0 SELECT 1; ELSE SELECT 2;", "SELECT 2", nested),
            (
                "CREATE PROC dbo.p AS BEGIN SELECT 1; END;",
                "SELECT 1",
                nested,
            ),
        ] {
            let pos = text.find(marker).unwrap();
            assert_eq!(
                analyze(text, pos..pos, false).unwrap_err(),
                expected.into(),
                "{text}"
            );
        }
        assert_eq!(
            analyze("SELECT N'select 1';", 9..17, true).unwrap_err(),
            "Cannot format safely. SQL unchanged.".into()
        );
        // Both directions exceed a pipe buffer. Earlier SQL errors must not
        // leave the parser or the stream in a failed state.
        let large = format!("SELECT N'{}';", "🌲".repeat(32_768));
        assert!(matches!(analyze(&large, 0..0, true),
            Ok(Output::Format { formatted, .. }) if formatted == large));
    }
}
