use crate::app::{Action::*, App, Pane};
use crate::syntax::Command::SyntaxStep;
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::db::metadata::Section;

impl App {
    pub(super) fn workspace_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        let shift = k.modifiers.contains(Mods::SHIFT);
        if self.focus == Pane::Editor
            && k.modifiers == Mods::ALT
            && matches!(k.code, Char('n' | 'p'))
        {
            return self.act(SyntaxStep(k.code == Char('n')));
        }
        if self.focus == Pane::Editor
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
            Char('e') if ctrl => return self.act(Agents),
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
        let live_objects = self.live() && self.focus == Pane::Objects && self.databases.is_none();
        let databases = self.focus == Pane::Objects && self.databases.is_some();
        let col = self.tab().grid.col;
        let action = match k.code {
            Char(' ') if k.modifiers.is_empty() && k.kind == KeyEventKind::Press => {
                self.open_quick_menu();
                return;
            }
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
}
