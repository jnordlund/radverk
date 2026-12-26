//! Only workspace actions belong here. A palette choice can open a review,
//! but cannot perform any of the actions inside that review.
use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane,
    },
    editor::commands,
    help::Category::{
        self, Connections, Databases, Editor as Sql, Files, General, Objects, Results as Grid, Rows,
    },
    syntax::Command::*,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::db::metadata::Section;

pub const PAGE: usize = 10;

#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    pub key: &'static str,
    pub label: std::borrow::Cow<'static, str>,
    pub action: Action,
}

pub struct Panel {
    pub query: String,
    pub selected: usize,
    pub matches: Vec<usize>,
    pub entries: Vec<Entry>,
    tab: uuid::Uuid,
    revision: u64,
}

impl Panel {
    pub fn new(app: &App) -> Self {
        let entries = available(app);
        Self {
            query: String::new(),
            selected: 0,
            matches: (0..entries.len()).collect(),
            entries,
            tab: app.tab().id,
            revision: app.tab().editor.revision,
        }
    }

    fn filter(&mut self) {
        let search = self.query.trim().to_lowercase();
        self.matches.clear();
        for (i, e) in self.entries.iter().enumerate() {
            let text = format!("{} {} {}", e.label, e.category.label(), e.key).to_lowercase();
            if search.split_whitespace().all(|word| text.contains(word)) {
                self.matches.push(i);
            }
        }
        self.matches.sort_by_key(|&i| {
            let e = &self.entries[i];
            (
                search.is_empty() || !e.key.eq_ignore_ascii_case(&search),
                !e.label.to_lowercase().starts_with(&search),
            )
        });
        self.selected = 0;
    }

    pub fn paste(&mut self, text: &str) {
        let remaining = 128usize.saturating_sub(self.query.chars().count());
        self.query
            .extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        self.filter();
    }

    pub fn step(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.matches.len().saturating_sub(1));
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        match k.code {
            Esc => return Some(Dismiss),
            Enter if k.kind == KeyEventKind::Press => {
                return self.matches.get(self.selected).copied().map(PickCommand);
            }
            Up | BackTab => self.step(-1),
            Down | Tab => self.step(1),
            PageDown => self.step(PAGE as isize),
            PageUp => self.step(-(PAGE as isize)),
            Home => self.selected = 0,
            End => self.step(isize::MAX),
            Backspace => {
                self.query.pop();
                self.filter();
            }
            Char('u') if k.modifiers == Mods::CONTROL => return Some(Clear),
            Char(c) if (k.modifiers - Mods::SHIFT).is_empty() && !c.is_control() => {
                self.paste(&c.to_string())
            }
            _ => {}
        }
        None
    }
}

impl App {
    pub fn palette_action(&mut self, action: Action) {
        let Some(Dialog::Palette(panel)) = &mut self.dialog else {
            return;
        };
        match action {
            Dismiss => self.dialog = None,
            Clear => {
                panel.query.clear();
                panel.filter();
            }
            // Keep the original entry ID even when a job finishes between paint and click.
            PickCommand(i) if panel.matches.contains(&i) => {
                let entry = panel.entries[i].clone();
                let (id, revision) = (panel.tab, panel.revision);
                self.dialog = None;
                if self.tab().id == id
                    && self.tab().editor.revision == revision
                    && available(self).contains(&entry)
                {
                    self.act(entry.action);
                } else {
                    self.notice = "Context changed. Reopen the command palette.".into();
                }
            }
            _ => {}
        }
    }
}

fn available(app: &App) -> Vec<Entry> {
    let t = app.tab();
    let running = t.query.run.is_some() || t.job.is_some();
    let idle = !running && t.read.is_none() && t.cell.pending.is_none();
    let mut commands = Commands(Vec::new());
    match app.focus {
        Pane::Connections | Pane::Objects => commands.tree(app),
        Pane::Queries if app.tab_cursor != app.current => commands.add(
            General,
            "Enter",
            "Switch to selected query",
            Switch(app.tab_cursor),
        ),
        Pane::Editor => commands.editor(app),
        Pane::Results if t.query.stats.is_some() => {
            commands.add(Grid, "Esc", "Show results", Results)
        }
        Pane::Results => commands.results(app, idle),
        Pane::Queries => {}
    }
    commands.global(app, running, idle);
    if let Ok(bindings) = &app.quick {
        for (slot, key) in crate::library::quick::KEYS.into_iter().enumerate() {
            if let Some(file) = bindings.file(slot) {
                commands.0.push(Entry {
                    category: Files,
                    key,
                    label: format!("Quick Query · {file}").into(),
                    action: QuickQuery(slot),
                });
            }
        }
    }
    commands.0
}

