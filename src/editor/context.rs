//! Lightweight completion context, never used to split or execute SQL.
use std::ops::Range;

struct Token {
    start: usize,
    end: usize,
    name: String,
    quoted: bool,
}

impl Token {
    fn is(&self, word: &str) -> bool {
        !self.quoted && self.name.eq_ignore_ascii_case(word)
    }

    fn identifier(&self) -> bool {
        self.quoted || self.name.starts_with(word_char)
    }
}

pub(super) fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '#' | '@')
}

fn tokens(sql: &str, cursor: usize) -> Option<Vec<Token>> {
    let mut result = Vec::new();
    let mut chars = sql.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut quoted = false;
        let name = match c {
            '-' if chars.next_if(|&(_, v)| v == '-').is_some() => {
                while chars.next_if(|&(_, v)| v != '\n').is_some() {}
                if start < cursor && cursor <= chars.peek().map_or(sql.len(), |t| t.0) {
                    return None;
                }
                continue;
            }
            '/' if chars.next_if(|&(_, v)| v == '*').is_some() => {
                let mut depth = 1;
                while let Some((_, ch)) = chars.next() {
                    if ch == '/' && chars.next_if(|&(_, v)| v == '*').is_some() {
                        depth += 1;
                    }
                    if ch == '*' && chars.next_if(|&(_, v)| v == '/').is_some() {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                let end = chars.peek().map_or(sql.len(), |t| t.0);
                if start < cursor && (cursor < end || (cursor == end && depth != 0)) {
                    return None;
                }
                continue;
            }
            '\'' | '[' | '"' => {
                let close = if c == '[' { ']' } else { c };
                let mut value = String::new();
                let mut closed = false;
                while let Some((_, ch)) = chars.next() {
                    if ch == close && chars.next_if(|&(_, v)| v == close).is_none() {
                        closed = true;
                        break;
                    }
                    value.push(ch);
                }
                let end = chars.peek().map_or(sql.len(), |t| t.0);
                if c == '\'' {
                    if start < cursor && (cursor < end || (cursor == end && !closed)) {
                        return None;
                    }
                    String::new()
                } else {
                    quoted = true;
                    value
                }
            }
            c if word_char(c) => {
                while chars.next_if(|&(_, v)| word_char(v)).is_some() {}
                let end = chars.peek().map_or(sql.len(), |t| t.0);
                sql[start..end].to_owned()
            }
            _ => c.to_string(),
        };
        let end = chars.peek().map_or(sql.len(), |t| t.0);
        let go = !quoted
            && name.eq_ignore_ascii_case("go")
            && sql[..start].rsplit('\n').next()?.trim().is_empty()
            && sql[end..]
                .split('\n')
                .next()?
                .split("--")
                .next()?
                .trim()
                .is_empty();
        if go || c == ';' {
            if start >= cursor {
                break;
            }
            result.clear();
            continue;
        }
        result.push(Token {
            start,
            end,
            name,
            quoted,
        });
    }
    Some(result)
}

// Bind a nested SELECT to its own FROM list. Function arguments and grouping
// parentheses still use the enclosing query.
fn query_scope(tokens: &[Token], cursor: usize) -> &[Token] {
    let mut openings = Vec::new();
    for (i, t) in tokens
        .iter()
        .enumerate()
        .take_while(|(_, t)| t.start < cursor)
    {
        if t.is("(") {
            openings.push(i);
        }
        if t.is(")") {
            openings.pop();
        }
    }
    let Some(start) = openings
        .into_iter()
        .rev()
        .map(|i| i + 1)
        .find(|&i| tokens.get(i).is_some_and(|t| t.is("SELECT")))
    else {
        return tokens;
    };
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate().skip(start) {
        if t.is("(") {
            depth += 1;
        }
        if t.is(")") {
            if depth == 0 {
                return &tokens[start..i];
            }
            depth -= 1;
        }
    }
    &tokens[start..]
}

pub(super) struct Source {
    pub schema: Option<String>,
    pub table: String,
    pub alias: Option<String>,
}

pub(super) struct Context {
    pub replace: Range<usize>,
    pub prefix: String,
    pub qualifiers: Vec<String>,
    pub sources: Vec<Source>,
    pub table: bool,
    pub join: bool,
}

impl Context {
    pub fn parse(sql: &str, cursor: usize) -> Option<Self> {
        let tokens = tokens(sql, cursor)?;
        let tokens = query_scope(&tokens, cursor);
        let mut replace = cursor..cursor;
        let mut prefix = String::new();
        let mut before = tokens.partition_point(|t| t.start < cursor);
        if before > 0 {
            let word = &tokens[before - 1];
            if word.end >= cursor && word.identifier() {
                before -= 1;
                let typed = &sql[word.start..cursor];
                if word.quoted {
                    let close = if typed.starts_with('[') { ']' } else { '"' };
                    if word.end > cursor && !sql[word.start..word.end].ends_with(close) {
                        // Never consume the remaining script after a half-typed opening bracket.
                        return None;
                    }
                    prefix = typed[1..]
                        .trim_end_matches(close)
                        .replace("]]", "]")
                        .replace("\"\"", "\"");
                } else {
                    prefix = typed.into();
                }
                replace = word.start..word.end;
            }
        }
        if replace.is_empty()
            && before > 0
            && tokens[before - 1].is(".")
            && let Some(next) = tokens.get(before)
            && next.start == cursor
            && next.identifier()
            && !next.quoted
        {
            replace.end = next.end;
        }
        let mut qualifiers = vec![];
        while before > 0 && tokens[before - 1].is(".") {
            if before < 2 || !tokens[before - 2].identifier() {
                return None;
            }
            qualifiers.push(tokens[before - 2].name.clone());
            before -= 2;
        }
        qualifiers.reverse();
        let prev = before.checked_sub(1).map(|i| &tokens[i]);
        let join = prev.is_some_and(|t| t.is("JOIN"));
        let table = join || prev.is_some_and(|t| t.is("FROM") || t.is("UPDATE") || t.is("INTO"));
        let mut sources = vec![];
        // Drop nested SELECT scopes instead of binding a subquery's alias in its parent.
        let mut depth = 0usize;
        for (i, t) in tokens.iter().enumerate() {
            if t.is("(") {
                depth += 1;
            }
            if t.is(")") {
                depth = depth.saturating_sub(1);
            }
            if depth != 0 || !(t.is("FROM") || t.is("JOIN")) || (table && i + 1 == before) {
                continue;
            }
            let mut j = i + 1;
            let Some(first) = tokens.get(j).filter(|v| v.identifier()) else {
                continue;
            };
            j += 1;
            let (schema, name) = if tokens.get(j).is_some_and(|t| t.is(".")) {
                let Some(second) = tokens.get(j + 1).filter(|t| t.identifier()) else {
                    continue;
                };
                j += 2;
                (Some(first.name.clone()), second.name.clone())
            } else {
                (None, first.name.clone())
            };
            if tokens.get(j).is_some_and(|t| t.is(".") || t.is("(")) {
                continue;
            }
            if tokens.get(j).is_some_and(|t| t.is("AS")) {
                j += 1;
            }
            let alias = tokens
                .get(j)
                .filter(|t| {
                    t.identifier()
                        && (t.quoted
                            || !super::KEYWORDS.contains(&t.name.to_ascii_uppercase().as_str()))
                })
                .map(|t| t.name.clone());
            sources.push(Source {
                schema,
                table: name,
                alias,
            });
        }
        Some(Self {
            replace,
            prefix,
            qualifiers,
            sources,
            table,
            join,
        })
    }
}
