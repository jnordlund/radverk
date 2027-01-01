use crate::{
    app::{
        Action::{Confirm, Refresh, Target},
        App, Dialog, Pane, Tab,
    },
    demo,
    object_search::{DatabaseSearch, DatabaseSearchState},
    workspace::{Databases, Node},
};

impl App {
    pub(super) fn activate_target(&mut self, i: usize) {
        self.focus(Pane::Connections);
        self.select_target(i);
        if self.live() {
            self.act(Refresh);
            self.focus(Pane::Objects);
        }
    }

    pub(super) fn step_target(&mut self, d: isize) {
        self.focus(Pane::Connections);
        if self.live() {
            self.browse_connections(d);
        } else {
            self.select_target(
                self.target
                    .saturating_add_signed(d)
                    .min(demo::TARGETS.len() - 1),
            );
        }
    }

    pub(super) fn toggle_databases(&mut self) {
        if !self.live() {
            return;
        }
        self.focus(Pane::Objects);
        self.expanded = None;
        self.last_click = None;
        self.table = 0;
        if self.databases.take().is_none() {
            self.databases = Some(Databases::load(&self.sources[self.target]));
        }
    }

    pub(super) fn refresh_objects(&mut self) {
        if self.live() {
            self.table = 0;
            self.expanded = None;
            self.last_click = None;
            if self.databases.is_some() {
                self.databases = Some(Databases::load(&self.sources[self.target]));
                return;
            }
            self.sources[self.target].refresh();
            for t in self.tabs.iter_mut().filter(|t| t.target == self.target) {
                t.sync_catalog(&self.sources[self.target]);
            }
        }
    }

    pub(super) fn find_object(&mut self) {
        if !self.live() {
            return;
        }
        self.focus(Pane::Objects);
        self.dialog = Some(if self.databases.is_some() {
            Dialog::FindDatabase(DatabaseSearch::default())
        } else {
            Dialog::Objects(Box::new(crate::object_search::Panel::new(self)))
        })
    }

    pub(crate) fn find_database(&mut self, mut search: DatabaseSearch) {
        self.last_click = None;
        let Some(dbs) = &self.databases else {
            return;
        };
        if search.name.is_empty() {
            search.state = DatabaseSearchState::Editing;
        } else if dbs.job.is_some() {
            search.state = DatabaseSearchState::Waiting;
        } else {
            let needle = search.name.to_lowercase();
            if let Some(row) = dbs
                .entries
                .iter()
                .position(|d| d.name.to_lowercase().contains(&needle))
            {
                self.table = row;
                return;
            }
            search.state = DatabaseSearchState::NoMatch;
        }
        self.dialog = Some(Dialog::FindDatabase(search));
    }

    pub(crate) fn poll_database_search(&mut self) {
        if let Some(Dialog::FindDatabase(search)) = &self.dialog
            && search.state == DatabaseSearchState::Waiting
            && self.databases.as_ref().is_none_or(|dbs| dbs.job.is_none())
        {
            self.prompt_action(Confirm);
        }
    }

    pub(super) fn scroll_objects(&mut self, d: isize) {
        self.focus(Pane::Objects);
        self.table = self
            .table
            .saturating_add_signed(d)
            .min(self.table_count().saturating_sub(1));
    }

    pub(super) fn next_columns(&mut self) {
        if !self.live() {
            return;
        }
        let Some(table) = self.expanded else {
            return;
        };
        self.focus(Pane::Objects);
        self.sources[self.target].found_column = None;
        self.table = table;
        let size = self.column_page(self.table);
        let Some(object) = self.sources[self.target].object(self.table) else {
            return;
        };
        let count = object.columns.len();
        self.column_offset += size;
        if self.column_offset >= count || count <= size + 1 {
            self.column_offset = 0;
        }
    }

    pub(super) fn select_object(&mut self, i: usize) {
        if self.live() && self.databases.is_none() && self.table_count() == 0 {
            self.act(Refresh);
            return;
        }
        if i >= self.table_count() {
            return;
        }
        self.focus(Pane::Objects);
        self.table = i;
        if let Some(source) = self.sources.get_mut(self.target) {
            source.found_column = None;
        }
        self.column_offset = 0;
        if let Some(dbs) = &self.databases {
            self.last_click = None;
            if !dbs.entries[i].accessible {
                self.notice = "No access to this database".into();
                return;
            }
            let name = dbs.entries[i].name.clone();
            let id = self.sources[self.target].profile.id.clone();
            if let Some(target) = self.database_target(&id, &name) {
                self.act(Target(target));
            }
            return;
        }
        if self.live()
            && let Node::Schema(first) = self.sources[self.target].nodes[i]
        {
            let source = &mut self.sources[self.target];
            source.toggle(first);
            self.table = source
                .nodes
                .iter()
                .position(|n| *n == Node::Schema(first))
                .unwrap();
            self.expanded = None;
            self.last_click = None;
            return;
        }
        self.expanded = if self.expanded == Some(i) {
            None
        } else {
            Some(i)
        }
    }

    pub(super) fn open_preview(&mut self, i: usize) {
        if i >= self.table_count() {
            return;
        }
        let mut tab = if let Some(source) = self.sources.get(self.target) {
            if self.databases.is_some() {
                return;
            }
            let Some(obj) = source.object(i).cloned() else {
                return;
            };
            let Ok(sql) = obj.preview_sql() else {
                self.notice = "Only tables and views support previews".into();
                return;
            };
            let mut tab = self.blank(self.target, &obj.label(), &sql);
            tab.load_preview(source, obj);
            tab
        } else {
            Tab::new(demo::TABLES[i], self.target, &demo::preview(i), i, 100)
        };
        tab.preview = true;
        self.tabs.push(tab);
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Results);
    }
}
