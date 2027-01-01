use super::{
    Editor, KEYWORDS, Lines, at_char,
    context::{Context, word_char},
    index,
};
use crate::sql_tools::{self, Operation, Output};
use radverk::db::{Kind, Object, quote, schema::Catalog};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const FUNCTIONS: &[&str] = &[
    "ABS",
    "AVG",
    "CAST",
    "COALESCE",
    "CONCAT",
    "CONVERT",
    "COUNT",
    "COUNT_BIG",
    "DATEADD",
    "DATEDIFF",
    "DATEPART",
    "DB_NAME",
    "GETDATE",
    "GETUTCDATE",
    "ISNULL",
    "JSON_QUERY",
    "JSON_VALUE",
    "LEN",
    "LOWER",
    "MAX",
    "MIN",
    "NEWID",
    "NULLIF",
    "OBJECT_ID",
    "REPLACE",
    "ROUND",
    "ROW_NUMBER",
    "STRING_AGG",
    "SUBSTRING",
    "SUM",
    "SYSDATETIME",
    "TRIM",
    "TRY_CAST",
    "TRY_CONVERT",
    "UPPER",
];
const SNIPPETS: &[(&str, &str)] = &[
    ("sel", "SELECT * FROM "),
    ("top100", "SELECT TOP (100) * FROM "),
    ("cnt", "SELECT COUNT(*) FROM "),
    (
        "cte",
        "WITH cte AS (\n    SELECT * FROM \n)\nSELECT * FROM cte;",
    ),
];

#[derive(Debug)]
pub struct Suggestion {
    pub label: String,
    pub detail: String,
    pub text: String,
    pub template: bool,
    cursor_delta: isize,
}

impl Suggestion {
    fn new(label: impl Into<String>, detail: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            text: text.into(),
            template: false,
            cursor_delta: 0,
        }
    }
    fn function(label: String, detail: String, name: String, has_paren: bool) -> Self {
        if has_paren {
            return Self {
                cursor_delta: 1,
                ..Self::new(label, detail, name)
            };
        }
        Self {
            label,
            detail,
            template: false,
            text: format!("{name}()"),
            cursor_delta: -1,
        }
    }
}

fn identifier(name: &str) -> String {
    if name.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '#'))
        && name.chars().all(word_char)
        && !super::reserved::requires_quotes(name)
    {
        name.into()
    } else {
        quote(name)
    }
}

fn qualified(o: &Object) -> String {
    o.quoted_name()
}

pub(super) fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || (!a.is_ascii() && a.to_lowercase() == b.to_lowercase())
}

fn matches_object(o: &Object, schema: Option<&str>, name: &str) -> bool {
    matches!(o.kind, Kind::Table | Kind::View)
        && eq(&o.name, name)
        && schema.is_none_or(|s| eq(s, &o.schema))
}

struct Binding<'a> {
    outer: bool,
    index: usize,
    name: &'a str,
}

fn bindings<'a>(ctx: &'a Context, catalog: &'a Catalog) -> Vec<Binding<'a>> {
    ctx.names
        .sources
        .iter()
        .filter_map(|s| {
            if s.columns.is_some()
                || s.schema.is_none() && ctx.names.locals.iter().any(|(n, _)| eq(n, &s.table))
            {
                return None;
            }
            let mut candidates = catalog
                .objects
                .iter()
                .enumerate()
                .filter(|(_, o)| matches_object(o, s.schema.as_deref(), &s.table));
            let (index, object) = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            Some(Binding {
                outer: s.outer,
                index,
                name: s.alias.as_deref().unwrap_or(&object.name),
            })
        })
        .collect()
}

