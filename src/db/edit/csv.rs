//! Build one parameterized, all-or-nothing insert from a bounded CSV snapshot.
use super::*;
use crate::storage::IoContext;
pub mod create;
use std::{
    fmt::Write,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;
const MAX_CELLS: usize = 250_000;
const MAX_COLUMNS: usize = 1024;
const FILE_ERROR: &str = "Cannot read CSV file.";
const CSV_ERROR: &str = "Invalid CSV quoting or delimiter.";

fn read(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).io_context(FILE_ERROR)?;
    if !meta.is_file() {
        return Err("Choose a regular CSV file.".into());
    }
    let mut data = String::new();
    fs::File::open(path)
        .io_context(FILE_ERROR)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut data)
        .io_context("Cannot read CSV as UTF-8.")?;
    if data.len() as u64 > MAX_BYTES {
        return Err("CSV exceeds 8 MiB.".into());
    }
    Ok(data)
}

// A blank line holds no record. Editors and spreadsheets often leave one at
// the end, and in a one-column file it would otherwise become a NULL or empty
// row. Quote an empty value ("") to import one.
fn skip_blank_lines(input: &mut &str) {
    while let Some(rest) = input
        .strip_prefix('\n')
        .or_else(|| input.strip_prefix("\r\n"))
        .or_else(|| input.strip_prefix('\r'))
    {
        *input = rest;
    }
}

// Preserve quoting: the CSV writer emits SQL NULL unquoted and text "NULL" quoted.
// Append detects the separator in the header. Create supplies it explicitly.
fn record(
    input: &mut &str,
    delimiter: &mut Option<char>,
    empty_null: bool,
) -> std::result::Result<Vec<Option<String>>, String> {
    let mut values = Vec::new();
    loop {
        if values.len() >= MAX_COLUMNS {
            return Err("Too many CSV columns.".into());
        }
        let quoted = input.starts_with('"');
        let value = if quoted {
            *input = &input[1..];
            let mut value = String::new();
            loop {
                let (part, rest) = input
                    .split_once('"')
                    .ok_or_else(|| format!("column {}: {CSV_ERROR}", values.len() + 1))?;
                value.push_str(part);
                *input = rest;
                if !rest.starts_with('"') {
                    break;
                }
                value.push('"');
                *input = &rest[1..];
            }
            value
        } else {
            let end = input
                .find(|c| {
                    matches!(c, '\r' | '\n' | '"')
                        || delimiter.map_or(matches!(c, ',' | ';'), |d| c == d)
                })
                .unwrap_or(input.len());
            let (value, rest) = input.split_at(end);
            *input = rest;
            value.to_owned()
        };
        values.push(
            (quoted || (value != "NULL" && (!empty_null || !value.is_empty()))).then_some(value),
        );
        match input.chars().next() {
            None => break,
            Some('\r' | '\n') => {
                *input = input.strip_prefix("\r\n").unwrap_or(&input[1..]);
                break;
            }
            Some(c) if *delimiter == Some(c) || (delimiter.is_none() && matches!(c, ',' | ';')) => {
                *delimiter = Some(c);
                *input = &input[c.len_utf8()..];
            }
            _ => return Err(format!("column {}: {CSV_ERROR}", values.len())),
        }
    }
    Ok(values)
}

pub struct CsvPlan {
    path: PathBuf,
    source: String,
    plan: Plan,
    pub count: usize,
}

impl CsvPlan {
    pub fn review(&self) -> &str {
        &self.plan.review
    }

    pub fn save(self, profile: &Profile, login: Login) -> Result<()> {
        if read(&self.path)? != self.source {
            return Err("CSV changed. Nothing sent. Reload and review again.".into());
        }
        write_once(profile, login, async move |db| self.apply(db).await)
    }

    pub async fn apply(self, db: &mut Client) -> Result<()> {
        self.plan.commit(db).await
    }
}

