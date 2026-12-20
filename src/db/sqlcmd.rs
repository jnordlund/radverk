//! Local, opt-in SQLCMD subset. Never run commands or consult environment variables.
use super::batches::{self, Lexer};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINES: usize = 200_000;
const MAX_FILES: usize = 256;
const MAX_DEPTH: usize = 32;

#[derive(Debug)]
pub struct Script {
    pub sql: String,
    pub sources: Sources,
    pub batches: usize,
}

#[derive(Debug, Default)]
pub struct Sources {
    pub root: Option<PathBuf>,
    pub includes: Vec<(PathBuf, String)>,
    // File zero is the editor. Each inclusion owns the exact source used for this run.
    lines: Vec<(usize, usize)>,
}

impl Sources {
    pub fn location(&self, expanded_line: usize) -> Option<(usize, usize)> {
        self.lines.get(expanded_line.checked_sub(1)?).copied()
    }

    pub fn label(&self, id: usize) -> String {
        if id == 0 {
            self.root
                .as_ref()
                .map_or_else(|| "Editor".into(), |path| path.display().to_string())
        } else {
            self.includes[id - 1].0.display().to_string()
        }
    }
}

#[derive(Default)]
struct Processor {
    vars: HashMap<String, String>,
    stack: Vec<PathBuf>,
    lexer: Lexer,
    sources: Sources,
    sql: String,
    bytes: usize,
    expanded: usize,
}

pub fn expand(
    text: &str,
    path: Option<&Path>,
    base: &Path,
    first_line: usize,
) -> Result<Script, String> {
    let mut p = Processor {
        bytes: text.len(),
        ..Default::default()
    };
    if text.len() > MAX_BYTES {
        return Err("SQLCMD input exceeds 8 MiB".into());
    }
    p.sources.root = path.map(Path::to_owned);
    if let Some(path) = path {
        p.stack
            .push(path.canonicalize().unwrap_or_else(|_| path.to_owned()));
    }
    p.process(
        text,
        path.and_then(Path::parent).unwrap_or(base),
        0,
        first_line,
    )?;
    let batches = batches::split(&p.sql, 1).len();
    if batches == 0 {
        return Err("No SQL batches to run".into());
    }
    Ok(Script {
        sql: p.sql,
        sources: p.sources,
        batches,
    })
}

impl Processor {
    fn process(
        &mut self,
        text: &str,
        dir: &Path,
        id: usize,
        first_line: usize,
    ) -> Result<(), String> {
        // line() appends LF. Keep any preceding CR, including inside literals.
        let lines = text.trim_start_matches('\u{feff}').split_terminator('\n');
        for (i, raw) in lines.enumerate() {
            let number = first_line + i;
            self.line(raw, dir, id, number)
                .map_err(|e| format!("{}:{number} · {e}", self.sources.label(id)))?;
        }
        Ok(())
    }

    fn line(&mut self, raw: &str, dir: &Path, id: usize, number: usize) -> Result<(), String> {
        let text = self.substitute(raw)?;
        let code = text.trim_start();
        if self.lexer.outside_token() && (code.starts_with(':') || code.starts_with("!!")) {
            let (command, args) = words(code);
            if command.eq_ignore_ascii_case(":setvar") {
                let (name, value) = words(args);
                if name.is_empty() || name.contains(['"', '$', '(', ')']) {
                    return Err("Invalid :setvar name".into());
                }
                let key = name.to_lowercase();
                if value.is_empty() {
                    self.vars.remove(&key);
                } else {
                    self.vars.insert(key, argument(value)?);
                }
                return Ok(());
            }
            if command.eq_ignore_ascii_case(":r") {
                let file = argument(args)?;
                if file.is_empty() {
                    return Err("Missing :r path".into());
                }
                return self.include(&dir.join(file));
            }
            return Err(format!("Unsupported SQLCMD directive {command}"));
        }
        // These SQLCMD commands also have forms without the colon. Never let
        // an unsupported batch repeat or exit reach the server as ordinary SQL.
        if self.lexer.outside_token() {
            let (command, args) = words(code.split_once("--").map_or(code, |(sql, _)| sql));
            if (command.eq_ignore_ascii_case("GO") && !args.is_empty())
                || ["QUIT", "EXIT", "RESET", "ED"]
                    .iter()
                    .any(|s| command.eq_ignore_ascii_case(s))
                || command
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("EXIT("))
            {
                return Err(format!("Unsupported SQLCMD directive {command}"));
            }
        }
        self.lexer.separator(&text);
        if self.sources.lines.len() >= MAX_LINES {
            return Err("SQLCMD exceeds 200,000 lines".into());
        }
        self.sources.lines.push((id, number));
        self.sql.push_str(&text);
        self.sql.push('\n');
        Ok(())
    }

    fn substitute(&mut self, mut raw: &str) -> Result<String, String> {
        let mut out = String::new();
        while let Some((prefix, rest)) = raw.split_once("$(") {
            let (name, tail) = rest.split_once(')').ok_or("Unclosed SQLCMD variable")?;
            let value = self
                .vars
                .get(&name.to_lowercase())
                .ok_or_else(|| format!("Undefined variable $({name})"))?;
            self.expanded += prefix.len() + value.len();
            if self.expanded > MAX_BYTES {
                return Err("SQLCMD expansion exceeds 8 MiB".into());
            }
            out.push_str(prefix);
            out.push_str(value);
            raw = tail;
        }
        self.expanded += raw.len() + 1;
        if self.expanded > MAX_BYTES {
            return Err("SQLCMD expansion exceeds 8 MiB".into());
        }
        out.push_str(raw);
        Ok(out)
    }

    fn include(&mut self, path: &Path) -> Result<(), String> {
        if self.stack.len() >= MAX_DEPTH || self.sources.includes.len() >= MAX_FILES {
            return Err("SQLCMD include limit reached (32 levels, 256 files)".into());
        }
        let unreadable =
            |e| crate::storage::Error::io("Cannot read UTF-8 include file.", e).to_string();
        let path = path.canonicalize().map_err(unreadable)?;
        if self.stack.contains(&path) {
            return Err(format!("Circular include: {}", path.display()));
        }
        if !path.metadata().map_err(unreadable)?.is_file() {
            return Err("Choose a regular SQLCMD include file.".into());
        }
        let mut text = String::new();
        let mut reader = File::open(&path)
            .map_err(unreadable)?
            .take((MAX_BYTES - self.bytes + 1) as u64);
        self.bytes += reader.read_to_string(&mut text).map_err(unreadable)?;
        if self.bytes > MAX_BYTES {
            return Err("SQLCMD input exceeds 8 MiB".into());
        }
        self.stack.push(path.clone());
        self.sources.includes.push((path.clone(), String::new()));
        let id = self.sources.includes.len();
        self.process(&text, path.parent().unwrap(), id, 1)?;
        self.sources.includes[id - 1].1 = text;
        self.stack.pop();
        Ok(())
    }
}