struct Commands(Vec<Entry>);

impl Commands {
    fn add(
        &mut self,
        category: Category,
        key: &'static str,
        label: &'static str,
        action: impl Into<Action>,
    ) {
        self.0.push(Entry {
            category,
            key,
            label: label.into(),
            action: action.into(),
        });
    }

    fn tree(&mut self, app: &App) {
        if app.live() {
            if app.focus == Pane::Connections && app.connections.group.is_some() {
                self.add(
                    Connections,
                    "Enter",
                    "Expand or collapse group",
                    ToggleGroup(None),
                );
                self.add(Connections, "g", "Rename or color group", EditGroup);
                return;
            }
            if app.focus == Pane::Connections {
                self.add(
                    Connections,
                    "Enter",
                    "Connect and show objects",
                    Target(app.target),
                );
            }
            if let Some(dbs) = &app.databases {
                self.add(Databases, "d", "Return to objects", ListDatabases);
                self.add(Databases, "r", "Refresh databases", Refresh);
                if app.focus == Pane::Objects {
                    self.add(Databases, "/", "Find a database", FindObject);
                    self.add(Databases, "c", "Create database", CreateDatabase);
                    self.add(Databases, "a", "Publish a trusted DACPAC", PublishDacpac);
                    self.add(Databases, "i", "Import BACPAC", ImportBacpac);
                    self.add(Databases, "o", "Restore database (.bak)", RestoreDatabase);
                    let i = app.table;
                    if let Some(db) = dbs.entries.get(i).filter(|db| db.accessible) {
                        self.add(Databases, "Enter", "Select database", Table(i));
                        self.add(Databases, "u", "Query Store history", QueryStore);
                        self.add(Databases, "x", "Export BACPAC", ExportBacpac(i));
                        self.add(Databases, "s", "Export DACPAC", ExtractDacpac(i));
                        self.add(
                            Databases,
                            "m",
                            "Compare schema from DACPAC",
                            CompareSchema(i),
                        );
                        self.add(
                            Databases,
                            "l",
                            "Compare two live database schemas",
                            CompareDatabases,
                        );
                        if db.change_key.is_some() {
                            self.add(Databases, "b", "Backup database (.bak)", BackupDatabase(i));
                            self.add(Databases, "p", "Live Profiler", LiveProfiler);
                            self.add(Databases, "F2", "Rename database", RenameDatabase(i));
                            self.add(Databases, "Del", "Drop database", DeleteDatabase(i));
                        }
                    }
                }
            } else {
                if app.focus == Pane::Objects {
                    self.add(Objects, "c", "Create a new table from CSV", NewCsv);
                    self.add(Objects, "g", "Table designer · New or edit", Designer);
                    self.add(Objects, "/", "Find an object", FindObject);
                }
                self.add(Objects, "d", "Show databases", ListDatabases);
                self.add(Objects, "r", "Refresh objects", Refresh);
            }
        }
        if app.focus == Pane::Objects && app.databases.is_none() && app.table < app.table_count() {
            let i = app.table;
            self.add(Objects, "Enter", "Expand or collapse", Table(i));
            let obj = app.sources.get(app.target).and_then(|s| s.object(i));
            if !app.live() || obj.is_some_and(|o| o.preview_sql().is_ok()) {
                self.add(Objects, "v", "Preview up to 100 rows", Preview(i));
            }
            if let Some(obj) = obj {
                self.add(Objects, "s", "Script as…", Scripts);
                if app.expanded == Some(i) && obj.columns.len() > app.column_page(i) + 1 {
                    self.add(Objects, "PgDn", "Show more columns", MoreColumns);
                }
                for (section, key, label) in [
                    (Section::Keys, "k", "Show keys"),
                    (Section::Indexes, "i", "Show indexes"),
                    (Section::Triggers, "t", "Show triggers"),
                ] {
                    if section.supports(obj.kind) {
                        self.add(Objects, key, label, Inspect(section, i));
                    }
                }
            }
        }
    }

    fn editor(&mut self, app: &App) {
        let t = app.tab();

        if !app.syntax.errors.is_empty() {
            self.add(Sql, "Alt+N", "Next syntax error", SyntaxStep(true));
            self.add(Sql, "Alt+P", "Previous syntax error", SyntaxStep(false));
            self.add(Sql, "", "Show syntax error details", SyntaxDetails);
        }
        if !app.editing {
            self.add(Sql, "Enter", "Start editing SQL", Editor);
        }
        for &(cmd, key, label) in commands::MENU {
            self.add(Sql, key, label, EditorCommand(cmd));
        }
        if t.editor.has_selection() && app.clipboard.is_none() {
            self.add(Sql, "Ctrl+C", "Copy selection", Copy);
        }
        if app.editing {
            self.add(
                Sql,
                "Ctrl+Space",
                "Suggest SQL, columns and snippets",
                Suggest,
            );
            if t.editor.can_undo() {
                self.add(Sql, "Ctrl+Z", "Undo", Undo);
            }
            if t.editor.can_redo() {
                self.add(Sql, "Ctrl+Y", "Redo", Redo);
            }
        }
    }

