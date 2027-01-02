//! Follow a foreign key from the selected preview row, in either direction.
use crate::{
    app::{Action, App, Dialog, Pane, Status, Tab},
    browse::Purpose,
    workspace::Catalog,
};
use radverk::{
    db::{
        Kind,
        browse::{Filter, JoinStep, Page, related_join},
        schema::Relation,
    },
    storage::Result,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Sample(bool),
    Join,
    JoinPath,
    CopySql,
    Ancestor(usize),
    Path(isize),
    SearchLinks,
    Direction,
    SelectRelation(isize),
    FollowRelation(usize),
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::RelationCommand(command)
    }
}

pub struct Panel {
    pub lines: Vec<String>,
    pub ancestor: usize,
    job: Option<crate::workspace::Job<Vec<String>>>,
    cancel: Option<tokio_util::sync::DropGuard>,
    origin: uuid::Uuid,
    profile: Box<radverk::storage::Profile>,
    row: Arc<crate::grid::Row>,
    catalog: Catalog,
    links: Vec<Link>,
    visible: Vec<usize>,
    pub search: String,
    pub searching: bool,
    pub direction: usize,
    pub selected: usize,
    pub error: &'static str,
}

// Retain the exact direction and FK, even for self-links or parallel keys.
// A schema reload invalidates the indices without keeping old catalogs alive.
pub struct Step {
    catalog: std::sync::Weak<radverk::db::schema::Catalog>,
    link: Link,
}

#[derive(Clone, Copy)]
struct Link {
    relation: usize,
    incoming: bool,
}

impl Link {
    fn target(&self, rel: &Relation) -> usize {
        if self.incoming {
            rel.parent
        } else {
            rel.referenced
        }
    }

    fn pairs(self, rel: &Relation) -> impl Iterator<Item = (&str, &str)> {
        rel.columns.iter().map(move |(child, parent)| {
            if self.incoming {
                (parent.as_str(), child.as_str())
            } else {
                (child.as_str(), parent.as_str())
            }
        })
    }
}

const REFRESH: &str = "Schema changed. Refresh Objects and reopen the table.";

pub fn available(tab: &Tab, catalog: &Catalog) -> bool {
    source_index(tab, catalog).is_ok_and(|source| {
        catalog.relations.iter().any(|rel| {
            (rel.parent == source || rel.referenced == source) && !rel.columns.is_empty()
        })
    })
}

fn source_index(tab: &Tab, catalog: &Catalog) -> Result<usize> {
    let obj = tab
        .cell
        .object
        .as_ref()
        .filter(|obj| obj.kind == Kind::Table)
        .ok_or("Open a table from Objects to follow relations.")?;
    if !tab.preview
        || tab.status != Status::TablePreview
        || tab.read.is_some()
        || tab.cell.pending.is_some()
        || tab.query.lost
        || tab.grid.messages
        || tab.grid.partial
        || matches!(tab.cell.last_update, Some(Err(_)))
    {
        return Err("Select a loaded table preview or reload with r.".into());
    }
    let g = &tab.grid;
    if g.anchor.is_some() || g.visible.get(g.row).is_none() {
        return Err("Select one row to follow its relations.".into());
    }
    catalog
        .objects
        .iter()
        .position(|o| {
            o.kind == Kind::Table
                && o.schema == obj.schema
                && o.name == obj.name
                && o.columns == obj.columns
        })
        .ok_or(REFRESH.into())
}

