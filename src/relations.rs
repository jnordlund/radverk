//! Follow a foreign key from the selected preview row, in either direction.
use crate::{
    app::{Action, App, Dialog, Pane, Tab},
    browse::Purpose,
    workspace::Catalog,
};
use radverk::{
    db::{
        Kind,
        browse::{Filter, Page},
        schema::Relation,
    },
    storage::Result,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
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
    catalog: Catalog,
    links: Vec<Link>,
    visible: Vec<usize>,
    pub search: String,
    pub searching: bool,
    pub direction: usize,
    pub selected: usize,
    pub error: &'static str,
}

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

    fn pairs<'a>(&self, rel: &'a Relation) -> impl Iterator<Item = (&'a str, &'a str)> {
        rel.columns.iter().map(|(child, parent)| {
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
        || tab.status != "Table preview"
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
    fn new(tab: &Tab, catalog: Catalog) -> Result<Self> {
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
    pub fn filter(&mut self) {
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

    fn open(&self, app: &mut App) -> Result<()> {
        let origin = app.tab();
        let source = &app.sources[origin.target];
        if !Arc::ptr_eq(&self.catalog, &source.catalog) {
            return Err(REFRESH.into());
        }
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
        let sql = page.display_sql(obj)?;
        let mut tab = app.blank(origin.target, &obj.label(), &sql);
        tab.origin = Some(origin.id);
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
    pub fn relation_command(&mut self, command: Command) {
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
            Command::FollowRelation(_) => {}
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
                        let i = current.grid.cols.iter().position(|c| c.name == *child)?;
                        let j = other
                            .grid
                            .columns()
                            .into_iter()
                            .find(|&j| other.grid.cols[j].name == *key)?;
                        let v = &other.grid.rows[other.grid.visible[other.grid.row]][j];
                        let text = v.raw();
                        (editable.contains(&i)
                            && *v != crate::grid::Value::Null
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
        match Panel::new(tab, source.catalog.clone()) {
            Ok(panel) => self.dialog = Some(Dialog::Relations(panel)),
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
