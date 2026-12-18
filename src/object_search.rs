use crate::{
    app::{
        Action::{self, *},
        App, Dialog,
    },
    workspace::{Catalog, Job, Source, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::db::Kind;
use std::sync::Arc;

pub const PAGE: usize = 10;
const KINDS: [Option<Kind>; 5] = [
    None,
    Some(Kind::Table),
    Some(Kind::View),
    Some(Kind::Procedure),
    Some(Kind::Function),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub object: usize,
    pub column: Option<usize>,
}

#[derive(Default, Clone)]
pub struct Filter {
    pub name: String,
    pub schema: String,
    pub kind: Option<Kind>,
}

impl Filter {
    fn search(&self, catalog: &Catalog) -> Vec<Hit> {
        let name = self.name.trim().to_lowercase();
        let schema = self.schema.trim().to_lowercase();
        // Keep catalog order within each rank, without sorting or copying metadata.
        let [mut hits, mut columns, mut partial, mut fields]: [Vec<Hit>; 4] = Default::default();
        for (index, obj) in catalog.objects.iter().enumerate() {
            if self.kind.is_some_and(|kind| kind != obj.kind)
                || (!schema.is_empty() && obj.schema.to_lowercase() != schema)
            {
                continue;
            }
            let object = Hit {
                object: index,
                column: None,
            };
            if name.is_empty() {
                hits.push(object);
                continue;
            }
            let label = obj.label().to_lowercase();
            if obj.name.to_lowercase() == name || label == name {
                hits.push(object);
            } else if label.contains(&name) {
                partial.push(object);
            }
            for (j, (field, _)) in obj.columns.iter().enumerate() {
                let field = field.to_lowercase();
                if field.contains(&name) {
                    let rank = if field == name {
                        &mut columns
                    } else {
                        &mut fields
                    };
                    rank.push(Hit {
                        column: Some(j),
                        ..object
                    });
                }
            }
        }
        hits.extend(columns);
        hits.extend(partial);
        hits.extend(fields);
        hits
    }
}

pub struct Panel {
    pub catalog: Catalog,
    pub database: String,
    target: usize,
    pub filter: Filter,
    pub schema_focus: bool,
    pub selected: usize,
    pub hits: Vec<Hit>,
    pub message: Option<&'static str>,
    pub job: Option<Job<Vec<Hit>>>,
    dirty: bool,
    confirm: bool,
    loading: bool,
}

impl Panel {
    pub fn new(app: &App) -> Self {
        let source = &app.sources[app.target];
        let mut p = Self {
            catalog: source.catalog.clone(),
            database: source.profile.database.clone(),
            target: app.target,
            filter: Filter::default(),
            schema_focus: false,
            selected: 0,
            hits: vec![],
            message: None,
            job: None,
            dirty: false,
            confirm: false,
            loading: source.job.is_some(),
        };
        p.update();
        p
    }

    fn update(&mut self) {
        self.selected = 0;
        self.hits.clear();
        self.confirm = false;
        if self.loading {
            self.message = Some("Loading catalog…");
            return;
        }
        // Coalesce edits into one pending search behind the current worker.
        if self.job.is_some() {
            self.dirty = true;
            return;
        }
        self.search();
    }

    fn search(&mut self) {
        self.message = None;
        let mut budget = 4096usize;
        let large = self.catalog.objects.iter().any(|obj| {
            budget = budget.saturating_sub(1 + obj.columns.len());
            budget == 0
        });
        if large {
            let (catalog, filter) = (self.catalog.clone(), self.filter.clone());
            self.job = Some(start(move || Ok(filter.search(&catalog))));
        } else {
            self.hits = self.filter.search(&self.catalog);
        }
    }

    fn same_source(&self, source: &Source, target: usize) -> bool {
        !source.retired && target == self.target && source.profile.database == self.database
    }

    fn field(&mut self) -> &mut String {
        if self.schema_focus {
            &mut self.filter.schema
        } else {
            &mut self.filter.name
        }
    }

    pub fn paste(&mut self, text: &str) {
        let field = self.field();
        let remaining = 512usize.saturating_sub(field.chars().count());
        field.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        self.update();
    }

    pub fn visible(&self) -> &[Hit] {
        let first = self.selected.saturating_sub(PAGE - 1);
        &self.hits[first..(first + PAGE).min(self.hits.len())]
    }

    pub fn step(&mut self, delta: isize) {
        self.confirm = false;
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.hits.len().saturating_sub(1));
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        match k.code {
            Esc => return Some(Dismiss),
            Enter if k.kind == KeyEventKind::Press => return Some(Confirm),
            Up => self.step(-1),
            Down => self.step(1),
            PageDown => self.step(PAGE as isize),
            PageUp => self.step(-(PAGE as isize)),
            Home => self.step(isize::MIN),
            End => self.step(isize::MAX),
            Tab | BackTab => return Some(SearchSchema(!self.schema_focus)),
            Left | Right => return Some(SearchType(if k.code == Left { -1 } else { 1 })),
            Backspace => {
                self.field().pop();
                self.update();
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
    pub fn poll_object_search(&mut self) {
        let Some(Dialog::Objects(p)) = &mut self.dialog else {
            return;
        };
        let source = &self.sources[self.target];
        if !p.same_source(source, self.target) || self.databases.is_some() {
            self.dialog = None;
            self.notice = "Database changed. Reopen search.".into();
            return;
        }
        if p.loading && source.job.is_none() {
            p.loading = false;
            p.catalog = source.catalog.clone();
            p.update();
        } else if !Arc::ptr_eq(&source.catalog, &p.catalog) {
            self.dialog = None;
            self.notice = "Catalog changed. Reopen search.".into();
            return;
        }
        if let Some(result) = poll(&mut p.job) {
            if std::mem::take(&mut p.dirty) {
                p.search();
            } else {
                match result {
                    Ok(hits) => p.hits = hits,
                    Err(msg) => p.message = Some(msg),
                }
                if p.confirm {
                    self.object_search_action(Confirm);
                }
            }
        }
    }

    pub fn object_search_action(&mut self, action: Action) {
        let Some(Dialog::Objects(p)) = &mut self.dialog else {
            return;
        };
        let hit = match action {
            Dismiss => {
                self.dialog = None;
                return;
            }
            SearchSchema(schema) => {
                p.schema_focus = schema;
                return;
            }
            SearchType(delta) => {
                let i = KINDS
                    .iter()
                    .position(|&kind| kind == p.filter.kind)
                    .unwrap();
                p.filter.kind =
                    KINDS[(i as isize + delta).rem_euclid(KINDS.len() as isize) as usize];
                p.update();
                return;
            }
            Clear => {
                p.filter = Filter::default();
                p.schema_focus = false;
                p.update();
                return;
            }
            Confirm if p.job.is_some() => {
                p.confirm = true;
                return;
            }
            Confirm => p.hits.get(p.selected).copied(),
            PickObject(hit) if p.visible().contains(&hit) => Some(hit),
            _ => None,
        };
        let Some(hit) = hit else { return };
        let source = &mut self.sources[self.target];
        if !p.same_source(source, self.target)
            || self.databases.is_some()
            || !Arc::ptr_eq(&source.catalog, &p.catalog)
        {
            self.dialog = None;
            self.notice = "Catalog changed. Reopen search.".into();
            return;
        }
        let Some(row) = source.reveal(hit.object) else {
            return;
        };
        let count = p.catalog.objects[hit.object].columns.len();
        source.found_column = hit.column.map(|j| (hit.object, j));
        self.dialog = None;
        self.last_click = None;
        self.table = row;
        self.expanded = hit.column.map(|_| row);
        let size = self.column_page(row);
        self.column_offset = hit
            .column
            .filter(|_| count > size + 1)
            .map_or(0, |j| j / size * size);
    }
}
