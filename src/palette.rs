//! Only workspace actions belong here. A palette choice can open a review,
//! but cannot perform any of the actions inside that review.
mod search;

use crate::sidebar::Command as Side;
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
pub use search::Location;

// Global shortcuts are valid even during text input. Local keys stay with
// their pane, where the same key can have several different meanings.
const GLOBAL_KEYS: &[(crossterm::event::KeyCode, &str, Action)] = &[
    (F(1), "F1", Layout),
    (F(3), "F3", Library),
    (F(5), "F5", Run),
    (F(6), "F6", Cancel),
    (F(7), "F7", FormatSql),
    (F(8), "F8", RunStatement),
    (F(9), "F9", Estimate),
    (F(10), "F10", ProfileQuery),
    (F(11), "F11", RunLarge),
    (F(12), "F12", Transactions),
    (Char('e'), "Ctrl+E", Agents),
    (Char('p'), "Ctrl+P", Palette),
    (Char('b'), "Ctrl+B", Project),
    (Char('o'), "Ctrl+O", Open),
    (Char('s'), "Ctrl+S", Save),
    (Char('g'), "Ctrl+G", SaveAs),
    (Char('c'), "Ctrl+C", Copy),
    (Char('w'), "Ctrl+W", Close),
];

pub fn global_key(k: KeyEvent, live: bool) -> Option<Action> {
    if matches!(k.code, Char('s' | 'S')) && k.modifiers == Mods::SHIFT | Mods::CONTROL {
        return Some(SaveAll);
    }
    if k.code == F(7) && k.modifiers == Mods::SHIFT {
        return Some(ReviewFormat);
    }
    if !matches!(
        (k.code, k.modifiers),
        (F(_), Mods::NONE) | (Char(_), Mods::CONTROL)
    ) {
        return None;
    }
    GLOBAL_KEYS
        .iter()
        .find(|(code, _, a)| *code == k.code && (live || !matches!(a, RunLarge | Transactions)))
        .map(|(_, _, a)| *a)
}

pub fn shortcut(action: Action) -> Option<&'static str> {
    GLOBAL_KEYS
        .iter()
        .find(|(_, _, a)| *a == action)
        .map(|(_, key, _)| *key)
}

pub const PAGE: usize = 10;

#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    pub key: &'static str,
    pub label: std::borrow::Cow<'static, str>,
    pub action: Action,
}

impl Entry {
    fn in_context(&self, pane: Pane) -> bool {
        match pane {
            Pane::Connections => {
                self.category == Connections || matches!(self.action, New | Refresh)
            }
            Pane::Objects => self.category == Objects || self.action == New,
            // A browsed tab may differ from the active tab. Only offer actions
            // that follow the browsed tab, or change the panel layout.
            Pane::Queries => matches!(
                self.action,
                Switch(_) | Sidebar(_) | Maximize | Layout | ToggleSidebar | Help
            ),
            Pane::Editor => {
                self.category == Sql
                    || matches!(
                        self.action,
                        Save | SaveAs | History | Library | TargetDetails
                    )
            }
            Pane::Results => {
                matches!(self.category, Grid | Rows)
                    || matches!(
                        self.action,
                        EditorCommand(commands::Command::Error(_))
                            | LiveStats
                            | Cancel
                            | TargetDetails
                    )
            }
        }
    }

