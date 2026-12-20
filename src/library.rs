//! Browse the selected connection's favorites and the shared local SQL library.
mod input;
pub mod quick;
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
    Reserved,
    Clear,
}

enum Output {
    List(Vec<Entry>, Option<Result<quick::Bindings>>),
    Shortcuts(quick::Bindings, &'static str),
    Saved(String, &'static str),
    Insert(String),
}

pub struct Panel {
    root: PathBuf,
    scope: Option<(String, String)>,
    pub candidate: Option<Favorite>,
    pub section: Section,
    pub search: String,
    pub name: Option<String>,
    pub selected: usize,
    pub slot: Option<usize>,
    pub rejected_key: bool,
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
            .filter(|e| q.is_empty() || e.label.to_lowercase().contains(&q))
            .collect()
    }

    fn field(&mut self) -> Option<&mut String> {
        if self.writing || self.slot.is_some() {
            return None;
        }
        self.message = "";
        if let Some(name) = &mut self.name {
            return Some(name);
        }
        self.selected = 0;
        Some(&mut self.search)
    }

    fn load(&mut self, section: Section) {
        self.section = section;
        self.entries.clear();
        self.selected = 0;
        self.highlight = None;
        self.search.clear();
        self.message = "";
        let root = self.root.clone();
        let scope = self.scope.clone();
        self.job = Some(start(move || {
            let entries = store::list(&root, section, scope)?;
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
        if app.tab().read.is_some() {
            return Err("Wait for the preview to finish.".into());
        }
        let Some(name) = &self.name else {
            self.name = Some(String::new());
            return Ok(());
        };
        let file = store::file_name(name)?;
        let e = &app.tab().editor;
        let sql = if self.section == Snippets {
            e.selected().unwrap_or_else(|| e.text())
        } else {
            e.text()
        };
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
                let path = self.root.join(self.section.folder()).join(&entry.label);
                if self.section == Queries || action == Cmd(Edit) {
                    app.open(path);
                    return Ok(true);
                }
                if app.tab().read.is_some() {
                    return Err("Wait for the preview to finish.".into());
                }
                self.job = Some(start(move || {
                    let doc = files::load(path)?;
                    if doc.original.trim().is_empty() {
                        return Err("The snippet is empty.".into());
                    }
                    Ok(Output::Insert(doc.original))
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
            root,
            scope: source.map(|s| (s.profile.id.clone(), s.profile.database.clone())),
            candidate: source
                .filter(|_| self.databases.is_none())
                .and_then(|s| s.object(self.table).map(|o| Favorite::new(&s.profile, o))),
            section: Queries,
            search: String::new(),
            name: None,
            selected: 0,
            slot: None,
            rejected_key: false,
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
            }
            Ok(Output::Saved(label, msg)) => {
                p.name = None;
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
