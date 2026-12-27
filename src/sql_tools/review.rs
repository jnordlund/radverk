//! Local edits only. Statement discovery here never enters the F8 execution path.
use super::{
    Job, Operation, Output, poll,
    styles::{self, Style, Styles},
};
use crate::{
    app::{Action, App, Dialog},
    dialog::ApprovalPage,
    syntax::Diagnostic,
    workspace,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind};
use std::ops::Range;
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    pub(super) range: Range<usize>,
    position: edtui::Index2,
    selection: Option<(edtui::Index2, edtui::Index2)>,
    pub caret: usize,
    tab: Uuid,
    document: (Uuid, u64),
    target: usize,
    connection: Option<(String, String, bool)>,
}
impl Source {
    pub fn new(app: &App) -> Self {
        let t = app.tab();
        Self {
            range: t.editor.range(),
            position: t.editor.caret(),
            selection: t.editor.selection_bounds(),
            caret: t.editor.caret_offset(),
            tab: t.id,
            document: (t.editor.document_id, t.editor.revision),
            target: t.target,
            connection: app
                .sources
                .get(t.target)
                .map(|s| (s.profile.id.clone(), s.profile.database.clone(), s.retired)),
        }
    }
    pub fn profile(&self) -> Option<&str> {
        self.connection.as_ref().map(|s| s.0.as_str())
    }
    pub fn current(&self, app: &App) -> bool {
        let t = app.tab();
        !t.sqlcmd
            && t.restoring.is_none()
            && t.id == self.tab
            && t.target == self.target
            && (t.editor.document_id, t.editor.revision) == self.document
            && t.editor.caret() == self.position
            && t.editor.selection_bounds() == self.selection
            && self
                .connection
                .as_ref()
                .map(|(id, db, retired)| (id, db, *retired))
                == app
                    .sources
                    .get(t.target)
                    .map(|s| (&s.profile.id, &s.profile.database, s.retired))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Choose(usize),
    Jump,
    CopyError,
    Ask,
    Apply,
    Scroll(isize),
    Pan(isize),
    View,
    CycleScope,
    NextStyle,
    OptionAt(usize),
    Save,
    Global,
    Profile,
    Import,
    Export,
    Back,
}
use Command::*;
impl From<Command> for Action {
    fn from(cmd: Command) -> Self {
        Self::SqlReview(cmd)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Errors,
    Selection,
    Statement,
    Document,
}
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Field {
    Name,
    Json,
}
pub struct Preview {
    pub before: String,
    pub after: String,
    pub span: Range<usize>,
    pub cursor: usize,
}
impl Preview {
    pub fn changed(&self) -> bool {
        self.before != self.after
    }
}

pub struct Panel {
    pub source: Source,
    pub scope: Scope,
    pub errors: Vec<Diagnostic>,
    pub index: usize,
    pub style: Style,
    pub name: String,
    pub field: Option<Field>,
    pub input: String,
    pub preview: Option<Preview>,
    pub status: String,
    pub split: bool,
    pub top: usize,
    pub left: usize,
    last_row: usize,
    last_column: usize,
    pub approval: ApprovalPage,
    pub offered: bool,
    job: Option<Job>,
    saving: Option<workspace::Job<Styles>>,
    span: Option<Range<usize>>,
    refresh: bool,
}
impl Panel {
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.saving.is_some() || self.refresh
    }
    pub fn errors(&self) -> bool {
        self.scope == Scope::Errors
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if self.saving.is_some() {
            return None;
        }
        if self.field.is_some() {
            return match k.code {
                Esc => Some(Back.into()),
                Enter if k.kind == KeyEventKind::Press => Some(Save.into()),
                Backspace => {
                    self.input.pop();
                    None
                }
                Char(c)
                    if k.modifiers
                        .difference(crossterm::event::KeyModifiers::SHIFT)
                        .is_empty() =>
                {
                    self.paste(&c.to_string());
                    None
                }
                _ => None,
            };
        }
        if !k.modifiers.is_empty() {
            return None;
        }
        let errors = self.errors();
        Some(
            match k.code {
                Esc => return Some(Action::Dismiss),
                Enter if errors => Jump,
                Enter if k.kind == KeyEventKind::Press => Apply,
                Char('f') if errors && k.kind == KeyEventKind::Press => Apply,
                Down if errors => Choose((self.index + 1) % self.errors.len()),
                Up if errors => Choose((self.index + self.errors.len() - 1) % self.errors.len()),
                Char('c') if errors => CopyError,
                Char('a') if errors => Ask,
                PageUp => Scroll(-5),
                PageDown => Scroll(5),
                Up => Scroll(-1),
                Down => Scroll(1),
                Left => Pan(-12),
                Right => Pan(12),
                Char('v') => View,
                _ if errors => return None,
                Tab => NextStyle,
                Char('r') => CycleScope,
                Char(c @ '1'..='9') => OptionAt(c as usize - '1' as usize),
                Char('s') => Save,
                Char('g') => Global,
                Char('p') => Profile,
                Char('i') => Import,
                Char('e') => Export,
                _ => return None,
            }
            .into(),
        )
    }
    pub fn paste(&mut self, text: &str) {
        let max = match self.field {
            Some(Field::Name) => 24,
            Some(Field::Json) => 2048,
            None => return,
        };
        if self.input.len() + text.len() <= max {
            self.input.push_str(text)
        } else {
            self.status = "Input too long.".into();
        }
    }
    fn invalidate(&mut self) {
        self.approval.invalidate();
        self.top = 0;
        self.left = 0;
        self.last_row = 0;
        self.last_column = self
            .errors
            .get(self.index)
            .map_or(0, |e| e.message.chars().count().saturating_sub(1));
        self.preview = None;
        self.refresh = true;
        self.status = "Checking with SQL helper…".into();
    }
    fn request(&mut self, app: &mut App) {
        self.refresh = false;
        let sql = app.tab().editor.text();
        let pos = self.source.caret;
        self.job = Some(match self.scope {
            Scope::Errors => {
                let e = &self.errors[self.index];
                let offset = sql
                    .split_inclusive('\n')
                    .take(e.line.saturating_sub(1))
                    .map(|l| l.chars().count())
                    .sum::<usize>()
                    .saturating_add(e.column.saturating_sub(1));
                app.sql_worker.submit(Operation::Fix, sql, offset..offset)
            }
            Scope::Statement if self.span.is_none() => {
                app.sql_worker.submit(Operation::Statement, sql, pos..pos)
            }
            _ => {
                let range = match self.scope {
                    Scope::Selection => self.source.range.clone(),
                    Scope::Statement => self.span.clone().unwrap(),
                    _ => 0..sql.chars().count(),
                };
                self.span = Some(range.clone());
                app.sql_worker.styled(sql, range, pos, self.style)
            }
        });
    }
    fn received(&mut self, app: &App, out: Output) -> bool {
        let sql = app.tab().editor.text();
        match out {
            Output::Statement { start, end }
                if self.scope == Scope::Statement
                    && self.span.is_none()
                    && start < end
                    && (start..=end).contains(&self.source.caret)
                    && end <= sql.chars().count() =>
            {
                self.span = Some(start..end);
                self.refresh = true;
            }
            Output::Styled {
                style,
                formatted,
                cursor,
            } if !self.errors()
                && style == self.style
                && !formatted.trim().is_empty()
                && cursor <= formatted.chars().count() =>
            {
                let Some(span) = self.span.clone() else {
                    return false;
                };
                let before = sql.chars().skip(span.start).take(span.len()).collect();
                self.preview = Some(Preview {
                    before,
                    after: formatted,
                    span,
                    cursor,
                });
            }
            Output::Fix { comma } if self.errors() => {
                let Some((at, ',')) = sql.char_indices().nth(comma) else {
                    return false;
                };
                let start = sql[..at].rfind('\n').map_or(0, |p| p + 1);
                let end = sql[at..].find('\n').map_or(sql.len(), |p| p + at);
                let before = sql[start..end].to_owned();
                let mut after = before.clone();
                after.remove(at - start);
                self.left = sql[start..at].chars().count().saturating_sub(24);
                self.preview = Some(Preview {
                    before,
                    after,
                    span: comma..comma + 1,
                    cursor: 0,
                });
            }
            _ => return false,
        }
        if let Some(p) = &self.preview {
            for text in [&p.before, &p.after] {
                for (i, line) in text.split('\n').enumerate() {
                    self.last_row = self.last_row.max(i);
                    self.last_column = self.last_column.max(line.chars().count().saturating_sub(1));
                }
            }
            if p.changed() && !self.errors() {
                self.top = p
                    .before
                    .split('\n')
                    .zip(p.after.split('\n'))
                    .take_while(|(a, b)| a == b)
                    .count()
                    .saturating_sub(1);
            }
            self.status = if self.errors() {
                "Unexpected comma before FROM. Remove it to finish the list."
            } else if !p.changed() {
                "Already formatted."
            } else {
                "Verified by ScriptDom. Apply edits only."
            }
            .into();
        }
        true
    }
    fn tick(&mut self, app: &mut App) {
        if let Some(result) = workspace::poll(&mut self.saving) {
            self.status = match result {
                Ok(s) => {
                    if let Some(style) = s.named.get(&self.input)
                        && *style == self.style
                    {
                        self.name = self.input.clone();
                    }
                    app.styles = s;
                    "Style preferences saved.".into()
                }
                Err(e) => e.message().into(),
            };
        }
        if let Some(result) = self.job.as_mut().and_then(poll) {
            self.job = None;
            if !self.refresh {
                match result {
                    Ok(out) => {
                        if !self.received(app, out) {
                            self.status = super::FAILED.into()
                        }
                    }
                    Err(err) => self.status = err.message().into(),
                }
            }
        }
        if self.refresh && self.job.is_none() {
            self.request(app)
        }
    }
    fn command(&mut self, app: &mut App, cmd: Command) -> bool {
        if self.saving.is_some() {
            return true;
        }
        if let Some(field) = self.field {
            match cmd {
                Back => {
                    self.field = None;
                    self.status.clear()
                }
                Save => match field {
                    Field::Name => {
                        if !styles::valid_name(&self.input)
                            || app.styles.named.contains_key(&self.input)
                        {
                            self.status =
                                "Use a new name (letters, digits, spaces, - or _).".into();
                            return true;
                        }
                        let mut next = app.styles.clone();
                        next.named.insert(self.input.clone(), self.style);
                        self.saving = Some(workspace::start(move || next.save()));
                        self.field = None;
                    }
                    Field::Json => {
                        let parsed = serde_json::from_str::<Style>(&self.input)
                            .ok()
                            .filter(|s| s.valid());
                        let Some(style) = parsed else {
                            self.status = "Invalid or unsupported style JSON.".into();
                            return true;
                        };
                        self.field = None;
                        self.style = style;
                        self.name = "Custom".into();
                        self.invalidate();
                    }
                },
                _ => {}
            }
            return true;
        }
        match cmd {
            Choose(i) if i < self.errors.len() => {
                self.index = i;
                self.invalidate()
            }
            Jump if self.errors() => {
                app.syntax.selected = Some(self.index);
                app.active().editor.jump_to_syntax(&self.errors[self.index]);
                app.act(Action::Editor);
                return false;
            }
            CopyError | Ask if self.errors() => {
                let e = &self.errors[self.index];
                let text = format!(
                    "Line {}, column {} · {}",
                    e.line,
                    e.column,
                    e.message.replace(char::is_control, " ")
                );
                if cmd == CopyError {
                    app.copy_name(text)
                } else {
                    let prompt = format!(
                        "-- Explain this local T-SQL syntax error and suggest a correction. {text}"
                    );
                    app.sidebar_draft(self.source.target, "Agent question", &prompt);
                    if app.tab().id != self.source.tab {
                        app.active().editor.select_all();
                        app.notice = format!(
                            "Review the question. {} opens Agents. Nothing shared.",
                            app.assigned_keys()[3]
                        );
                    }
                    return false;
                }
            }
            Apply if self.approval.allows(self.top.min(u16::MAX as usize)) && !self.busy() => {
                let Some(p) = &self.preview else { return true };
                if !p.changed() {
                    return true;
                }
                let editor = &mut app.active().editor;
                let applied = if self.errors() {
                    editor.remove_separator(p.span.start)
                } else {
                    editor
                        .apply_span(
                            p.span.clone(),
                            &p.after,
                            p.cursor,
                            self.scope == Scope::Selection,
                        )
                        .unwrap_or(false)
                };
                app.notice = if applied {
                    "SQL updated. Ctrl+Z in editor to undo."
                } else {
                    "SQL unchanged."
                }
                .into();
                return false;
            }
            View => {
                self.split ^= true;

                self.approval.invalidate()
            }
            Scroll(n) => self.top = self.top.saturating_add_signed(n).min(self.last_row),
            Pan(n) => {
                self.left = self.left.saturating_add_signed(n).min(self.last_column);
                self.approval.invalidate()
            }
            _ if self.errors() => {}
            CycleScope => {
                self.scope = match self.scope {
                    Scope::Selection => Scope::Statement,
                    Scope::Statement => Scope::Document,
                    _ if !self.source.range.is_empty() => Scope::Selection,
                    _ => Scope::Statement,
                };
                self.span = None;
                self.invalidate();
            }
            NextStyle => {
                let mut list = app.styles.list();
                let n = list
                    .position(|(name, _)| name == self.name)
                    .map_or(0, |i| i + 1);
                let (name, style) = app.styles.list().nth(n).unwrap_or(styles::BUILTINS[0]);
                self.style = style;
                self.name = name.into();
                self.invalidate();
            }
            OptionAt(i) if i < 9 => {
                self.style.change(i);
                self.name = "Custom".into();
                self.invalidate()
            }
            Global | Profile | Save if self.preview.is_none() || self.busy() => {
                self.status = "A verified preview is required to save preferences.".into();
            }
            Import | Save => {
                self.input.clear();
                self.field = Some(if cmd == Import {
                    Field::Json
                } else {
                    Field::Name
                });
                self.status.clear();
            }
            Export => app.copy_name(serde_json::to_string(&self.style).unwrap()),
            Global | Profile => {
                if !app
                    .styles
                    .list()
                    .any(|(n, s)| n == self.name && s == self.style)
                {
                    self.status = "Save this custom style first.".into();
                    return true;
                }
                let mut next = app.styles.clone();
                if cmd == Global {
                    next.global = Some(self.name.clone());
                } else if let Some(id) = self.source.profile() {
                    if next.profiles.get(id) == Some(&self.name) {
                        next.profiles.remove(id);
                    } else {
                        next.profiles.insert(id.to_owned(), self.name.clone());
                    }
                } else {
                    self.status = "No connection profile in demo.".into();
                    return true;
                }
                self.saving = Some(workspace::start(move || next.save()));
            }
            _ => {}
        }
        true
    }
}

impl App {
    pub fn open_sql_review(&mut self, errors: bool) {
        if self.tab().sqlcmd || self.tab().restoring.is_some() {
            self.notice = "SQL tools paused.".into();
            return;
        }
        if !errors && !self.tab().editor.has_sql_input() {
            self.notice = "No SQL here.".into();
            return;
        }
        let source = Source::new(self);
        let scope = if errors {
            if !self.syntax.matches(self.tab()) || self.syntax.current().is_none() {
                return;
            }
            Scope::Errors
        } else if source.range.is_empty() {
            Scope::Document
        } else {
            Scope::Selection
        };
        let (name, style) = self.styles.chosen(source.profile());
        let mut p = Box::new(Panel {
            source,
            scope,
            style,
            name: name.into(),
            index: self.syntax.selected.unwrap_or(0),
            errors: if errors {
                self.syntax.errors.clone()
            } else {
                vec![]
            },
            field: None,
            input: String::new(),
            preview: None,
            status: String::new(),
            split: false,
            top: 0,
            left: 0,
            last_row: 0,
            last_column: 0,
            approval: Default::default(),
            offered: false,
            job: None,
            saving: None,
            span: None,
            refresh: false,
        });
        self.active().editor.cancel_choices();
        p.invalidate();
        p.request(self);
        self.dialog = Some(Dialog::SqlReview(p));
    }

