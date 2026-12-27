//! Search immutable snapshots and local filenames. Selecting a match only navigates.
use super::*;
use crate::{
    demo,
    workspace::{Catalog, Job, poll, start},
};
use radverk::db::schema::Hit;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Tab(usize),
    Source(usize),
    Database(usize),
    Object(usize, Hit),
    Saved,
}

impl Entry {
    fn link(category: Category, label: String, location: Location) -> Self {
        Self {
            category,
            key: "",
            label: label.into(),
            action: Locate(location),
        }
    }
}

// Keep a broad query bounded even with several very large catalogs loaded.
const LIMIT: usize = 512;
struct Snapshot {
    links: Vec<Entry>,
    catalogs: Vec<(usize, String, Option<Catalog>)>,
    root: Option<PathBuf>,
}

impl Snapshot {
    fn new(app: &App) -> Self {
        let mut links: Vec<_> = app
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let name = app.tab_label(i);
                let file = if t.alias.is_some() && t.file.is_some() {
                    format!(" · {}", t.name)
                } else {
                    String::new()
                };
                Entry::link(
                    General,
                    format!("{name}{file} · {}", app.tab_target(i)),
                    Location::Tab(i),
                )
            })
            .collect();
        let mut catalogs = vec![];
        for (i, s) in app.sources.iter().enumerate().filter(|(_, s)| !s.retired) {
            let p = &s.profile;
            let source = format!(
                "{} · {} / {} · {}",
                p.environment,
                p.name,
                p.database,
                p.endpoint()
            );
            links.push(Entry::link(
                Connections,
                source.clone(),
                Location::Source(i),
            ));
            catalogs.push((i, source, Some(s.catalog.clone())));
        }
        if !app.live() {
            for (i, (env, name)) in demo::TARGETS.into_iter().enumerate() {
                links.push(Entry::link(
                    Connections,
                    format!("{env} · {name} / Demo"),
                    Location::Source(i),
                ));
            }
            catalogs.push((app.target, "Demo".into(), None));
        }
        if let Some(dbs) = &app.databases {
            for (i, db) in dbs.entries.iter().enumerate() {
                links.push(Entry::link(
                    Databases,
                    db.name.clone(),
                    Location::Database(i),
                ));
            }
        }
        catalogs.sort_by_key(|(i, ..)| *i != app.target);
        Self {
            links,
            catalogs,
            root: app.library_root.as_ref().ok().cloned(),
        }
    }

    fn find(&self, prefix: Option<char>, query: &str) -> Vec<Entry> {
        let include = |key| prefix.is_none_or(|p| p == key);
        let matches = |label: &str| {
            let label = label.to_lowercase();
            query.split_whitespace().all(|w| label.contains(w))
        };
        let mut results = vec![];
        for e in &self.links {
            if include(if e.category == General { ':' } else { '!' }) && matches(&e.label) {
                results.push(e.clone());
                if results.len() > LIMIT {
                    return results;
                }
            }
        }
        if include('~')
            && let Some(root) = &self.root
            && let Ok(files) = crate::library::query_names(root)
        {
            for file in files.into_iter().filter(|s| matches(s)) {
                results.push(Entry::link(Files, file, Location::Saved));
                if results.len() > LIMIT {
                    return results;
                }
            }
        }
        if include('@') || include('#') {
            for (source, name, catalog) in &self.catalogs {
                let catalog = catalog
                    .as_deref()
                    .unwrap_or_else(|| demo::completion_catalog());
                for (object, obj) in catalog.objects.iter().enumerate() {
                    let label = obj.label();
                    let mut add = |text: String, column| {
                        results.push(Entry::link(
                            Objects,
                            format!("{text} · {name}"),
                            Location::Object(*source, Hit { object, column }),
                        ));
                        results.len() > LIMIT
                    };
                    if include('@') && matches(&label) && add(label.clone(), None) {
                        return results;
                    }
                    if include('#') {
                        for (j, (column, _)) in obj.columns.iter().enumerate() {
                            if matches(column) && add(format!("{column} · {label}"), Some(j)) {
                                return results;
                            }
                        }
                    }
                }
            }
        }
        results
    }
}

pub(super) struct Search {
    snapshot: Arc<Snapshot>,
    pub job: Option<Job<Vec<Entry>>>,
    requested: Option<(Option<char>, String)>,
    pub generation: u64,
}

impl Search {
    pub fn new(app: &App) -> Self {
        Self {
            snapshot: Arc::new(Snapshot::new(app)),
            job: None,
            requested: None,
            generation: 0,
        }
    }

    pub fn reset(previous: &Self) -> Self {
        Self {
            snapshot: previous.snapshot.clone(),
            job: None,
            requested: None,
            generation: previous.generation + 1,
        }
    }

    pub fn valid(&self, app: &App, entry: &Entry) -> bool {
        match entry.action {
            Locate(Location::Object(i, _)) => {
                self.snapshot.catalogs.iter().any(|(index, _, catalog)| {
                    *index == i
                        && match catalog {
                            Some(c) => app
                                .sources
                                .get(i)
                                .is_some_and(|s| !s.retired && Arc::ptr_eq(c, &s.catalog)),
                            None => !app.live(),
                        }
                })
            }
            Locate(Location::Saved) => {
                app.library_root.as_ref().ok() == self.snapshot.root.as_ref()
            }
            _ => Snapshot::new(app).links.contains(entry),
        }
    }

    fn launch(&mut self) {
        if let Some((prefix, query)) = self.requested.take() {
            let snapshot = self.snapshot.clone();
            self.job = Some(start(move || Ok(snapshot.find(prefix, &query))));
        }
    }

    pub fn update(&mut self, prefix: Option<char>, query: &str) {
        self.generation += 1;
        self.requested = Some((prefix, query.to_owned()));
        if self.job.is_none() {
            self.launch();
        }
    }
}

impl Panel {
    pub fn truncated(&self) -> bool {
        self.entries.len() > self.commands + LIMIT
    }
    pub fn searching(&self) -> bool {
        self.search.job.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.search.job) {
            if self.search.requested.is_some() {
                self.search.launch();
            } else if let Ok(entries) = result {
                self.matches
                    .extend(self.entries.len()..self.entries.len() + entries.len());
                self.entries.extend(entries);
                self.search.generation += 1;
            }
        }
    }
}

impl App {
    pub(super) fn locate(&mut self, location: Location, label: &str) {
        match location {
            Location::Tab(i) => self.act(Switch(i)),
            Location::Source(i) => {
                self.select_target(i);
                self.focus(Pane::Connections);
            }
            Location::Database(i) => {
                self.table = i;
                self.focus(Pane::Objects);
            }
            Location::Object(i, hit) => {
                self.select_target(i);
                self.focus(Pane::Objects);
                if self.live() {
                    // A hidden Objects panel still has zero height until the next draw.
                    if self.viewport.width >= 80 && self.viewport.height >= 21 {
                        self.arrange(self.viewport);
                    }
                    self.reveal_hit(hit);
                } else {
                    self.table = hit.object;
                    self.expanded = hit.column.map(|_| hit.object);
                    self.column_offset = hit.column.unwrap_or(0);
                }
            }
            Location::Saved => {
                self.open_library(false);
                if let Some(Dialog::Library(p)) = &mut self.dialog {
                    p.search = label.into();
                }
            }
        }
    }
}
