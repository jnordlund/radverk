use super::Dialog;
use crate::app::Action::{self, *};
use crossterm::event::{
    KeyCode::{self, *},
    KeyEvent, KeyEventKind, KeyModifiers as Mods,
};
use radverk::{db::execution::Transaction, storage::Secret};

impl Dialog {
    // Every key belongs to the modal. None means it needs no further action.
    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        match self {
            Self::Agents => None, // The agent panel receives the whole event in App::input.
            Self::ChangePassword(p) => p.key(k),
            #[cfg(target_os = "linux")]
            Self::Password(p) => p.key(k),
            Self::Layout(split) => split.key(k),
            Self::Docker(p) => p.key(k),
            Self::Profiles(p) => p.key(k),
            Self::Transactions => transaction_key(k, scroll),
            Self::Columns(p) => p.key(k),
            Self::Compare(p) => p.key(k),
            Self::Tools(p) => p.key(k, scroll),
            Self::Project => crate::project::Project::key(k),
            Self::NewCsv(p) => p.key(k),
            Self::Designer(p) => p.key(k),
            Self::Schema(p) => p.key(k),
            Self::Store(p) => p.key(k.code),
            Self::Profiler(p) => p.key(k, scroll),
            Self::Scripts(menu) => menu.key(k, scroll),
            Self::Database(form) => form.key(k, scroll),
            Self::Cell(draft) => draft.key(k, scroll),
            Self::Insert(form) => form.key(k, scroll),
            Self::Csv(form) => form.key(k, scroll),
            Self::Palette(p) => p.key(k),
            Self::Library(p) => p.key(k),
            Self::QuickMenu(menu) => menu.key(k),
            Self::Plan(p) => p.key(k.code),
            Self::Help(p) => p.key(k),
            Self::Checking(_) => (k.code == Esc).then_some(Dismiss),
            Self::History(p) => p.key(k),
            Self::Relations(_) => scroll_delta(k.code, 6)
                .map(|delta| crate::relations::Command::SelectRelation(delta).into())
                .or_else(|| message_key(k, scroll)),
            Self::Server(draft) => draft.key(k, scroll),
            Self::Objects(p) => p.key(k),
            Self::Metadata(p) => p.key(k, scroll),
            Self::Approve(r) => review_key(k, r.body.page),
            Self::RowWrite(r) => review_key(k, r.body.page),
            Self::Write(_) | Self::Overwrite(_) | Self::Prod(_) | Self::Discard(_) => {
                confirmation_key(k, scroll)
            }
            Self::Export(s) | Self::Filter(s) | Self::FindDatabase(s) | Self::Path(_, s) => {
                text_key(k, scroll, || Some(s))
            }
            Self::Summary(..)
            | Self::Sql(_)
            | Self::Sqlcmd(_)
            | Self::SqlcmdError(_)
            | Self::Syntax(_)
            | Self::PreparingDelete(_)
            | Self::Quick(_) => message_key(k, scroll),
        }
    }

    pub fn paste(&mut self, text: String) {
        match self {
            Self::ChangePassword(p) => p.paste(Secret::new(text)),
            #[cfg(target_os = "linux")]
            Self::Password(p) => p.paste(Secret::new(text)),
            Self::Docker(p) => p.paste(Secret::new(text)),
            Self::Profiles(p) => p.paste(Secret::new(text)),
            Self::Tools(p) => p.paste(&text),
            Self::NewCsv(p) => p.paste(&text),
            Self::Designer(p) => p.paste(&text),
            Self::Schema(p) => p.paste(&text),
            Self::Profiler(p) => p.paste(&text),
            Self::Database(form) => form.paste(&text),
            Self::Cell(draft) => draft.paste(&text),
            Self::Insert(form) => form.paste(&text),
            Self::Csv(form) => form.paste(&text),
            Self::Palette(p) => p.paste(&text),
            Self::Library(p) => p.paste(&text),
            Self::Help(p) => p.paste(&text),
            Self::History(p) => p.paste(&text),
            Self::Server(draft) => draft.paste(&text),
            Self::Objects(p) => p.paste(&text),
            Self::Metadata(p) => p.paste(&text),
            Self::Export(s) | Self::Filter(s) | Self::FindDatabase(s) | Self::Path(_, s) => {
                paste_text(s, &text);
            }
            Self::Agents
            | Self::Layout(_)
            | Self::Transactions
            | Self::Columns(_)
            | Self::Compare(_)
            | Self::Summary(..)
            | Self::Project
            | Self::Store(_)
            | Self::Sql(_)
            | Self::Sqlcmd(_)
            | Self::SqlcmdError(_)
            | Self::Syntax(_)
            | Self::Scripts(_)
            | Self::PreparingDelete(_)
            | Self::RowWrite(_)
            | Self::Write(_)
            | Self::QuickMenu(_)
            | Self::Plan(_)
            | Self::Quick(_)
            | Self::Checking(_)
            | Self::Overwrite(_)
            | Self::Prod(_)
            | Self::Approve(_)
            | Self::Relations(_)
            | Self::Discard(_) => {}
        }
    }
}

