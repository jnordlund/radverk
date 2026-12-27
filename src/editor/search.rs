//! Search a frozen set of documents. Revalidate every participant before writing any.
use super::{
    Editor, Index2, Lines, at_char,
    commands::{
        Command::{self, *},
        Panel,
    },
    context,
};
use crate::{
    app::{App, Dialog, Tab},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use regex::RegexBuilder;
use std::{ops::Range, sync::Arc};
use uuid::Uuid;

pub const SCOPES: [&str; 3] = ["Tab", "All tabs", "Selection"];
pub const ROLES: [&str; 4] = ["Any", "Table", "Column", "Alias"];
pub const FILTERS: [&str; 3] = ["Any target", "Connection", "Database"];
#[derive(Default, Clone, Copy)]
pub struct Options {
    pub scope: usize,
    pub role: usize,
    pub target: usize,
    pub insensitive: bool,
    pub words: bool,
    pub regex: bool,
    pub code: bool,
}
struct Document {
    id: Uuid,
    editor: Uuid,
    rev: u64,
    profile: String,
    database: String,
    text: String,
    label: String,
    selection: Range<usize>,
}
fn target(app: &App, t: &Tab) -> (String, String, String) {
    let p = app.sources.get(t.target).map(|s| &s.profile);
    (
        p.map_or_else(String::new, |p| p.id.clone()),
        t.query
            .database
            .clone()
            .or_else(|| p.map(|p| p.database.clone()))
            .unwrap_or_default(),
        p.map_or_else(|| "Demo".into(), |p| p.name.clone()),
    )
}
impl Document {
    fn matches(&self, t: &Tab) -> bool {
        self.id == t.id && self.editor == t.editor.document_id && self.rev == t.editor.revision
    }
}
pub struct Hit {
    pub doc: usize,
    pub row: usize,
    pub col: usize,
    pub end: usize,
    range: Range<usize>,
    pub replacement: String,
    pub included: bool,
}
type Matches = Result<Vec<Hit>, &'static str>;
#[derive(Default)]
pub struct Search {
    docs: Arc<Vec<Document>>,
    origin: usize,
    pub options: Options,
    pub hits: Vec<Hit>,
    pub current: usize,
    pub review: bool,
    pub(crate) approval: crate::dialog::ApprovalPage,
    pub offered: bool,
    pub scroll: usize,
    pub error: Option<&'static str>,
    job: Option<Job<Matches>>,
    pending: bool,
    history: usize,
}
impl Search {
    pub fn new(app: &App, all: bool) -> Self {
        let mut s = Self::default();
        s.options.scope = usize::from(all);
        s.capture(app);
        s
    }
    fn capture(&mut self, app: &App) {
        let all = self.options.scope == 1;
        self.origin = if all { app.current } else { 0 };
        self.docs = Arc::new(
            app.tabs
                .iter()
                .enumerate()
                .filter(|(i, _)| all || *i == app.current)
                .map(|(i, t)| {
                    let (profile, database, name) = target(app, t);
                    let text = t.editor.text();
                    let range = t.editor.range();
                    let selection =
                        at_char(&text, range.start).unwrap()..at_char(&text, range.end).unwrap();
                    Document {
                        id: t.id,
                        editor: t.editor.document_id,
                        rev: t.editor.revision,
                        profile,
                        label: format!(
                            "{} · {name} / {}",
                            app.tab_label(i),
                            if database.is_empty() {
                                "Demo"
                            } else {
                                &database
                            }
                        ),
                        database,
                        text,
                        selection,
                    }
                })
                .collect(),
        );
    }
    pub fn highlights(&self, t: &Tab) -> &[Hit] {
        let Some(i) = self.docs.iter().position(|d| d.matches(t)) else {
            return &[];
        };
        &self.hits
            [self.hits.partition_point(|h| h.doc < i)..self.hits.partition_point(|h| h.doc <= i)]
    }
    pub fn label(&self, h: &Hit) -> &str {
        &self.docs[h.doc].label
    }
    pub fn context(&self, h: &Hit) -> String {
        let text = &self.docs[h.doc].text;
        let before = text[..h.range.start]
            .chars()
            .rev()
            .take_while(|c| *c != '\n')
            .take(14)
            .collect::<Vec<_>>();
        let after = text[h.range.end..]
            .chars()
            .take_while(|c| *c != '\n')
            .take(14)
            .collect::<String>();
        format!(
            "{}{}{}",
            before.into_iter().rev().collect::<String>(),
            self.matched(h).chars().take(24).collect::<String>(),
            after
        )
    }
    pub fn matched(&self, h: &Hit) -> &str {
        &self.docs[h.doc].text[h.range.clone()]
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn finish(&mut self, result: Matches) {
        match result {
            Ok(hits) => self.hits = hits,
            Err(e) => self.error = Some(e),
        }
    }
    pub fn tick(&mut self, find: &str, replace: &str) {
        if let Some(result) = poll(&mut self.job) {
            if self.pending {
                self.pending = false;
                self.scan(find, replace)
            } else {
                self.finish(result.unwrap_or(Err("Search interrupted")))
            }
        }
    }
    pub fn scan(&mut self, find: &str, replace: &str) {
        self.current = 0;
        self.review = false;
        self.hits.clear();
        self.error = None;
        if self.busy() {
            self.pending = true;
            return;
        }
        if find.is_empty() {
            return;
        }
        let options = self.options;
        let origin = self.origin;
        let docs = self.docs.clone();
        let size = if options.scope == 1 {
            docs.iter().map(|d| d.text.len()).sum()
        } else {
            docs[origin].text.len()
        };
        if size > 65536 || options.regex {
            let (find, replace) = (find.to_owned(), replace.to_owned());
            self.job = Some(start(move || {
                Ok(scan(&docs, origin, options, &find, &replace))
            }));
        } else {
            self.finish(scan(&docs, origin, options, find, replace))
        }
    }
}

fn scan(docs: &[Document], origin: usize, opt: Options, find: &str, replace: &str) -> Matches {
    if find.len() > 4096 || replace.len() > 65536 {
        return Err("Search or replacement too long");
    }
    let pattern = if opt.regex {
        find.into()
    } else {
        regex::escape(find)
    };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(opt.insensitive)
        .size_limit(2 << 20)
        .build()
        .map_err(|_| "Invalid or overly complex expression")?;
    let mut hits = vec![];
    let references = replace.matches('$').count();
    let mut total = 0usize;
    let active = &docs[origin];
    if opt.scope == 2 && active.selection.is_empty() {
        return Err("Select text before opening Find");
    }
    for (doc, d) in docs.iter().enumerate() {
        if doc != origin
            && (opt.scope != 1
                || opt.target > 0 && d.profile != active.profile
                || opt.target == 2 && d.database != active.database)
        {
            continue;
        }
        let spans = if opt.code || opt.role != 0 {
            context::search_spans(&d.text, opt.role)
        } else {
            vec![]
        };
        let mut offset = 0;
        for (row, line) in d.text.split('\n').enumerate() {
            let (mut last, mut chars) = (0, 0);
            for caps in re.captures_iter(line) {
                let m = caps.get(0).unwrap();
                let range = offset + m.start()..offset + m.end();
                if opt.scope == 2
                    && (range.start < active.selection.start || range.end > active.selection.end)
                {
                    continue;
                }
                if opt.words
                    && (line[..m.start()].ends_with(context::word_char)
                        || line[m.end()..].starts_with(context::word_char))
                {
                    continue;
                }
                if opt.code || opt.role != 0 {
                    let span = spans.get(spans.partition_point(|s| s.end <= range.start));
                    if opt.role == 0 && span.is_some_and(|s| s.start < range.end)
                        || opt.role != 0
                            && !span.is_some_and(|s| s.start <= range.start && range.end <= s.end)
                    {
                        continue;
                    }
                }
                if m.is_empty() {
                    return Err("Use a pattern that consumes text");
                }
                if hits.len() >= 10000 {
                    return Err("More than 10,000 hits. Narrow the search.");
                }
                let mut replacement = String::new();
                if opt.regex {
                    if references.saturating_mul(m.len()) > 16 << 20 {
                        return Err("Replacement too large");
                    }
                    caps.expand(replace, &mut replacement)
                } else {
                    replacement.push_str(replace)
                }
                total += replacement.len();
                if total > 16 << 20 {
                    return Err("Replacement exceeds 16 MiB");
                }
                let col = chars + line[last..m.start()].chars().count();
                chars = col + m.as_str().chars().count();
                last = m.end();
                hits.push(Hit {
                    doc,
                    row,
                    col,
                    end: chars,
                    range,
                    replacement,
                    included: true,
                });
            }
            offset += line.len() + 1;
        }
    }
    Ok(hits)
}
impl App {
    pub fn find_action(&mut self, cmd: Command) {
        let Some(Dialog::Tools(mut p)) = self.dialog.take() else {
            return;
        };
        self.search_command(&mut p, cmd);
        self.dialog = Some(Dialog::Tools(p));
    }
    fn search_command(&mut self, p: &mut Panel, cmd: Command) {
        p.status.clear();
        let s = &mut p.search;
        if s.review {
            if cmd != Apply {
                s.approval.invalidate();
            }
            if !matches!(cmd, Scroll(_)) {
                s.scroll = 0
            }
            match cmd {
                Scroll(delta) => {
                    let hit = &s.hits[s.current];
                    s.scroll = s.scroll.saturating_add_signed(delta).min(
                        s.matched(hit)
                            .chars()
                            .count()
                            .max(hit.replacement.chars().count())
                            .saturating_sub(1)
                            / 32,
                    );
                }
                Back => s.review = false,
                Toggle => s.hits[s.current].included ^= true,
                ToggleTab => {
                    let h = &s.hits[s.current];
                    let (doc, on) = (h.doc, !h.included);
                    for hit in &mut s.hits {
                        if hit.doc == doc {
                            hit.included = on
                        }
                    }
                }
                Pick(i) if i < s.hits.len() => {
                    s.current = i;
                    s.hits[i].included ^= true;
                }
                Next => s.current = (s.current + 1) % s.hits.len(),
                Previous => s.current = (s.current + s.hits.len() - 1) % s.hits.len(),
                Apply if s.approval.allows(s.current) => self.apply_search(p, false),
                _ => {}
            }
            return;
        }
        let previous_scope = s.options.scope;
        let o = &mut s.options;
        match cmd {
            Field(second) => {
                p.second = second;
                return;
            }
            Scope => o.scope = (o.scope + 1) % 3,
            Case => o.insensitive ^= true,
            Words => o.words ^= true,
            Regex => o.regex ^= true,
            Code => o.code ^= true,
            Role => o.role = (o.role + 1) % 4,
            Target => {
                o.scope = 1;
                o.target = (o.target + 1) % 3;
            }
            History => {
                if self.find_history.is_empty() {
                    p.status = "No session searches".into();
                    return;
                }
                s.history %= self.find_history.len();
                p.find = self.find_history[s.history].clone();
                s.history += 1;
            }
            Next | Previous | Replace | ReplaceAll => {
                if s.busy() || s.error.is_some() {
                    return;
                }
                if p.find.is_empty() {
                    p.status = "Enter text to find".into();
                    return;
                }
                self.find_history.retain(|v| v != &p.find);
                self.find_history.insert(0, p.find.clone());
                self.find_history.truncate(20);
                if s.hits.is_empty() {
                    p.status = "No matches".into();
                    return;
                }
                if cmd == ReplaceAll {
                    s.review = true;
                    s.scroll = 0;
                    return;
                }
                let t = self.tab();
                let r = t.editor.range();
                let Some(i) = s.docs.iter().position(|d| d.matches(t)) else {
                    p.status = "Document changed. Reopen Find.".into();
                    return;
                };
                let d = &s.docs[i];
                let a = at_char(&d.text, r.start).unwrap();
                let b = at_char(&d.text, r.end).unwrap();
                let current = s.hits.iter().position(|h| h.doc == i && h.range == (a..b));
                if cmd == Replace
                    && let Some(n) = current
                {
                    s.current = n;
                    self.apply_search(p, true);
                    return;
                }
                let n = if cmd == Previous {
                    s.hits
                        .iter()
                        .rposition(|h| (h.doc, h.range.start) < (i, a))
                        .unwrap_or(s.hits.len() - 1)
                } else {
                    s.hits
                        .iter()
                        .position(|h| {
                            (h.doc, h.range.start) >= (i, if current.is_some() { b } else { a })
                        })
                        .unwrap_or(0)
                };
                let h = &s.hits[n];
                let Some(index) = self.tabs.iter().position(|t| s.docs[h.doc].matches(t)) else {
                    p.status = "Document changed. Reopen Find.".into();
                    return;
                };
                s.current = n;
                if self.current != index {
                    self.agents.cancel_edit();
                }
                self.current = index;
                self.tab_cursor = index;
                let ed = &mut self.active().editor;
                ed.anchor = Some(Index2::new(h.row, h.col));
                ed.set_cursor(Index2::new(h.row, h.end), true);
                p.status = format!("Match {} of {} · line {}", n + 1, s.hits.len(), h.row + 1);
                return;
            }
            _ => return,
        }
        if s.options.scope != previous_scope {
            let original = &s.docs[s.origin];
            let keep = original
                .matches(self.tab())
                .then(|| original.selection.clone());
            s.capture(self);
            if let Some(selected) = keep {
                Arc::get_mut(&mut s.docs).unwrap()[s.origin].selection = selected;
            }
        }
        p.refresh()
    }
    fn apply_search(&mut self, p: &mut Panel, single: bool) {
        let s = &mut p.search;
        let mut plan = vec![];
        let mut count = 0;
        for (i, d) in s.docs.iter().enumerate() {
            let mut last = 0;
            let mut new = String::new();
            let hits = if single {
                &s.hits[s.current..=s.current]
            } else {
                &s.hits
                    [s.hits.partition_point(|h| h.doc < i)..s.hits.partition_point(|h| h.doc <= i)]
            };
            for h in hits.iter().filter(|h| h.doc == i && (single || h.included)) {
                new.push_str(&d.text[last..h.range.start]);
                new.push_str(&h.replacement);
                last = h.range.end;
                count += 1;
            }
            if last == 0 {
                continue;
            }
            let Some(index) = self.tabs.iter().position(|t| {
                d.matches(t) && t.saving.is_none() && t.restoring.is_none() && {
                    let (profile, db, _) = target(self, t);
                    profile == d.profile && db == d.database
                }
            }) else {
                s.review = false;
                s.capture(self);
                p.refresh();
                p.status = "Document or target changed. Review again.".into();
                return;
            };
            new.push_str(&d.text[last..]);
            if new != d.text {
                plan.push((index, i, new));
            }
        }
        if plan.is_empty() {
            p.status = "No changes selected".into();
            return;
        }
        let group = (plan.len() > 1).then(|| (Uuid::new_v4(), plan.len()));
        if !plan.iter().any(|e| e.0 == self.current) {
            self.agents.cancel_edit();
            self.current = plan[0].0;
            self.tab_cursor = self.current;
        }
        for (index, i, new) in plan {
            let e = &mut self.tabs[index].editor;
            e.cancel_snippet();
            if single {
                e.insert(&s.hits[s.current].replacement);
            } else {
                e.capture_change(&s.docs[i].text, &new);
                e.undo.back_mut().unwrap().group = group;
                e.state.lines = Lines::from(new);
                e.set_cursor(Index2::new(0, 0), false);
            }
        }
        let original = &s.docs[s.origin];
        let saved = original.selection.clone();
        let id = original.id;
        let original_len = original.text.len();

        s.capture(self);
        if s.options.scope == 2 && s.docs[s.origin].id == id {
            let delta = s.docs[s.origin].text.len() as isize - original_len as isize;
            Arc::get_mut(&mut s.docs).unwrap()[s.origin].selection =
                saved.start..saved.end.saturating_add_signed(delta);
        }
        p.refresh();
        p.status = format!("Replaced {count} · Unsaved · Ctrl+Z after closing");
    }
    pub fn document_undo(&mut self, redo: bool) {
        let key = KeyEvent::new(
            KeyCode::Char(if redo { 'y' } else { 'z' }),
            KeyModifiers::CONTROL,
        );
        let top =
            |e: &Editor| if redo { e.redo.last() } else { e.undo.back() }.and_then(|s| s.group);
        let Some(id) = top(&self.tab().editor) else {
            self.active().editor.key(key);
            return;
        };
        if self
            .tabs
            .iter()
            .filter(|t| top(&t.editor) == Some(id))
            .count()
            != id.1
        {
            self.notice = "Check newer edits or missing tabs before grouped undo/redo.".into();
            return;
        }
        for t in &mut self.tabs {
            if top(&t.editor) == Some(id) {
                t.editor.key(key)
            }
        }
    }
}
