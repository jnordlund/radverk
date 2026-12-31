//! Searchable shortcut reference. Only the original menu actions are executable.
use crate::app::{Action, App, Pane};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    General,
    Connections,
    Objects,
    Databases,
    Editor,
    Results,
    Rows,
    Files,
    Activity,
    Agents,
    Troubleshooting,
}

use Category::*;

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            General => "General",
            Connections => "Connections",
            Objects => "Objects",
            Databases => "Databases",
            Editor => "SQL Editor",
            Results => "Results",
            Rows => "Row editing",
            Files => "Files",
            Activity => "Activity",
            Agents => "Agents",
            Troubleshooting => "Troubleshooting",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Shortcut {
    pub category: Category,
    pub key: &'static str,
    pub label: &'static str,
    pub button: Option<(&'static str, Action)>,
    live: Option<bool>,
}

const fn entry(category: Category, key: &'static str, label: &'static str) -> Shortcut {
    Shortcut {
        category,
        key,
        label,
        button: None,
        live: None,
    }
}

impl Shortcut {
    const fn sql(mut self) -> Self {
        self.live = Some(true);
        self
    }
    const fn demo(mut self) -> Self {
        self.live = Some(false);
        self
    }
    const fn button(mut self, text: &'static str, action: Action) -> Self {
        self.button = Some((text, action));
        self
    }
}

static SHORTCUTS: &[Shortcut] = &[
    entry(General, "1–5", "Focus a panel in navigation mode"),
    entry(General, "Ctrl+E", "Agents and session access").button("Agents", Action::Agents),
    entry(General, "Ctrl+P", "Open command palette"),
    entry(General, "z", "Maximize panel or restore split view"),
    entry(General, "F1", "Adjust or reset panel layout"),
    entry(General, "Tab", "Focus next panel"),
    entry(General, "Shift+Tab", "Focus previous panel"),
    entry(General, "Esc", "Leave text input or close a dialog"),
    entry(General, "n", "New query tab"),
    entry(General, "↑ ↓", "Select a tab in Queries"),
    entry(General, "Enter", "Switch to selected query"),
    entry(General, "Ctrl+W", "Close current tab"),
    entry(General, "h", "Query history").button("History", Action::History),
    entry(General, "q", "Quit Radverk").button("Quit", Action::Quit),
    entry(General, "?", "Keyboard shortcuts"),
    entry(General, "0", "Toggle sidebar in navigation mode"),
    entry(General, "M", "Open context menu or right-click"),
    entry(
        General,
        "Ctrl+P target",
        "Inspect run target and result origin",
    ),
    entry(
        General,
        "F2 / F3",
        "History · Expand groups / compare two runs",
    ),
    entry(General, "F4 / F9", "History · Compare editor / save query"),
    entry(
        General,
        "F6 / F7 / F8",
        "History · Outcome / profile / database",
    ),
    entry(General, "3 then /", "Find a query by name or target"),
    entry(General, "3 then i", "Inspect selected query"),
    entry(General, "3 then p", "Pin or unpin selected query"),
    entry(General, "3 then r", "Rename selected query"),
    entry(General, "3 then d", "Duplicate selected query"),
    entry(General, "Shift+↑ ↓", "Queries · Move within pin group"),
    entry(Agents, "Ctrl+E", "Pair an agent and review permissions"),
    entry(Agents, "A / M / N", "Access · All, metadata or none"),
    entry(Agents, "", "Share only the SQL and results needed"),
    entry(Agents, "", "Review proposed edits before applying"),
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    entry(Agents, "", "Rex · Check pane and PID before sharing"),
    entry(
        Troubleshooting,
        "Connection",
        "Failed · Check host, port and login",
    ),
    #[cfg(target_os = "macos")]
    entry(
        Troubleshooting,
        "Credentials",
        "Waiting · Check the Keychain prompt",
    ),
    #[cfg(not(target_os = "macos"))]
    entry(
        Troubleshooting,
        "Credentials",
        "Waiting · Unlock Secret Service",
    ),
    entry(
        Troubleshooting,
        "Query stuck",
        "Check blocking · F6 requests cancel",
    ),
    entry(
        Troubleshooting,
        "Agent missing",
        "Check pairing and session access",
    ),
    entry(
        Troubleshooting,
        "Permissions",
        "Denied · Check profile and session",
    ),
    entry(
        Troubleshooting,
        "Syntax",
        "Unavailable · Check SQL helper setup",
    ),
    entry(General, "Tab / ← →", "Help · Categories or shortcut list"),
    entry(Connections, "1", "Focus Connections in navigation mode"),
    entry(Connections, "↑ ↓", "Select a profile or group"),
    entry(Connections, "PgUp PgDn", "Move one page in Connections").sql(),
    entry(Connections, "Home End", "First or last visible tree entry").sql(),
    entry(
        Connections,
        "← →",
        "Collapse, expand or move to parent / child",
    )
    .sql(),
    entry(Connections, "Enter", "Expand or collapse selected group").sql(),
    entry(Connections, "g", "Rename or color selected group").sql(),
    entry(Connections, "", "Local SQL Server containers").button("Docker", Action::Docker),
    entry(Connections, "Space / ← →", "Docker · Image or storage"),
    entry(Connections, "p", "Manage connection profiles").button("Profiles", Action::Profiles),
    entry(Connections, "Enter", "Connect and show objects").sql(),
    entry(Connections, "n", "New query on selected profile").sql(),
    entry(Connections, "i", "Compare selected profile and active tab").sql(),
    entry(Connections, "F3", "Toggle profile favorite").sql(),
    entry(Connections, "e", "Edit selected profile").sql(),
    entry(Connections, "t", "Test selected connection").sql(),
    entry(Connections, "F4", "View certificate and compare SHA-256").sql(),
    entry(Connections, "F2", "Password, Entra or Kerberos status").sql(),
    entry(Connections, "Enter", "Focus demo objects").demo(),
    entry(Connections, "c", "Connect to SQL Server")
        .demo()
        .button("Connect", Action::Connect),
    #[cfg(target_os = "linux")]
    entry(Connections, "u", "Re-enter session password and refresh").sql(),
    entry(Connections, "d", "Show databases").sql(),
    entry(Connections, "r", "Refresh objects").sql(),
    entry(Connections, "Esc", "Return to results"),
    entry(Objects, "2", "Focus Objects in navigation mode"),
    entry(Objects, "↑ ↓", "Select an object"),
    entry(Objects, "Enter", "Expand or collapse"),
    entry(Objects, "v", "Preview up to 100 rows in a new tab"),
    entry(Objects, "/", "Find objects and columns").sql(),
    entry(Objects, "d", "Show databases").sql(),
    entry(Objects, "r", "Refresh objects").sql(),
    entry(Objects, "R", "Reload schema after login failure").sql(),
    entry(Objects, "PgDn", "Show more columns").sql(),
    entry(Objects, "F4", "Object details and columns").sql(),
    entry(Objects, "j", "Create JOIN draft from a foreign key").sql(),
    entry(Objects, "l", "Follow a relationship").sql(),
    entry(Objects, "k", "Show keys").sql(),
    entry(Objects, "F3", "Open favorites").sql(),
    entry(Objects, "i", "Show indexes").sql(),
    entry(Objects, "t", "Show triggers").sql(),
    entry(Objects, "Type", "Filter open metadata details").sql(),
    entry(Objects, "M / Ctrl+P", "Create a new table from CSV").sql(),
    entry(Objects, "Space / ← →", "New table from CSV · Delimiter").sql(),
    entry(Objects, "↑ ↓ / ← →", "CSV preview · Select a column").sql(),
    entry(Objects, "g", "Table designer · New or edit").sql(),
    entry(Objects, "o", "Read definition").sql(),
    entry(Objects, "L", "Dependencies").sql(),
    entry(Objects, "F", "Search definitions").sql(),
    entry(Objects, "u", "Procedure performance").sql(),
    entry(Objects, "E", "Execute procedure").sql(),
    entry(Objects, "s", "Script as…").sql(),
    entry(
        Objects,
        "c / a / d / e",
        "Script as · Create, alter, drop, exec",
    )
    .sql(),
    entry(Databases, "Enter", "Select database").sql(),
    entry(Databases, "/", "Find a database").sql(),
    entry(Databases, "d", "Return to objects").sql(),
    entry(Databases, "M / Ctrl+P", "Create database").sql(),
    entry(Databases, "F2", "Rename database").sql(),
    entry(Databases, "Del", "Drop database").sql(),
    entry(Databases, "i", "Import BACPAC").sql(),
    entry(Databases, "x", "Export BACPAC").sql(),
    entry(Databases, "b", "Database backup (.bak)").sql(),
    entry(Databases, "M / Ctrl+P", "Restore database (.bak)").sql(),
    entry(Databases, "s", "Export DACPAC").sql(),
    entry(Databases, "m", "Compare schema from DACPAC").sql(),
    entry(Databases, "l", "Compare two live database schemas").sql(),
    entry(Databases, "p", "Live Profiler").sql(),
    entry(Databases, "a", "Publish a trusted DACPAC").sql(),
    entry(Databases, "u", "Query Store history").sql(),
    entry(Databases, "F3", "Drop dialog · Toggle disconnect").sql(),
    entry(Databases, "F4", "Drop dialog · Toggle history cleanup").sql(),
    entry(Databases, "s", "Drop dialog · Preview SQL").sql(),
    entry(Databases, "Space", "Drop dialog · Toggle checkbox").sql(),
    entry(Databases, "r", "Database in use · Review options").sql(),
    entry(Databases, "Tab", "Switch fields or options").sql(),
    entry(Databases, "↑ ↓", "Restore, BACPAC, DACPAC · Switch fields").sql(),
    entry(Databases, "y", "Confirm reviewed operation").sql(),
    entry(Editor, "4", "Focus SQL editor in navigation mode"),
    entry(Editor, "Enter", "Start editing SQL"),
    entry(Editor, "Esc", "Dismiss suggestions or navigate"),
    entry(Editor, "F5", "Run selection or entire script").sql(),
    entry(Editor, "F5", "Simulate execution").demo(),
    entry(Editor, "F6", "Cancel query or pending sign-in"),
    entry(Editor, "F7", "Format selection or entire script"),
    entry(Editor, "F8", "Run current statement"),
    entry(Editor, "F9", "Show estimated execution plan").sql(),
    entry(Editor, "F10", "Run with actual plan and statistics").sql(),
    entry(Editor, "F11", "Run large result for export").sql(),
    entry(Editor, "F12", "Transactions · Begin, Commit, Rollback").sql(),
    entry(Editor, "Ctrl+Space", "Suggest SQL, columns and snippets"),
    entry(Editor, "Tab", "Accept suggestion or indent"),
    entry(Editor, "Shift+Arrows", "Select text"),
    entry(Editor, "Ctrl+A", "Select all SQL"),
    entry(Editor, "Ctrl+C", "Copy selection"),
    entry(Editor, "Ctrl+Z", "Undo"),
    entry(Editor, "Ctrl+Y", "Redo"),
    entry(Editor, "F2", "Editor tools · Soft wrap and folding"),
    entry(Editor, "Shift+F7", "Review SQL formatting and styles"),
    entry(Editor, "Ctrl+F", "Find and replace"),
    entry(Editor, "Ctrl+H", "Open replacement"),
    entry(Editor, "Ctrl+Shift+F", "Search open tabs"),
    entry(Editor, "Ctrl+T", "Find · Review replacements"),
    entry(Editor, "Ctrl+R", "Find · Replace selected match"),
    entry(Editor, "F2", "Suggestions · Toggle details"),
    entry(Editor, "F3", "Suggestions · Toggle inline preview"),
    entry(Editor, "Ctrl+L", "Go to line"),
    entry(Editor, "Ctrl+K", "Toggle line comments"),
    entry(Editor, "Ctrl+D", "Duplicate lines"),
    entry(Editor, "Alt+↑ / ↓", "Move lines up or down"),
    entry(Editor, "F4", "Go to selected error in Messages").sql(),
    entry(Editor, "Alt+N", "Next syntax error"),
    entry(Editor, "Alt+P", "Previous syntax error"),
    entry(Editor, "Ctrl+P", "Enable, disable or delay syntax checks"),
    entry(Editor, "Ctrl+P", "Syntax details · F for Quick Fix"),
    entry(Editor, "Ctrl+P", "Toggle SQLCMD mode for this tab").sql(),
    entry(Editor, "JOIN + Space", "Suggest joins from foreign keys"),
    entry(Editor, "↑ / ↓", "Browse suggestions or use wheel"),
    entry(Editor, "Ctrl+Space", "Snippets · sel, top100, cnt, cte"),
    entry(Editor, "F3", "Open SQL library"),
    entry(Results, "5", "Focus Results in navigation mode"),
    entry(Results, "Arrows", "Move between cells"),
    entry(Results, "f", "Messages · Filter by level").sql(),
    entry(Results, ", / .", "Messages · Previous / next error").sql(),
    entry(Results, "y / Y", "Messages · Copy error / include SQL").sql(),
    entry(Results, "a", "Messages · Review error for an agent").sql(),
    entry(Results, "u", "Toggle live query statistics while running").sql(),
    entry(Results, "t", "Explore F9/F10 plan tree · c compares plans").sql(),
    entry(Results, "← →", "Plan tree · Collapse or expand branch").sql(),
    entry(Results, "[ ]", "Plan tree · Previous or next statement").sql(),
    entry(Results, "Enter", "Plan tree · Operator details").sql(),
    entry(Results, "Shift+Arrows", "Select a range"),
    entry(Results, "PgUp / PgDn", "Move one page"),
    entry(Results, "Home / End", "First or last row"),
    entry(Results, "y", "Copy cell or selection"),
    entry(Results, "x", "Export CSV, JSON or Excel").button("Export", Action::Export),
    entry(Results, "v", "Columns · hide, show or move"),
    entry(Results, "Space", "Columns · Toggle visibility"),
    entry(Results, "← / →", "Columns · Move within pin group"),
    entry(Results, "r", "Columns · Reset widths, order, visibility"),
    entry(Results, "=", "Sum selected numeric values"),
    entry(Results, "d", "Compare data across results"),
    entry(
        Results,
        "Ctrl+U",
        "Compare Data · Clear search or export path",
    ),
    entry(Results, "s", "Sort loaded rows"),
    entry(Results, "p", "Pin or unpin column"),
    entry(Results, "/", "Filter loaded rows"),
    entry(Results, "- / +", "Change column width"),
    entry(Results, "a", "Fit column to contents"),
    entry(Results, "Enter", "Toggle row detail"),
    entry(Results, "Esc", "Close detail or clear filter"),
    entry(Results, "m", "Toggle messages"),
    entry(Results, "D", "Copy SQL to new tab after login failure").sql(),
    entry(Results, "[ / ]", "Previous or next result set").sql(),
    entry(Results, "[ / ]", "Preview · Previous or next page").sql(),
    entry(Results, "l", "Preview · Open related rows").sql(),
    entry(Results, "b", "Related · Back to source tab").sql(),
    entry(Results, "f", "Preview · Filter on server").sql(),
    entry(Results, "o", "Preview · Sort on server").sql(),
    entry(Results, "Tab / ← →", "Server · Operator or direction").sql(),
    entry(Results, "↑ / ↓", "Server · Select rule").sql(),
    entry(Results, "Ctrl+N", "Server · Add another filter").sql(),
    entry(Results, "Ctrl+R", "Server · Remove selected rule").sql(),
    entry(Results, "Ctrl+X", "Server · Clear filters or sorts").sql(),
    entry(Results, "r", "Preview · Reload page").sql(),
    entry(Results, "Alt+↑ / ↓", "Scroll row detail"),
    entry(Results, "Alt+PgUp/PgDn", "Page through row detail"),
    entry(Results, "Alt+Home/End", "Start or end of row detail"),
    entry(Results, "e", "Show demo editing status").demo(),
    entry(Rows, "e", "Edit cell").sql(),
    entry(Rows, "i", "Insert row").sql(),
    entry(Rows, "Del", "Delete row").sql(),
    entry(Rows, "c", "Import CSV rows").sql(),
    entry(Rows, "Tab", "Insert · Next field").sql(),
    entry(Rows, "Shift+Tab", "Insert · Previous field").sql(),
    entry(Rows, "Ctrl+D", "Insert · Use default").sql(),
    entry(Rows, "Ctrl+N", "Toggle SQL NULL").sql(),
    entry(Rows, "Ctrl+U", "Clear value").sql(),
    entry(Rows, "Enter", "Review changes").sql(),
    entry(Rows, "y", "Confirm reviewed change").sql(),
    entry(Files, "Ctrl+P xel", "Open offline XEL event file").button("Open XEL", Action::OpenXel),
    entry(Files, "Ctrl+B", "SQL project · Open or return").button("Project", Action::Project),
    entry(Files, "Tab / ← →", "SQL project · Scripts or diagnostics"),
    entry(Files, "Ctrl+O", "Open SQL file or .sqlproj").button("Open", Action::Open),
    entry(Files, "Ctrl+S", "Save SQL file").button("Save", Action::Save),
    entry(Files, "Ctrl+Shift+S", "Save all changed SQL files").button("Save all", Action::SaveAll),
    entry(Files, "Ctrl+P", "Quick Open or restore workspace"),
    entry(Files, "t / k", "Recovery · Toggle copies / keep off").sql(),
    entry(Files, "Enter / Esc", "Recovery warning · Review / dismiss").sql(),
    entry(Files, "o / b", "Recovery · Open draft / both versions").sql(),
    entry(Files, "Enter", "Recovery · Toggle source path / SQL").sql(),
    entry(Files, "Ctrl+G", "Save SQL as a new file").button("Save as", Action::SaveAs),
    entry(Files, "Ctrl+U", "Clear file path"),
    entry(Files, "F3", "Open SQL library").button("Library", Action::Library),
    entry(Files, "Tab / ← →", "Library · Change section"),
    entry(Files, "Ctrl+N", "Library · Add favorite or save copy"),
    entry(Files, "Ctrl+R", "Library · Remove favorite"),
    entry(Files, "Ctrl+O", "Library · Edit snippet as a file"),
    entry(Files, "Ctrl+K", "Library · Quick Query shortcuts"),
    entry(Files, "M / F2 / F4", "Library · Actions, preview or recent"),
    entry(Files, "F9", "Library · Add diagnostic queries"),
    entry(Files, "/   O   F4", "Quick Queries · Search, open or sort"),
    entry(Files, "F2 / F4", "Shortcut · Scope or always review"),
    entry(Editor, "F2 / F3", "SQLCMD review · Files or variables").sql(),
    entry(
        Editor,
        "F6 / F7 / F8",
        "SQLCMD · Diff, reveal or next batch",
    )
    .sql(),
    entry(General, "Space", "Quick Queries in navigation mode"),
    entry(Files, "Space 1–9", "Run Quick Query in navigation mode").sql(),
    entry(Activity, "↑ ↓", "Scroll activity log").sql(),
    entry(Activity, "PgUp / PgDn", "Scroll one page").sql(),
    entry(Activity, "Home", "Oldest retained event").sql(),
    entry(Activity, "End", "Follow latest events").sql(),
    entry(Activity, "Tab", "Schema Compare · Activity or report").sql(),
    entry(Activity, "F6", "Request cancellation when available").sql(),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Choose(Category),
    Move(isize),
    Scroll(isize),
    SwitchPane,
    Search,
    ClearSearch,
    Example,
    Back,
}

pub struct Panel {
    extra: Vec<Shortcut>,
    bindings: [&'static str; 4],
    pub live: bool,
    pub example: bool,
    pub tips: Vec<crate::palette::Entry>,
    pub category: Category,
    pub query: Option<String>,
    pub list_focus: bool,
    pub top: usize,
    pub page: usize,
}

impl Panel {
    pub fn new(app: &App) -> Self {
        let category = match app.focus {
            Pane::Connections => Connections,
            Pane::Objects if app.databases.is_some() => Databases,
            Pane::Objects => Objects,
            Pane::Editor => Editor,
            Pane::Results => Results,
            Pane::Queries => General,
        };
        Self {
            category,
            extra: app
                .extra_help()
                .into_iter()
                .map(|(key, name)| entry(General, key, name))
                .collect(),
            bindings: app.assigned_keys(),
            live: app.live(),
            example: false,
            tips: crate::palette::tips(app),
            query: None,
            list_focus: false,
            top: 0,
            page: 1,
        }
    }

    pub fn guidance(&self) -> (&'static str, &'static str) {
        match self.category {
            General => (
                "Try 0 twice, then open Layout and press p to pin the sidebar.",
                "getting-started",
            ),
            Connections => ("Select a profile, then Enter to connect.", "connections"),
            Objects => ("Select a table, then v to preview rows.", "objects"),
            Databases => (
                "Check the target before any database change.",
                "database-tools",
            ),
            Editor if self.live => ("F5 can write. Try SELECT 1 on a test database.", "editor"),
            Editor => ("Type SELECT 1, then F5 to simulate.", "editor"),
            Results => ("Press / to filter rows, then Esc to clear.", "results"),
            Rows => ("Review the row and new value before writing.", "results"),
            Files => ("Use Ctrl+P and ~sales to find saved SQL.", "quick-queries"),
            Activity => ("Open a saved XEL file via Ctrl+P and xel.", "performance"),
            Agents => (
                "Open Agents to review access before sharing.",
                "agent-permissions",
            ),
            Troubleshooting => (
                "If blocked, inspect the session before F6.",
                "troubleshooting",
            ),
        }
    }
    pub fn categories(&self) -> impl Iterator<Item = Category> + '_ {
        [
            General,
            Connections,
            Objects,
            Databases,
            Editor,
            Results,
            Rows,
            Files,
            Activity,
            Agents,
            Troubleshooting,
        ]
        .into_iter()
        .filter(|c| self.live || !matches!(c, Databases | Rows | Activity))
    }

    pub fn entries(&self) -> Vec<Shortcut> {
        let search = self.query.as_ref().map(|q| q.trim().to_ascii_lowercase());
        let mut entries: Vec<_> = SHORTCUTS
            .iter()
            .chain(&self.extra)
            .copied()
            .map(|mut s| {
                s.key = match s.key {
                    "F1" => self.bindings[0],
                    "Ctrl+B" => self.bindings[1],
                    "Ctrl+O" if !s.label.contains("snippet") => self.bindings[2],
                    "Ctrl+E" => self.bindings[3],
                    key => key,
                };
                s
            })
            .filter(|s| s.live.is_none_or(|live| live == self.live))
            .filter(|s| match &search {
                None => s.category == self.category,
                Some(q) => {
                    let text = format!("{} {} {}", s.category.label(), s.key, s.label)
                        .to_ascii_lowercase();
                    crate::palette::matches_words(q, &text)
                }
            })
            .collect();
        if let Some(q) = search {
            // A single key such as "m" should not match every word containing it.
            if q.len() == 1 && entries.iter().any(|s| s.key.eq_ignore_ascii_case(&q)) {
                let typed = self.query.as_ref().unwrap().trim();
                if entries.iter().any(|s| s.key == typed) {
                    entries.retain(|s| s.key == typed);
                } else {
                    entries.retain(|s| s.key.eq_ignore_ascii_case(&q));
                }
            } else {
                entries.sort_by_key(|s| !s.key.eq_ignore_ascii_case(&q));
            }
        }
        entries
    }

    pub fn apply(&mut self, command: Command) {
        use Command::*;
        match command {
            Example => {
                self.example = !self.example;
                return;
            }
            Choose(category) => {
                self.category = category;
                self.query = None;
                self.list_focus = false;
            }
            Move(delta) => {
                let current = self.categories().position(|c| c == self.category).unwrap();
                let next = self.categories().nth(current.saturating_add_signed(delta));
                self.category = next.unwrap_or(self.category);
                self.list_focus = false;
            }
            Scroll(delta) => {
                self.top = self.top.saturating_add_signed(delta);
                self.list_focus = true;
                return;
            }
            SwitchPane => {
                self.list_focus = !self.list_focus;
                return;
            }
            ClearSearch => {
                self.query = Some(String::new());
            }
            Search => {
                self.query.get_or_insert_default();
            }
            Back => {
                self.query = None;
                self.list_focus = false;
            }
        }
        self.example = false;
        self.top = 0;
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(q) = &mut self.query {
            q.extend(
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(256usize.saturating_sub(q.chars().count())),
            );
            self.top = 0;
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Action> {
        use Command::*;
        let ctrl = key.modifiers.contains(Mods::CONTROL);
        let searching = self.query.is_some();
        let command = match key.code {
            Esc | Enter if searching => Back,
            Char('u') if ctrl && searching => ClearSearch,
            Enter => Example,
            Esc => return Some(Action::Dismiss),
            Up | Down => {
                let delta = if key.code == Up { -1 } else { 1 };
                if searching || self.list_focus {
                    Scroll(delta)
                } else {
                    Move(delta)
                }
            }
            PageUp => Scroll(-(self.page as isize)),
            PageDown => Scroll(self.page as isize),
            Home => Scroll(isize::MIN),
            End => Scroll(isize::MAX),
            _ if let Some(q) = &mut self.query => {
                match key.code {
                    Backspace => {
                        q.pop();
                    }
                    Char(c) if !ctrl && !c.is_control() && q.chars().count() < 256 => q.push(c),
                    _ => return None,
                }
                self.top = 0;
                return None;
            }
            Tab | BackTab => SwitchPane,
            Left if key.modifiers.is_empty() && self.list_focus => SwitchPane,
            Right if key.modifiers.is_empty() && !self.list_focus => SwitchPane,
            Char('/') => Search,
            Char('q') if key.modifiers.is_empty() => return Some(Action::Quit),
            _ => return None,
        };
        Some(Action::Shortcuts(command))
    }
}