fn transaction_key(k: KeyEvent, scroll: &mut u16) -> Option<Action> {
    if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
        match k.code {
            Char('b') => return Some(ReviewTransaction(Transaction::Begin)),
            Char('c') => return Some(ReviewTransaction(Transaction::Commit)),
            Char('r') => return Some(ReviewTransaction(Transaction::Rollback)),
            _ => {}
        }
    }
    message_key(k, scroll)
}

pub const SINGLE_VALUE: &str = "Paste a single value without tabs or line breaks.";

pub fn paste_text(field: &mut String, text: &str) {
    field.extend(text.chars().filter(|c| !c.is_control()));
}

// Looking up a field can clear errors, reset a filter or turn NULL into text.
// Only do it when the keystroke actually edits the field.
pub fn text_key<'a>(
    k: KeyEvent,
    scroll: &mut u16,
    field: impl FnOnce() -> Option<&'a mut String>,
) -> Option<Action> {
    let ctrl = k.modifiers.contains(Mods::CONTROL);
    match k.code {
        Char(c) if !ctrl => field()?.push(c),
        Backspace => {
            field()?.pop();
        }
        Char('u') if ctrl => field()?.clear(),
        _ => return message_key(k, scroll),
    }
    None
}

pub fn message_key(k: KeyEvent, scroll: &mut u16) -> Option<Action> {
    match k.code {
        Esc => Some(Dismiss),
        Enter => Some(Confirm),
        _ => {
            scroll_text(k.code, scroll);
            None
        }
    }
}

fn scroll_text(code: KeyCode, scroll: &mut u16) {
    match code {
        Up | PageUp => *scroll = scroll.saturating_sub(1),
        Down | PageDown => *scroll = scroll.saturating_add(1),
        _ => {}
    }
}

pub fn scroll_delta(code: KeyCode, page: usize) -> Option<isize> {
    Some(match code {
        Up => -1,
        Down => 1,
        PageUp => -(page as isize),
        PageDown => page as isize,
        Home => isize::MIN,
        End => isize::MAX,
        _ => return None,
    })
}

pub fn review_key(k: KeyEvent, page: usize) -> Option<Action> {
    scroll_delta(k.code, page)
        .map(ScrollReview)
        .or_else(|| approval(k))
}

pub fn confirmation_key(k: KeyEvent, scroll: &mut u16) -> Option<Action> {
    scroll_text(k.code, scroll);
    approval(k)
}

pub fn confirms(k: KeyEvent) -> bool {
    k.code == Char('y') && k.kind == KeyEventKind::Press && k.modifiers.is_empty()
}

pub fn approval(k: KeyEvent) -> Option<Action> {
    match k.code {
        Esc | Enter => Some(Dismiss),
        _ if confirms(k) => Some(Confirm),
        _ => None,
    }
}
