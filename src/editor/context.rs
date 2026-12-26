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

fn tokens(sql: &str, cursor: usize, mut excluded: impl FnMut(Range<usize>)) -> Option<Vec<Token>> {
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
                excluded(start..chars.peek().map_or(sql.len(), |t| t.0));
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
                excluded(start..end);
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
                    excluded(start..end);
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
        if cursor != usize::MAX && (go || c == ';') {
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

// Include declarations and unqualified candidates. This is not name binding.
pub(crate) fn references(sql: &str, query: &str) -> Vec<usize> {
    let Some(words) = tokens(sql, usize::MAX, |_| {}) else {
        return vec![];
    };
    let (schema, name) = query
        .split_once('.')
        .map_or((None, query), |(s, n)| (Some(s), n));
    let clean = |s: &str| {
        s.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_lowercase()
    };
    let name = clean(name);
    let schema = schema.map(clean);
    words
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            if !t.identifier() || t.name.to_lowercase() != name {
                return None;
            }
            if let Some(schema) = &schema
                && i >= 2
                && words[i - 1].is(".")
                && words[i - 2].identifier()
                && words[i - 2].name.to_lowercase() != *schema
            {
                return None;
            }
            Some(t.start)
        })
        .collect()
}

// Shared lexer keeps comments, escaped strings and quoted identifiers distinct.
// Roles are lexical hints for navigation; never use them to rewrite SQL automatically.
pub(super) fn search_spans(sql: &str, role: usize) -> Vec<Range<usize>> {
    let mut skipped = vec![];
    let words = tokens(sql, usize::MAX, |r| skipped.push(r)).unwrap_or_default();
    if role == 0 {
        return skipped;
    }
    let mut spans = vec![];
    let mut aliases = std::collections::HashSet::new();
    let mut tables = std::collections::HashSet::new();
    for (i, t) in words.iter().enumerate() {
        if t.is("AS") {
            aliases.insert(i + 1);
        }
        if !(t.is("JOIN") || t.is("FROM") || t.is("UPDATE") || t.is("INTO")) {
            continue;
        }
        let mut j = i + 1;
        while words.get(j).is_some_and(Token::identifier) {
            tables.insert(j);
            j += 1;
            if !words.get(j).is_some_and(|t| t.is(".")) {
                break;
            }
            j += 1;
        }
        if j > i + 1 {
            aliases.insert(j);
        }
    }
    let valid = |t: &Token| {
        t.quoted
            || t.identifier()
                && !t.name.starts_with(|c: char| c.is_ascii_digit())
                && !super::KEYWORDS.contains(&t.name.to_ascii_uppercase().as_str())
    };
    let names: std::collections::HashSet<_> = aliases
        .iter()
        .filter_map(|&i| words.get(i))
        .filter(|t| valid(t))
        .map(|t| t.name.to_lowercase())
        .collect();
    for (i, t) in words.iter().enumerate() {
        if !valid(t) {
            continue;
        }
        let k = if tables.contains(&i) {
            1
        } else if aliases.contains(&i)
            || words.get(i + 1).is_some_and(|w| w.is(".")) && names.contains(&t.name.to_lowercase())
        {
            3
        } else if words.get(i + 1).is_some_and(|w| w.is("(")) {
            continue;
        } else {
            2
        };
        if role == k {
            spans.push(t.start..t.end);
        }
    }
    spans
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
    pub locals: Vec<(String, Vec<String>)>,
    pub replace: Range<usize>,
    pub prefix: String,
    pub qualifiers: Vec<String>,
    pub sources: Vec<Source>,
    pub table: bool,
    pub join: bool,
}

impl Context {
    pub fn parse(sql: &str, cursor: usize) -> Option<Self> {
        let tokens = tokens(sql, cursor, |_| {})?;
        let mut locals = locals(sql, cursor, &tokens);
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
            if tokens.get(j).is_some_and(|t| t.is("("))
                && tokens.get(j + 1).is_some_and(|t| t.is("SELECT"))
                && let Some(end) = closing(tokens, j)
                && let Some(alias) = tokens
                    .get(end + 1 + usize::from(tokens.get(end + 1).is_some_and(|t| t.is("AS"))))
                    .filter(|t| t.identifier())
            {
                locals.push((alias.name.clone(), projected(&tokens[j + 2..end], false)));
                sources.push(Source {
                    schema: None,
                    table: alias.name.clone(),
                    alias: None,
                });
                continue;
            }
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
            locals,
            replace,
            prefix,
            qualifiers,
            sources,
            table,
            join,
        })
    }
}