fn suggestions(ctx: &Context, catalog: &Catalog, has_paren: bool) -> Vec<Suggestion> {
    let mut list = Vec::new();
    let prefix = ctx.prefix.to_lowercase();
    let matches = |s: &str| prefix.is_empty() || s.to_lowercase().starts_with(&prefix);
    let sources = bindings(ctx, catalog);
    let scope = &ctx.qualifiers;
    let schema = scope.first().map(String::as_str);
    let in_schema = |o: &Object| schema.is_none_or(|s| eq(&o.schema, s));
    let objects = &catalog.objects;
    if scope.len() > 2 || (ctx.table && scope.len() > 1) {
        return list;
    }
    if !ctx.table {
        // A duplicate qualifier cannot safely bind to either a local or catalog source.
        let mut seen = HashSet::new();
        let duplicates: HashSet<_> = ctx
            .names
            .sources
            .iter()
            .map(|s| s.name().to_lowercase())
            .filter(|name| !seen.insert(name.clone()))
            .collect();
        if scope.len() == 1 && duplicates.contains(&scope[0].to_lowercase()) {
            return list;
        }
        for s in &ctx.names.sources {
            let alias = s.name();
            if duplicates.contains(&alias.to_lowercase())
                || s.schema.is_some()
                || scope.len() > 1
                || schema.is_some_and(|q| !eq(q, alias))
            {
                continue;
            }
            if let Some(cols) = s.columns.as_ref().or_else(|| {
                ctx.names
                    .locals
                    .iter()
                    .rev()
                    .find(|(n, _)| eq(n, &s.table))
                    .map(|(_, c)| c)
            }) {
                let mut unique = HashSet::new();
                let ambiguous: HashSet<_> = cols
                    .iter()
                    .map(|c| c.to_lowercase())
                    .filter(|c| !unique.insert(c.clone()))
                    .collect();
                for col in cols
                    .iter()
                    .filter(|n| matches(n) && !ambiguous.contains(&n.to_lowercase()))
                {
                    let (label, text) =
                        if scope.is_empty() && (ctx.names.sources.len() > 1 || s.outer) {
                            (
                                format!("{alias}.{col}"),
                                format!("{}.{}", identifier(alias), identifier(col)),
                            )
                        } else {
                            (col.clone(), identifier(col))
                        };
                    list.push(Suggestion::new(label, format!("Local · {}", s.table), text));
                }
                if !scope.is_empty() {
                    return list;
                }
            }
        }
        let mut columns = |idx: usize, qualifier: Option<&str>, alias: &str| {
            let object = &objects[idx];
            for (col, (name, ty)) in object.columns.iter().enumerate() {
                if !matches(name) {
                    continue;
                }
                let (label, text) = if let Some(q) = qualifier {
                    (
                        format!("{q}.{name}"),
                        format!("{}.{}", identifier(q), identifier(name)),
                    )
                } else {
                    (name.clone(), identifier(name))
                };
                let detail = catalog
                    .descriptions
                    .get(&(idx, col))
                    .map_or_else(|| ty.clone(), |d| format!("{ty} · {d}"));
                list.push(Suggestion::new(label, detail, text));
            }
            if prefix.is_empty() && object.columns.len() > 1 {
                let cols = object
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(i, (n, _))| {
                        if i == 0 && qualifier.is_none() {
                            identifier(n)
                        } else {
                            format!("{}.{}", identifier(alias), identifier(n))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                list.push(Suggestion::new(
                    format!("All columns · {alias}"),
                    format!("{} columns", object.columns.len()),
                    cols,
                ));
            }
        };
        if let Some(name) = scope.last() {
            if scope.len() == 1 {
                let mut found = sources.iter().filter(|b| eq(b.name, name));
                if let Some(b) = found.next() {
                    if found.next().is_none() {
                        columns(b.index, None, b.name);
                    }
                    return list;
                }
            }
            if scope.len() == 1 && seen.contains(&name.to_lowercase()) {
                return list;
            }
            let mut found = objects
                .iter()
                .enumerate()
                .filter(|(_, o)| matches_object(o, schema.filter(|_| scope.len() == 2), name));
            if let Some((idx, _)) = found.next() {
                if found.next().is_none() {
                    columns(idx, None, name);
                }
                return list;
            }
            if scope.len() == 2 {
                return list;
            }
        } else {
            for b in &sources {
                if !duplicates.contains(&b.name.to_lowercase()) {
                    columns(
                        b.index,
                        (ctx.names.sources.len() > 1 || b.outer).then_some(b.name),
                        b.name,
                    );
                }
            }
            for (name, ty) in &ctx.names.variables {
                if matches(name) {
                    list.push(Suggestion::new(name, format!("Variable · {ty}"), name));
                }
            }
        }
    }
    if ctx.join {
        for b in &sources {
            for fk in &catalog.relations {
                let Some(index) = fk.other(b.index) else {
                    continue;
                };
                let other = &objects[index];
                if !in_schema(other) || !matches(&other.name) {
                    continue;
                }
                let mut target = if schema.is_some() {
                    quote(&other.name)
                } else {
                    qualified(other)
                };
                let mut alias = other.name.clone();
                let mut n = 1;
                while sources.iter().any(|s| eq(s.name, &alias)) {
                    alias = format!("j{n}");
                    n += 1;
                }
                if alias != other.name {
                    target.push_str(&format!(" AS {}", quote(&alias)));
                }
                let on = fk.predicate(b.index, b.name, &alias);
                list.push(Suggestion::new(
                    format!("JOIN {}", other.label()),
                    &on,
                    format!("{target} ON {on}"),
                ));
            }
        }
    }
    if ctx.join && scope.is_empty() {
        paths(&mut list, catalog, &sources, &prefix);
    }
    if !ctx.table && scope.is_empty() {
        for &(name, sql) in SNIPPETS {
            if matches(name) {
                let mut item = Suggestion::new(
                    name,
                    format!("Snippet · {}", sql.lines().next().unwrap()),
                    sql,
                );
                if let Some((_, tail)) = sql.split_once("FROM ") {
                    item.cursor_delta = -(tail.len() as isize);
                }
                list.push(item);
            }
        }
        for &name in FUNCTIONS {
            if matches(name) {
                list.push(Suggestion::function(
                    name.into(),
                    signature(name).map_or_else(|| "Function".into(), |s| format!("{name}{s}")),
                    name.into(),
                    has_paren,
                ));
            }
        }
        for &name in KEYWORDS {
            if matches(name) {
                list.push(Suggestion::new(name, "Keyword", name));
            }
        }
    }
    if ctx.table && scope.is_empty() {
        for (name, _) in &ctx.names.locals {
            if matches(name) {
                list.push(Suggestion::new(name, "Local source", identifier(name)));
            }
        }
    }
    let mut schemas = HashSet::new();
    let mut fuzzy = vec![];
    let mut aliases = vec![];
    let used = ctx
        .names
        .sources
        .iter()
        .map(|s| s.alias.as_deref().unwrap_or(&s.table))
        .collect::<Vec<_>>();
    for o in objects {
        if scope.is_empty() && matches(&o.schema) && schemas.insert(&o.schema) {
            list.push(Suggestion::new(&o.schema, "Schema", quote(&o.schema)));
        }
        if !in_schema(o) {
            continue;
        }
        if !matches(&o.name)
            && prefix.len() >= 2
            && matches!(o.kind, Kind::View | Kind::Table)
            && fuzzy.len() < 100
        {
            let name = o.name.to_lowercase();
            let mut iter = name.chars();
            if prefix.chars().all(|c| iter.any(|v| v == c)) {
                fuzzy.push(Suggestion::new(
                    o.label(),
                    "Fuzzy match",
                    if schema.is_some() {
                        quote(&o.name)
                    } else {
                        qualified(o)
                    },
                ));
            }
        }
        if !matches(&o.name) {
            continue;
        }
        let (name, text) = if schema.is_some() {
            (o.name.clone(), quote(&o.name))
        } else {
            (o.label(), qualified(o))
        };
        if ctx.table
            && schema.is_none()
            && !prefix.is_empty()
            && aliases.len() < 100
            && matches!(o.kind, Kind::View | Kind::Table)
        {
            let alias = short_alias(o, &used);
            aliases.push(Suggestion::new(
                format!("{name} AS {alias}"),
                "Unique alias",
                format!("{text} AS {}", identifier(&alias)),
            ));
        }
        match o.kind {
            Kind::Table => list.push(Suggestion::new(name, "Table", text)),
            Kind::View => list.push(Suggestion::new(name, "View", text)),
            Kind::Function if !ctx.table => {
                let ty = o
                    .columns
                    .iter()
                    .find(|(n, _)| n == "RETURNS")
                    .map_or("", |(_, ty)| ty.as_str());
                list.push(Suggestion::function(
                    name,
                    format!(
                        "({}) → {ty}",
                        o.columns
                            .iter()
                            .filter(|(n, _)| n != "RETURNS")
                            .map(|(n, t)| format!("{n} {t}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    text,
                    has_paren,
                ));
            }
            Kind::Procedure if !ctx.table => list.push(Suggestion::new(name, "Procedure", text)),
            _ => {}
        }
    }
    list.extend(aliases);
    list.extend(fuzzy);
    list
}

impl Editor {
    pub(super) fn after_join(&self) -> bool {
        let p = self.state.cursor;
        // Quick trigger only. Context::parse still excludes strings and comments.
        p.col >= 5
            && self.state.lines.iter_row().nth(p.row).is_some_and(|line| {
                let start = p.col - 5;
                (start == 0 || !word_char(line[start - 1]))
                    && line[start..start + 4]
                        .iter()
                        .zip("JOIN".chars())
                        .all(|(c, expected)| c.eq_ignore_ascii_case(&expected))
            })
    }

    pub fn suggest(&mut self) {
        self.complete(false);
    }

    fn tab_catalog(&self) -> &Catalog {
        self.catalog
            .as_deref()
            .unwrap_or_else(|| crate::demo::completion_catalog())
    }

    pub(super) fn complete(&mut self, automatic: bool) {
        self.pending_completion = None;
        self.details_scroll = 0;
        self.choice = 0;
        self.choices.clear();
        if self.has_selection() {
            return;
        }
        // Avoid scanning the script on every keystroke in an ordinary word.
        // Once open, the list is filtered on every additional character.
        if automatic {
            let p = self.state.cursor;
            if p.col >= 2
                && self
                    .state
                    .lines
                    .iter_row()
                    .nth(p.row)
                    .is_some_and(|line| word_char(line[p.col - 2]))
            {
                return;
            }
        }
        let text = self.text();
        let cursor = at_char(&text, self.offset(self.state.cursor)).unwrap();
        let Some(ctx) = Context::parse(&text, cursor) else {
            return;
        };
        if automatic && !ctx.table && ctx.qualifiers.is_empty() {
            return;
        }
        // Only the workspace can resolve a USE against other loaded databases.
        if ctx.database.is_none() || self.catalog.is_none() {
            self.choices = suggestions(
                &ctx,
                self.tab_catalog(),
                text[ctx.replace.end..].starts_with('('),
            );
        }
        self.replacement = ctx.replace.clone();
        self.completion_rev = self.revision;
        if ctx.join && ctx.prefix.is_empty() {
            self.details = true
        }
        self.pending_completion = Some(Box::new(Plan { text, ctx }));
    }

    pub fn accept(&mut self, i: usize) {
        if self.completion_rev != self.revision || self.has_selection() || i >= self.choices.len() {
            return;
        }
        let item = self.choices.swap_remove(i);
        if item.template {
            self.expand_snippet(&item.text);
            return;
        }
        let mut text = self.text();
        let end =
            (self.replacement.start + item.text.len()).saturating_add_signed(item.cursor_delta);
        if text[self.replacement.clone()] != item.text {
            let at = index(&text[..self.replacement.start]);
            self.capture(at, &text[self.replacement.clone()], &item.text);
            self.endings
                .replace(&text, self.replacement.clone(), &item.text);
            text.replace_range(self.replacement.clone(), &item.text);
            self.state.lines = Lines::from(text.as_str());
        }
        self.set_cursor(index(&text[..end]), false);
    }
}

fn short_alias(o: &Object, used: &[&str]) -> String {
    let mut base: String = o
        .name
        .chars()
        .filter(char::is_ascii_uppercase)
        .take(4)
        .collect();
    if base.is_empty() {
        base = o
            .name
            .chars()
            .find(char::is_ascii_alphabetic)
            .unwrap_or('t')
            .into()
    }
    base.make_ascii_lowercase();
    let mut alias = base.clone();
    for i in 2.. {
        if !used.iter().any(|s| eq(s, &alias)) {
            break;
        }
        alias = format!("{base}{i}");
    }
    alias
}

// Bound the two-edge walk, including high fan-out catalogs.
fn paths(list: &mut Vec<Suggestion>, catalog: &Catalog, sources: &[Binding<'_>], prefix: &str) {
    let mut edges = std::collections::HashMap::<_, Vec<_>>::new();
    for fk in &catalog.relations {
        edges.entry(fk.parent).or_default().push(fk);
        if fk.parent != fk.referenced {
            edges.entry(fk.referenced).or_default().push(fk);
        }
    }
    let used: Vec<_> = sources.iter().map(|b| b.name).collect();
    let mut considered = 0;
    for b in sources {
        for first in edges.get(&b.index).into_iter().flatten() {
            let Some(mid) = first.other(b.index) else {
                continue;
            };
            if sources.iter().any(|s| s.index == mid) {
                continue;
            }
            let middle = &catalog.objects[mid];
            let a = short_alias(middle, &used);
            let mut taken = used.clone();
            taken.push(&a);
            for second in edges.get(&mid).into_iter().flatten() {
                considered += 1;
                if considered > 2048 {
                    return;
                }
                let Some(end) = second.other(mid) else {
                    continue;
                };
                if mid == end || sources.iter().any(|s| s.index == end) {
                    continue;
                }
                let dest = &catalog.objects[end];
                if !dest.name.to_lowercase().starts_with(prefix) {
                    continue;
                }
                let z = short_alias(dest, &taken);
                let sql = format!(
                    "{} AS {} ON {} JOIN {} AS {} ON {}",
                    qualified(middle),
                    quote(&a),
                    first.predicate(b.index, b.name, &a),
                    qualified(dest),
                    quote(&z),
                    second.predicate(mid, &a, &z)
                );
                list.push(Suggestion::new(
                    format!("JOIN {} via {}", dest.name, middle.name),
                    "Two foreign keys",
                    sql,
                ));
            }
        }
    }
}

fn signature(name: &str) -> Option<&'static str> {
    Some(match name {
        "DATEADD" => "(part, number, date) → date",
        "DATEDIFF" => "(part, start, end) → int",
        "DATEPART" => "(part, date) → int",
        "SUBSTRING" => "(text, start, length) → text",
        "REPLACE" => "(text, pattern, replacement) → text",
        "CAST" | "TRY_CAST" => "(expression AS type) → type",
        "CONVERT" | "TRY_CONVERT" => "(type, expression, style) → type",
        "COUNT" => "(expression) → int",
        "COUNT_BIG" => "(expression) → bigint",
        "ABS" | "AVG" | "MAX" | "MIN" | "SUM" => "(expression) → numeric or input type",
        "COALESCE" => "(expression, …) → highest precedence type",
        "CONCAT" => "(value, …) → text",
        "ISNULL" => "(value, replacement) → input type",
        "LOWER" | "UPPER" | "TRIM" => "(text) → text",
        "LEN" => "(text) → int or bigint",
        "GETDATE" | "GETUTCDATE" => "() → datetime",
        "SYSDATETIME" => "() → datetime2",
        "STRING_AGG" => "(expression, separator) → text",
        "ROW_NUMBER" => "() → bigint",
        "OBJECT_ID" => "(name, type) → int",
        "DB_NAME" => "(id) → nvarchar",
        "NEWID" => "() → uniqueidentifier",
        "NULLIF" => "(first, second) → first type",
        "JSON_QUERY" | "JSON_VALUE" => "(expression, path) → nvarchar",
        _ => return None,
    })
}

impl Editor {
    pub fn timing(&self) -> String {
        self.automatic
            .map_or_else(|| "Off".into(), |ms| format!("{ms} ms"))
    }
    pub(super) fn trigger(&mut self, word: bool) {
        match self.automatic {
            Some(0) => self.complete(word),
            Some(ms) => {
                self.due = Some(std::time::Instant::now() + std::time::Duration::from_millis(ms))
            }
            None => {}
        }
    }
    pub(super) fn parameter_hint(&mut self) {
        self.signature_active = false;
        if self.state.lines.len() > 2000
            || self
                .state
                .lines
                .len_col(self.state.cursor.row)
                .is_some_and(|len| len > 32768)
        {
            return;
        }
        let sql = self.text();
        let cursor = at_char(&sql, self.offset(self.state.cursor)).unwrap();
        if let Some((name, n)) = super::context::parameter(&sql, cursor)
            && let Some(sig) = signature(&name)
        {
            let (params, returns) = sig.split_once(')').unwrap();
            let args = params[1..]
                .split(", ")
                .enumerate()
                .map(|(i, param)| {
                    if i == n {
                        format!("[{param}]")
                    } else {
                        param.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            self.hint = Some(format!("{name}({args}){returns} · argument {}", n + 1));
            self.signature_active = true;
        }
    }
    pub fn snippet_active(&self) -> bool {
        !self.placeholders.is_empty()
    }
    pub fn cancel_snippet(&mut self) {
        self.placeholders.clear();
        self.cancel_choices()
    }
    pub(super) fn next_placeholder(&mut self) {
        if let Some(r) = self.placeholders.pop_front() {
            let sql = self.text();
            if let (Some(a), Some(b)) = (at_char(&sql, r.start), at_char(&sql, r.end)) {
                self.anchor = Some(index(&sql[..a]));
                self.set_cursor(index(&sql[..b]), true);
            }
        }
    }
    fn expand_snippet(&mut self, sql: &str) {
        static SLOT: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"\$\{\d+:([^{}\n]+)\}").unwrap());
        let text = self.text();
        let input = self.endings.normalize_input(sql).0;
        let mut output = String::new();
        let mut last = 0;
        let mut slots = std::collections::VecDeque::new();
        let mut offset = text[..self.replacement.start].chars().count();
        for c in SLOT.captures_iter(&input) {
            let hit = c.get(0).unwrap();
            let part = &input[last..hit.start()];
            output.push_str(part);
            offset += part.chars().count();
            let start = offset;
            output.push_str(&c[1]);
            offset += c[1].chars().count();
            slots.push_back(start..offset);
            last = hit.end();
        }
        output.push_str(&input[last..]);
        self.anchor = Some(index(&text[..self.replacement.start]));
        self.set_cursor(index(&text[..self.replacement.end]), true);
        self.insert(&output);
        self.placeholders = slots;
        self.next_placeholder();
    }
}

pub(super) struct Plan {
    text: String,
    ctx: Context,
}

enum AnalysisJob {
    Waiting {
        due: Instant,
        text: String,
        start: usize,
    },
    Running(sql_tools::Job),
}

struct Analysis {
    ctx: Context,
    paren: bool,
    job: AnalysisJob,
}

impl Analysis {
    fn poll(&mut self, worker: &mut sql_tools::Worker) -> Option<radverk::storage::Result<Output>> {
        match &mut self.job {
            AnalysisJob::Waiting { due, text, start } => {
                if Instant::now() >= *due {
                    self.job = AnalysisJob::Running(worker.submit(
                        Operation::Completion,
                        std::mem::take(text),
                        *start..*start,
                    ));
                }
                None
            }
            AnalysisJob::Running(job) => sql_tools::poll(job),
        }
    }
}

pub struct Request {
    tab: uuid::Uuid,
    document: uuid::Uuid,
    revision: u64,
    generation: u64,
    target: usize,
    database: Option<String>,
    snippets: Option<crate::workspace::Job<Vec<(String, String)>>>,
    analysis: Option<Analysis>,
}

impl Request {
    pub fn current(&self, t: &crate::app::Tab) -> bool {
        t.id == self.tab
            && t.editor.document_id == self.document
            && t.editor.revision == self.revision
            && t.editor.generation == self.generation
            && t.target == self.target
            && t.query.database == self.database
    }
}

impl crate::app::App {
    // Keep the local pass and late ScriptDom refinements in the same scope.
    fn scoped_suggestions(&mut self, ctx: &Context, paren: bool) -> Vec<Suggestion> {
        let tab = self.tab();
        let (Some(database), Some(source)) = (&ctx.database, self.sources.get(tab.target)) else {
            return suggestions(ctx, tab.editor.tab_catalog(), paren);
        };
        // USE must never load a schema, change targets or borrow a different profile.
        let catalog = self.sources.iter().find(|s| {
            !s.retired
                && s.profile.id == source.profile.id
                && s.profile.database == *database
                && !s.catalog.objects.is_empty()
        });
        let (choices, hint) = if let Some(s) = catalog {
            (suggestions(ctx, &s.catalog, paren), None)
        } else {
            let name = database.replace(char::is_control, "�");
            (
                suggestions(ctx, &Catalog::default(), paren),
                Some(format!("Schema unavailable · USE {name}")),
            )
        };
        self.active().editor.hint = hint;
        choices
    }

    pub fn request_completions(&mut self) {
        self.completion = None;
        let e = &mut self.active().editor;
        e.cancel_choices();
        e.suggest();
        self.start_completions(true);
    }

    pub(crate) fn start_completions(&mut self, manual: bool) {
        let Some(plan) = self.active().editor.pending_completion.take() else {
            return;
        };
        self.completion = None;
        let Plan { mut text, ctx } = *plan;
        let paren = text[ctx.replace.end..].starts_with('(');
        if ctx.database.is_some() && self.live() {
            self.active().editor.choices = self.scoped_suggestions(&ctx, paren);
        }
        let snippets = if manual
            && !ctx.table
            && ctx.qualifiers.is_empty()
            && let Ok(root) = self.library_root.clone()
        {
            let prefix = ctx.prefix.to_lowercase();
            Some(crate::workspace::start(move || {
                crate::library::snippets(&root, &prefix)
            }))
        } else {
            None
        };

        // Plain catalog and keyword completion needs no helper. Never send
        // a draft to SQL Server or interpret this stand-in as editor text.
        let analysis = if !self.syntax.disabled
            && self.syntax.status.is_none()
            && !self.tab().sqlcmd
            && text.len() <= 1024 * 1024
            && text.contains(['(', '@', '#'])
        {
            let start = text[..ctx.replace.start].chars().count();
            text.replace_range(ctx.replace.clone(), "__radverk_cursor__");
            // Coalesce typing before sharing the worker with F7/F8 and diagnostics.
            let job = if manual {
                AnalysisJob::Running(self.sql_worker.submit(
                    Operation::Completion,
                    text,
                    start..start,
                ))
            } else {
                AnalysisJob::Waiting {
                    due: Instant::now() + Duration::from_millis(120),
                    text,
                    start,
                }
            };
            Some(Analysis { ctx, paren, job })
        } else {
            None
        };
        let t = self.tab();
        let e = &t.editor;
        self.completion = (snippets.is_some() || analysis.is_some()).then(|| Request {
            tab: t.id,
            document: e.document_id,
            revision: e.revision,
            generation: e.generation,
            target: t.target,
            database: t.query.database.clone(),
            snippets,
            analysis,
        });
    }

    pub fn poll_completions(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        if self
            .tab()
            .editor
            .due
            .is_some_and(|due| due <= std::time::Instant::now())
        {
            let can = self.editing && self.dialog.is_none();
            let e = &mut self.active().editor;
            e.due = None;
            if can {
                e.suggest();
                self.start_completions(false);
            }
        }
        let Some(mut r) = self.completion.take() else {
            return;
        };
        let t = &self.tabs[self.current];
        if !self.editing || self.dialog.is_some() || !r.current(t) {
            return;
        }
        if self.syntax.disabled || t.sqlcmd {
            r.analysis = None;
        }
        if let Some(a) = &mut r.analysis
            && let Some(result) = a.poll(&mut self.sql_worker)
        {
            if let Ok(Output::Completion { completion }) = result
                && a.ctx.names != completion
            {
                a.ctx.names = completion;
                let mut refined = self.scoped_suggestions(&a.ctx, a.paren);
                let e = &mut self.active().editor;
                let selected = e.choices.get(e.choice).map(|s| s.text.clone());
                refined.extend(e.choices.drain(..).filter(|s| s.template));
                e.choice = selected
                    .and_then(|s| refined.iter().position(|v| v.text == s))
                    .unwrap_or(0);
                e.choices = refined;
            }
            r.analysis = None;
        }
        if let Some(Ok(snippets)) = crate::workspace::poll(&mut r.snippets) {
            for (name, sql) in snippets {
                let mut item = Suggestion::new(name, "Library snippet", sql);
                item.template = true;
                self.active().editor.choices.push(item);
            }
        }
        if r.snippets.is_some() || r.analysis.is_some() {
            self.completion = Some(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{Action, App},
        editor::{Names, context::Source},
    };

    #[test]
    fn late_analysis_cannot_reintroduce_the_starting_catalog_after_use() {
        let mut app = crate::tests::query_fixture("DEV");
        app.sources[0].install(crate::demo::completion_catalog().clone());
        app.act(Action::New);
        let e = &mut app.active().editor;
        e.insert("USE missing;\nSELECT u. FROM dbo.Users u WHERE (1=1)");
        e.click(9, 1, false);
        app.request_completions();
        let analysis = app.completion.as_mut().unwrap().analysis.as_mut().unwrap();
        let (send, receive) = tokio::sync::oneshot::channel();
        analysis.job = AnalysisJob::Running(receive);
        // Force a new set of bindings when the helper returns.
        let completion = std::mem::take(&mut analysis.ctx.names);
        assert_eq!(completion.sources[0].table, "Users");
        send.send(Ok(Output::Completion { completion })).unwrap();
        app.poll_completions();
        assert!(app.completion.is_none());
        assert!(app.tab().editor.choices.is_empty());
        assert_eq!(
            app.tab().editor.hint.as_deref(),
            Some("Schema unavailable · USE missing")
        );
    }

    #[test]
    fn delayed_analysis_requires_the_same_document_caret_and_database() {
        for change in 0..6 {
            let mut app = App::new();
            app.act(Action::New);
            let e = &mut app.active().editor;
            e.insert("SELECT v. FROM (VALUES (1)) v(Answer)");
            e.click(9, 0, false);
            app.request_completions();
            let (send, receive) = tokio::sync::oneshot::channel();
            let request = app.completion.as_mut().unwrap();
            request.analysis.as_mut().unwrap().job = AnalysisJob::Running(receive);
            match change {
                0 => {}
                1 => {
                    app.active().editor.insert("x");
                    app.active().editor.insert("y");
                }
                2 => {
                    app.active().query.database = Some("different".into());
                }
                3 => {
                    app.active().editor.click(0, 0, false);
                }
                4 => {
                    let id = app.current;
                    app.act(Action::New);
                    app.act(Action::Switch(id));
                    app.act(Action::Editor);
                }
                _ => app.active().editor.cancel_choices(),
            }
            let before = app.tab().editor.text();
            send.send(Ok(Output::Completion {
                completion: Names {
                    sources: vec![Source {
                        table: "v".into(),
                        schema: None,
                        alias: None,
                        outer: false,
                        columns: Some(vec!["Answer".into()]),
                    }],
                    ..Default::default()
                },
            }))
            .unwrap();
            app.poll_completions();
            assert_eq!(
                app.tab().editor.choices.iter().any(|s| s.label == "Answer"),
                change == 0
            );
            assert_eq!(app.tab().editor.text(), before);
        }
    }
}