    pub fn consequence(&self, live: bool) -> (&'static str, bool) {
        match self.action {
            Run | RunStatement | ProfileQuery | RunLarge | QuickQuery(_) if live => (
                "Runs SQL · May change data. Check the target and selection.",
                true,
            ),
            Run | RunStatement | QuickQuery(_) => ("Simulates SQL using local sample rows.", false),
            Estimate => (
                "Requests a plan from SQL Server without running the script.",
                false,
            ),
            Preview(_) | Reload | Page(_) if live => ("Reads rows from SQL Server.", false),
            DatabaseBlocked(reason) => (reason, true),
            BackupDatabase(_) => ("New .bak file on SQL Server · review before backup", false),
            RestoreDatabase => (
                "Server .bak → new database only · inspect header first",
                true,
            ),
            ExportBacpac(_) | ExtractDacpac(_) => (
                "Local package file · review source and destination first",
                false,
            ),
            ImportBacpac => ("Local BACPAC → new database only · review required", true),
            PublishDacpac => (
                "Trusted local DACPAC · review deployment before publish",
                true,
            ),
            CreateDatabase | DeleteDatabase(_) | RenameDatabase(_) | Designer | NewCsv | Edit
            | DeleteRow | InsertRow | ImportCsv | ReviewTransaction(_) => {
                ("May change data · Opens controls for review first.", true)
            }
            Sidebar(Side::CloseOthers) => ("Review unpinned tabs before closing.", true),
            #[cfg(target_os = "linux")]
            SessionPassword => (
                "Refreshes objects using a password held in memory until exit.",
                false,
            ),
            Sidebar(Side::AskAgent) => (
                "Creates a local question draft. No access is granted.",
                false,
            ),
            Sidebar(Side::Join | Side::NewSelect) => {
                ("Creates a draft without running SQL.", false)
            }
            Cancel => (
                "Requests cancellation. Changes may already have taken effect.",
                true,
            ),
            Target(_)
            | Refresh
            | ListDatabases
            | Inspect(..)
            | Sidebar(Side::Test | Side::BrowseDatabases)
                if live =>
            {
                ("May connect to SQL Server and request credentials.", false)
            }
            Locate(Location::Saved) => (
                "Finds this file in the SQL library without executing it.",
                false,
            ),
            Switch(_) | Locate(Location::Tab(_)) => {
                ("Switches to the open tab and its run target.", false)
            }
            Locate(_) => (
                "Reveals the item without connecting or changing the SQL tab.",
                false,
            ),
            Export => (
                "Opens export options for the visible result columns.",
                false,
            ),
            EditorCommand(commands::Command::AgentLock) => (
                "Changes direct editing on the active tab. Reads stay unchanged.",
                true,
            ),
            Agents => ("Review session access, sharing and SQL proposals.", false),
            ToggleSidebar => (
                "Shows or hides the sidebar until you restore the layout.",
                false,
            ),
            Layout => (
                "Choose a preset, pin the sidebar or adjust panel sizes.",
                false,
            ),
            _ => ("", false),
        }
    }
}

pub struct Panel {
    pub query: String,
    pub selected: usize,
    pub matches: Vec<usize>,
    pub entries: Vec<Entry>,
    pub context: bool,
    selection: std::ops::Range<usize>,
    run_target: usize,
    run_database: Option<String>,
    grid_selection: (usize, usize, usize),
    opener: Option<(Pane, bool)>,
    commands: usize,
    search: search::Search,
    target: usize,
    table: usize,
    database: Option<String>,
    catalog: Option<crate::workspace::Catalog>,
    tab: uuid::Uuid,
    browsed: Option<uuid::Uuid>,
    revision: u64,
}

impl Panel {
    pub fn new(app: &App) -> Self {
        Self::open(app, false, None)
    }