    fn results(&mut self, app: &App, idle: bool) {
        let t = app.tab();
        let g = &t.grid;
        let q = &t.query;

        if t.has_plan() {
            self.add(Grid, "t", "Explore execution plan tree", PlanTree);
        }
        if g.messages {
            self.add(Grid, "m", "Show results", Results);
            if let Some(&(_, line)) = q.errors.first()
                && q.revision == t.editor.revision
            {
                self.add(
                    Sql,
                    "F4",
                    "Go to first SQL error",
                    EditorCommand(commands::Command::Error(line)),
                );
            }
        } else {
            self.add(Grid, "m", "Show messages", Messages);
            if !g.filter.is_empty() {
                self.add(
                    Grid,
                    if g.detail { "" } else { "Esc" },
                    "Clear local filter",
                    Clear,
                );
            }
            if !g.rows.is_empty() {
                self.add(Grid, "/", "Filter loaded rows", Filter);
                self.add(Grid, "s", "Sort loaded rows", Sort(g.col));
            }
            if t.can_arrange() {
                self.add(Grid, "v", "Columns · hide, show or move", Columns);
                if t.comparable() {
                    self.add(Grid, "d", "Compare data across results", CompareData);
                }
            }
            if !g.visible.is_empty() {
                self.add(Grid, "=", "Sum selected values", Sum);
                self.add(Grid, "Enter", "Toggle row detail", Detail);
                if app.clipboard.is_none() {
                    self.add(Grid, "y", "Copy cell or selection", Copy);
                }
            }
            if app.export_error().is_none() {
                self.add(Grid, "x", "Export CSV, JSON or Excel", Export);
            }
            if !g.rows.is_empty() || !q.sets.is_empty() || t.status == "Table preview" {
                self.add(
                    Grid,
                    "p",
                    if g.cols[g.col].pinned {
                        "Unpin column"
                    } else {
                        "Pin column"
                    },
                    Pin,
                );
                self.add(Grid, "a", "Fit column to contents", Fit(g.col));
                if g.cols[g.col].width < 60 {
                    self.add(Grid, "+", "Increase column width", Width(1));
                }
                if g.cols[g.col].width > 5 {
                    self.add(Grid, "-", "Decrease column width", Width(-1));
                }
            }
            if t.editable().is_ok() {
                self.add(Rows, "e", "Edit cell", Edit);
            }
            if let Ok(table) = t.write_table() {
                if table.can_insert() {
                    self.add(Rows, "i", "Insert row", InsertRow);
                    self.add(Rows, "c", "Import CSV rows", ImportCsv);
                }
                if table.can_delete() && g.anchor.is_none() && !g.visible.is_empty() {
                    self.add(Rows, "Del", "Delete row", DeleteRow);
                }
            }
        }
        if t.origin
            .is_some_and(|id| app.tabs.iter().any(|tab| tab.id == id))
        {
            self.add(Grid, "b", "Back to source tab", BackToSource);
        }
        if t.preview && t.cell.object.is_some() && idle {
            self.add(Grid, "r", "Reload preview page", Reload);
            if t.status == "Table preview" && !q.lost && q.session.is_none() {
                if !g.messages {
                    self.add(Grid, "f", "Filter on server", ServerFilter);
                    self.add(Grid, "o", "Sort on server", ServerSort);
                    if crate::relations::available(t, &app.sources[t.target].catalog) {
                        self.add(Grid, "l", "Open related rows", Relations);
                    }
                }
                if t.cell.page.pageable() {
                    if t.cell.page.offset > 0 {
                        self.add(Grid, "[", "Previous preview page", Page(false));
                    }
                    if !t.cell.end {
                        self.add(Grid, "]", "Next preview page", Page(true));
                    }
                }
            }
        } else if q.sets.len() > 1 {
            if q.current > 0 {
                self.add(Grid, "[", "Previous result set", ChangeResult(-1));
            }
            if q.current + 1 < q.sets.len() {
                self.add(Grid, "]", "Next result set", ChangeResult(1));
            }
        }
    }

