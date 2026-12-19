mod keyboard;
mod mouse;

use crate::app::{Action::*, App, Dialog};
use crossterm::event::{Event, KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};

impl Dialog {
    fn text_field(&mut self) -> Option<&mut String> {
        match self {
            Self::Profiler(p) => p.field(),
            Self::Library(p) => p.field(),
            Self::Tools(p) => p.field(),
            Self::Database(f) => f.field(),
            Self::Metadata(panel) => {
                panel.top = 0;
                Some(&mut panel.filter)
            }
            Self::Server(d) => d.field(),
            Self::Csv(form) if form.job.is_none() => {
                form.error.clear();
                Some(&mut form.path)
            }
            Self::Insert(form) => form.text(),
            Self::Cell(d) => {
                d.null = false;
                d.error = "";
                Some(&mut d.text)
            }
            Self::Export(s) | Self::Filter(s) | Self::Path(_, s) | Self::FindDatabase(s) => Some(s),
            _ => None,
        }
    }

    fn needs_approval(&self) -> bool {
        matches!(self, Self::Profiler(p) if p.review.is_some() && p.form.is_none())
            || matches!(self, Self::Database(f) if f.editing_delete() || matches!(f.state, crate::provision::State::Review {..}))
            || matches!(
                self,
                Self::Write(_)
                    | Self::RowWrite(_)
                    | Self::Overwrite(_)
                    | Self::Prod(_)
                    | Self::Approve(_)
                    | Self::Discard(_)
            )
    }
}

