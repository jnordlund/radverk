//! Read-only metadata for editable scripts. Never submit the generated text here.
use super::{Client, Kind, METADATA, Object, quote};
use crate::storage::Result;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Script {
    Create,
    Alter,
    Drop,
    Exec,
}

impl Script {
    pub fn options(kind: Kind) -> &'static [Self] {
        use Script::*;
        match kind {
            Kind::Table => &[Create, Drop],
            Kind::Procedure => &[Create, Alter, Drop, Exec],
            Kind::View | Kind::Function => &[Create, Alter, Drop],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Create => "CREATE",
            Self::Alter => "ALTER",
            Self::Drop => "DROP",
            Self::Exec => "EXEC",
        }
    }
}

const UNAVAILABLE: &str = "Object changed or unavailable. Refresh Objects.";
const DEFINITION: &str = "Definition unavailable. Check VIEW DEFINITION, encryption or CLR.";
const UNSUPPORTED: &str = "Cannot safely script this definition.";
const TABLE: &str = "Unsupported table features or incomplete metadata.";
const PARAMETERS: &str = "Unsupported parameter or missing type metadata.";

pub enum Generated {
    Sql(String),
    UnsupportedColumn { name: String, datatype: String },
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Procedure => "PROCEDURE",
        Kind::View => "VIEW",
        Kind::Function => "FUNCTION",
        Kind::Table => "TABLE",
    }
}

const LOOKUP: &str = r#"
SELECT o.object_id, RTRIM(o.type),
       CASE WHEN DATALENGTH(m.definition) <= 1048576 THEN m.definition END,
       m.uses_ansi_nulls, m.uses_quoted_identifier, DATALENGTH(m.definition),
       HAS_PERMS_BY_NAME(@P1, 'OBJECT', 'VIEW DEFINITION')
FROM sys.objects o LEFT JOIN sys.sql_modules m ON m.object_id=o.object_id
WHERE o.object_id=OBJECT_ID(@P1) AND o.is_ms_shipped=0
  AND SCHEMA_NAME(o.schema_id) COLLATE Latin1_General_100_BIN2=@P2
  AND o.name COLLATE Latin1_General_100_BIN2=@P3;"#;

pub async fn generate(client: &mut Client, object: &Object, action: Script) -> Result<Generated> {
    generate_checked(client, object, action, None).await
}

pub async fn generate_checked(
    client: &mut Client,
    object: &Object,
    action: Script,
    expected: Option<i32>,
) -> Result<Generated> {
    if !Script::options(object.kind).contains(&action) {
        return Err(UNSUPPORTED.into());
    }
    let name = format!("{}.{}", quote(&object.schema), quote(&object.name));
    let rows = client
        .query(LOOKUP, &[&name, &object.schema, &object.name])
        .await
        .map_err(|_| METADATA)?
        .into_first_result();
    let row = rows.first().ok_or(UNAVAILABLE)?;
    let id = row.get::<i32, _>(0).ok_or(UNAVAILABLE)?;
    if expected.is_some_and(|v| v != id) {
        return Err(UNAVAILABLE.into());
    }
    match (object.kind, row.get::<&str, _>(1).ok_or(UNAVAILABLE)?) {
        (Kind::Table, "U")
        | (Kind::View, "V")
        | (Kind::Procedure, "P" | "PC")
        | (Kind::Function, "FN" | "IF" | "TF" | "FS" | "FT") => {}
        _ => return Err(UNAVAILABLE.into()),
    }
    let sql = match action {
        Script::Drop => format!("DROP {} {name};", kind_name(object.kind)),
        Script::Exec => arguments(client, id, &name).await?,
        Script::Create if object.kind == Kind::Table => {
            if row.get::<i32, _>(6) != Some(1) {
                return Err("CREATE TABLE requires VIEW DEFINITION on this table.".into());
            }
            return table(client, id, &name).await;
        }
        Script::Create | Script::Alter => {
            if row.get::<i64, _>(5).is_some_and(|n| n > 1048576) {
                return Err("Definition exceeds 1 MiB.".into());
            }
            let definition = row.get::<&str, _>(2).ok_or(DEFINITION)?;
            let setting = |i: usize| {
                row.get::<bool, _>(i)
                    .map(|b| if b { "ON" } else { "OFF" })
                    .ok_or(DEFINITION)
            };
            let body = module(definition, object.kind, &name, action)?;
            format!(
                "SET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nGO\n{body}",
                setting(3)?,
                setting(4)?
            )
        }
    };
    validate_script(sql).map(Generated::Sql)
}

fn validate_script(sql: String) -> Result<String> {
    if sql.len() > 1024 * 1024
        || sql
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("Script too large or contains unsupported control characters.".into());
    }
    // CRLF can be part of a SQL literal. Reject bare CR without rewriting the script.
    if sql.split('\r').skip(1).any(|tail| !tail.starts_with('\n')) {
        return Err(UNSUPPORTED.into());
    }
    Ok(sql)
}