impl Table {
    pub fn prepare_csv(self: &Arc<Self>, path: PathBuf) -> std::result::Result<CsvPlan, String> {
        self.insert?;
        let path = crate::expand_home(path)?;
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Err("Use a .csv file name.".into());
        }
        let source = read(&path)?;
        let mut input = source.strip_prefix('\u{feff}').unwrap_or(&source);
        let mut delimiter = None;
        skip_blank_lines(&mut input);
        let header = record(&mut input, &mut delimiter, false)?;
        let mut seen = std::collections::HashSet::new();
        let mut fields = vec![];
        let mut names = vec![];
        for name in header {
            let name = name.as_deref().unwrap_or("NULL");
            if name.is_empty() {
                return Err("CSV header contains an empty column name.".into());
            }
            let field = self
                .writable_inputs()
                .find(|f| f.name == name && f.supported())
                .ok_or_else(|| {
                    format!(
                        "CSV column {} must match a writable column exactly.",
                        fields.len() + 1
                    )
                })?;
            if !seen.insert(&field.name) {
                return Err(format!("Duplicate CSV column {}.", quote(name)));
            }
            fields.push(field);
            names.push(quote(name));
        }
        let mut omitted = vec![];
        for f in self.writable_inputs().filter(|f| !seen.contains(&f.name)) {
            if !f.nullable && !f.has_default {
                return Err(format!("Missing required column {}.", quote(&f.name)));
            }
            omitted.push(quote(&f.name));
        }
        delimiter.get_or_insert(',');
        let mut count = 0;
        let mut payload = String::from("[");
        let mut sample = String::new();
        loop {
            skip_blank_lines(&mut input);
            if input.is_empty() {
                break;
            }
            if count >= MAX_ROWS || (count + 1) * fields.len() > MAX_CELLS {
                return Err("CSV exceeds 10,000 rows or 250,000 cells.".into());
            }
            count += 1;
            let mut row = record(&mut input, &mut delimiter, false)
                .map_err(|e| format!("Data row {count}: {e}"))?;
            if row.len() != fields.len() {
                return Err(format!(
                    "Data row {count}: expected {} fields, found {}.",
                    fields.len(),
                    row.len()
                ));
            }
            for (field, value) in fields.iter().zip(&mut row) {
                field
                    .bind(value.as_deref())
                    .map_err(|e| format!("Data row {count}, {}: {e}", quote(&field.name)))?;
                if let Some(s) = value {
                    // Normalize every accepted spelling before SQL Server converts the text.
                    if field.kind == "uniqueidentifier" {
                        *s = uuid::Uuid::parse_str(s)
                            .map_err(|_| "Invalid GUID.")?
                            .to_string();
                    } else if field.kind == "bit" {
                        *s = if matches!(s.as_str(), "1" | "true") {
                            "1"
                        } else {
                            "0"
                        }
                        .into();
                    }
                }
            }
            if count <= 5 {
                write!(sample, "\n{count}   ").unwrap();
                for (i, v) in row.iter().enumerate() {
                    if i > 0 {
                        sample.push_str(" | ");
                    }
                    if let Some(s) = v {
                        write!(sample, "{s:?}").unwrap();
                    } else {
                        sample.push_str("NULL");
                    }
                }
            }
            if count > 1 {
                payload.push(',');
            }
            payload.push_str(&serde_json::to_string(&row).map_err(|_| "Cannot encode CSV data.")?);
        }
        if count == 0 {
            return Err("CSV has no data rows.".into());
        }
        payload.push(']');
        let columns = names.join(", ");
        let statement = insert_statement(&self.name, &columns, fields.len(), "OUTPUT 1 AS changed");
        let defaults = if omitted.is_empty() {
            String::new()
        } else {
            format!("\nDefault or NULL: {}", omitted.join(", "))
        };
        let review = format!(
            "File  {path:?}\nColumns  {columns}{defaults}\n\nSample ({} of {count}){sample}\n\n{statement}",
            count.min(5)
        );
        Ok(CsvPlan {
            path,
            source,
            count,
            plan: Plan {
                table: self.clone(),
                operation: Operation::Import(count),
                statement,
                review,
                key: String::new(),
                key_count: 0,
                params: vec![Box::new(payload)],
            },
        })
    }
}

fn insert_statement(table: &str, columns: &str, count: usize, output: &str) -> String {
    let aliases = (0..count).map(|i| format!("[c{i}]")).collect::<Vec<_>>();
    let schema = aliases
        .iter()
        .enumerate()
        .map(|(i, a)| format!("{a} nvarchar(max) 'strict $[{i}]'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "INSERT INTO {table} ({columns})\n{output}\nSELECT {} FROM OPENJSON(@P1) WITH ({schema});",
        aliases.join(", ")
    )
}
