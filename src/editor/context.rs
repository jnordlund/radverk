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

    fn can_be_alias(&self) -> bool {
        self.quoted
            || self.identifier()
                && !self.name.starts_with(|c: char| c.is_ascii_digit())
                && !super::reserved::requires_quotes(&self.name)
    }

    fn identifier(&self) -> bool {
        self.quoted || self.name.starts_with(word_char)
    }
}

pub(super) fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '#' | '@')
}

fn tokens(sql: &str, cursor: usize, excluded: impl FnMut(Range<usize>)) -> Option<Vec<Token>> {
    scan(sql, cursor, excluded, None)
}

#[derive(Default)]
struct Batch {
    names: Names,
    database: Option<String>,
}

fn scan(
    sql: &str,
    cursor: usize,
    mut excluded: impl FnMut(Range<usize>),
    mut batch: Option<&mut Batch>,
) -> Option<Vec<Token>> {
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
            if let Some(batch) = batch.as_deref_mut() {
                declarations(sql, &result, batch);
                if go {
                    // GO clears variables, but USE persists on the connection.
                    batch.names.variables.clear();
                }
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
    if let Some(batch) = batch {
        let before = result.partition_point(|t| t.end <= cursor);
        declarations(sql, &result[..before], batch);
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
    let names: std::collections::HashSet<_> = aliases
        .iter()
        .filter_map(|&i| words.get(i))
        .filter(|t| t.can_be_alias())
        .map(|t| t.name.to_lowercase())
        .collect();
    for (i, t) in words.iter().enumerate() {
        if !t.can_be_alias() {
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

// T-SQL also permits consecutive statements without a semicolon. Preserve
// the WITH list across UNION arms, but never into a new top-level query.
fn statement_at(tokens: &[Token], cursor: usize) -> &[Token] {
    let mut depth = 0usize;
    let mut start = 0;
    let mut select = false;
    for (i, t) in tokens.iter().enumerate() {
        if t.is("(") {
            depth += 1;
        }
        if t.is(")") {
            depth = depth.saturating_sub(1);
        }
        if depth != 0 {
            continue;
        }
        if t.is("UNION") || t.is("INTERSECT") || t.is("EXCEPT") {
            select = false;
        }
        if select
            && ["SELECT", "UPDATE", "DELETE", "INSERT", "MERGE"]
                .iter()
                .any(|w| t.is(w))
        {
            if t.start >= cursor {
                return &tokens[start..i];
            }
            start = i;
            select = false;
        }
        if t.is("SELECT") {
            select = true;
        }
    }
    &tokens[start..]
}

// Keep enclosing SELECTs for correlated expressions. A CTE or ordinary
// derived table starts an independent scope.
fn query_scopes(tokens: &[Token], cursor: usize) -> Vec<&[Token]> {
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
    let mut scopes = Vec::new();
    let mut include_root = true;
    for i in openings
        .into_iter()
        .rev()
        .filter(|i| tokens.get(i + 1).is_some_and(|t| t.is("SELECT")))
    {
        let end = closing(tokens, i).unwrap_or(tokens.len());
        scopes.push(&tokens[i + 1..end]);
        // Keep malformed, deeply nested drafts from multiplying the work.
        if scopes.len() >= 16
            || i > 0
                && ["FROM", "JOIN", "AS", "APPLY"]
                    .iter()
                    .any(|w| tokens[i - 1].is(w))
        {
            include_root = false;
            break;
        }
    }
    if include_root {
        scopes.push(tokens);
    }
    for scope in &mut scopes {
        *scope = &scope[query_arm(scope, cursor)];
    }
    scopes
}

fn query_arm(scope: &[Token], cursor: usize) -> Range<usize> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut end = scope.len();
    for (i, t) in scope.iter().enumerate() {
        if t.is("(") {
            depth += 1;
        }
        if t.is(")") {
            depth = depth.saturating_sub(1);
        }
        if depth == 0 && (t.is("UNION") || t.is("INTERSECT") || t.is("EXCEPT")) {
            if t.start >= cursor {
                end = i;
                break;
            }
            start = i + 1;
        }
    }
    start..end
}

#[derive(serde::Deserialize, Debug, PartialEq)]
pub struct Source {
    pub schema: Option<String>,
    pub table: String,
    pub alias: Option<String>,
    pub columns: Option<Vec<String>>,
    pub outer: bool,
}

impl Source {
    pub fn name(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.table)
    }
}

#[derive(serde::Deserialize, Debug, Default, PartialEq)]
pub struct Names {
    pub locals: Vec<(String, Vec<String>)>,
    pub variables: Vec<(String, String)>,
    pub sources: Vec<Source>,
}

pub(super) struct Context {
    pub names: Names,
    pub database: Option<String>,
    pub replace: Range<usize>,
    pub prefix: String,
    pub qualifiers: Vec<String>,
    pub table: bool,
    pub join: bool,
}

impl Context {
    pub fn parse(sql: &str, cursor: usize) -> Option<Self> {
        let mut batch = Batch::default();
        let statement = scan(sql, cursor, |_| {}, Some(&mut batch))?;
        let Batch {
            mut names,
            database,
        } = batch;
        let statement = statement_at(&statement, cursor);
        ctes(cursor, statement, &mut names);
        let mut scopes = query_scopes(statement, cursor).into_iter();
        let tokens = scopes.next()?;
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
        names.sources = sources(tokens, table.then_some(before), false);
        if !table {
            for outer in scopes {
                let mut enclosing = sources(outer, None, true);
                enclosing.retain(|s| {
                    !names
                        .sources
                        .iter()
                        .any(|inner| super::completion::eq(inner.name(), s.name()))
                });
                names.sources.extend(enclosing);
            }
        }
        Some(Self {
            names,
            database,
            replace,
            prefix,
            qualifiers,
            table,
            join,
        })
    }
}

fn sources(tokens: &[Token], editing: Option<usize>, outer: bool) -> Vec<Source> {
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
        if depth != 0 || !(t.is("FROM") || t.is("JOIN")) || editing == Some(i + 1) {
            continue;
        }
        let mut j = i + 1;
        if tokens.get(j).is_some_and(|t| t.is("("))
            && tokens.get(j + 1).is_some_and(|t| t.is("SELECT"))
            && let Some(end) = closing(tokens, j)
            && let at = end + 1 + usize::from(tokens.get(end + 1).is_some_and(|t| t.is("AS")))
            && let Some(alias) = tokens.get(at).filter(|t| t.can_be_alias())
        {
            let columns = if tokens.get(at + 1).is_some_and(|t| t.is("(")) {
                closing(tokens, at + 1)
                    .map(|k| projected(&tokens[at + 2..k], true))
                    .unwrap_or_default()
            } else {
                projected(&tokens[j + 2..end], false)
            };
            sources.push(Source {
                schema: None,
                table: alias.name.clone(),
                alias: None,
                columns: Some(columns),
                outer,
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
            .filter(|t| t.can_be_alias())
            .map(|t| t.name.clone());
        sources.push(Source {
            schema,
            table: name,
            alias,
            columns: None,
            outer,
        });
    }
    sources
}

// Only suggest columns with a known output name. In particular, the last
// operand of a calculation isn't a projected column.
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
        if depth != 0 {
            continue;
        }
        let stop = !definition
            && [
                "FROM",
                "WHERE",
                "UNION",
                "INTERSECT",
                "EXCEPT",
                "ORDER",
                "GROUP",
            ]
            .iter()
            .any(|w| t.is(w));
        if stop || t.is(",") || i + 1 == tokens.len() {
            let end = i + usize::from(!stop && !t.is(","));
            let part = &tokens[start..end];
            let candidate = match part {
                [first, ..] if definition => Some(first),
                [first, eq, ..] if eq.is("=") => Some(first),
                [only] => Some(only),
                [.., prev, last]
                    if (prev.is(".")
                        && part.iter().enumerate().all(|(i, t)| {
                            if i % 2 == 0 {
                                t.identifier()
                            } else {
                                t.is(".")
                            }
                        }))
                        || prev.is("AS")
                        || prev.is(")")
                        || prev.identifier()
                        || prev.name.is_empty() =>
                {
                    Some(last)
                }
                _ => None,
            };
            if let Some(n) =
                candidate.filter(|n| n.can_be_alias() && (n.quoted || !n.name.starts_with('@')))
            {
                names.push(n.name.clone());
            }
            if stop {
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

fn declarations(sql: &str, all: &[Token], batch: &mut Batch) {
    let names = &mut batch.names;
    let mut i = 0;
    let mut depth = 0usize;
    while i < all.len() {
        let token = &all[i];
        i += 1;
        if token.is("(") {
            depth += 1;
        } else if token.is(")") {
            depth = depth.saturating_sub(1);
        } else if depth == 0
            && token.is("USE")
            && let Some(db) = all.get(i).filter(|t| t.can_be_alias())
        {
            // Top-level only, excluding OPTION (USE HINT (...)). Keep one
            // character past the 128-character limit to avoid matching a prefix.
            batch.database = Some(db.name.chars().take(129).collect());
            i += 1;
        } else if token.is("DECLARE") {
            while let Some(var) = all.get(i).filter(|t| !t.quoted && t.name.starts_with('@')) {
                i += 1;
                if all.get(i).is_some_and(|t| t.is("AS")) {
                    i += 1;
                }
                let Some(ty) = all.get(i).filter(|t| t.identifier() && !t.is("TABLE")) else {
                    break;
                };
                i += 1;
                if all.get(i).is_some_and(|t| t.is("."))
                    && all.get(i + 1).is_some_and(Token::identifier)
                {
                    i += 2;
                }
                if all.get(i).is_some_and(|t| t.is("(")) {
                    let Some(end) = closing(all, i) else { break };
                    i = end + 1;
                }
                names
                    .variables
                    .push((var.name.clone(), sql[ty.start..all[i - 1].end].to_owned()));
                if all.get(i).is_some_and(|t| t.is("=")) {
                    while let Some(t) = all.get(i) {
                        if t.is(",")
                            || t.is(";")
                            || t.is("DECLARE")
                            || t.is("SELECT")
                            || t.is("USE")
                            || t.is("CREATE")
                            || t.is("DROP")
                        {
                            break;
                        }
                        if t.is("(") {
                            i = closing(all, i).unwrap_or(all.len());
                        }
                        i += 1;
                    }
                }
                if !all.get(i).is_some_and(|t| t.is(",")) {
                    break;
                }
                i += 1;
            }
        } else if (token.is("CREATE") || token.is("DROP"))
            && all.get(i).is_some_and(|t| t.is("TABLE"))
        {
            i += 1;
            if token.is("DROP")
                && all.get(i).is_some_and(|t| t.is("IF"))
                && all.get(i + 1).is_some_and(|t| t.is("EXISTS"))
            {
                i += 2;
            }
            while let Some(name) = all.get(i).filter(|t| t.identifier()) {
                i += 1;
                if name.name.starts_with('#') {
                    names
                        .locals
                        .retain(|(n, _)| !super::completion::eq(n, &name.name));
                    if token.is("CREATE")
                        && all.get(i).is_some_and(|t| t.is("("))
                        && let Some(end) = closing(all, i)
                    {
                        names
                            .locals
                            .push((name.name.clone(), projected(&all[i + 1..end], true)));
                        i = end + 1;
                    }
                }
                if !token.is("DROP") || !all.get(i).is_some_and(|t| t.is(",")) {
                    break;
                }
                i += 1;
            }
        }
    }
}

fn ctes(cursor: usize, statement: &[Token], names: &mut Names) {
    let Some(mut i) = statement.iter().position(|t| t.is("WITH")) else {
        return;
    };
    while let Some(name) = statement.get(i + 1).filter(|t| t.can_be_alias()) {
        let mut j = i + 2;
        let mut fields = None;
        if statement.get(j).is_some_and(|t| t.is("("))
            && let Some(end) = closing(statement, j)
        {
            fields = Some(projected(&statement[j + 1..end], true));
            j = end + 1;
        }
        if !statement.get(j).is_some_and(|t| t.is("AS"))
            || !statement.get(j + 1).is_some_and(|t| t.is("("))
        {
            break;
        }
        let Some(end) = closing(statement, j + 1) else {
            break;
        };
        let body = &statement[j + 2..end];
        if !body.first().is_some_and(|t| t.is("SELECT")) {
            break;
        }
        if statement[end].end > cursor {
            // Only a UNION ALL member can refer back to the current CTE.
            let arm = query_arm(body, cursor);
            if let Some(fields) = fields
                && arm.start > 0
                && body[arm.start - 1].is("UNION")
                && let [all, member @ ..] = &body[arm]
                && all.is("ALL")
                && let Some(select) = member.iter().find(|t| !t.is("("))
                && select.is("SELECT")
                && select.start < cursor
            {
                names.locals.push((name.name.clone(), fields));
            }
            break;
        }
        names.locals.push((
            name.name.clone(),
            fields.unwrap_or_else(|| projected(&statement[j + 3..end], false)),
        ));
        i = end + 1;
        if !statement.get(i).is_some_and(|t| t.is(",")) {
            break;
        }
    }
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