// Only infer explicit names. Wildcards and calculated expressions without aliases
// do not identify a column reliably without a database query.
fn projected(tokens: &[Token], definition: bool) -> Vec<String> {
    let mut names = vec![];
    let mut depth = 0usize;
    let mut start = 0;
    for (i, t) in tokens.iter().enumerate() {
        if t.is("(") {
            depth += 1;
        }
        if t.is(")") {
            depth = depth.saturating_sub(1);
        }
        if depth == 0 && (t.is(",") || t.is("FROM") || i + 1 == tokens.len()) {
            let end = i + usize::from(!t.is(",") && !t.is("FROM"));
            let part = &tokens[start..end];
            let name = if definition {
                part.first()
            } else {
                part.last()
            };
            if let Some(n) = name.filter(|n| {
                n.identifier() && (n.quoted || !n.name.starts_with(|c: char| c.is_ascii_digit()))
            }) {
                names.push(n.name.clone());
            }
            if t.is("FROM") {
                break;
            }
            start = i + 1;
        }
    }
    names
}

fn closing(tokens: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, t) in tokens.iter().enumerate().skip(i) {
        if t.is("(") {
            depth += 1
        }
        if t.is(")") {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(k);
            }
        }
    }
    None
}

fn locals(sql: &str, cursor: usize, statement: &[Token]) -> Vec<(String, Vec<String>)> {
    let mut result = vec![];
    if sql.contains('#')
        && let Some(all) = tokens(&sql[..cursor], usize::MAX, |_| {})
    {
        for (i, w) in all.windows(4).enumerate() {
            if w[0].is("CREATE")
                && w[1].is("TABLE")
                && w[2].name.starts_with('#')
                && w[3].is("(")
                && let Some(end) = closing(&all, i + 3)
            {
                result.push((w[2].name.clone(), projected(&all[i + 4..end], true)));
            }
        }
    }
    for (i, w) in statement.windows(3).enumerate() {
        if !(w[0].is("WITH") || w[0].is(",")) || !w[1].identifier() {
            continue;
        }
        let mut j = i + 2;
        let mut fields = None;
        if w[2].is("(")
            && let Some(end) = closing(statement, j)
        {
            fields = Some(projected(&statement[j + 1..end], true));
            j = end + 1;
        }
        if statement.get(j).is_some_and(|t| t.is("AS"))
            && statement.get(j + 1).is_some_and(|t| t.is("("))
            && statement.get(j + 2).is_some_and(|t| t.is("SELECT"))
            && let Some(end) = closing(statement, j + 1)
        {
            result.push((
                w[1].name.clone(),
                fields.unwrap_or_else(|| projected(&statement[j + 3..end], false)),
            ));
        }
    }
    result
}

pub(super) fn parameter(sql: &str, cursor: usize) -> Option<(String, usize)> {
    let words = tokens(sql, cursor, |_| {})?;
    let mut depth = 0;
    let mut pos = 0;
    for (i, t) in words
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, t)| t.start < cursor)
    {
        if t.is(")") {
            depth += 1
        } else if t.is("(") {
            if depth == 0 {
                return Some((words.get(i.checked_sub(1)?)?.name.to_ascii_uppercase(), pos));
            }
            depth -= 1;
        } else if depth == 0 && t.is(",") {
            pos += 1
        }
    }
    None
}

/// A display hint only. Skip quoted names, string literals, comments and
/// transaction statements. Keep both boundary lines visible.
pub(super) fn block_end(sql: &str, row: usize) -> Option<usize> {
    let words = tokens(sql, usize::MAX, |_| {})?;
    let mut stack = Vec::new();
    let mut line = 0;
    let mut previous = 0;
    for (i, t) in words.iter().enumerate() {
        line += sql[previous..t.start].matches('\n').count();
        previous = t.start;
        if line > row && stack.is_empty() {
            break;
        }
        if t.is("GO")
            && sql[..t.start].rsplit('\n').next()?.trim().is_empty()
            && sql[t.end..]
                .lines()
                .next()
                .unwrap_or("")
                .split("--")
                .next()?
                .trim()
                .is_empty()
        {
            if line >= row {
                return None;
            }
            stack.clear();
        }
        if t.is("BEGIN")
            && words.get(i + 1).is_some_and(|n| {
                [
                    "TRAN",
                    "TRANSACTION",
                    "DISTRIBUTED",
                    "DIALOG",
                    "CONVERSATION",
                ]
                .iter()
                .any(|w| n.is(w))
            })
        {
            continue;
        }
        if t.is("END") && words.get(i + 1).is_some_and(|n| n.is("CONVERSATION")) {
            continue;
        }
        if t.is("(") || t.is("BEGIN") || t.is("CASE") {
            stack.push((line, t.is("(")));
        } else if (t.is(")") || t.is("END"))
            && let Some((start, paren)) = stack.pop()
        {
            if paren != t.is(")") {
                return None;
            }
            if start == row && line > start + 1 {
                return Some(line);
            }
        }
    }
    None
}
