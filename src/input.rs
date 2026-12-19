use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crossterm::event::{
    Event,
    KeyCode::*,
    KeyEvent, KeyEventKind, KeyModifiers as Mods, MouseButton, MouseEvent,
    MouseEventKind::{
        Down as Press, Drag, ScrollDown, ScrollLeft, ScrollRight, ScrollUp, Up as Release,
    },
};
use radverk::db::metadata::Section;
use std::time::{Duration, Instant};

impl Dialog {
    pub fn review(&mut self) -> Option<&mut crate::query::ReviewBody> {
        match self {
            Self::Profiles(p) => p.review.as_mut().map(|r| &mut r.body),
            Self::Profiler(p) if p.form.is_none() => p.review.as_mut(),
            Self::Approve(r) => Some(&mut r.body),
            Self::RowWrite(r) => Some(&mut r.body),
            _ => None,
        }
    }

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
        if self.focus == 3 && k.modifiers == Mods::ALT && matches!(k.code, Char('n' | 'p')) {
            return self.act(SyntaxStep(k.code == Char('n')));
        }
        if self.focus == 3
            && let Some(command) = crate::editor::commands::Command::shortcut(k)
        {
            return self.act(EditorCommand(command));
        }
        if k.code == F(4)
            && self.tab().grid.messages
            && let Some(&(_, line)) = self.tab().query.errors.first()
        {
            return self.act(EditorCommand(crate::editor::commands::Command::Error(line)));
        }
        match k.code {
            F(1) => return self.act(Layout),
            F(3) => return self.act(Library),
            Char('p') if ctrl => return self.act(Palette),
            Char('b') if ctrl => return self.act(Project),
            Char('o') if ctrl => return self.act(Open),
            Char('s') if ctrl => return self.act(Save),
            Char('g') if ctrl => return self.act(SaveAs),
            F(5) => return self.act(Run),
            F(6) => return self.act(Cancel),
            F(7) => return self.act(FormatSql),
            F(8) => return self.act(RunStatement),
            F(9) => return self.act(Estimate),
            F(10) => return self.act(ProfileQuery),
            F(11) if self.live() => return self.act(RunLarge),
            F(12) if self.live() => return self.act(Transactions),
            Char('c') if ctrl => return self.act(Copy),
            Char('w') if ctrl => return self.act(Close),
            _ => {}
        }
        if self.editing {
            if k.code == Esc {
                if self.tab().editor.choices.is_empty() {
                    self.editing = false
                }
                self.active().editor.choices.clear()
            } else {
                self.active().editor.key(k)
            }
            return;
        }
        let col = self.tab().grid.col;
        let action = match k.code {
            Char(' ') if k.modifiers.is_empty() && k.kind == KeyEventKind::Press => {
                self.open_quick_menu();
                return;
            }
            Char(c @ '1'..='5') if k.modifiers.is_empty() => Focus(c as usize - '1' as usize),
            Tab => Focus((self.focus + 1) % 5),
            BackTab => Focus((self.focus + 4) % 5),
            Char('z') if k.modifiers.is_empty() => Maximize,
            Char('q') => Quit,
            Char('?') => Help,
            Char('h') => History,
            Char('n') => New,
            Esc if self.focus < 3 => Focus(4),
            Home | End | PageUp | PageDown if self.focus == 0 && self.live() => {
                let page = self.panels[0].height.saturating_sub(2).max(1) as isize;
                Browse(match k.code {
                    Home => isize::MIN,
                    End => isize::MAX,
                    PageUp => -page,
                    _ => page,
                })
            }
            Up | Down if self.focus < 3 => {
                let delta = if k.code == Up { -1 } else { 1 };
                match self.focus {
                    0 => self.act(Browse(delta)),
                    1 => self.act(ScrollObjects(delta)),
                    _ => {
                        self.tab_cursor = self
                            .tab_cursor
                            .saturating_add_signed(delta)
                            .min(self.tabs.len() - 1)
                    }
                }
                return;
            }
            Char('u')
                if self.focus == 4 && k.modifiers.is_empty() && self.tab().query.can_monitor() =>
            {
                LiveStats
            }
            _ if self.focus == 4 && self.tab().query.stats.is_some() => match k.code {
                Esc | Enter => Results,
                Char('m') => Messages,
                Up => ScrollStats(-1),
                Down => ScrollStats(1),
                PageUp => ScrollStats(-(self.page as isize)),
                PageDown => ScrollStats(self.page as isize),
                Home => ScrollStats(isize::MIN),
                End => ScrollStats(isize::MAX),
                _ => return,
            },
            Enter => match self.focus {
                0 if self.connections.group.is_some() => ToggleGroup(None),
                0 if self.live() => Target(self.target),
                0 => Focus(1),
                1 => Table(self.table),
                2 => Switch(self.tab_cursor),
                3 => Editor,
                4 if self.tab().grid.messages => Results,
                _ => Detail,
            },
            Char(c @ ('k' | 'i' | 't'))
                if self.live() && self.focus == 1 && self.databases.is_none() =>
            {
                let section = match c {
                    'k' => Section::Keys,
                    'i' => Section::Indexes,
                    _ => Section::Triggers,
                };
                Inspect(section, self.table)
            }
            Char('c') if self.live() && self.focus == 1 && self.databases.is_none() => NewCsv,
            Char('g') if self.live() && self.focus == 1 && self.databases.is_none() => Designer,
            Char('s') if self.live() && self.focus == 1 && self.databases.is_none() => Scripts,
            Char('c') if self.focus == 1 && self.databases.is_some() => CreateDatabase,
            Char('i') if self.focus == 1 && self.databases.is_some() => ImportBacpac,
            Char('b') if self.focus == 1 && self.databases.is_some() => BackupDatabase(self.table),
            Char('o') if self.focus == 1 && self.databases.is_some() => RestoreDatabase,
            F(2) if self.focus == 1 && self.databases.is_some() => RenameDatabase(self.table),
            Delete if self.focus == 1 && self.databases.is_some() => DeleteDatabase(self.table),
            Char('s') if self.focus == 1 && self.databases.is_some() => ExtractDacpac(self.table),
            Char('a') if !ctrl && self.focus == 1 && self.databases.is_some() => PublishDacpac,
            Char('l') if !ctrl && self.focus == 1 && self.databases.is_some() => CompareDatabases,
            Char('u') if !ctrl && self.focus == 1 && self.databases.is_some() => QueryStore,
            Char('p') if self.focus == 1 && self.databases.is_some() => LiveProfiler,
            #[cfg(target_os = "linux")]
            Char('u')
                if self.focus == 0
                    && self.live()
                    && self.connections.group.is_none()
                    && self.sources[self.target].profile.uses_password() =>
            {
                SessionPassword
            }
            Char('p') if self.focus == 0 => Profiles,
            Left | Right if self.focus == 0 && self.live() => Branch(k.code == Right),
            Char('g') if self.focus == 0 && self.connections.group.is_some() => EditGroup,
            Char('m') if self.focus == 1 && self.databases.is_some() => CompareSchema(self.table),
            Char('x') if self.focus == 1 && self.databases.is_some() => ExportBacpac(self.table),
            Char('d')
                if self.live()
                    && (self.focus == 1 || self.focus == 0 && self.connections.group.is_none()) =>
            {
                ListDatabases
            }
            Char('/') if self.live() && self.focus == 1 => FindObject,
            PageDown if self.live() && self.focus == 1 => MoreColumns,
            Char('r')
                if self.live()
                    && (self.focus == 1 || self.focus == 0 && self.connections.group.is_none()) =>
            {
                Refresh
            }
            Char('v') if self.focus == 1 => Preview(self.table),
            _ if self.focus != 4 => return,
            Char('l') if self.live() && !ctrl && !self.tab().grid.messages => Relations,
            Char('b') if !ctrl && self.tab().origin.is_some() => BackToSource,
            Char('r') if self.tab().cell.object.is_some() => Reload,
            Char('x') => Export,
            Char('f') if self.live() && !self.tab().grid.messages => ServerFilter,
            Char('o') if self.live() && !self.tab().grid.messages => ServerSort,
            Char(c @ ('[' | ']')) if self.tab().cell.object.is_some() => Page(c == ']'),
            Char('[') => ChangeResult(-1),
            Char(']') => ChangeResult(1),
            Up | PageUp if self.tab().grid.messages => {
                ScrollMessages(if k.code == Up { -1 } else { -10 })
            }
            Down | PageDown if self.tab().grid.messages => {
                ScrollMessages(if k.code == Down { 1 } else { 10 })
            }
            Char('t') if !ctrl && self.tab().has_plan() => PlanTree,
            Char('m') => {
                if self.tab().grid.messages {
                    Results
                } else {
                    Messages
                }
            }
            Esc if self.tab().grid.messages => Results,
            _ if self.tab().grid.messages => return,
            Esc if self.tab().grid.detail => Detail,
            Esc if !self.tab().grid.filter.is_empty() => Clear,
            Char('v') if !ctrl => Columns,
            Char('d') if !ctrl => CompareData,
            Char('=') if !ctrl => Sum,
            Char('s') => Sort(col),
            Char('/') => Filter,
            Char('p') => Pin,
            Char('a') => Fit(col),
            Char('+') => Width(1),
            Char('-') => Width(-1),
            Char('y') => Copy,
            Char('c') if self.live() && !ctrl => ImportCsv,
            Char('i') if self.live() => InsertRow,
            Delete if self.live() => DeleteRow,
            Char('e') => Edit,
            Up | Down | PageUp | PageDown | Home | End
                if self.tab().grid.detail && k.modifiers.contains(Mods::ALT) =>
            {
                ScrollDetail(match k.code {
                    Up => -1,
                    Down => 1,
                    PageUp => -(self.page as isize),
                    PageDown => self.page as isize,
                    Home => isize::MIN,
                    _ => isize::MAX,
                })
            }
            Left | Right | Up | Down | PageUp | PageDown | Home | End => {
                let (dx, dy) = match k.code {
                    Left => (-1, 0),
                    Right => (1, 0),
                    Up => (0, -1),
                    Down => (0, 1),
                    PageUp => (0, -(self.page as isize)),
                    PageDown => (0, self.page as isize),
                    Home => (0, isize::MIN),
                    _ => (0, isize::MAX),
                };
                self.active().grid.step(dx, dy, shift);
                return;
            }
            _ => return,
        };
        self.act(action)
    }
    pub(crate) fn hit(&self, x: u16, y: u16) -> Option<(ratatui::layout::Rect, Action)> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains((x, y).into()))
            .copied()
    }
    fn mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        let hit = self.hit(x, y);
        if self.dialog.is_some() {
            match m.kind {
                Press(MouseButton::Left) => {
                    if let Some((_, a)) = hit {
                        self.act(a)
                    }
                }
                ScrollDown | ScrollUp if matches!(&self.dialog, Some(Dialog::Profiles(p)) if p.review.is_none()) =>
                {
                    self.act(ProfileCommand(crate::profiles::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if let Some(Dialog::Objects(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Docker(_))) => self
                    .act(DockerCommand(crate::containers::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Project)) => {
                    self.act(ProjectCommand(crate::project::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::NewCsv(_))) => self
                    .act(CsvCommand(crate::csv_create::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Designer(_))) => self
                    .act(DesignCommand(crate::designer::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Schema(_))) => self
                    .act(SchemaCommand(crate::schema_compare::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Store(_))) => {
                    self.act(StoreCommand(crate::store::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Plan(_))) => {
                    self.act(PlanCommand(crate::plan::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if let Some(Dialog::QuickMenu(menu)) = &mut self.dialog => {
                    menu.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if let Some(Dialog::Palette(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Help(_))) => {
                    use crate::help::Command;
                    let delta = if m.kind == ScrollUp { -1 } else { 1 };
                    let category = matches!(hit, Some((_, Shortcuts(Command::Choose(_)))))
                        && matches!(&self.dialog, Some(Dialog::Help(panel)) if panel.query.is_none());
                    self.act(Shortcuts(if category {
                        Command::Move(delta)
                    } else {
                        Command::Scroll(2 * delta)
                    }));
                }
                ScrollDown | ScrollUp if matches!(&self.dialog, Some(Dialog::Database(f)) if f.show_activity) =>
                {
                    self.act(ScrollActivity(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Metadata(_))) => {
                    self.act(ScrollMetadata(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Library(_))) => {
                    self.act(LibraryCommand(crate::library::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Relations(_))) => {
                    self.act(SelectRelation(if m.kind == ScrollUp { -1 } else { 1 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Compare(_))) => {
                    self.act(CompareCommand(crate::compare::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Columns(_))) => {
                    self.act(ColumnCommand(crate::columns::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if let Some(Dialog::History(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Insert(_))) => {
                    self.act(RowField(if m.kind == ScrollUp { -1 } else { 1 }));
                }
                ScrollDown | ScrollUp
                    if self.dialog.as_mut().and_then(Dialog::review).is_some() =>
                {
                    self.act(ScrollReview(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Profiler(_))) => self
                    .act(ProfilerCommand(crate::profiler::Command::Scroll(
                        if m.kind == ScrollUp { -2 } else { 2 },
                    ))),
                ScrollDown => self.dialog_scroll = self.dialog_scroll.saturating_add(2),
                ScrollUp => self.dialog_scroll = self.dialog_scroll.saturating_sub(2),
                _ => {}
            }
            return;
        }
        match m.kind {
            Press(MouseButton::Left) => {
                self.drag = None;
                let Some((area, a)) = hit else { return };
                // Expanding a table collapses the previous branch. A second press
                // at the same point must still open the original table.
                let previous = self.last_click.take().filter(|(t, _, u, v)| {
                    (*u, *v) == (x, y) && t.elapsed() < Duration::from_millis(450)
                });
                if let Some((_, Table(i), _, _)) = previous {
                    self.act(Preview(i));
                    return;
                }
                let double = previous.is_some_and(|(_, b, _, _)| a == b);
                if !double {
                    self.last_click = Some((Instant::now(), a, x, y))
                }
                if !matches!(a, Complete(_) | Palette) {
                    self.active().editor.choices.clear()
                }
                match a {
                    Cell(..) if double => self.act(Detail),
                    Divider(i) if double => self.act(Fit(i)),
                    Divider(i) => self.drag = Some((a, x, y, self.tab().grid.cols[i].width)),
                    Resize(split) => self.drag = Some((a, x, y, split.size(&self.panels))),
                    Cell(..) | Editor => {
                        self.act(a);
                        self.drag = Some((a, area.x, area.y, 0));
                        if a == Editor {
                            self.active().editor.click(
                                (x - area.x) as usize,
                                (y - area.y) as usize,
                                false,
                            )
                        }
                    }
                    _ => self.act(a),
                }
            }
            Drag(MouseButton::Left) => {
                self.last_click = None;
                if let Some((a, sx, sy, start)) = self.drag {
                    let delta = |p: u16, s: u16| {
                        (start as i32 + p as i32 - s as i32).clamp(0, 65535) as u16
                    };
                    match a {
                        Divider(i) => self.active().grid.cols[i].width = delta(x, sx).clamp(5, 60),
                        Resize(split) => {
                            use crate::layout::Split;
                            let size = match split {
                                Split::Sidebar => delta(x, sx),
                                Split::Queries => delta(sy, y),
                                _ => delta(y, sy),
                            };
                            self.resize_split(split, size);
                        }
                        Cell(..) => {
                            if let Some((_, Cell(r, c))) = hit {
                                self.active().grid.select(r, c, true)
                            }
                        }
                        Editor => self.active().editor.click(
                            x.saturating_sub(sx) as usize,
                            y.saturating_sub(sy) as usize,
                            true,
                        ),
                        _ => {}
                    }
                }
            }
            Release(MouseButton::Left) => {
                // The Queries title doubles as the grip for the lower sidebar split.
                if let Some((Resize(crate::layout::Split::Queries), sx, sy, _)) = self.drag.take()
                    && (sx, sy) == (x, y)
                {
                    self.act(Focus(2));
                }
            }
            ScrollLeft | ScrollRight if self.panels[4].contains((x, y).into()) => {
                self.act(Move(if m.kind == ScrollLeft { -1 } else { 1 }, 0))
            }
            ScrollUp | ScrollDown => {
                let d = if m.kind == ScrollUp { -1 } else { 1 };
                if matches!(hit, Some((_, Complete(_)))) {
                    self.active()
                        .editor
                        .key(KeyEvent::new(if d < 0 { Up } else { Down }, Mods::empty()))
                } else if matches!(hit, Some((_, Inspector | ScrollDetail(_)))) {
                    self.act(ScrollDetail(2 * d))
                } else if self.panels[0].contains((x, y).into()) {
                    self.act(Browse(d))
                } else if self.panels[1].contains((x, y).into()) {
                    self.act(ScrollObjects(d))
                } else if self.panels[2].contains((x, y).into()) {
                    self.act(ScrollTabs(d))
                } else if self.panels[4].contains((x, y).into()) {
                    if self.tab().query.stats.is_some() {
                        self.act(ScrollStats(3 * d))
                    } else if self.tab().grid.messages {
                        self.act(ScrollMessages(3 * d as i16))
                    } else {
                        self.act(Move(0, 3 * d))
                    }
                } else if self.panels[3].contains((x, y).into()) {
                    self.active()
                        .editor
                        .key(KeyEvent::new(if d < 0 { Up } else { Down }, Mods::empty()))
                }
            }
            _ => {}
        }
    }
}
