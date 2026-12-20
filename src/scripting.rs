//! Keep the metadata read and the new query bound to the selected Objects source.
use crate::{
    app::{Action, App, Dialog, Pane},
    dialog::input,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent};
use radverk::db::{
    self, Object,
    script::{Generated, Script},
};

pub struct Menu {
    pub target: usize,
    pub object: Object,
    pub job: Option<Job<Generated>>,
    pub error: Option<String>,
    pub action: Option<Script>,
}

impl Menu {
    pub fn key(&self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if let KeyCode::Char(c) = k.code
            && k.modifiers.is_empty()
        {
            return self
                .choices()
                .iter()
                .copied()
                .find(|&action| Self::shortcut(action) == c)
                .map(Action::Generate);
        }
        input::message_key(k, scroll)
    }

    pub fn shortcut(action: Script) -> char {
        action.label().as_bytes()[0].to_ascii_lowercase() as char
    }

    pub fn choices(&self) -> &'static [Script] {
        if self.job.is_some() {
            &[]
        } else {
            Script::options(self.object.kind)
        }
    }
}

impl App {
    pub fn scripts(&mut self) {
        if self.databases.is_some() {
            return;
        }
        let Some(source) = self.sources.get(self.target) else {
            return;
        };
        let Some(object) = source.object(self.table) else {
            self.notice = "Select an object first".into();
            return;
        };
        self.dialog = Some(Dialog::Scripts(Box::new(Menu {
            target: self.target,
            object: object.clone(),
            job: None,
            action: None,
            error: None,
        })));
        self.last_click = None;
    }

    pub fn generate_script(&mut self, action: Script) {
        let Some(Dialog::Scripts(menu)) = &mut self.dialog else {
            return;
        };
        if !menu.choices().contains(&action) {
            return;
        }
        let source = &self.sources[menu.target];
        let profile = source.profile.clone();
        let login = source.login;
        let object = menu.object.clone();
        self.dialog_scroll = 0;
        menu.action = Some(action);
        menu.error = None;
        menu.job = Some(start(move || {
            db::read_using(&profile, login, async |client| {
                db::script::generate(client, &object, action).await
            })
        }));
    }

    pub fn poll_script(&mut self) {
        let Some(Dialog::Scripts(menu)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut menu.job) else {
            return;
        };
        let sql = match result {
            Ok(Generated::Sql(sql)) => sql,
            Ok(Generated::UnsupportedColumn { name, datatype }) => {
                menu.error = Some(format!(
                    "Cannot script column {name} ({datatype}). Define it manually."
                ));
                return;
            }
            Err(error) => {
                menu.error = Some(error.message().into());
                return;
            }
        };
        let target = menu.target;
        let name = format!("{} {}", menu.action.unwrap().label(), menu.object.label());
        self.dialog = None;
        self.tabs.push(self.blank(target, &name, &sql));
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        self.notice = "Script opened · Not executed".into();
    }
}