    pub fn update_sql_review(&mut self, cmd: Option<Command>) {
        let Some(Dialog::SqlReview(mut p)) = self.dialog.take() else {
            return;
        };
        if !p.source.current(self) || (p.errors() && !self.syntax.matches(self.tab())) {
            self.notice = "SQL or target changed. Reopen review.".into();
            return;
        }
        if let Some(cmd) = cmd {
            if !p.command(self, cmd) {
                return;
            }
        } else {
            p.tick(self)
        }
        self.dialog = Some(Dialog::SqlReview(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        syntax::Command::SyntaxDetails,
        tests::{paint, query_fixture},
    };
    use crossterm::event::{Event, KeyModifiers};
    #[test]
    fn quick_fix_rejects_modified_keys_and_a_revision_that_was_undone() {
        let sql = "SELECT 1, FROM t;";
        for stale in [false, true] {
            let mut a = query_fixture("PROD");
            a.active().editor.insert(sql);
            a.poll_syntax(std::time::Instant::now());
            a.syntax.errors.push(Diagnostic {
                line: 1,
                column: 11,
                message: "Unexpected FROM".into(),
            });
            a.act(SyntaxDetails);
            let Some(Dialog::SqlReview(mut p)) = a.dialog.take() else {
                panic!()
            };
            p.job = None;
            assert!(p.received(&a, Output::Fix { comma: 8 }));
            a.dialog = Some(Dialog::SqlReview(p));
            a.act(Apply);
            assert_eq!(a.tab().editor.text(), sql);
            assert!(paint(&mut a, 80, 24).contains("F Quick Fix"));
            a.input(Event::Key(KeyEvent::new(Char('f'), KeyModifiers::CONTROL)));
            assert_eq!(a.tab().editor.text(), sql);
            if stale {
                a.active().editor.insert("x");
                a.active()
                    .editor
                    .key(KeyEvent::new(Char('z'), KeyModifiers::CONTROL));
                assert_eq!(a.tab().editor.text(), sql);
            }
            a.act(Apply);
            assert!(a.dialog.is_none());
            assert_eq!(
                a.tab().editor.text(),
                if stale { sql } else { "SELECT 1 FROM t;" }
            );
            assert!(
                a.history.is_empty() && a.tab().saving.is_none() && a.tab().query.session.is_none()
            );
        }
    }
}
