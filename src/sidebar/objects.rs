use super::*;
use crate::workspace::Node;
use radverk::db::{Kind, quote};

impl App {
    pub(super) fn object_command(&mut self, cmd: C) {
        let Some(source) = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
        else {
            return;
        };
        let Some(&Node::Object(index)) = source.nodes.get(self.table) else {
            return;
        };
        let cat = source.catalog.clone();
        let object = &cat.objects[index];
        let name = object.quoted_name();
        match cmd {
            C::Details => {
                let lines = object
                    .columns
                    .iter()
                    .map(|(name, ty)| format!("{}  {ty}", quote(name)))
                    .collect();
                self.show_sidebar(
                    format!("{:?} · {name}", object.kind),
                    Mode::Columns(index),
                    lines,
                    vec![],
                );
            }
            C::CopyName => self.copy_name(name),
            C::InsertName => self.insert_object_name(&name),
            C::NewSelect => {
                if let Ok(sql) = object.preview_sql() {
                    self.sidebar_draft(self.target, "SELECT", &sql);
                }
            }
            C::AskAgent => {
                // Object names are untrusted metadata. Never send or grant access from the tree.
                let prompt = format!(
                    "-- Explain this database object and its relationships: {}",
                    name.replace(char::is_control, " ")
                );
                self.sidebar_draft(self.target, "Agent question", &prompt);
                self.active().editor.select_all();
                self.notice = format!(
                    "Review the question. {} opens Agents. Nothing shared.",
                    self.assigned_keys()[3]
                );
            }
            C::FavoriteObject => self.sidebar_library(true),
            C::Relationships | C::Join => {
                let mut lines = vec![];
                let mut indices = vec![];
                for (i, fk) in cat.relations.iter().enumerate() {
                    let Some(other) = fk.other(index) else {
                        continue;
                    };
                    let next = &cat.objects[other];
                    let keys = fk.predicate(index, "a", "b");
                    lines.push(format!("{} · {keys}", next.quoted_name()));
                    indices.push(if cmd == C::Join { i } else { other });
                }
                if indices.is_empty() {
                    self.notice = "No visible foreign keys for this table.".into();
                    return;
                }
                let (title, mode) = if cmd == C::Join {
                    ("Generate JOIN", Mode::Join(index))
                } else {
                    ("Relationships", Mode::Reveal)
                };
                self.show_sidebar(format!("{title} · {name}"), mode, lines, indices);
            }
            _ => {}
        }
    }

    fn insert_object_name(&mut self, name: &str) {
        let t = self.tab();
        if t.target != self.target
            || t.query
                .database
                .as_ref()
                .is_some_and(|db| db != &self.sources[self.target].profile.database)
        {
            self.notice = "Choose a query on the same connection and database first.".into();
            return;
        }
        if t.read.is_some() || t.restoring.is_some() {
            self.notice = "Wait for the document to load.".into();
            return;
        }
        self.active().editor.insert(name);
        self.act(Editor);
    }

    pub(super) fn object_choice(&mut self, p: &Panel, action: Action) {
        let source = &mut self.sources[self.target];
        let cat = source.catalog.clone();
        match p.mode {
            Mode::Columns(i) => {
                if let Some((name, _)) = cat.objects[i].columns.get(p.selected) {
                    let col = quote(name);
                    match action {
                        Sidebar(C::CopyColumn) => {
                            self.copy_name(format!("{}.{}", cat.objects[i].quoted_name(), col))
                        }
                        Sidebar(C::InsertColumn) => self.insert_object_name(&col),
                        _ => {}
                    }
                }
            }
            Mode::Reveal => {
                if let Some(row) = source.reveal(p.indices[p.selected]) {
                    self.table = row;
                    self.expanded = Some(row);
                    self.column_offset = 0;
                }
            }
            Mode::Join(i) => {
                let fk = &cat.relations[p.indices[p.selected]];
                let Some(other) = fk.other(i) else { return };
                if cat.objects[i].kind != Kind::Table || cat.objects[other].kind != Kind::Table {
                    return;
                }
                let sql = format!(
                    "SELECT a.*, b.*\nFROM {} AS [a]\nJOIN {} AS [b] ON {};",
                    cat.objects[i].quoted_name(),
                    cat.objects[other].quoted_name(),
                    fk.predicate(i, "a", "b")
                );
                self.sidebar_draft(self.target, "JOIN", &sql);
            }
            _ => {}
        }
    }
}
