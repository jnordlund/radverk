use super::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Open,
    Insert,
    On,
    Edit,
    Rename,
    Duplicate,
    MoveFolder,
    Tags,
    Description,
    Star,
    Assign,
    Ask,
    Delete,
}
use Op::*;
pub const MENU: [(Op, &str); 13] = [
    (Open, "Open in new tab"),
    (Insert, "Insert into editor"),
    (On, "Open on…"),
    (Edit, "Edit file"),
    (Rename, "Rename"),
    (Duplicate, "Duplicate"),
    (MoveFolder, "Move to folder"),
    (Tags, "Tags"),
    (Description, "Description"),
    (Star, "Toggle favorite"),
    (Assign, "Assign shortcut"),
    (Ask, "Ask agent · prepare question"),
    (Delete, "Delete…"),
];
impl Panel {
    pub fn operation(&self) -> Option<Op> {
        self.menu.map(|i| MENU[i].0)
    }
    pub fn selected_entry(&self) -> Option<&Entry> {
        self.matches().get(self.selected).copied()
    }
    pub(super) fn more(&mut self, app: &mut App, action: Action) -> Result<bool> {
        use Action::{Confirm, Dismiss, LibraryCommand as C};
        let index = self.menu.unwrap();
        if action == Dismiss {
            if self.edit.take().is_none() {
                self.menu = None
            }
            self.delete_shown = false;
            return Ok(false);
        }
        let op = MENU[index].0;
        if self.edit.is_none() {
            if let C(Command::Move(d)) = action {
                self.menu = Some(index.saturating_add_signed(d).min(MENU.len() - 1));
                return Ok(false);
            }
            if let C(Command::Choose(i)) = action
                && i < MENU.len()
            {
                self.menu = Some(i);
                return self.more(app, Confirm);
            }
            if action != Confirm {
                return Ok(false);
            }
            let entry = self.selected_entry().ok_or("Choose a file.")?;
            let label = entry.label.clone();
            match op {
                Edit => {
                    app.open(self.root.join(self.section.folder()).join(label));
                    return Ok(true);
                }
                Assign if self.section == Queries => {
                    self.menu = None;
                    self.shortcuts(app, C(Command::Shortcuts))?;
                    return Ok(false);
                }
                Assign => return Err("Only saved queries support shortcuts.".into()),
                Insert | Open | Ask => {
                    let sql = entry
                        .sql
                        .as_ref()
                        .ok_or("No preview available. Choose Edit file.")?;
                    if sql.trim().is_empty() {
                        return Err("Empty SQL file.".into());
                    }
                    if op != Insert && app.sources.get(app.target).is_some_and(|s| s.retired) {
                        return Err("Profile changed. Reopen it first.".into());
                    }
                    app.recent_files.insert(
                        (self.section.folder(), label.clone()),
                        std::time::Instant::now(),
                    );
                    if op == Insert {
                        if app.tab().read.is_some() {
                            return Err("Wait for the preview to finish.".into());
                        }
                        app.active().editor.insert(sql);
                        app.act(Action::Editor);
                    } else if op == Ask {
                        app.sidebar_draft(
                            app.target,
                            "Agent question",
                            &format!("-- Please explain this SQL.\n{sql}"),
                        );
                        app.active().editor.select_all();
                        app.notice = format!(
                            "Review the question. {} opens Agents. Nothing shared.",
                            app.assigned_keys()[3]
                        );
                    } else {
                        app.sidebar_draft(app.target, &label, sql)
                    }
                    return Ok(true);
                }
                Star => {}
                _ => {
                    self.edit = Some(match op {
                        Tags => entry.details.tags.clone(),
                        Description => entry.details.description.clone(),
                        Rename => label,
                        On => app
                            .sources
                            .get(app.target)
                            .ok_or("Choose a live connection first.")?
                            .profile
                            .database
                            .clone(),
                        _ => String::new(),
                    });
                    self.destination = app.target;
                    self.delete_shown = false;
                    return Ok(false);
                }
            }
        } else if op == On
            && let C(Command::Move(d)) = action
        {
            self.destination = self
                .destination
                .saturating_add_signed(d)
                .min(app.sources.len() - 1);
            self.edit = Some(app.sources[self.destination].profile.database.clone());
            return Ok(false);
        } else if op == Delete && (!self.delete_shown || action != C(Command::DeleteConfirmed))
            || op != Delete && action != Confirm
        {
            return Ok(false);
        }
        let e = self.selected_entry().ok_or("Choose a file.")?;
        let value = self.edit.clone().unwrap_or_default();
        if op == On {
            let profile = &app.sources[self.destination].profile;
            let target = app
                .database_target(&profile.id.clone(), &value)
                .ok_or("Invalid database.")?;
            app.sidebar_draft(
                target,
                &e.label,
                e.sql.as_ref().ok_or("Preview unavailable.")?,
            );
            return Ok(true);
        }
        let entry = Entry {
            label: e.label.clone(),
            sql: e.sql.clone(),
            details: e.details.clone(),
            ..Default::default()
        };
        let root = self.root.clone();
        let section = self.section;
        self.writing = true;
        self.job = Some(start(move || {
            Ok(Output::Saved(
                store::change(&root, section, entry, op, value)?,
                "Library updated.",
            ))
        }));
        self.menu = None;
        self.edit = None;
        Ok(false)
    }
}