impl App {
    pub fn input(&mut self, event: Event) {
        if matches!(self.dialog, Some(Dialog::Agents)) && !matches!(event, Event::Resize(..)) {
            if !self.too_small {
                self.agent_input(event);
            }
            return;
        }
        match event {
            Event::Resize(..) => {
                self.column_offset = 0;
                self.hits.clear();
                self.drag = None;
                self.last_click = None
            }
            Event::Key(k) if k.kind == KeyEventKind::Release => {}
            // The resize prompt obscures every control, including confirmations.
            Event::Key(k) if self.too_small && self.dialog.is_none() => match k.code {
                F(6) => self.act(Cancel),
                Char('q') if !self.editing && k.modifiers.is_empty() => self.act(Quit),
                _ => {}
            },
            _ if self.too_small => {}
            Event::Key(k) => self.key(k),
            Event::Mouse(m) => self.mouse(m),
            Event::Paste(s) => {
                if let Some(Dialog::ChangePassword(p)) = &mut self.dialog {
                    p.paste(radverk::storage::Secret::new(s));
                    return;
                }
                if let Some(Dialog::Docker(p)) = &mut self.dialog {
                    p.paste(radverk::storage::Secret::new(s));
                    return;
                }
                #[cfg(target_os = "linux")]
                if let Some(Dialog::Password(p)) = &mut self.dialog {
                    p.paste(radverk::storage::Secret::new(s));
                    return;
                }
                if let Some(Dialog::Profiles(p)) = &mut self.dialog {
                    p.paste(radverk::storage::Secret::new(s));
                    return;
                }
                if let Some(Dialog::Library(p)) = &mut self.dialog
                    && s.chars().any(char::is_control)
                {
                    p.message = "Paste a single line.";
                    return;
                }
                if let Some(Dialog::Tools(p)) = &mut self.dialog
                    && s.chars().any(char::is_control)
                {
                    p.status = "Paste a single line without tabs.".into();
                    return;
                }
                if let Some(Dialog::NewCsv(p)) = &mut self.dialog {
                    p.paste(&s);
                    return;
                }
                if let Some(Dialog::Designer(p)) = &mut self.dialog {
                    p.paste(&s);
                    return;
                }
                if let Some(Dialog::Schema(p)) = &mut self.dialog {
                    p.paste(&s);
                    return;
                }
                if let Some(Dialog::History(panel)) = &mut self.dialog {
                    panel.paste(&s);
                    return;
                }
                if let Some(Dialog::Objects(panel)) = &mut self.dialog {
                    panel.paste(&s);
                    return;
                }
                if let Some(Dialog::Palette(panel)) = &mut self.dialog {
                    panel.paste(&s);
                    return;
                }
                if let Some(Dialog::Help(panel)) = &mut self.dialog {
                    panel.paste(&s);
                    return;
                }
                if let Some(Dialog::Database(f)) = &mut self.dialog
                    && f.operation != crate::provision::Operation::Delete
                    && s.chars().any(char::is_control)
                {
                    f.error = "Paste a single line without tabs.";
                    return;
                }
                if let Some(Dialog::Server(d)) = &mut self.dialog
                    && !d.sorting()
                    && s.chars().any(char::is_control)
                {
                    d.error = "Paste a single value without tabs or line breaks.";
                    return;
                }
                if let Some(Dialog::Csv(form)) = &mut self.dialog
                    && s.chars().any(char::is_control)
                {
                    form.error = "Paste a single path.".into();
                    return;
                }
                if let Some(Dialog::Insert(form)) = &mut self.dialog
                    && s.chars().any(char::is_control)
                {
                    form.error = "Paste a single value without tabs or line breaks.";
                    return;
                }
                if let Some(Dialog::Cell(d)) = &mut self.dialog
                    && s.chars().any(char::is_control)
                {
                    d.error = "Paste a single value without tabs or line breaks.";
                    return;
                }
                if let Some(field) = self.dialog.as_mut().and_then(Dialog::text_field) {
                    field.extend(s.chars().filter(|c| !c.is_control()))
                } else if self.dialog.is_none() && self.editing {
                    self.active().editor.insert(&s)
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, k: KeyEvent) {
        self.last_click = None;
        self.drag = None;
        self.notice.clear();
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        let shift = k.modifiers.contains(Mods::SHIFT);
        if let Some(dialog) = &mut self.dialog {
            #[cfg(target_os = "linux")]
            if let Dialog::Password(p) = dialog {
                if let Some(action) = p.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::ChangePassword(p) = dialog {
                if let Some(action) = p.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Docker(p) = dialog {
                if let Some(a) = p.key(k) {
                    self.act(a);
                }
                return;
            }
            if let Dialog::Project = dialog {
                if !ctrl
                    && !k.modifiers.contains(Mods::ALT)
                    && let Some(action) = crate::project::Project::key(k.code)
                {
                    self.act(action);
                }
                return;
            }
            if let Dialog::NewCsv(p) = dialog {
                if let Some(a) = p.key(k) {
                    self.act(a);
                }
                return;
            }
            if let Dialog::Designer(p) = dialog {
                if let Some(action) = p.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Schema(p) = dialog {
                if let Some(action) = p.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Store(panel) = dialog {
                if let Some(action) = panel.key(k.code) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Plan(panel) = dialog {
                if let Some(action) = panel.key(k.code) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Layout(split) = dialog {
                if let Some(a) = split.key(k) {
                    self.act(a);
                }
                return;
            }
            if let Dialog::Profiles(p) = dialog {
                if let Some(a) = p.key(k) {
                    self.act(a);
                }
                return;
            }
            if matches!(dialog, Dialog::Transactions) {
                use radverk::db::execution::Transaction::*;
                if k.modifiers.is_empty() && k.kind == KeyEventKind::Press {
                    match k.code {
                        Char('b') => return self.act(ReviewTransaction(Begin)),
                        Char('c') => return self.act(ReviewTransaction(Commit)),
                        Char('r') => return self.act(ReviewTransaction(Rollback)),
                        _ => {}
                    }
                }
            }
            if let Dialog::Compare(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Columns(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::History(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Objects(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Palette(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Help(panel) = dialog {
                if let Some(action) = panel.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Tools(panel) = dialog
                && let Some(command) = panel.key(k)
            {
                return self.act(EditorCommand(command));
            }
            if let Dialog::QuickMenu(menu) = dialog {
                if let Some(action) = menu.key(k) {
                    self.act(action);
                }
                return;
            }
            if let Dialog::Library(p) = dialog {
                use crate::library::{Command as C, Section, quick};
                if p.slot.is_some() {
                    if k.kind == KeyEventKind::Repeat && !matches!(k.code, Up | Down) {
                        return;
                    }
                    return self.act(match k.code {
                        Esc => Dismiss,
                        Enter => Confirm,
                        Char('r') if ctrl => LibraryCommand(C::Remove),
                        Up => LibraryCommand(C::Move(-1)),
                        Down => LibraryCommand(C::Move(1)),
                        _ => LibraryCommand(quick::slot(k).map_or(C::Reserved, C::Slot)),
                    });
                }
                let cmd = match k.code {
                    Tab | BackTab => {
                        let sections = Section::ALL;
                        let i = sections.iter().position(|s| *s == p.section).unwrap();
                        let delta = if shift || k.code == BackTab { 2 } else { 1 };
                        C::Section(sections[(i + delta) % 3])
                    }
                    Up => C::Move(-1),
                    Down => C::Move(1),
                    Home => C::Move(isize::MIN),
                    End => C::Move(isize::MAX),
                    PageUp => C::Move(-8),
                    PageDown => C::Move(8),
                    Char('k') if ctrl => C::Shortcuts,
                    Char('n') if ctrl => C::Save,
                    Char('r') if ctrl => C::Remove,
                    Char('o') if ctrl => C::Edit,
                    Char('u') if ctrl => C::Clear,
                    Char(c) if !ctrl => {
                        if let Some(f) = p.field() {
                            f.push(c);
                        }
                        return;
                    }
                    Backspace => {
                        if let Some(f) = p.field() {
                            f.pop();
                        }
                        return;
                    }
                    Enter if k.kind == KeyEventKind::Press => return self.act(Confirm),
                    Esc => return self.act(Dismiss),
                    _ => return,
                };
                return self.act(LibraryCommand(cmd));
            }
            if let Dialog::Profiler(p) = dialog {
                use crate::profiler::{Command as C, Form};
                if let Some(Form::Filter(_, i)) = &p.form
                    && matches!(k.code, Tab | BackTab | Down | Up)
                {
                    let step = if shift || matches!(k.code, BackTab | Up) {
                        3
                    } else {
                        1
                    };
                    let next = (*i + step) % 4;
                    return self.act(ProfilerCommand(C::Field(next)));
                }
                if p.form.is_none() && !ctrl {
                    let cmd = if p.review.is_some() {
                        match k.code {
                            Char('t') => Some(C::Template),
                            Char('d') => Some(C::Duration),
                            Char('b') => Some(C::Limit),
                            Char('f') => Some(C::Filter),
                            _ => None,
                        }
                    } else {
                        let c = &p.captures[p.selected];
                        match k.code {
                            Char('n') => Some(C::New),
                            Char('f') => Some(C::Filter),
                            Char('x') => Some(C::Export),
                            Right | Tab => Some(C::Select((p.selected + 1) % p.captures.len())),
                            Left | BackTab => Some(C::Select(
                                (p.selected + p.captures.len() - 1) % p.captures.len(),
                            )),
                            Up => Some(C::Scroll(-1)),
                            Down => Some(C::Scroll(1)),
                            Home => Some(C::Scroll(isize::MIN)),
                            End => Some(C::Scroll(isize::MAX)),
                            PageUp => Some(C::Scroll(-(c.page as isize))),
                            PageDown => Some(C::Scroll(c.page as isize)),
                            _ => None,
                        }
                    };
                    if let Some(cmd) = cmd {
                        return self.act(ProfilerCommand(cmd));
                    }
                }
            }
            let approval = dialog.needs_approval();
            match k.code {
                Tab | BackTab if matches!(dialog, Dialog::Database(f) if f.editing_delete()) => {
                    self.act(DropFocus(if k.code == BackTab || shift { -1 } else { 1 }))
                }
                Char(' ' | 's')
                    if let Dialog::Database(f) = dialog
                        && f.editing_delete()
                        && k.kind == KeyEventKind::Press
                        && k.modifiers.is_empty() =>
                {
                    let action = if k.code == Char('s') {
                        PreviewDrop
                    } else {
                        crate::provision::DROP_CHOICES[f.drop_focus]
                    };
                    self.act(action)
                }
                F(3) if matches!(dialog, Dialog::Database(f) if f.operation == crate::provision::Operation::Publish)
                    && k.kind == KeyEventKind::Press =>
                {
                    self.act(TogglePublishMode)
                }
                F(3) | F(4)
                    if matches!(dialog, Dialog::Database(_)) && k.kind == KeyEventKind::Press =>
                {
                    self.act(if k.code == F(3) {
                        ToggleDisconnect
                    } else {
                        ToggleHistoryCleanup
                    })
                }
                Char('r') if matches!(dialog, Dialog::Database(f) if f.can_retry_delete()) => {
                    self.act(DeleteOptions)
                }
                F(6) if matches!(dialog, Dialog::Database(_) | Dialog::Profiler(_)) => {
                    self.act(Cancel)
                }
                Up | Down | Tab | BackTab if matches!(dialog, Dialog::Insert(_)) => {
                    self.act(RowField(if matches!(k.code, Up | BackTab) || shift {
                        -1
                    } else {
                        1
                    }));
                }
                Char('d') if ctrl && matches!(dialog, Dialog::Insert(_)) => self.act(DefaultValue),
                Tab | BackTab if let Dialog::Server(d) = dialog => {
                    let action = d.cycle(k.code == BackTab || shift);
                    self.act(action);
                }
                Char('r') if ctrl && matches!(dialog, Dialog::Server(_)) => self.act(RemoveRule),
                Char('x') if ctrl && matches!(dialog, Dialog::Server(_)) => self.act(ClearRules),
                Char('n') if ctrl && matches!(dialog, Dialog::Server(_)) => self.act(AddFilter),
                Up | Down if matches!(dialog, Dialog::Server(_)) => {
                    self.act(StepRule(k.code == Down))
                }
                Tab | BackTab if matches!(dialog, Dialog::Database(f) if matches!(f.state, crate::provision::State::Report(_))) => {
                    self.act(ToggleActivity)
                }
                Up | Down | PageUp | PageDown | Home | End
                    if let Dialog::Database(f) = dialog
                        && f.show_activity
                        && let Some(log) = &f.activity =>
                {
                    let delta = match k.code {
                        Up => -1,
                        Down => 1,
                        PageUp => -(log.page as isize),
                        PageDown => log.page as isize,
                        Home => isize::MIN,
                        _ => isize::MAX,
                    };
                    self.act(ScrollActivity(delta));
                }
                Tab | BackTab if let Dialog::Database(f) = dialog => {
                    let file = !f.editing_file;
                    self.act(DatabaseField(file));
                }
                Esc => self.act(Dismiss),
                Char(key)
                    if let Dialog::Scripts(menu) = dialog
                        && k.modifiers.is_empty() =>
                {
                    if let Some(&action) = menu
                        .choices()
                        .iter()
                        .find(|&&s| crate::scripting::Menu::shortcut(s) == key)
                    {
                        self.act(Generate(action));
                    }
                }
                Char('n') if ctrl && matches!(dialog, Dialog::Cell(_) | Dialog::Insert(_)) => {
                    self.act(ToggleNull)
                }
                _ if matches!(dialog, Dialog::Checking(_)) => {}
                Up | Down | PageUp | PageDown | Home | End
                    if let Dialog::Metadata(panel) = dialog =>
                {
                    let delta = match k.code {
                        Up => -1,
                        Down => 1,
                        PageUp => -(panel.page as isize),
                        PageDown => panel.page as isize,
                        Home => isize::MIN,
                        _ => isize::MAX,
                    };
                    self.act(ScrollMetadata(delta));
                }
                Up | Down | PageUp | PageDown | Home | End
                    if matches!(dialog, Dialog::Relations(_)) =>
                {
                    self.act(SelectRelation(match k.code {
                        Up => -1,
                        Down => 1,
                        PageUp => -6,
                        PageDown => 6,
                        Home => isize::MIN,
                        _ => isize::MAX,
                    }))
                }
                Up | Down | PageUp | PageDown | Home | End
                    if let Some(review) = dialog.review() =>
                {
                    let delta = match k.code {
                        Up => -1,
                        Down => 1,
                        PageUp => -(review.page as isize),
                        PageDown => review.page as isize,
                        Home => isize::MIN,
                        _ => isize::MAX,
                    };
                    self.act(ScrollReview(delta));
                }
                Enter => self.act(if approval { Dismiss } else { Confirm }),
                Char('y')
                    if approval && k.kind == KeyEventKind::Press && k.modifiers.is_empty() =>
                {
                    self.act(Confirm)
                }
                Char(c) if !ctrl => {
                    if let Some(field) = dialog.text_field() {
                        field.push(c)
                    }
                }
                Backspace => {
                    if let Some(field) = dialog.text_field() {
                        field.pop();
                    }
                }
                Char('u') if ctrl => {
                    if let Some(field) = dialog.text_field() {
                        field.clear()
                    }
                }
                Home | End | PageDown | PageUp if matches!(dialog, Dialog::Database(f) if f.operation == crate::provision::Operation::Publish && approval) =>
                {
                    self.dialog_scroll = match k.code {
                        Home => 0,
                        End => u16::MAX,
                        PageDown => self.dialog_scroll.saturating_add(5),
                        _ => self.dialog_scroll.saturating_sub(5),
                    };
                }
                Up | PageUp => self.dialog_scroll = self.dialog_scroll.saturating_sub(1),
                Down | PageDown => self.dialog_scroll = self.dialog_scroll.saturating_add(1),
                _ => {}
            }
            return;
        }
        self.workspace_key(k);
    }
}