impl Panel {
    fn new(tab: &Tab, source: &crate::workspace::Source) -> Result<Self> {
        let catalog = source.catalog.clone();
        let profile = Box::new(source.profile.clone());
        let source = source_index(tab, &catalog)?;
        let g = &tab.grid;
        let mut links = vec![];
        for (relation, rel) in catalog.relations.iter().enumerate() {
            // A self-reference has two distinct traversal directions.
            for incoming in [false, true] {
                let from = if incoming { rel.referenced } else { rel.parent };
                if source == from && !rel.columns.is_empty() {
                    links.push(Link { relation, incoming });
                }
            }
        }
        if links.is_empty() {
            return Err("No visible active foreign keys for this table.".into());
        }
        links.sort_by_key(|l| {
            let rel = &catalog.relations[l.relation];
            (
                !l.pairs(rel).any(|(from, _)| from == g.cols[g.col].name),
                l.incoming,
            )
        });
        Ok(Self {
            catalog,
            lines: vec![],
            ancestor: 0,
            job: None,
            cancel: None,
            origin: tab.id,
            profile,
            row: g.rows[g.visible[g.row]].clone(),
            visible: (0..links.len()).collect(),
            search: String::new(),
            searching: false,
            direction: 0,
            links,
            selected: 0,
            error: "",
        })
    }

    pub fn len(&self) -> usize {
        self.visible.len()
    }

