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
    text: String,
    cursor_delta: isize,
}

impl Suggestion {
    fn new(label: impl Into<String>, detail: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            text: text.into(),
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
    format!("{}.{}", quote(&o.schema), quote(&o.name))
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
    if !ctx.table {
        let mut columns = |object: &Object, qualifier: Option<&str>| {
            for (name, ty) in &object.columns {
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
                list.push(Suggestion::new(label, ty, text));
            }
        };
        if let Some(name) = scope.last() {
            if scope.len() == 1 {
                let mut found = sources.iter().filter(|b| eq(b.name, name));
                if let Some(b) = found.next() {
                    if found.next().is_none() {
                        columns(&objects[b.index], None);
                    }
                    return list;
                }
            }
            let mut found = objects
                .iter()
                .filter(|o| matches_object(o, schema.filter(|_| scope.len() == 2), name));
            if let Some(o) = found.next() {
                if found.next().is_none() {
                    columns(o, None);
                }
                return list;
            }
            if scope.len() == 2 {
                return list;
            }
        } else {
            for b in &sources {
                columns(&objects[b.index], (ctx.sources.len() > 1).then_some(b.name));
            }
        }
    }
    if ctx.join {
        for b in &sources {
            for fk in &catalog.relations {
                let reverse = b.index == fk.referenced;
                if !reverse && b.index != fk.parent {
                    continue;
                }
                let other = &objects[if reverse { fk.parent } else { fk.referenced }];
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
                let on = fk
                    .columns
                    .iter()
                    .map(|(left, right)| {
                        let (l, r) = if reverse {
                            (right, left)
                        } else {
                            (left, right)
                        };
                        format!(
                            "{}.{} = {}.{}",
                            quote(b.name),
                            quote(l),
                            quote(&alias),
                            quote(r)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");
                list.push(Suggestion::new(
                    format!("JOIN {}", other.label()),
                    &on,
                    format!("{target} ON {on}"),
                ));
            }
        }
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
                    "Function".into(),
                    name.into(),
                    has_paren,
                ));
            }
        }
    }
    let mut schemas = HashSet::new();
    for o in objects {
        if scope.is_empty() && matches(&o.schema) && schemas.insert(&o.schema) {
            list.push(Suggestion::new(&o.schema, "Schema", quote(&o.schema)));
        }
        if !matches(&o.name) || !in_schema(o) {
            continue;
        }
        let (name, text) = if schema.is_some() {
            (o.name.clone(), quote(&o.name))
        } else {
            (o.label(), qualified(o))
        };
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
                    format!("Function {ty}"),
                    text,
                    has_paren,
                ));
            }
            Kind::Procedure if !ctx.table => list.push(Suggestion::new(name, "Procedure", text)),
            _ => {}
        }
    }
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
    }

    pub fn accept(&mut self, i: usize) {
        if i >= self.choices.len() {
            return;
        }
        let item = self.choices.swap_remove(i);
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