// sp_rename can leave the old name in sys.sql_modules. Replace the full
// declaration using the catalog name, without touching the body or its literals.
fn module(text: &str, kind: Kind, name: &str, action: Script) -> Result<String> {
    let start = trivia(text)?;
    let (verb, mut rest) = token(start)?;
    if verb.eq_ignore_ascii_case("CREATE") {
        let (next, after) = token(rest)?;
        if next.eq_ignore_ascii_case("OR") {
            let (alter, tail) = token(after)?;
            if !alter.eq_ignore_ascii_case("ALTER") {
                return Err(UNSUPPORTED.into());
            }
            rest = tail;
        }
    } else if !verb.eq_ignore_ascii_case("ALTER") {
        return Err(UNSUPPORTED.into());
    }
    let (keyword, rest) = token(rest)?;
    let expected = kind_name(kind);
    if !(keyword.eq_ignore_ascii_case(expected)
        || kind == Kind::Procedure && keyword.eq_ignore_ascii_case("PROC"))
    {
        return Err(UNSUPPORTED.into());
    }
    let (_, mut body) = token(rest)?;
    if let Some(after_dot) = trivia(body)?.strip_prefix('.') {
        (_, body) = token(after_dot)?;
    }
    let tail = trivia(body)?;
    if tail.starts_with('.') || tail.starts_with(';') || tail.is_empty() {
        return Err(UNSUPPORTED.into());
    }
    let prefix = &text[..text.len() - start.len()];
    Ok(format!(
        "{prefix}{} {expected} {name}{body}",
        action.label()
    ))
}

fn trivia(mut text: &str) -> Result<&str> {
    loop {
        text = text.trim_start_matches([' ', '\t', '\r', '\n', '\u{feff}']);
        if let Some(line) = text.strip_prefix("--") {
            text = line.split_once('\n').ok_or(UNSUPPORTED)?.1;
        } else if let Some(comment) = text.strip_prefix("/*") {
            let mut depth = 1;
            let mut bytes = comment.bytes().enumerate().peekable();
            loop {
                let (_, c) = bytes.next().ok_or(UNSUPPORTED)?;
                if c == b'/' && bytes.next_if(|(_, b)| *b == b'*').is_some() {
                    depth += 1;
                } else if c == b'*'
                    && let Some((end, _)) = bytes.next_if(|(_, b)| *b == b'/')
                {
                    depth -= 1;
                    if depth == 0 {
                        text = &comment[end + 1..];
                        break;
                    }
                }
            }
        } else {
            return Ok(text);
        }
    }
}

fn token(text: &str) -> Result<(&str, &str)> {
    let text = trivia(text)?;
    if let Some(first @ ('[' | '"')) = text.chars().next() {
        let end = if first == '[' { ']' } else { '"' };
        let mut chars = text.char_indices().skip(1).peekable();
        while let Some((i, c)) = chars.next() {
            if c == end && chars.next_if(|(_, next)| *next == end).is_none() {
                return Ok(text.split_at(i + 1));
            }
        }
        return Err(UNSUPPORTED.into());
    }
    let end = text.find(|c: char| !ident(c)).unwrap_or(text.len());
    if end == 0 {
        return Err(UNSUPPORTED.into());
    }
    Ok(text.split_at(end))
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '@' | '$' | '#')
}

async fn arguments(client: &mut Client, id: i32, name: &str) -> Result<String> {
    let rows = client
        .query(include_str!("script_fields.sql"), &[&id, &true])
        .await
        .map_err(|_| METADATA)?
        .into_first_result();
    let mut declarations = String::new();
    let mut args = Vec::new();
    let mut outputs = Vec::new();
    for row in rows {
        let param = row.get::<&str, _>(0).ok_or(PARAMETERS)?;
        let ty = row.get::<&str, _>(1).ok_or(PARAMETERS)?;
        if !param.starts_with('@') || !param.chars().all(ident) {
            return Err(PARAMETERS.into());
        }
        let output = row.get::<bool, _>(2).ok_or(PARAMETERS)?;
        declarations.push_str(&format!("DECLARE {param} {ty};\n"));
        let suffix = if output {
            outputs.push(format!("{param} AS {}", quote(param)));
            " OUTPUT"
        } else {
            ""
        };
        args.push(format!("    {param} = {param}{suffix}"));
    }
    if args.is_empty() {
        return Ok(format!("EXEC {name};"));
    }
    let mut sql = format!(
        "-- Set input values before running. Uninitialized variables pass NULL.\n\
         -- To use a procedure default, pass DEFAULT or omit the optional argument.\n\
         {declarations}\nEXEC {name}\n{};",
        args.join(",\n")
    );
    if !outputs.is_empty() {
        sql.push_str(&format!("\nSELECT {};", outputs.join(", ")));
    }
    Ok(sql)
}