    pub fn label(&self, i: usize) -> String {
        self.describe(self.visible[i])
    }
    fn clear(&mut self) {
        self.job = None;
        self.cancel = None;
        self.lines.clear();
        self.error = "";
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn filter(&mut self) {
        self.clear();
        let q = self.search.to_lowercase();
        self.visible = (0..self.links.len())
            .filter(|&i| {
                (self.direction == 0 || (self.direction == 2) == self.links[i].incoming)
                    && self.describe(i).to_lowercase().contains(&q)
            })
            .collect();
        self.selected = 0;
        self.error = if self.visible.is_empty() {
            "No matching relationships."
        } else {
            ""
        };
    }
    fn describe(&self, i: usize) -> String {
        let link = &self.links[i];
        let rel = &self.catalog.relations[link.relation];
        let target = &self.catalog.objects[link.target(rel)];
        let direction = if link.incoming { "Children" } else { "Parent" };
        let mapping = link
            .pairs(rel)
            .map(|(a, b)| format!("{a} → {b}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{direction:<8}  {}  ·  {mapping}", target.label())
    }

    fn validate(&self, origin: &Tab, source: &crate::workspace::Source) -> Result<()> {
        source_index(origin, &self.catalog)?;
        let g = &origin.grid;
        if origin.id != self.origin
            || source.retired
            || source.profile != *self.profile
            || !Arc::ptr_eq(&self.row, &g.rows[g.visible[g.row]])
            || !Arc::ptr_eq(&self.catalog, &source.catalog)
        {
            return Err(REFRESH.into());
        }
        Ok(())
    }

    fn resolve(&self, app: &App) -> Result<(&radverk::db::Object, Page)> {
        let origin = app.tab();
        self.validate(origin, &app.sources[origin.target])?;
        let link = &self.links[*self
            .visible
            .get(self.selected)
            .ok_or("No matching relationships.")?];
        let rel = &self.catalog.relations[link.relation];
        if rel.protected {
            return Err("Cannot follow a masked or encrypted key.".into());
        }
        let obj = &self.catalog.objects[link.target(rel)];
        let g = &origin.grid;
        let row = &g.rows[g.visible[g.row]];
        let mut page = Page::default();
        for (from, to) in link.pairs(rel) {
            let index = g.cols.iter().position(|c| c.name == from).ok_or(REFRESH)?;
            let value = &row[index];
            let filter = Filter::related(to, &g.cols[index].kind, value)?;
            page.filters.push(filter);
        }
        Ok((obj, page))
    }

    fn open(&self, app: &mut App) -> Result<()> {
        let (obj, page) = self.resolve(app)?;
        let origin = app.tab();
        let source = &app.sources[origin.target];
        let sql = page.display_sql(obj)?;
        let mut tab = app.blank(origin.target, &obj.label(), &sql);
        tab.origin = Some(origin.id);
        tab.relation = Some(Step {
            catalog: Arc::downgrade(&self.catalog),
            link: self.links[self.visible[self.selected]],
        });
        tab.preview = true;
        tab.cell.object = Some(obj.clone());
        // Keep the exact scope for retry even if the first read fails.
        tab.cell.page = page.clone();
        tab.last_sql = sql;
        tab.read_page(source, page, Purpose::Reload);
        app.tabs.push(tab);
        app.current = app.tabs.len() - 1;
        app.tab_cursor = app.current;
        app.focus(Pane::Results);
        Ok(())
    }
}

impl App {
    pub fn relation_chain(&self) -> Vec<usize> {
        let mut path = vec![self.current];
        while let Some(id) = self.tabs[*path.last().unwrap()].origin {
            let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
                break;
            };
            if path.contains(&i) {
                break;
            }
            path.push(i);
        }
        path.reverse();
        path
    }

    pub fn poll_sample(&mut self) {
        let Some(Dialog::Relations(p)) = &mut self.dialog else {
            return;
        };
        if let Some(result) = crate::workspace::poll(&mut p.job) {
            p.cancel = None;
            let source = &self.sources[self.tabs[self.current].target];
            if p.validate(&self.tabs[self.current], source).is_err() {
                p.error = REFRESH;
                return;
            }
            match result {
                Ok(lines) => p.lines = lines,
                Err(e) => p.error = e.message(),
            }
        }
    }

    fn path_sql(&self, panel: &Panel) -> Result<String> {
        let catalog = &panel.catalog;
        let target = self.tab().target;
        panel.validate(self.tab(), &self.sources[target])?;
        let path = self.relation_chain();
        let first = &self.tabs[path[0]];
        if path.len() < 2 || first.origin.is_some() {
            return Err("Open the entire relationship path first.".into());
        }
        let mut steps = Vec::new();
        for pair in path.windows(2) {
            let from = &self.tabs[pair[0]];
            let to = &self.tabs[pair[1]];
            let step = to.relation.as_ref().ok_or(REFRESH)?;
            if from.target != target
                || to.target != target
                || !step.catalog.ptr_eq(&Arc::downgrade(catalog))
            {
                return Err(REFRESH.into());
            }
            let link = step.link;
            let rel = &catalog.relations[link.relation];
            let destination = link.target(rel);
            let start = if link.incoming {
                rel.referenced
            } else {
                rel.parent
            };
            if rel.protected
                || from.cell.object.as_ref() != Some(&catalog.objects[start])
                || to.cell.object.as_ref() != Some(&catalog.objects[destination])
            {
                return Err(REFRESH.into());
            }
            steps.push(JoinStep {
                object: &catalog.objects[destination],
                pairs: link.pairs(rel).collect(),
            });
        }
        Ok(related_join(
            first.cell.object.as_ref().ok_or(REFRESH)?,
            &steps,
        ))
    }

    fn related_tool(&mut self, panel: &mut Panel, command: Command) -> Result<bool> {
        panel.clear();
        let tab = self.tab();
        let source = &self.sources[tab.target];
        match command {
            Command::Sample(count) => {
                let (obj, page) = panel.resolve(self)?;
                let profile = source.profile.clone();
                let login = source.login;
                let object = obj.clone();
                let stop = tokio_util::sync::CancellationToken::new();
                panel.cancel = Some(stop.clone().drop_guard());
                panel.job = Some(crate::workspace::start(move || {
                    radverk::db::read_cancellable(&profile, login, stop, async |db| {
                        page.related_sample(db, &object, count).await
                    })
                }));
            }
            Command::CopySql => {
                let (obj, page) = panel.resolve(self)?;
                self.copy_name(page.display_sql(obj)?)
            }
            Command::Join | Command::JoinPath => {
                let sql = if command == Command::JoinPath {
                    self.path_sql(panel)?
                } else {
                    let (obj, _) = panel.resolve(self)?;
                    let link = &panel.links[panel.visible[panel.selected]];
                    let rel = &panel.catalog.relations[link.relation];
                    let left = tab.cell.object.as_ref().ok_or(REFRESH)?;
                    related_join(
                        left,
                        &[JoinStep {
                            object: obj,
                            pairs: link.pairs(rel).collect(),
                        }],
                    )
                };
                let mut draft = self.blank(tab.target, "Related JOIN", &sql);
                draft.editor.set_original("");
                self.tabs.push(draft);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.focus(Pane::Editor);
                self.notice = "JOIN template · TOP 100 · Not executed".into();
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    pub fn relation_command(&mut self, command: Command) {
        if let Command::Path(d) = command {
            let len = self.relation_chain().len();
            if let Some(Dialog::Relations(p)) = &mut self.dialog {
                p.ancestor = p.ancestor.saturating_add_signed(d).min(len - 1)
            }
            return;
        }
        if let Command::Ancestor(index) = command {
            let path = self.relation_chain();
            let Some(&tab) = path.get(index) else { return };
            self.current = tab;
            self.tab_cursor = tab;
            self.dialog = None;
            self.focus(Pane::Results);
            return;
        }
        if matches!(
            command,
            Command::Sample(_) | Command::CopySql | Command::Join | Command::JoinPath
        ) && matches!(self.dialog, Some(Dialog::Relations(_)))
        {
            let Some(Dialog::Relations(mut p)) = self.dialog.take() else {
                return;
            };
            match self.related_tool(&mut p, command) {
                Ok(true) => return,
                Err(e) => p.error = e.message(),
                _ => {}
            }
            self.dialog = Some(Dialog::Relations(p));
            return;
        }
        let Some(Dialog::Relations(panel)) = &mut self.dialog else {
            return;
        };
        match command {
            Command::SearchLinks => panel.searching = true,
            Command::Direction => {
                panel.direction = (panel.direction + 1) % 3;
                panel.filter()
            }
            Command::SelectRelation(delta) => {
                panel.clear();
                if panel.len() == 0 {
                    return;
                }
                panel.selected = panel
                    .selected
                    .saturating_add_signed(delta)
                    .min(panel.len() - 1);
                panel.error = "";
            }
            Command::FollowRelation(i) if i < panel.len() => {
                panel.selected = i;
                self.act(Action::Confirm);
            }
            _ => {}
        }
    }

    pub fn related_choices(&self, editable: &[usize]) -> Vec<Vec<(usize, String)>> {
        let current = self.tab();
        let catalog = &self.sources[current.target].catalog;
        let Ok(source) = source_index(current, catalog) else {
            return vec![];
        };
        let mut choices = vec![];
        for other in self
            .tabs
            .iter()
            .filter(|t| t.target == current.target && !std::ptr::eq(*t, current))
        {
            let Ok(parent) = source_index(other, catalog) else {
                continue;
            };
            for relation in catalog.relations.iter().filter(|r| {
                !r.protected
                    && r.parent == source
                    && r.referenced == parent
                    && !r.columns.is_empty()
            }) {
                let fields: Option<Vec<_>> = relation
                    .columns
                    .iter()
                    .map(|(child, key)| {
                        let &i = editable
                            .iter()
                            .find(|&&i| current.grid.cols[i].name == *child)?;
                        let j = other
                            .grid
                            .cols
                            .iter()
                            .position(|c| !c.hidden && c.name == *key)?;
                        let v = &other.grid.rows[other.grid.visible[other.grid.row]][j];
                        let text = v.raw();
                        (*v != crate::grid::Value::Null
                            && text.len() <= 8192
                            && !text.chars().any(char::is_control))
                        .then_some((i, text))
                    })
                    .collect();
                if let Some(fields) = fields {
                    choices.push(fields);
                }
            }
        }
        choices
    }

    pub fn relations(&mut self) {
        let tab = self.tab();
        let Some(source) = self.sources.get(tab.target) else {
            return;
        };
        match Panel::new(tab, source) {
            Ok(mut panel) => {
                panel.ancestor = self.relation_chain().len().saturating_sub(2);
                self.dialog = Some(Dialog::Relations(panel))
            }
            Err(msg) => self.notice = msg.into(),
        }
    }

    pub fn follow(&mut self, mut panel: Panel) {
        if let Err(error) = panel.open(self) {
            panel.error = error.message();
            self.dialog = Some(Dialog::Relations(panel));
        }
    }

    pub fn back_to_source(&mut self) {
        let Some(id) = self.tab().origin else { return };
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.current = i;
            self.tab_cursor = i;
            self.focus(Pane::Results);
        } else {
            self.notice = "The source tab was closed.".into();
        }
    }
}