    fn open(app: &App, context: bool, opener: Option<(Pane, bool)>) -> Self {
        let mut entries = available(app);
        if context
            && app.focus == Pane::Objects
            && let Some(dbs) = &app.databases
        {
            entries.retain(|e| e.category == Databases);
            if let Some(db) = dbs.entries.get(app.table) {
                let reason = if !db.accessible {
                    "Blocked · no access to the selected database"
                } else {
                    "Blocked · protected database"
                };
                for (key, label) in [
                    ("b", "Backup database (.bak)"),
                    ("x", "Export BACPAC"),
                    ("s", "Export DACPAC"),
                    ("m", "Compare schema from DACPAC"),
                    ("F2", "Rename database"),
                    ("Del", "Drop database"),
                ] {
                    if !entries.iter().any(|e| e.key.eq_ignore_ascii_case(key)) {
                        entries.push(Entry {
                            category: Databases,
                            key,
                            label: format!("{label} · blocked").into(),
                            action: DatabaseBlocked(reason),
                        });
                    }
                }
            }
        } else if context {
            entries.retain(|e| e.in_context(app.focus));
            // Put actions on the selection ahead of setup and layout. Never
            // move an execution or write command to the top of the menu.
            entries.sort_by_key(|e| match (app.focus, e.action) {
                (Pane::Objects, Table(_)) | (Pane::Results, Detail) | (Pane::Editor, Editor) => 0,
                (Pane::Objects, Preview(_)) | (Pane::Results, Copy) | (Pane::Editor, Copy) => 1,
                (Pane::Objects, Sidebar(Side::Details | Side::CopyName | Side::NewSelect))
                | (Pane::Results, Filter | FilterValue("=") | Sort(_) | Export | Columns | Pin)
                | (Pane::Editor, EditorCommand(commands::Command::Find) | Undo | Redo) => 2,
                _ => 3,
            });
        } else {
            entries.sort_by_key(|e| {
                // Never promote SQL or destructive commands to the default choice.
                if e.consequence(app.live()).1
                    || matches!(e.action, Quit | Close | QuickQuery(_) | Run | RunStatement)
                {
                    return usize::MAX;
                }
                app.recent_commands
                    .iter()
                    .position(|a| *a == e.action)
                    .unwrap_or(usize::MAX)
            });
        }
        Self {
            context,
            selection: app.tab().editor.range(),
            run_target: app.tab().target,
            run_database: app.tab().query.database.clone(),
            grid_selection: (
                app.tab().query.current,
                app.tab().grid.row,
                app.tab().grid.col,
            ),
            opener,
            commands: entries.len(),
            search: search::Search::new(app),
            target: app.target,
            table: app.table,
            database: app
                .databases
                .as_ref()
                .and_then(|d| d.entries.get(app.table))
                .map(|d| d.name.clone()),
            catalog: app.sources.get(app.target).map(|s| s.catalog.clone()),
            query: String::new(),
            selected: 0,
            matches: (0..entries.len()).collect(),
            entries,
            tab: app.tab().id,
            browsed: (app.focus == Pane::Queries).then(|| app.tabs[app.tab_cursor].id),
            revision: app.tab().editor.revision,
        }
    }

    fn filter(&mut self) {
        let search = self.query.trim().to_lowercase();
        self.entries.truncate(self.commands);
        self.matches.clear();
        let prefix = search.chars().next().filter(|c| ">@#:!~".contains(*c));
        let search = if prefix.is_some() {
            search[1..].trim()
        } else {
            &search
        };
        if !self.context && prefix != Some('>') && (prefix.is_some() || !search.is_empty()) {
            self.search.update(prefix, search);
            if prefix.is_some() {
                self.selected = 0;
                return;
            }
        } else {
            self.search = search::Search::reset(&self.search);
        }
        for (i, e) in self.entries.iter().enumerate() {
            let text = format!("{} {} {}", e.label, e.category.label(), e.key).to_lowercase();
            if matches_words(search, &text) {
                self.matches.push(i);
            }
        }
        self.matches.sort_by_key(|&i| {
            let e = &self.entries[i];
            (
                search.is_empty() || !e.key.eq_ignore_ascii_case(search),
                !e.label.to_lowercase().starts_with(search),
            )
        });
        self.selected = 0;
    }

    pub fn screen(&self) -> (bool, u64, usize) {
        (self.context, self.search.generation, self.selected)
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
            Char('p')
                if self.context
                    && k.modifiers == Mods::CONTROL
                    && k.kind == KeyEventKind::Press =>
            {
                return Some(Palette);
            }
            Char(c) if (k.modifiers - Mods::SHIFT).is_empty() && !c.is_control() => {
                self.paste(&c.to_string())
            }
            _ => {}
        }
        None
    }
}

impl App {
    pub fn find_tabs(&mut self) {
        let mut p = Panel::new(self);
        p.query = ":".into();
        p.filter();
        self.dialog = Some(Dialog::Palette(Box::new(p)));
    }

