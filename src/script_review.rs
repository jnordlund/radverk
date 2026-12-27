//! SQLCMD review owns a frozen expansion. Browsing it never reads or runs another file.
use crate::{
    app::{Action, App, Dialog},
    document::{Document, Format},
    query::{Approval, REVIEW_WIDTH, Review, ReviewBody},
    workspace::start,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as M};
use radverk::db::sqlcmd::Script;
use std::collections::HashMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Sql,
    Files,
    Variables,
    Compare,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    View(View),
    Reveal,
    Batch(isize),
    Open,
    Expanded,
    Edit,
    Select(usize),
    Move(isize),
    Uses(isize),
}
impl From<Cmd> for Action {
    fn from(c: Cmd) -> Action {
        Self::ScriptReview(c)
    }
}
#[derive(Default)]
pub struct Inspector {
    pub view: View,
    pub cursor: usize,
    pub use_page: usize,
    pub input: Option<String>,
    pub overrides: HashMap<String, String>,
    pub revealed: bool,
    pub masked: bool,
    batch: usize,
    offsets: Vec<usize>,
}
impl Inspector {
    pub fn document(&mut self, a: &Approval, s: &Script) -> ReviewBody {
        use std::fmt::Write;
        self.masked = !self.revealed
            && (s.masked != s.sql
                || (1..=s.sources.includes.len()).any(|i| s.sources.hidden_path(i)));
        let sources = &s.sources;
        let mut text = format!(
            "Files: {} · Batches: {} · Variables: {}\nSource 0  {}\n",
            sources.includes.len() + 1,
            s.batches,
            s.variables.len(),
            sources.label(0)
        );
        for i in 0..sources.includes.len() {
            let (parent, line) = sources.parents[i];
            let _ = writeln!(
                text,
                "Include {} ← {parent}:{line}  {}",
                i + 1,
                sources.review_label(i + 1, self.revealed)
            );
        }
        let _ = writeln!(text, "── Expanded SQL · file:line · * substitution ──");
        let sql_start = Document::plain(text.trim_end(), REVIEW_WIDTH, Format::Sql).lines;
        let sql = if self.masked { &s.masked } else { &s.sql };
        self.offsets.clear();
        let mut last = 0;
        for (i, (line, raw)) in sql
            .split_terminator('\n')
            .zip(s.original.split_terminator('\n'))
            .enumerate()
        {
            if s.starts.get(self.offsets.len()) == Some(&(i + 1)) {
                let top = self.offsets.last().copied().unwrap_or(0)
                    + Document::plain(&text[last..text.len() - 1], REVIEW_WIDTH, Format::Sql).lines;
                last = text.len();
                self.offsets.push(top);
            }
            let (file, row) = sources.location(i + 1).unwrap();
            let changed = raw != line;
            if self.view == View::Compare && changed {
                let _ = writeln!(text, "− {file}:{row} {raw}");
            }
            let _ = writeln!(
                text,
                "{} {file}:{row}  {line}",
                if changed { "*" } else { " " }
            );
        }
        ReviewBody {
            target: Document::plain(&a.target, REVIEW_WIDTH, Format::Heading),
            sql: Some(Document::plain(&text, REVIEW_WIDTH, Format::Sql)),
            pending: None,
            top: 0,
            page: 0,
            can_approve: false,
            approval: Default::default(),
            sql_start,
        }
    }
    pub fn key(&mut self, k: KeyEvent, page: usize) -> Option<Action> {
        use Cmd::*;
        if let Some(input) = &mut self.input {
            match k.code {
                Esc => self.input = None,
                Enter => return Some(Edit.into()),
                Char('u') if k.modifiers == M::CONTROL => input.clear(),
                Char(c)
                    if (k.modifiers - M::SHIFT).is_empty()
                        && !c.is_control()
                        && input.len() < 4096 =>
                {
                    input.push(c)
                }
                Backspace => {
                    input.pop();
                }
                _ => {}
            }
            return None;
        }
        let list = matches!(
            self.view,
            crate::script_review::View::Files | crate::script_review::View::Variables
        );
        use crate::script_review::View as V;
        Some(
            match k.code {
                F(2) => View(V::Files),
                F(3) => View(V::Variables),
                F(6) => View(if self.view == V::Compare {
                    V::Sql
                } else {
                    V::Compare
                }),
                F(7) => Reveal,
                F(8) => Batch(if k.modifiers.contains(M::SHIFT) {
                    -1
                } else {
                    1
                }),
                F(4) if self.view == V::Files => Open,
                Char('o') if k.modifiers == M::CONTROL => Expanded,
                Esc if self.view != V::Sql => View(V::Sql),
                Left if self.view == V::Variables => Uses(-1),
                Right if self.view == V::Variables => Uses(1),
                Up if list => Move(-1),
                Down if list => Move(1),
                Enter if self.view == V::Variables => Edit,
                Enter if list => Open,
                Esc => return Some(Action::Dismiss),
                _ if list => return None,
                _ => return crate::dialog::input::review_key(k, page),
            }
            .into(),
        )
    }
}
impl App {
    pub fn script_action(&mut self, a: Action) {
        let Action::ScriptReview(c) = a else {
            self.prompt_action(a);
            return;
        };
        let Some(Dialog::Approve(mut r)) = self.dialog.take() else {
            return;
        };
        let Some(s) = &r.script else {
            self.dialog = Some(Dialog::Approve(r));
            return;
        };
        let p = &mut r.inspector;
        let mut rebuild = false;
        let count = if p.view == View::Files {
            s.sources.includes.len() + 1
        } else {
            s.variables.len()
        };
        if matches!(c, Cmd::Select(_) | Cmd::Move(_) | Cmd::View(_)) {
            p.use_page = 0;
        }
        match c {
            Cmd::Uses(d) if p.view == View::Variables && p.cursor < count => {
                p.use_page = p
                    .use_page
                    .saturating_add_signed(d)
                    .min(s.variables[p.cursor].uses.len().saturating_sub(1) / 4)
            }
            Cmd::Select(i) if i < count && p.input.is_none() => p.cursor = i,
            Cmd::Move(d) => {
                p.cursor = p
                    .cursor
                    .saturating_add_signed(d)
                    .min(count.saturating_sub(1))
            }
            Cmd::View(v) => {
                rebuild = (v == View::Compare || p.view == View::Compare) && v != p.view;
                p.view = v;
                p.cursor = 0;
                p.input = None
            }
            Cmd::Reveal => {
                p.revealed ^= true;
                rebuild = true
            }
            Cmd::Batch(d) if matches!(p.view, View::Sql | View::Compare) => {
                p.batch = (p.batch as isize + d).rem_euclid(s.batches as isize) as usize;
                r.body.top = p.offsets[p.batch];
            }
            Cmd::Open
                if p.view == View::Files
                    && p.cursor > 0
                    && (p.revealed || !s.sources.hidden_path(p.cursor)) =>
            {
                {
                    let (path, text) = &s.sources.includes[p.cursor - 1];
                    let label = path.file_name().unwrap_or_default().to_string_lossy();
                    self.sidebar_draft(self.tab().target, &label, text)
                }
                return;
            }
            Cmd::Expanded if !p.masked && p.view == View::Sql => {
                self.sidebar_draft(self.tab().target, "Expanded SQL", &s.sql);
                return;
            }
            Cmd::Edit if p.view == View::Variables && p.cursor < count => {
                if let Some(value) = p.input.take() {
                    p.overrides
                        .insert(s.variables[p.cursor].name.to_lowercase(), value);
                    p.view = View::Sql;
                    p.batch = 0;
                    p.use_page = 0;
                    p.cursor = 0;
                    p.revealed = false;
                    self.dialog = Some(Dialog::Sqlcmd(Some(start(move || {
                        Ok(Review::sqlcmd(r.snapshot, r.inspector))
                    }))));
                    return;
                }
                p.input = Some(String::new());
            }
            _ => {}
        }
        if rebuild {
            self.dialog = Some(Dialog::Sqlcmd(Some(start(move || {
                r.body = r
                    .inspector
                    .document(&r.snapshot, r.script.as_ref().unwrap());
                Ok(Ok(*r))
            }))));
        } else {
            self.dialog = Some(Dialog::Approve(r))
        }
    }
}
