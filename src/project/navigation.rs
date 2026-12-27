use super::build::{self, Files};
use radverk::storage::{IoContext, Result};
use sha2::{Digest, Sha256};
use std::{io::Read, path::PathBuf};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
pub struct Jump {
    pub line: usize,
    pub column: usize,
    pub version: Option<[u8; 32]>,
}

pub struct Hit {
    pub text: String,
    pub path: PathBuf,
    pub jump: Jump,
}

pub fn version(sql: &str) -> [u8; 32] {
    Sha256::digest(sql.as_bytes()).into()
}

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
    pub hits: Vec<Hit>,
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
            hits.push(Hit {
                text: format!("File · {relative}"),
                path: path.clone(),
                jump: Jump {
                    line: 1,
                    column: 1,
                    version: None,
                },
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
        let mut digest = None;
        let mut prev = 0;
        let mut cursor = edtui::Index2::new(0, 0);
        let text = sql.strip_prefix('\u{feff}').unwrap_or(&sql);
        for pos in crate::editor::references(text, &query) {
            cursor = crate::editor::end_of(cursor, &text[prev..pos]);
            prev = pos;
            let (line, column) = (cursor.row + 1, cursor.col + 1);
            hits.push(Hit {
                text: format!("{relative}:{line}:{column} · {query}"),
                path: path.clone(),
                jump: Jump {
                    line,
                    column,
                    version: Some(*digest.get_or_insert_with(|| version(&sql))),
                },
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