    pub fn open_context_menu(&mut self, opener: Option<(Pane, bool)>) {
        let panel = Panel::open(self, true, opener);
        self.dialog = Some(Dialog::Palette(Box::new(panel)));
        self.invalidate_controls();
    }

    pub fn palette_action(&mut self, action: Action) {
        let Some(Dialog::Palette(panel)) = &mut self.dialog else {
            return;
        };
        match action {
            Palette if panel.context => {
                let opener = panel.opener;
                let query = std::mem::take(&mut panel.query);
                let mut all = Panel::open(self, false, opener);
                if !query.is_empty() {
                    all.paste(&query);
                }
                self.dialog = Some(Dialog::Palette(Box::new(all)));
            }
            Dismiss => {
                if let Some((pane, editing)) = panel.opener {
                    self.focus = pane;
                    self.editing = editing;
                }
                self.dialog = None;
            }
            Clear => {
                panel.query.clear();
                panel.filter();
            }
            // Keep the original entry ID even when a job finishes between paint and click.
            PickCommand(i) if panel.matches.contains(&i) => {
                let entry = panel.entries[i].clone();
                if matches!(entry.action, DatabaseBlocked(_)) {
                    return;
                }
                let Some(Dialog::Palette(panel)) = self.dialog.take() else {
                    unreachable!()
                };
                let valid = self.tab().id == panel.tab
                    && panel.browsed.is_none_or(|id| {
                        self.tabs.get(self.tab_cursor).is_some_and(|t| t.id == id)
                    })
                    && self.tab().editor.revision == panel.revision
                    && self.tab().target == panel.run_target
                    && self.tab().query.database == panel.run_database
                    && self.tab().editor.range() == panel.selection
                    && (self.focus != Pane::Results
                        || panel.grid_selection
                            == (
                                self.tab().query.current,
                                self.tab().grid.row,
                                self.tab().grid.col,
                            ))
                    && self.target == panel.target
                    && self.table == panel.table
                    && self
                        .databases
                        .as_ref()
                        .and_then(|d| d.entries.get(self.table))
                        .map(|d| &d.name)
                        == panel.database.as_ref()
                    && panel.catalog.as_ref().is_none_or(|catalog| {
                        self.sources
                            .get(self.target)
                            .is_some_and(|s| std::sync::Arc::ptr_eq(catalog, &s.catalog))
                    });
                if valid
                    && let Locate(location) = entry.action
                    && panel.search.valid(self, &entry)
                {
                    self.locate(location, &entry.label);
                } else if valid && available(self).contains(&entry) {
                    self.recent_commands.retain(|a| *a != entry.action);
                    self.recent_commands.insert(0, entry.action);
                    self.recent_commands.truncate(5);
                    self.act(entry.action);
                } else {
                    self.notice = "Context changed. Reopen the command palette.".into();
                }
            }
            _ => {}
        }
    }
}

pub fn matches_words(search: &str, text: &str) -> bool {
    search.split_whitespace().all(|word| {
        text.contains(word)
            || (word.len() >= 3
                && [
                    ("execute", "run"),
                    ("execute", "simulate"),
                    ("stop", "cancel"),
                    ("abort", "cancel"),
                    ("codex", "agent"),
                    ("claude", "agent"),
                    ("download", "export"),
                    ("find", "search"),
                    ("preferences", "layout"),
                ]
                .iter()
                .any(|(alias, label)| alias.starts_with(word) && text.contains(label)))
    })
}

pub fn tips(app: &App) -> Vec<Entry> {
    let mut entries = available(app);
    let primary = match app.focus {
        Pane::Editor => [Cancel, Run, Editor],
        Pane::Connections => [Target(app.target), New, Profiles],
        Pane::Objects => [Table(app.table), Preview(app.table), FindObject],
        Pane::Queries => [Switch(app.tab_cursor), New, Close],
        Pane::Results => [Cancel, Detail, Filter],
    };
    entries.retain(|e| !e.key.is_empty());
    entries.sort_by_key(|e| primary.iter().position(|a| *a == e.action).unwrap_or(3));
    entries.truncate(3);
    entries
}