async fn table(client: &mut Client, id: i32, name: &str) -> Result<Generated> {
    let rows = client
        .query(include_str!("script_fields.sql"), &[&id, &false])
        .await
        .map_err(|_| METADATA)?
        .into_first_result();
    if rows.is_empty() {
        return Err(TABLE.into());
    }
    let mut fields = Vec::new();
    let mut review_nullability = false;
    for row in rows {
        let col = row
            .get::<&str, _>(0)
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or(TABLE)?;
        let Some(definition) = row.get::<&str, _>(1) else {
            if let Some(datatype @ ("text" | "ntext" | "vector")) = row.get::<&str, _>(3) {
                return Ok(Generated::UnsupportedColumn {
                    name: quote(col),
                    datatype: datatype.into(),
                });
            }
            return Err(TABLE.into());
        };
        review_nullability |= row.get::<bool, _>(4) == Some(true);
        fields.push(format!("{} {definition}", quote(col)));
    }
    let constraints = client
        .query(include_str!("script_constraints.sql"), &[&id])
        .await
        .map_err(|_| TABLE)?
        .into_first_result();
    for row in constraints {
        fields.push(row.get::<&str, _>(0).ok_or(TABLE)?.to_owned());
    }
    let warning = if review_nullability {
        "-- Review computed column nullability. SQL Server can infer it from primary key declarations.\n"
    } else {
        ""
    };
    validate_script(format!(
        "{warning}-- Columns and constraints only. Review indexes, triggers and storage separately.\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;\nGO\nCREATE TABLE {name} (\n    {}\n);",
        fields.join(",\n    ")
    )).map(Generated::Sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_scripts_keep_mixed_line_endings_in_literals() {
        let sql = "SET ANSI_NULLS ON;\nGO\nALTER VIEW [s].[v] AS\r\nSELECT N'A\r\nB\nC' AS v;\r\n";
        assert_eq!(validate_script(sql.into()).unwrap(), sql);
    }

    #[test]
    fn generated_script_limit_counts_both_bytes_of_crlf() {
        let mut sql = " ".repeat(1024 * 1024 - 2);
        sql.push_str("\r\n");
        assert!(validate_script(sql.clone()).is_ok());
        sql.push(' ');
        assert!(validate_script(sql).is_err());
    }

    #[test]
    fn generated_scripts_reject_unpaired_cr_and_unsupported_controls() {
        for sql in [
            "SELECT 1\r",
            "A\rB",
            "A\r\r\nB",
            "A\r\nB\rC",
            "A\0B",
            "A\u{1b}B",
        ] {
            assert!(validate_script(sql.into()).is_err(), "{sql:?}");
        }
    }

    #[test]
    fn rewrite_only_the_module_declaration() {
        let intro = "-- CREATE PROC untouched\n/* a /* nested */ comment */\n";
        let signature = " @x int AS SELECT N'CREATE PROC old', @x; -- ALTER\n";
        for head in [
            "crEate /* hi */ OR -- why\n Alter PROC [old]]schema] . [old.]]name]",
            "alter procedure old",
            "CREATE PROCEDURE \"old\"\"schema\".\"old.name\"",
        ] {
            let text = format!("{intro}{head}{signature}");
            assert_eq!(
                module(&text, Kind::Procedure, "[dbo].[new]]name]", Script::Alter).unwrap(),
                format!("{intro}ALTER PROCEDURE [dbo].[new]]name]{signature}")
            );
        }
        assert_eq!(
            module(
                "ALTER VIEW v AS SELECT 1 AS id",
                Kind::View,
                "[s].[v]",
                Script::Create
            )
            .unwrap(),
            "CREATE VIEW [s].[v] AS SELECT 1 AS id"
        );
        assert_eq!(
            module(
                "CREATE FUNCTION f() RETURNS int AS BEGIN RETURN 1 END",
                Kind::Function,
                "[s].[f]",
                Script::Alter
            )
            .unwrap(),
            "ALTER FUNCTION [s].[f]() RETURNS int AS BEGIN RETURN 1 END"
        );
    }

    #[test]
    fn reject_ambiguous_or_incomplete_declarations() {
        for text in [
            "/* never ends",
            "CREATE PROC [oops AS SELECT 1",
            "CREATE VIEW v AS SELECT 1 AS id",
            "EXEC p",
            "ALTER PROC x.y.z AS SELECT 1",
            "CREATE PROCEDURE p;2 AS SELECT 1",
            "CREATE PROC p",
        ] {
            assert!(
                module(text, Kind::Procedure, "[dbo].[p]", Script::Alter).is_err(),
                "{text}"
            );
        }
    }
}
