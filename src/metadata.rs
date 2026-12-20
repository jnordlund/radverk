//! A read-only Objects branch. Closing the panel drops the result receiver.
use crate::{
    app::{Action, App, Dialog, Pane},
    dialog::input,
    document::{Document, Format},
    workspace::{Job, poll, start},
};
use crossterm::event::KeyEvent;
use radverk::db::{self, Kind, metadata::Section};

pub const WIDTH: u16 = 68;

pub struct Entry {
    search: String,
    pub doc: Document,
}

impl Entry {
    pub fn new(text: String) -> Self {
        Self {
            search: text.to_lowercase(),
            doc: Document::plain(&text, WIDTH, Format::Value),
        }
    }
}

pub struct Panel {
    pub section: Section,
    pub target: Document,
    pub filter: String,
    pub job: Option<Job<Vec<Entry>>>,
    pub error: Option<&'static str>,
    pub entries: Vec<Entry>,
    pub top: usize,
    pub page: usize,
}

impl Panel {
    fn field(&mut self) -> &mut String {
        self.top = 0;
        &mut self.filter
    }

    pub fn paste(&mut self, text: &str) {
        input::paste_text(self.field(), text);
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if let Some(delta) = input::scroll_delta(k.code, self.page) {
            return Some(Action::ScrollMetadata(delta));
        }
        input::text_key(k, scroll, || Some(self.field()))
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            match result {
                Ok(items) => self.entries = items,
                Err(reason) => self.error = Some(reason.message()),
            }
        }
    }

    pub fn matches(&self) -> impl Iterator<Item = &Document> {
        let term = self.filter.to_lowercase();
        self.entries
            .iter()
            .filter(move |e| e.search.contains(&term))
            .map(|e| &e.doc)
    }

    pub fn status(&self) -> Option<&'static str> {
        if self.job.is_some() {
            Some("Reading…")
        } else if self.error.is_some() {
            self.error
        } else if self.entries.is_empty() {
            Some(match self.section {
                Section::Keys => "No visible keys.",
                Section::Indexes => "No visible indexes.",
                Section::Triggers => "No visible triggers.",
            })
        } else if self.matches().next().is_none() {
            Some("No matches. Ctrl+U clears the filter.")
        } else {
            None
        }
    }
}

impl App {
    // One row for the object, one for paging and one for the table/view branches.
    pub fn column_page(&self, row: usize) -> usize {
        let branches = self.sources[self.target]
            .object(row)
            .is_some_and(|o| Section::Indexes.supports(o.kind));
        self.panels[1]
            .height
            .saturating_sub(4 + u16::from(branches))
            .max(1) as usize
    }

    pub fn inspect_metadata(&mut self, section: Section, row: usize) {
        if self.databases.is_some() {
            return;
        }
        let Some(source) = self.sources.get(self.target) else {
            return;
        };
        let Some(object) = source
            .object(row)
            .filter(|o| section.supports(o.kind))
            .cloned()
        else {
            self.notice = if section == Section::Keys {
                "Select a table to inspect keys"
            } else {
                "Select a table or view"
            }
            .into();
            return;
        };
        let profile = source.profile.clone();
        let login = source.login;
        let kind = if object.kind == Kind::View {
            "View"
        } else {
            "Table"
        };
        let label = format!(
            "{} · {} / {} · {kind} {}",
            profile.environment,
            profile.name,
            profile.database,
            object.label()
        );
        let job = start(move || {
            let entries = db::read_using(&profile, login, async |client| {
                section.read(client, &object).await
            })?;
            Ok(entries.into_iter().map(Entry::new).collect())
        });
        self.focus(Pane::Objects);
        self.table = row;
        self.last_click = None;
        self.dialog = Some(Dialog::Metadata(Box::new(Panel {
            section,
            target: Document::plain(&label, WIDTH, Format::Heading),
            filter: String::new(),
            job: Some(job),
            error: None,
            entries: vec![],
            top: 0,
            page: 0,
        })));
    }
}
