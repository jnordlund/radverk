use crate::app::{Action::*, App};
use crate::syntax::Command::SyntaxStep;
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::db::metadata::Section;

impl App {
    pub(super) fn workspace_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        let shift = k.modifiers.contains(Mods::SHIFT);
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
            Char('c') if !self.live() && k.modifiers.is_empty() => Connect,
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
}