    fn global(&mut self, app: &App, running: bool, idle: bool) {
        let t = app.tab();
        self.add(
            Connections,
            if app.focus == Pane::Connections {
                "p"
            } else {
                ""
            },
            "Manage connection profiles",
            Profiles,
        );
        self.add(
            Connections,
            "",
            "Local SQL Server containers · Docker",
            Docker,
        );
        if !app.live() {
            self.add(Connections, "c", "Connect to SQL Server", Connect);
        }
        self.add(Files, "", "Open offline XEL event file", OpenXel);
        self.add(General, "F1", "Adjust panel layout", Layout);
        self.add(
            General,
            if app.editing { "" } else { "z" },
            if app.maximized {
                "Restore split view"
            } else {
                "Maximize focused panel"
            },
            Maximize,
        );
        self.add(General, "", "Reset panel layout", ResetLayout);
        let selected = t.editor.has_selection();
        self.add(General, "n", "New query tab", New);
        if app.opening.is_none() {
            if app.library_root.is_ok() {
                self.add(
                    Files,
                    "F3",
                    if app.live() {
                        "Open SQL library · favorites and snippets"
                    } else {
                        "Open SQL library · queries and snippets"
                    },
                    Library,
                );
            }
            self.add(Files, "Ctrl+B", "SQL project · Open or return", Project);
            self.add(Files, "Ctrl+O", "Open SQL file or .sqlproj", Open);
        }
        if t.saving.is_none() {
            self.add(Files, "Ctrl+S", "Save SQL file", Save);
            self.add(Files, "Ctrl+G", "Save SQL as a new file", SaveAs);
        }
        if t.query.can_monitor() && t.status != "Cancelling" {
            self.add(
                Sql,
                if app.focus == Pane::Results { "u" } else { "" },
                if t.query.stats.is_some() {
                    "Close live query statistics"
                } else {
                    "Show live query statistics"
                },
                LiveStats,
            );
        }
        if running {
            self.add(Sql, "F6", "Cancel query", Cancel);
        }
        if app.live() {
            use radverk::db::execution::Transaction::*;
            self.add(Sql, "", "Toggle SQLCMD mode", ToggleSqlcmd);
            self.add(Sql, "F12", "Transaction status and controls", Transactions);
            for &action in t.transaction_state().actions() {
                let label = match action {
                    Begin => "Begin transaction",
                    Commit => "Commit transaction",
                    Rollback => "Rollback transaction",
                };
                self.add(Sql, "", label, ReviewTransaction(action));
            }
        }
        if t.editor.has_sql_input() {
            if idle && !t.query.lost {
                let run = match (app.live(), selected) {
                    (true, true) => "Run selection",
                    (true, false) => "Run SQL script",
                    (false, true) => "Simulate selection",
                    (false, false) => "Simulate SQL script",
                };
                self.add(Sql, "F5", run, Run);
                if !selected && !t.sqlcmd {
                    self.add(
                        Sql,
                        "F8",
                        if app.live() {
                            "Run current statement"
                        } else {
                            "Simulate current statement"
                        },
                        RunStatement,
                    );
                }
                if app.live() {
                    self.add(Sql, "F11", "Run large result for export", RunLarge);
                    self.add(Sql, "F9", "Show estimated execution plan", Estimate);
                    self.add(
                        Sql,
                        "F10",
                        "Run with actual plan and statistics",
                        ProfileQuery,
                    );
                }
            }
            if !t.sqlcmd {
                self.add(
                    Sql,
                    "F7",
                    if selected {
                        "Format selection"
                    } else {
                        "Format SQL script"
                    },
                    FormatSql,
                );
            }
        }
        self.add(
            Sql,
            "",
            if app.syntax.disabled {
                "Enable live syntax checks"
            } else {
                "Disable live syntax checks"
            },
            ToggleSyntax,
        );
        self.add(General, "h", "Query history", History);
        self.add(
            General,
            "Ctrl+E",
            "Agents · Pair, share context, activity and SQL proposals",
            Agents,
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if app.sharing_label().is_some() {
            self.add(General, "", "Manage agent access", ManageAgent);
        }
        self.add(General, "?", "Keyboard shortcuts", Help);
        for (pane, (key, label)) in Pane::ALL.into_iter().zip([
            ("1", "Focus Connections"),
            ("2", "Focus Objects"),
            ("3", "Focus Queries"),
            ("4", "Focus SQL editor"),
            ("5", "Focus Results"),
        ]) {
            if app.focus != pane {
                self.add(General, key, label, Focus(pane));
            }
        }
        let closable = |tab: &crate::app::Tab| {
            tab.cell.pending.is_none() && tab.query.run.is_none() && tab.saving.is_none()
        };
        if closable(t) {
            self.add(General, "Ctrl+W", "Close current tab", Close);
        }
        if app.exporting.is_none() && app.clipboard.is_none() && app.tabs.iter().all(closable) {
            self.add(General, "q", "Quit Radverk", Quit);
        }
    }
}