fn words(s: &str) -> (&str, &str) {
    let s = s.trim();
    s.split_once(char::is_whitespace)
        .map_or((s, ""), |(word, rest)| (word, rest.trim_start()))
}

fn argument(s: &str) -> Result<String, String> {
    if let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        if !inner.replace("\"\"", "").contains('"') {
            return Ok(inner.replace("\"\"", "\""));
        }
    } else if !s.contains('"') && !s.contains(char::is_whitespace) {
        return Ok(s.to_owned());
    }
    Err("Expected one argument. Quote values and paths with spaces.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn nested_includes_share_variables_and_preserve_locations() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("Seed Data")).unwrap();
        fs::write(
            root.join("Seed Data/one.sql"),
            ":r two.sql\n:setvar name \"Åby centrum\"",
        )
        .unwrap();
        fs::write(
            root.join("Seed Data/two.sql"),
            "\u{feff}SELECT '$(NAME)'\r\nGO",
        )
        .unwrap();
        let script = expand(":SetVar name Malmö\n:setvar folder \"Seed Data\"\n:R \"$(folder)/one.sql\"\nSELECT N'$(Name)'", Some(&root.join("deploy.sql")), Path::new("/"), 7).unwrap();
        assert_eq!(script.sql, "SELECT 'Malmö'\r\nGO\nSELECT N'Åby centrum'\n");
        assert_eq!(script.batches, 2);
        assert_eq!(script.sources.lines, [(2, 1), (2, 2), (0, 10)]);
    }

    #[test]
    fn line_endings_survive_substitution_and_includes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("child.sql"), "SELECT N'C\r\nD';\n").unwrap();
        let sql = ":setvar name A\r\nSELECT N'$(name)\r\nB';\nGO\r\n:r child.sql\r\n";
        let script = expand(sql, None, dir.path(), 1).unwrap();
        assert_eq!(script.sql, "SELECT N'A\r\nB';\nGO\r\nSELECT N'C\r\nD';\n");
        assert_eq!(script.batches, 2);
        assert_eq!(
            script.sources.lines,
            [(0, 2), (0, 3), (0, 4), (1, 1), (1, 2)]
        );
    }

    #[test]
    fn lexical_context_and_repeated_includes() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.sql"), "SELECT 1").unwrap();
        let sql =
            "/* /* nested */\n:r missing\n*/\nSELECT 'str\n:!! test\nGO\n'\n:r a.sql\n:r a.sql";
        let script = expand(sql, None, temp.path(), 1).unwrap();
        assert_eq!(script.batches, 1);
        assert!(script.sql.ends_with("SELECT 1\nSELECT 1\n"));
        assert_eq!(script.sources.includes.len(), 2);
    }

    #[test]
    fn limits_apply_to_the_entire_tree_and_expansion() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("empty.sql"), "").unwrap();
        let too_many = ":r empty.sql\n".repeat(MAX_FILES + 1);
        assert!(
            expand(&too_many, None, dir.path(), 1)
                .unwrap_err()
                .contains("limit")
        );
        let growth = format!(
            ":setvar v {}\nSELECT {}",
            "x".repeat(8192),
            "$(v)".repeat(1024)
        );
        assert!(
            expand(&growth, None, dir.path(), 1)
                .unwrap_err()
                .contains("expansion")
        );
    }

    #[test]
    fn rejects_cycles_unreadable_files_commands_and_unresolved_values() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.sql"), ":r b.sql").unwrap();
        fs::write(temp.path().join("b.sql"), ":r ./a.sql").unwrap();
        fs::write(temp.path().join("bad.sql"), [255]).unwrap();
        for (tail, expected) in [
            (":r a.sql", "Circular"),
            (":r bad.sql", "UTF-8"),
            (":r missing", "File or directory not found"),
            (":connect elsewhere", "Unsupported"),
            ("GO 2 -- repeat", "Unsupported"),
            ("EXIT(SELECT 1)", "Unsupported"),
            ("!! echo", "Unsupported"),
            (":!! echo", "Unsupported"),
            (":setvar foo 1\n:setvar foo\nSELECT $(foo)", "Undefined"),
            ("SELECT $(PATH)", "Undefined"),
            (":r \"unterminated", "Quote"),
            (":setvar name two words", "Quote"),
        ] {
            let error = expand(&format!("SELECT 1\nGO\n{tail}"), None, temp.path(), 1).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}