pub fn available(app: &App) -> Vec<Entry> {
    let t = app.tab();
    let running = t.query.run.is_some() || t.job.is_some();
    let idle = !running && t.read.is_none() && t.cell.pending.is_none();
    let mut commands = Commands(Vec::new());
    if app.minimized_profiler.is_some() {
        commands.add(Databases, "", "Return to Live Profiler", LiveProfiler);
    }
    if app.bacpac.is_some() {
        commands.add(Databases, "", "Return to BACPAC job", ResumeBacpac);
    }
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
    if app.focus == Pane::Queries {
        let t = &app.tabs[app.tab_cursor];
        for (key, label, cmd) in [
            ("i", "Query details", Side::TabInfo),
            ("/", "Find a query tab", Side::FindTab),
            ("n", "New query on this connection", Side::NewHere),
            ("d", "Duplicate SQL", Side::Duplicate),
            ("r", "Rename tab", Side::Rename),
            (
                "p",
                if t.pinned { "Unpin tab" } else { "Pin tab" },
                Side::PinTab,
            ),
            ("Shift+↑", "Move tab up", Side::MoveTab(-1)),
            ("Shift+↓", "Move tab down", Side::MoveTab(1)),
            ("", "Save as…", Side::TabSaveAs),
            ("", "Save to library", Side::SaveLibrary),
            ("", "Compare with…", Side::CompareSql),
            ("", "Close others…", Side::CloseOthers),
            ("", "Close tabs to the right…", Side::CloseRight),
            ("", "Close all saved tabs…", Side::CloseSaved),
        ] {
            commands.add(General, key, label, Sidebar(cmd));
        }
        if app.live() {
            commands.add(General, "", "Change connection…", Sidebar(Side::Retarget));
        }
        // Keep tab details first. Never unlock the active tab while browsing another.
        if app.tab_cursor == app.current {
            commands.editor_menu(app);
        }
    }
    commands.global(app, running, idle);
    if let Ok(bindings) = &app.quick {
        for (slot, key) in crate::library::quick::KEYS.into_iter().enumerate() {
            if bindings.available(slot, app)
                && let Some(file) = bindings.file(slot)
            {
                commands.0.push(Entry {
                    category: Files,
                    key,
                    label: format!("Quick Query · {file}").into(),
                    action: QuickQuery(slot),
                });
            }
        }
    }
    for entry in &mut commands.0 {
        if crate::settings::NAV.contains(&entry.action) {
            entry.key = app.shortcut(entry.action).unwrap_or(entry.key)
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
        let action = action.into();
        self.0.push(Entry {
            category,
            key: if key.is_empty() {
                shortcut(action).unwrap_or(key)
            } else {
                key
            },
            label: label.into(),
            action,
        });
    }

    fn tree(&mut self, app: &App) {
        if app.live() {
            if app.sources[app.target].retired {
                return;
            }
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
                self.add(Connections, "n", "New query tab", New);
                let profile = &app.sources[app.target].profile;
                self.add(
                    Connections,
                    "d",
                    "Browse databases",
                    Sidebar(Side::BrowseDatabases),
                );
                self.add(Connections, "t", "Test connection", Sidebar(Side::Test));
                #[cfg(target_os = "linux")]
                if profile.uses_password() {
                    self.add(
                        Connections,
                        "u",
                        "Re-enter session password",
                        SessionPassword,
                    );
                }
                self.add(Connections, "e", "Edit profile", Sidebar(Side::EditProfile));
                self.add(
                    Connections,
                    "F4",
                    "View certificate",
                    Sidebar(Side::Certificate),
                );
                let (title, action) = if profile.kerberos {
                    ("Check Kerberos status", Side::Account)
                } else if profile.entra.is_some() {
                    ("Sign in again", Side::Account)
                } else {
                    ("Change password", Side::Password)
                };
                self.add(Connections, "F2", title, Sidebar(action));
                self.add(
                    Connections,
                    "F3",
                    if app.connections.stars.contains(&profile.id) {
                        "Remove from favorites"
                    } else {
                        "Add to favorites"
                    },
                    Sidebar(Side::Star),
                );
                self.add(
                    Connections,
                    "i",
                    "Show connection details, run target and result origin",
                    TargetDetails,
                );
            }
            if let Some(dbs) = &app.databases {
                self.add(Databases, "d", "Return to objects", ListDatabases);
                self.add(Databases, "r", "Refresh databases", Refresh);
                if app.focus == Pane::Objects {
                    self.add(Databases, "/", "Find a database", FindObject);
                    self.add(Databases, "", "Create database", CreateDatabase);
                    self.add(Databases, "a", "Publish a trusted DACPAC", PublishDacpac);
                    self.add(Databases, "i", "Import BACPAC", ImportBacpac);
                    self.add(Databases, "", "Restore database (.bak)", RestoreDatabase);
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
                    self.add(
                        Objects,
                        "F",
                        "Search definitions",
                        Explore(crate::inspection::View::Search),
                    );
                    self.add(Objects, "", "Create a new table from CSV", NewCsv);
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
                use crate::inspection::View;
                if obj.kind == radverk::db::Kind::Procedure {
                    self.add(Objects, "E", "Execute procedure", ExecuteProcedure);
                }
                if obj.kind != radverk::db::Kind::Table {
                    self.add(Objects, "o", "Read definition", Explore(View::Definition));
                }
                self.add(Objects, "L", "Dependencies", Explore(View::Dependencies));
                if obj.kind == radverk::db::Kind::Procedure {
                    self.add(Objects, "u", "Performance", Explore(View::Performance));
                }
                self.add(Objects, "s", "Script as…", Scripts);
                self.add(
                    Objects,
                    "F4",
                    "Object details and columns",
                    Sidebar(Side::Details),
                );
                if obj.preview_sql().is_ok() {
                    self.add(Objects, "", "New SELECT", Sidebar(Side::NewSelect));
                }
                self.add(Objects, "", "Insert into editor", Sidebar(Side::InsertName));
                self.add(Objects, "", "Copy name", Sidebar(Side::CopyName));
                if obj.kind == radverk::db::Kind::Table {
                    self.add(Objects, "l", "Relationships", Sidebar(Side::Relationships));
                    self.add(Objects, "j", "Generate JOIN", Sidebar(Side::Join));
                }
                self.add(
                    Objects,
                    "",
                    "Add to favorites",
                    Sidebar(Side::FavoriteObject),
                );
                self.add(
                    Objects,
                    "",
                    "Ask agent · Draft question",
                    Sidebar(Side::AskAgent),
                );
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

    fn editor_menu(&mut self, app: &App) {
        for (cmd, key, label) in commands::menu(app.tab()) {
            if cmd == commands::Command::Formatter
                || (app.focus != Pane::Editor && cmd != commands::Command::AgentLock)
            {
                continue;
            }
            self.add(Sql, key, label, EditorCommand(cmd));
        }
    }

    fn editor(&mut self, app: &App) {
        let t = app.tab();

        self.add(Sql, "", "Cycle syntax delay", SyntaxDelay);
        if !app.syntax.errors.is_empty() {
            self.add(Sql, "Alt+N", "Next syntax error", SyntaxStep(true));
            self.add(Sql, "Alt+P", "Previous syntax error", SyntaxStep(false));
            self.add(Sql, "", "Show syntax error details", SyntaxDetails);
        }
        if !app.editing {
            self.add(Sql, "Enter", "Start editing SQL", Editor);
        }
        self.editor_menu(app);
        if t.editor.has_selection() && app.clipboard.is_none() {
            self.add(Sql, "", "Copy selection", Copy);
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
            use crate::query::messages::Command as M;
            if q.has_output() && !t.query_running() {
                self.add(
                    Grid,
                    "f",
                    "Filter messages by level",
                    MessageCommand(M::Filter),
                );
                if t.selected_error().is_some() {
                    self.add(
                        Grid,
                        ",",
                        "Previous run error",
                        MessageCommand(M::Step(false)),
                    );
                    self.add(Grid, ".", "Next run error", MessageCommand(M::Step(true)));
                    self.add(
                        Grid,
                        "y",
                        "Copy selected error",
                        MessageCommand(M::Copy(false)),
                    );
                    if t.submitted_sql().is_some() {
                        self.add(
                            Grid,
                            "Y",
                            "Copy selected error with SQL",
                            MessageCommand(M::Copy(true)),
                        );
                    }
                    self.add(
                        Grid,
                        "a",
                        "Ask agent about selected error",
                        MessageCommand(M::Ask),
                    );
                }
            }
            if let Some(line) = q.error_line()
                && !t.editor_changed_since_run()
            {
                self.add(
                    Sql,
                    "F4",
                    "Go to selected SQL error",
                    EditorCommand(commands::Command::Error(line)),
                );
            }
        } else {
            self.add(Grid, "m", "Show messages", Messages);
            if !g.filter.is_empty() {
                if g.filter_without_column(g.col).is_some() {
                    self.add(Grid, "", "Remove column filter", RemoveColumnFilter);
                }
                self.add(
                    Grid,
                    if g.detail_visible() { "" } else { "Esc" },
                    "Clear local filter",
                    Clear,
                );
            }
            if !g.rows.is_empty() {
                self.add(Grid, "/", "Filter loaded rows", Filter);
                self.add(Grid, "s", "Sort loaded rows", Sort(g.col));
                if !g.visible.is_empty() {
                    for (label, op) in [
                        ("Filter by this value", "="),
                        ("Exclude this value", "!="),
                        ("Contains this value", "contains"),
                        ("Greater than this value", ">"),
                        ("Less than this value", "<"),
                    ] {
                        self.add(Grid, "", label, FilterValue(op));
                    }
                }
            }
            if t.can_arrange() {
                self.add(Grid, "v", "Columns · hide, show or move", Columns);
                self.add(Grid, "", "Hide current column", HideCurrent);
                self.add(Grid, "", "Copy column name", CopyColumn);
                if t.comparable(app.live()) {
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
            if g.detail_visible() {
                use crate::inspector::Tool as T;
                use radverk::export::RowFormat as R;
                for (key, name, tool) in [
                    ("P", "Pin or unpin field", T::PinField),
                    ("Z", "Maximize or restore value", T::MaxValue),
                    ("G", "Find field or value", T::Find),
                    ("N", "Copy field name", T::Name),
                    ("Y", "Copy field value", T::Value),
                    ("B", "Copy name and value", T::Both),
                    ("J", "Copy visible row as JSON", T::Row(R::Json)),
                    ("C", "Copy visible row as CSV", T::Row(R::Csv)),
                    ("I", "Copy INSERT template", T::Row(R::Insert)),
                ] {
                    self.add(Grid, key, name, FieldTool(tool))
                }
            }
            if t.editable().is_ok() {
                self.add(Rows, "e", "Edit cell", Edit);
            }
            if let Ok(table) = t.write_table() {
                if table.can_insert() {
                    self.add(Rows, "i", "Insert row", InsertRow);
                    if !g.visible.is_empty() && g.anchor.is_none() {
                        self.add(Rows, "D", "Duplicate row into insert form", DuplicateRow)
                    }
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
        self.add(Files, "", "Compare saved plans (.sqlplan)", ComparePlans);
        self.add(Files, "", "Open offline XEL event file", OpenXel);
        self.add(
            General,
            if app.editing { "" } else { "0" },
            "Toggle sidebar",
            ToggleSidebar,
        );
        let selected_source = app.live()
            && app.focus == Pane::Connections
            && app.connections.group.is_none()
            && !app.sources[app.target].retired;
        if !selected_source {
            self.add(
                General,
                "",
                "Show run target and result origin",
                TargetDetails,
            );
        }
        self.add(
            General,
            "",
            "Settings · preferences and notifications",
            Settings,
        );
        self.add(
            General,
            "",
            "Jobs and notifications · Doctor diagnostics",
            JobsPanel,
        );
        self.add(General, "", "About and updates · version history", About);
        self.add(General, "", "Adjust panel layout", Layout);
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
        if !selected_source && app.focus != Pane::Queries {
            self.add(General, "n", "New query tab", New);
        }
        if app.opening.is_none() {
            if app.library_root.is_ok() {
                self.add(
                    Files,
                    if selected_source { "Ctrl+P" } else { "" },
                    if app.live() {
                        "Open SQL library · favorites and snippets"
                    } else {
                        "Open SQL library · queries and snippets"
                    },
                    Library,
                );
            }
            self.add(Files, "", "SQL project · Open or return", Project);
            self.add(Files, "", "Open SQL file or .sqlproj", Open);
            if app.live() {
                self.add(
                    Files,
                    "",
                    "Restore previous workspace · drafts and missing files",
                    RestoreWorkspace,
                );
            }
            self.add(Files, "", "Quick Open · recent and pinned files", QuickOpen);
        }
        if t.saving.is_none() {
            self.add(Files, "", "Save SQL file", Save);
            self.add(Files, "Ctrl+Shift+S", "Save all edited files", SaveAll);
            self.add(Files, "", "Save SQL as a new file", SaveAs);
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
            self.add(Sql, "", "Cancel query", Cancel);
        }
        if app.live() {
            use radverk::db::execution::Transaction::*;
            self.add(Sql, "", "Toggle SQLCMD mode", ToggleSqlcmd);
            self.add(Sql, "", "Transaction status and controls", Transactions);
            for &action in t.transaction_state().actions() {
                let label = match action {
                    Begin => "Begin transaction",
                    Commit => "Commit transaction",
                    Rollback => "Rollback transaction",
                };
                self.add(Sql, "", label, ReviewTransaction(action));
            }
        }
        if app.can_rerun() {
            self.add(Sql, "", "Review rerun of previous SQL", ReviewRerun);
        }
        if app.agents.edit_label(t).is_some() {
            self.add(Sql, "", "Review last agent edit", ReviewAgentChange);
        }
        if t.editor.has_sql_input() {
            if idle && !selected && !t.sqlcmd {
                self.add(
                    Sql,
                    "",
                    "Select current statement without running",
                    SelectStatement,
                );
            }
            if idle && !t.query.lost {
                let run = match (app.live(), selected) {
                    (true, true) => "Run selection",
                    (true, false) => "Run SQL script",
                    (false, true) => "Simulate selection",
                    (false, false) => "Simulate SQL script",
                };
                self.add(Sql, "", run, Run);
                if !selected && !t.sqlcmd {
                    self.add(
                        Sql,
                        "",
                        if app.live() {
                            "Run current statement"
                        } else {
                            "Simulate current statement"
                        },
                        RunStatement,
                    );
                }
                if app.live() {
                    self.add(Sql, "", "Run large result for export", RunLarge);
                    self.add(Sql, "", "Show estimated execution plan", Estimate);
                    self.add(Sql, "", "Run with actual plan and statistics", ProfileQuery);
                }
            }
            if !t.sqlcmd {
                self.add(
                    Sql,
                    "",
                    if selected {
                        "Format selection"
                    } else {
                        "Format SQL script"
                    },
                    FormatSql,
                );
                self.add(
                    Sql,
                    "Shift+F7",
                    "Review SQL formatting and styles",
                    ReviewFormat,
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
            "",
            "Agents · Pair, share context, activity and SQL proposals",
            Agents,
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if app.sharing_label().is_some() {
            self.add(
                General,
                "",
                "Manage agent access",
                app.manage_agent_action(),
            );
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
            self.add(General, "", "Close current tab", Close);
        }
        if app.exporting.is_none() && app.clipboard.is_none() && app.tabs.iter().all(closable) {
            self.add(General, "q", "Quit Radverk", Quit);
        }
    }
}
