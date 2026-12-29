use crate::app::{Action::*, App, Pane};
use crate::syntax::Command::SyntaxStep;
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::db::metadata::Section;

impl App {
    pub(super) fn workspace_key(&mut self, k: KeyEvent) {
        if k.code == Esc && self.export_active() {
            return self.act(CancelExport);
        }
        if let Some(action) = self.extra_key(k) {
            if k.kind == KeyEventKind::Press {
                self.act(action)
            }
            return;
        }
        // A terminal can encode a quick Esc then character as a single Alt
        // chord. Only dispatch explicit bindings, never the plain character.
        if k.modifiers.contains(Mods::ALT)
            && let Char(c) = k.code
        {
            if self.focus == Pane::Editor && k.modifiers == Mods::ALT && matches!(c, 'n' | 'p') {
                return self.act(SyntaxStep(c == 'n'));
            }
            self.notice = "Unbound Alt key · Press Esc separately".into();
            return;
        }
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        let shift = k.modifiers.contains(Mods::SHIFT);
        if self.editing {
            if k.code == Null || ctrl && k.code == Char(' ') {
                return self.act(Suggest);
            }
            if !self.tab().editor.choices.is_empty() {
                match k.code {
                    F(3) => return self.act(CompletionInline),
                    F(2) => return self.act(CompletionDetails),
                    PageUp => return self.act(CompletionPage(-1)),
                    PageDown => return self.act(CompletionPage(1)),
                    _ => {}
                }
            }
            if k.code == Esc
                && (self.tab().editor.due.is_some()
                    || self
                        .completion
                        .as_ref()
                        .is_some_and(|r| r.current(self.tab()))
                    || self.tab().editor.snippet_active())
            {
                self.completion = None;
                self.active().editor.cancel_snippet();
                return;
            }
        }
        if self.focus == Pane::Editor
            && let Some(command) = crate::editor::commands::Command::shortcut(k)
        {
            return self.act(EditorCommand(command));
        }
        use crate::sidebar::Command as C;
        if !self.editing && k.kind == KeyEventKind::Press && (k.modifiers - Mods::SHIFT).is_empty()
        {
            match k.code {
                Char('R')
                    if self.databases.is_none()
                        && self
                            .sources
                            .get(self.target)
                            .is_some_and(|s| s.retry_credentials()) =>
                {
                    return self.act(RetrySchema(self.target));
                }
                Char('D') if self.tab().query.credential_failed => {
                    return self.act(CopyStoppedSql(self.tab().id));
                }
                _ => {}
            }
        }
        if !self.editing {
            let cmd = match (self.focus, k.code, k.modifiers) {
                (Pane::Connections, key, Mods::NONE)
                    if self.live() && self.connections.group.is_none() =>
                {
                    match key {
                        F(4) => Some(C::Certificate),
                        F(2) => Some(if self.sources[self.target].profile.uses_password() {
                            C::Password
                        } else {
                            C::Account
                        }),
                        Char('t') => Some(C::Test),
                        Char('e') => Some(C::EditProfile),
                        F(3) => Some(C::Star),
                        Char('d') => Some(C::BrowseDatabases),
                        _ => None,
                    }
                }
                (Pane::Queries, Up | Down, Mods::SHIFT) => {
                    Some(C::MoveTab(if k.code == Up { -1 } else { 1 }))
                }
                (Pane::Queries, key, Mods::NONE) => match key {
                    Char('i') => Some(C::TabInfo),
                    Char('r') => Some(C::Rename),
                    Char('p') => Some(C::PinTab),
                    Char('/') => Some(C::FindTab),
                    Char('d') => Some(C::Duplicate),
                    Char('n') => Some(C::NewHere),
                    _ => None,
                },
                (Pane::Objects, key, Mods::NONE) if self.live() && self.databases.is_none() => {
                    match key {
                        F(4) => Some(C::Details),
                        Char('j') => Some(C::Join),
                        Char('l') => Some(C::Relationships),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(cmd) = cmd {
                return self.act(Sidebar(cmd));
            }
        }
        if k.code == F(4)
            && self.tab().grid.messages
            && let Some(line) = self.tab().query.error_line()
        {
            return self.act(EditorCommand(crate::editor::commands::Command::Error(line)));
        }
        if let Some(action) = crate::palette::global_key(k, self.live()) {
            return self.act(self.navigation(action));
        }
        // An unbound Ctrl chord must not fall through to a pane's plain
        // letter shortcut (for example Ctrl+Alt+S sorting the results).
        if ctrl && k.modifiers != Mods::CONTROL && matches!(k.code, Char(_)) {
            return;
        }
        if self.editing {
            if ctrl && matches!(k.code, Char('z' | 'y')) {
                return self.act(if k.code == Char('z') { Undo } else { Redo });
            }
            if k.code == Esc {
                if self.tab().editor.choices.is_empty() {
                    self.editing = false
                }
                self.active().editor.cancel_choices()
            } else {
                self.active().editor.key(k);
                self.start_completions(false);
            }
            return;
        }
        let live_objects = self.live() && self.focus == Pane::Objects && self.databases.is_none();
        let databases = self.focus == Pane::Objects && self.databases.is_some();
        let col = self.tab().grid.col;
        let action = match k.code {
            Char(' ') if k.modifiers.is_empty() && k.kind == KeyEventKind::Press => {
                self.open_quick_menu();
                return;
            }
            Char('M') if (k.modifiers - Mods::SHIFT).is_empty() => ContextMenu,
            Char('0') if k.modifiers.is_empty() && k.kind == KeyEventKind::Press => ToggleSidebar,
            Char(c @ '1'..='5') if k.modifiers.is_empty() => {
                Focus(Pane::ALL[c as usize - '1' as usize])
            }
            Tab => Focus(self.focus.next()),
            BackTab => Focus(self.focus.previous()),
            Char('z') if k.modifiers.is_empty() => Maximize,
            Char('c') if !self.live() && k.modifiers.is_empty() => Connect,
            Char('q') => Quit,
            Char('?') => Help,
            Char('h') => History,
            Char('n') => New,
            Esc if self.focus.in_sidebar() => Focus(Pane::Results),
            Home | End | PageUp | PageDown if self.focus == Pane::Connections && self.live() => {
                let page = self.panels[0].height.saturating_sub(2).max(1) as isize;
                Browse(match k.code {
                    Home => isize::MIN,
                    End => isize::MAX,
                    PageUp => -page,
                    _ => page,
                })
            }
            Up | Down if self.focus.in_sidebar() => {
                let delta = if k.code == Up { -1 } else { 1 };
                match self.focus {
                    Pane::Connections => self.act(Browse(delta)),
                    Pane::Objects => self.act(ScrollObjects(delta)),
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
                if self.focus == Pane::Results
                    && k.modifiers.is_empty()
                    && self.tab().query.can_monitor() =>
            {
                LiveStats
            }
            _ if self.focus == Pane::Results && self.tab().query.stats.is_some() => match k.code {
                Esc | Enter => Results,
                Char('m') => Messages,
                Char('f') => FreezeStats,
                Char('[') => StepStats(false),
                Char(']') => StepStats(true),
                Char('y') => CopyStats,
                Up => ScrollStats(-1),
                Down => ScrollStats(1),
                PageUp => ScrollStats(-(self.page as isize)),
                PageDown => ScrollStats(self.page as isize),
                Home => ScrollStats(isize::MIN),
                End => ScrollStats(isize::MAX),
                _ => return,
            },
            Enter => match self.focus {
                Pane::Connections if self.connections.group.is_some() => ToggleGroup(None),
                Pane::Connections if self.live() => Target(self.target),
                Pane::Connections => Focus(Pane::Objects),
                Pane::Objects => Table(self.table),
                Pane::Queries => Switch(self.tab_cursor),
                Pane::Editor => Editor,
                Pane::Results if self.tab().grid.messages => Results,
                Pane::Results => Detail,
            },
            Char(c @ ('k' | 'i' | 't')) if live_objects => {
                let section = match c {
                    'k' => Section::Keys,
                    'i' => Section::Indexes,
                    _ => Section::Triggers,
                };
                Inspect(section, self.table)
            }
            Char('c') if live_objects => NewCsv,
            Char('g') if live_objects => Designer,
            Char('E') if live_objects && !ctrl => ExecuteProcedure,
            Char('o') if live_objects && !ctrl => Explore(crate::inspection::View::Definition),
            Char('L') if live_objects && !ctrl => Explore(crate::inspection::View::Dependencies),
            Char('F') if live_objects && !ctrl => Explore(crate::inspection::View::Search),
            Char('u') if live_objects && !ctrl => Explore(crate::inspection::View::Performance),
            Char('s') if live_objects => Scripts,
            Char('c') if databases => CreateDatabase,
            Char('i') if databases => ImportBacpac,
            Char('b') if databases => BackupDatabase(self.table),
            Char('o') if databases => RestoreDatabase,
            F(2) if databases => RenameDatabase(self.table),
            Delete if databases => DeleteDatabase(self.table),
            Char('s') if databases => ExtractDacpac(self.table),
            Char('a') if !ctrl && databases => PublishDacpac,
            Char('l') if !ctrl && databases => CompareDatabases,
            Char('u') if !ctrl && databases => QueryStore,
            Char('p') if databases => LiveProfiler,
            #[cfg(target_os = "linux")]
            Char('u')
                if self.focus == Pane::Connections
                    && self.live()
                    && self.connections.group.is_none()
                    && self.sources[self.target].profile.uses_password() =>
            {
                SessionPassword
            }
            Char('i')
                if self.focus == Pane::Connections
                    && self.live()
                    && self.connections.group.is_none() =>
            {
                TargetDetails
            }
            Char('p') if self.focus == Pane::Connections => Profiles,
            Left | Right if self.focus == Pane::Connections && self.live() => {
                Branch(k.code == Right)
            }
            Char('g') if self.focus == Pane::Connections && self.connections.group.is_some() => {
                EditGroup
            }
            Char('m') if databases => CompareSchema(self.table),
            Char('x') if databases => ExportBacpac(self.table),
            Char('d')
                if self.live()
                    && (self.focus == Pane::Objects
                        || self.focus == Pane::Connections && self.connections.group.is_none()) =>
            {
                ListDatabases
            }
            Char('/') if self.live() && self.focus == Pane::Objects => FindObject,
            PageDown if self.live() && self.focus == Pane::Objects => MoreColumns,
            Char('r')
                if self.live()
                    && (self.focus == Pane::Objects
                        || self.focus == Pane::Connections && self.connections.group.is_none()) =>
            {
                Refresh
            }
            Char('v') if self.focus == Pane::Objects => Preview(self.table),
            _ if self.focus != Pane::Results => return,
            Char('l') if self.live() && !ctrl && !self.tab().grid.messages => Relations,
            Char('b') if !ctrl && self.tab().origin.is_some() => BackToSource,
            Char('r') if self.tab().cell.object.is_some() => Reload,
            Char('x') => Export,
            Char('f') if self.live() && !self.tab().grid.messages => ServerFilter,
            Char('o') if self.live() && !self.tab().grid.messages => ServerSort,
            Char(c @ ('[' | ']')) if self.tab().cell.object.is_some() => Page(c == ']'),
            Char('[') => ChangeResult(-1),
            Char(']') => ChangeResult(1),
            Char(c @ ('f' | ',' | '.' | 'y' | 'Y' | 'a'))
                if self.tab().grid.messages && !ctrl && self.tab().query.has_output() =>
            {
                use crate::query::messages::Command as M;
                MessageCommand(match c {
                    'f' => M::Filter,
                    ',' | '.' => M::Step(c == '.'),
                    'y' | 'Y' => M::Copy(c == 'Y'),
                    _ => M::Ask,
                })
            }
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
            Esc if self.tab().grid.pending_filter().is_some() => Clear,
            Esc if self.tab().grid.detail_visible() => Detail,
            Esc if !self.tab().grid.filter.is_empty() => Clear,
            Char('v') if !ctrl => Columns,
            Char('d') if !ctrl => CompareData,
            Char('=') if !ctrl => Sum,
            Char('S') => AddSort(col),
            Char(c @ ('P' | 'Z' | 'G' | 'N' | 'B' | 'J' | 'C' | 'I' | 'Y'))
                if self.tab().grid.detail_visible() && !ctrl =>
            {
                use crate::inspector::Tool::*;
                use radverk::export::RowFormat::*;
                FieldTool(match c {
                    'P' => PinField,
                    'Z' => MaxValue,
                    'G' => Find,
                    'N' => Name,
                    'B' => Both,
                    'J' => Row(Json),
                    'C' => Row(Csv),
                    'I' => Row(Insert),
                    _ => Value,
                })
            }
            Char('R') if self.tab().grid.detail_visible() => RawDetail,
            Char('H') if self.tab().grid.detail_visible() => HideEmpty,
            Char('s') => Sort(col),
            Char('/') => Filter,
            Char('p') => Pin,
            Char('a') => Fit(col),
            Char('+') => Width(1),
            Char('-') => Width(-1),
            Char('y') => Copy,
            Char('c') if self.live() && !ctrl => ImportCsv,
            Char('D') if self.live() && !ctrl => DuplicateRow,
            Char('i') if self.live() => InsertRow,
            Delete if self.live() => DeleteRow,
            Char('e') => Edit,
            Up | Down | PageUp | PageDown | Home | End
                if self.tab().grid.detail_visible() && k.modifiers.contains(Mods::ALT) =>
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
}
