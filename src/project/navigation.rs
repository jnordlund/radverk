use super::build::{self, Files, Item};
use radverk::storage::{IoContext, Result};
use std::{io::Read, path::PathBuf};
use tokio_util::sync::CancellationToken;
use unicode_segmentation::UnicodeSegmentation;

pub const TYPES: [&str; 4] = ["Table", "View", "Procedure", "Function"];
#[derive(Default)]
pub struct Prompt {
    pub template: Option<usize>,
    pub text: String,
    pub error: &'static str,
}

pub fn draft(kind: usize, text: &str) -> Option<String> {
    let (schema, name) = text.trim().split_once('.').unwrap_or(("dbo", text.trim()));
    if [schema, name].iter().any(|s| {
        s.trim().is_empty()
            || s.encode_utf16().count() > 128
            || s.contains(['.', '[', ']'])
            || s.contains(char::is_control)
    }) {
        return None;
    }
    let id = format!(
        "{}.{}",
        radverk::db::quote(schema.trim()),
        radverk::db::quote(name.trim())
    );
    Some(match kind {
        0 => format!("CREATE TABLE {id} (\n    [Id] int NOT NULL PRIMARY KEY\n);\n"),
        1 => format!("CREATE VIEW {id} AS\nSELECT 1 AS [Id];\n"),
        2 => format!(
            "CREATE PROCEDURE {id}\nAS\nBEGIN\n    SET NOCOUNT ON;\n    SELECT 1 AS [Id];\nEND;\n"
        ),
        _ => format!(
            "CREATE FUNCTION {id} (@Value int)\nRETURNS int\nAS\nBEGIN\n    RETURN @Value;\nEND;\n"
        ),
    })
}

pub struct Matches {
    pub files: Files,
    pub hits: Vec<Item>,
    pub status: &'static str,
}
pub fn search(path: PathBuf, query: String, stop: CancellationToken) -> Result<Matches> {
    let files = build::open(path)?;
    let dir = files.project.parent().unwrap();
    let mut hits = vec![];
    let mut remaining = 64 * 1024 * 1024u64;
    let mut status = "Saved scripts · lexical matches including definitions. Esc returns.";
    let needle = query.to_lowercase();
    for path in &files.scripts {
        if stop.is_cancelled() {
            return Err("Search cancelled.".into());
        }
        let relative = path.strip_prefix(dir).unwrap().to_string_lossy();
        if relative.to_lowercase().contains(&needle) {
            hits.push(Item {
                text: format!("File · {relative}"),
                location: Some((path.clone(), 1, 1)),
            });
        }
        if hits.len() >= 2000 {
            status = "First 2,000 matches only. Refine your search.";
            break;
        }
        const READ: &str = "Cannot read a project script. Check access and UTF-8 encoding.";
        if !path.is_file() || path.canonicalize().io_context(READ)? != *path {
            return Err("Script moved or linked. Reopen the project.".into());
        }
        let limit = remaining.min(2 * 1024 * 1024);
        let mut sql = String::new();
        std::fs::File::open(path)
            .io_context(READ)?
            .take(limit + 1)
            .read_to_string(&mut sql)
            .io_context(READ)?;
        if sql.len() as u64 > limit {
            return Err("Search supports 2 MiB per script and 64 MiB total.".into());
        }
        remaining -= sql.len() as u64;
        let sql = sql.trim_start_matches('\u{feff}');
        let (mut prev, mut line, mut col) = (0, 1, 1);
        for pos in crate::editor::references(sql, &query) {
            for g in sql[prev..pos].graphemes(true) {
                if g.ends_with('\n') {
                    line += 1;
                    col = 1
                } else {
                    col += 1
                }
            }
            prev = pos;
            hits.push(Item {
                text: format!("{relative}:{line}:{col} · {query}"),
                location: Some((path.clone(), line, col)),
            });
            if hits.len() >= 2000 {
                status = "First 2,000 matches only. Refine your search.";
                break;
            }
        }
        if hits.len() >= 2000 {
            break;
        }
    }
    Ok(Matches {
        files,
        hits,
        status,
    })
}
