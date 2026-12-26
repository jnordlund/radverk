//! Browse the selected connection's favorites and the shared local SQL library.
mod actions;
mod input;
pub use actions::{MENU, Op};
pub mod quick;

pub(crate) fn query_names(root: &std::path::Path) -> radverk::storage::Result<Vec<String>> {
    Ok(store::list(root, Section::Queries, None)?
        .into_iter()
        .map(|e| e.label)
        .collect())
}
mod store;

use crate::{
    app::{Action, App, Dialog, Pane},
    files,
    workspace::{Job, poll, start},
};
use radverk::storage::Result;
use std::path::PathBuf;
use store::{Entry, Favorite};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Favorites,
    Queries,
    Snippets,
}
use Section::*;

impl Section {
    pub const ALL: [Self; 3] = [Favorites, Queries, Snippets];
    pub fn label(self) -> &'static str {
        match self {
            Favorites => "Favorites",
            Queries => "Queries",
            Snippets => "Snippets",
        }
    }
    fn folder(self) -> &'static str {
        match self {
            Queries => "queries",
            Snippets => "snippets",
            Favorites => unreachable!(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Section(Section),
    Move(isize),
    Pick(usize),
    Save,
    Remove,
    Edit,
    Shortcuts,
    Slot(usize),
    More,
    Context(usize),
    Choose(usize),
    DeleteConfirmed,
    Preview,
    Install,
    Recent,
    QuickSearch,
    Reserved,
    Always,
    Local,
    Clear,
}

enum Output {
    List(Vec<Entry>, Option<Result<quick::Bindings>>),
    Shortcuts(quick::Bindings, &'static str),
    Saved(String, &'static str),
    Insert(String),
}

pub struct Panel {
    pub preview: bool,
    pub menu: Option<usize>,
    pub edit: Option<String>,
    pub destination: usize,
    pub delete_shown: bool,
    pub recent: bool,
    root: PathBuf,
    scope: Option<(String, String)>,
    pub candidate: Option<Favorite>,
    pub section: Section,
    pub search: String,
    pub name: Option<String>,
    pub history_sql: Option<String>,
    pub selected: usize,
    pub slot: Option<usize>,
    pub rejected_key: bool,
    pub local: bool,
    pub always: bool,
    manage: bool,
    entries: Vec<Entry>,
    highlight: Option<String>,
    job: Option<Job<Output>>,
    writing: bool,
    pub message: &'static str,
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn matches(&self) -> Vec<&Entry> {
        let q = self.search.to_lowercase();
        self.entries
            .iter()
            .filter(|e| {
                q.is_empty() || e.label.to_lowercase().contains(&q) || e.search.contains(&q)
            })
            .collect()
    }

    fn field(&mut self) -> Option<&mut String> {
        if self.writing || self.slot.is_some() {
            return None;
        }
        self.message = "";
        if self.menu.is_some() {
            if self.operation() == Some(Op::Delete) {
                return None;
            }
            return self.edit.as_mut();
        }
        if let Some(name) = &mut self.name {
            return Some(name);
        }
        self.selected = 0;
        Some(&mut self.search)
    }

    fn load(&mut self, section: Section) {
        self.section = section;
        self.recent = false;
        self.entries.clear();
        self.selected = 0;
        self.highlight = None;
        self.search.clear();
        self.message = "";
        let root = self.root.clone();
        let scope = self.scope.clone();
        self.job = Some(start(move || {
            let entries = store::browse(&root, section, scope)?;
            Ok(Output::List(
                entries,
                (section == Queries).then(|| quick::Bindings::load(&root)),
            ))
        }));
    }

    fn favorite(&mut self, f: Favorite, add: bool) {
        let root = self.root.clone();
        self.writing = true;
        self.job = Some(start(move || {
            let label = if add { f.label() } else { String::new() };
            store::update(&root, f, add)?;
            Ok(Output::Saved(
                label,
                if add {
                    "Favorite added."
                } else {
                    "Favorite removed."
                },
            ))
        }));
    }

    fn create(&mut self, app: &App) -> Result<()> {
        if self.section == Favorites {
            self.favorite(
                self.candidate
                    .clone()
                    .ok_or("Select an object in Objects first.")?,
                true,
            );
            return Ok(());
        }
        if self.history_sql.is_none() && app.tab().read.is_some() {
            return Err("Wait for the preview to finish.".into());
        }
        let Some(name) = &self.name else {
            self.name = Some(String::new());
            return Ok(());
        };
        let file = store::file_name(name)?;
        let sql = self
            .history_sql
            .clone()
            .unwrap_or_else(|| app.tab().editor.sql_input());
        if sql.trim().is_empty() {
            return Err("Enter SQL in the editor first.".into());
        }
        let dir = self.root.join(self.section.folder());
        self.writing = true;
        self.job = Some(start(move || {
            store::save(&dir, &file, sql)?;
            Ok(Output::Saved(file, "Copy saved. Current tab unchanged."))
        }));
        Ok(())
    }

    // Return true to close the panel.
    fn handle(&mut self, app: &mut App, action: Action) -> Result<bool> {
        use Action::{Confirm, Dismiss, LibraryCommand as Cmd};
        use Command::*;
        if self.writing {
            return Ok(false);
        }
        self.message = "";
        if self.menu.is_some() {
            return self.more(app, action);
        }
        if self.slot.is_some()
            || (self.section == Queries
                && self.name.is_none()
                && !self.busy()
                && action == Cmd(Shortcuts))
        {
            self.shortcuts(app, action)?;
            return Ok(false);
        }
        if action == Dismiss {
            self.history_sql = None;
            return Ok(self.name.take().is_none());
        }
        if action == Cmd(Clear) {
            if let Some(f) = self.field() {
                f.clear();
            }
            return Ok(false);
        }
        if self.name.is_some() {
            if action == Confirm {
                self.create(app)?;
            }
            return Ok(false);
        }
        if let Cmd(Section(section)) = action {
            self.load(section);
            return Ok(false);
        }
        if self.busy() || (action == Cmd(Edit) && self.section != Snippets) {
            return Ok(false);
        }
        match action {
            Cmd(Move(delta)) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(delta)
                    .min(self.matches().len().saturating_sub(1));
            }
            Cmd(Save) => self.create(app)?,
            Cmd(Preview) => self.preview ^= true,
            Cmd(Install) if self.section == Queries => {
                let dir = self.root.join("queries");
                self.writing = true;
                self.job = Some(start(move || {
                    store::diagnostics(&dir)?;
                    Ok(Output::Saved(
                        "Diagnostics/Blocking.sql".into(),
                        "Diagnostics added. No SQL executed.",
                    ))
                }))
            }
            Cmd(Recent) if self.section != Favorites => {
                self.recent ^= true;
                self.selected = 0;
                if self.recent {
                    self.entries.sort_by_key(|e| {
                        std::cmp::Reverse(
                            app.recent_files
                                .get(&(self.section.folder(), e.label.clone()))
                                .copied(),
                        )
                    })
                } else {
                    self.entries
                        .sort_by_cached_key(|e| (!e.details.star, e.label.to_lowercase()))
                }
            }
            Cmd(More | Context(_)) if self.section != Favorites => {
                if let Cmd(Context(i)) = action {
                    self.selected = i
                }
                if self.selected_entry().is_some() {
                    self.menu = Some(0)
                }
            }
            Cmd(Remove) if self.section == Favorites => {
                let f = self
                    .matches()
                    .get(self.selected)
                    .and_then(|e| e.object.clone())
                    .ok_or("Select a favorite first.")?;
                self.favorite(f, false);
            }
            Confirm | Cmd(Pick(_)) | Cmd(Edit) => {
                if let Cmd(Pick(i)) = action {
                    self.selected = i;
                }
                let entries = self.matches();
                let entry = entries.get(self.selected).ok_or("No matching entries.")?;
                if let Some(f) = &entry.object {
                    let source = &mut app.sources[app.target];
                    app.table = source
                        .catalog
                        .objects
                        .iter()
                        .position(|o| f.matches(o))
                        .and_then(|i| source.reveal(i))
                        .ok_or("Object unavailable. Refresh Objects or remove this favorite.")?;
                    app.databases = None;
                    app.column_offset = 0;
                    app.expanded = Some(app.table);
                    app.focus(Pane::Objects);
                    app.last_click = None;
                    return Ok(true);
                }
                app.recent_files.insert(
                    (self.section.folder(), entry.label.clone()),
                    std::time::Instant::now(),
                );
                let path = self.root.join(self.section.folder()).join(&entry.label);
                if self.section == Queries || action == Cmd(Edit) {
                    app.open(path);
                    return Ok(true);
                }
                if app.tab().read.is_some() {
                    return Err("Wait for the preview to finish.".into());
                }
                let preview = entry.sql.clone();
                self.job = Some(start(move || {
                    let doc = files::load(path)?;
                    if preview.as_ref() != Some(&doc.original) {
                        return Err("Snippet changed or unavailable. Reopen F3.".into());
                    }
                    if doc.sql().trim().is_empty() {
                        return Err("The snippet is empty.".into());
                    }
                    Ok(Output::Insert(doc.sql().to_owned()))
                }));
            }
            _ => {}
        }
        Ok(false)
    }
}

impl App {
    pub fn open_library(&mut self, favorites: bool) {
        if self.opening.is_some() {
            self.notice = "Wait for the file to open.".into();
            return;
        }
        let root = match &self.library_root {
            Ok(root) => root.clone(),
            Err(e) => {
                self.notice = (*e).into();
                return;
            }
        };
        let source = self.sources.get(self.target);
        let mut panel = Box::new(Panel {
            preview: true,
            menu: None,
            edit: None,
            destination: 0,
            delete_shown: false,
            recent: false,
            root,
            scope: source.map(|s| (s.profile.id.clone(), s.profile.database.clone())),
            candidate: source
                .filter(|_| self.databases.is_none())
                .and_then(|s| s.object(self.table).map(|o| Favorite::new(&s.profile, o))),
            section: Queries,
            search: String::new(),
            name: None,
            history_sql: None,
            selected: 0,
            slot: None,
            rejected_key: false,
            local: false,
            always: false,
            manage: false,
            entries: vec![],
            highlight: None,
            job: None,
            writing: false,
            message: "",
        });
        panel.load(if favorites && self.live() {
            Favorites
        } else {
            Queries
        });
        self.dialog = Some(Dialog::Library(panel));
    }

    pub fn sidebar_library(&mut self, favorite: bool) {
        self.open_library(favorite);
        if let Some(Dialog::Library(p)) = &mut self.dialog {
            if favorite {
                if let Some(candidate) = p.candidate.clone() {
                    p.favorite(candidate, true);
                }
            } else {
                p.name = Some(String::new());
            }
        }
    }

    pub fn library_action(&mut self, action: Action) {
        let Some(Dialog::Library(mut p)) = self.dialog.take() else {
            unreachable!()
        };
        match p.handle(self, action) {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => p.message = e.message(),
        }
        self.dialog = Some(Dialog::Library(p));
    }

    pub fn poll_library(&mut self) {
        let Some(Dialog::Library(p)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut p.job) else {
            return;
        };
        p.writing = false;
        match result {
            Err(error) => p.message = error.message(),
            Ok(Output::Shortcuts(bindings, message)) => {
                self.quick = Ok(bindings);
                p.slot = None;
                p.message = message;
            }
            Ok(Output::List(entries, bindings)) => {
                if let Some(bindings) = bindings {
                    self.quick = bindings;
                    if let Err(msg) = self.quick {
                        p.message = msg.message();
                    }
                }
                if let Some(label) = p.highlight.take()
                    && p.search.is_empty()
                {
                    p.selected = entries.iter().position(|e| e.label == label).unwrap_or(0);
                }
                p.entries = entries;
                if std::mem::take(&mut p.manage) {
                    self.library_action(Action::LibraryCommand(Command::Shortcuts))
                }
            }
            Ok(Output::Saved(label, msg)) => {
                p.name = None;
                p.history_sql = None;
                p.load(p.section);
                p.highlight = Some(label);
                p.message = msg;
            }
            Ok(Output::Insert(sql)) => {
                self.dialog = None;
                self.active().editor.insert(&sql);
                self.act(Action::Editor);
                self.notice = "Snippet inserted · Not executed".into();
            }
        }
    }
}

pub(crate) fn snippets(root: &std::path::Path, prefix: &str) -> Result<Vec<(String, String)>> {
    use std::io::Read;
    let mut list = vec![];
    for e in store::list(root, Snippets, None)?
        .into_iter()
        .filter(|e| e.label.to_lowercase().starts_with(prefix))
        .take(32)
    {
        let path = root.join(Snippets.folder()).join(&e.label);
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        let Ok(file) = options.open(path) else {
            continue;
        };
        if !file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 32768)
        {
            continue;
        }
        let mut sql = String::new();
        if file.take(32769).read_to_string(&mut sql).is_ok() && sql.len() <= 32768 {
            files::strip_bom(&mut sql);
            if !sql.trim().is_empty() {
                list.push((e.label, sql));
            }
        }
    }
    Ok(list)
}
