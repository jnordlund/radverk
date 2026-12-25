use super::{
    Editor, KEYWORDS, Lines, at_char,
    context::{Context, word_char},
    index,
};
use radverk::db::{Kind, Object, quote, schema::Catalog};
use std::collections::HashSet;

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
    if name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(word_char)
        && !KEYWORDS.contains(&name.to_ascii_uppercase().as_str())
    {
        name.into()
    } else {
        quote(name)
    }
}

fn qualified(o: &Object) -> String {
    o.quoted_name()
}

fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || (!a.is_ascii() && a.to_lowercase() == b.to_lowercase())
}

fn matches_object(o: &Object, schema: Option<&str>, name: &str) -> bool {
    matches!(o.kind, Kind::Table | Kind::View)
        && eq(&o.name, name)
        && schema.is_none_or(|s| eq(s, &o.schema))
}

struct Binding<'a> {
    index: usize,
    name: &'a str,
}

fn bindings<'a>(ctx: &'a Context, catalog: &'a Catalog) -> Vec<Binding<'a>> {
    ctx.sources
        .iter()
        .filter_map(|s| {
            if s.schema.is_none() && ctx.locals.iter().any(|(n, _)| eq(n, &s.table)) {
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
    if scope.is_empty() {
        for (name, _) in &ctx.locals {
            if matches(name) {
                list.push(Suggestion::new(name, "Local source", identifier(name)));
            }
        }
    }
    if !ctx.table {
        for s in &ctx.sources {
            let alias = s.alias.as_ref().unwrap_or(&s.table);
            if s.schema.is_some() || scope.len() > 1 || schema.is_some_and(|q| !eq(q, alias)) {
                continue;
            }
            if let Some((_, cols)) = ctx.locals.iter().rev().find(|(n, _)| eq(n, &s.table)) {
                for col in cols.iter().filter(|n| matches(n)) {
                    let text = if scope.is_empty() && ctx.sources.len() > 1 {
                        format!("{}.{}", identifier(alias), identifier(col))
                    } else {
                        identifier(col)
                    };
                    list.push(Suggestion::new(col, format!("Local · {}", s.table), text));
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
                columns(b.index, (ctx.sources.len() > 1).then_some(b.name), b.name);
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
        for &name in KEYWORDS {
            if matches(name) {
                list.push(Suggestion::new(name, "Keyword", name));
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
    }
    let mut schemas = HashSet::new();
    let mut fuzzy = vec![];
    let mut aliases = vec![];
    let used = ctx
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

    pub(super) fn complete(&mut self, automatic: bool) {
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
        let catalog = self
            .catalog
            .as_deref()
            .unwrap_or_else(|| crate::demo::completion_catalog());
        self.choices = suggestions(&ctx, catalog, text[ctx.replace.end..].starts_with('('));
        self.replacement = ctx.replace;
        self.completion_rev = self.revision;
        if ctx.join && ctx.prefix.is_empty() {
            self.details = true
        }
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

pub struct Request {
    tab: uuid::Uuid,
    document: uuid::Uuid,
    revision: u64,
    generation: u64,
    target: usize,
    database: Option<String>,
    job: crate::workspace::Job<Vec<(String, String)>>,
}
impl crate::app::App {
    pub fn request_completions(&mut self) {
        self.completion = None;
        let e = &mut self.active().editor;
        e.cancel_choices();
        e.suggest();
        if e.has_selection() {
            return;
        }
        let text = e.text();
        let cursor = at_char(&text, e.offset(e.state.cursor)).unwrap();
        let Some(ctx) = Context::parse(&text, cursor) else {
            return;
        };
        if ctx.table || !ctx.qualifiers.is_empty() {
            return;
        }
        let Ok(root) = self.library_root.clone() else {
            return;
        };
        let t = self.tab();
        let e = &t.editor;
        self.completion = Some(Request {
            tab: t.id,
            document: e.document_id,
            revision: e.revision,
            generation: e.generation,
            target: t.target,
            database: t.query.database.clone(),
            job: crate::workspace::start(move || {
                crate::library::snippets(&root, &ctx.prefix.to_lowercase())
            }),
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
                e.suggest()
            }
        }
        let Some(r) = self.completion.take() else {
            return;
        };
        let t = self.tab();
        let e = &t.editor;
        if !self.editing
            || self.dialog.is_some()
            || t.id != r.tab
            || e.document_id != r.document
            || e.revision != r.revision
            || e.generation != r.generation
            || t.target != r.target
            || t.query.database != r.database
        {
            return;
        }
        match r.job.try_recv() {
            Ok(Ok(snippets)) => {
                for (name, sql) in snippets {
                    let mut item = Suggestion::new(name, "Library snippet", sql);
                    item.template = true;
                    self.active().editor.choices.push(item);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => self.completion = Some(r),
            _ => {}
        }
    }
}
