//! Actions scoped to the saved profile picker. Opening a workspace is always explicit.
use super::{Command as C, *};
use crate::restore::{PreviewTab, Workspace};

pub const MENU: &[(Command, &str)] = &[
    (C::Open, "Enter   Open"),
    (C::Tabs, "F2      Preview saved tabs"),
    (C::Recover, "r       Recover local SQL without connecting"),
    (C::Star, "F3      Toggle favorite"),
    (C::NewQuery, "n       Open and start a new query"),
    (C::Browse, "d       Open and browse databases"),
    (C::Test, "t       Test connection"),
    (C::Edit, "e       Edit profile"),
];

pub enum Overlay {
    Menu(usize),
    Tabs {
        rows: Vec<PreviewTab>,
        cursor: usize,
        prod: bool,
        different: bool,
    },
}

impl Overlay {
    pub fn key(&self, k: KeyEvent) -> Option<Action> {
        if k.code == Esc || (matches!(self, Self::Tabs { .. }) && k.code == F(2)) {
            return Some(Dismiss);
        }
        if let Some(step) = navigation(k.code) {
            return Some(ProfileCommand(step));
        }
        if let Self::Menu(index) = self
            && k.modifiers.is_empty()
        {
            return Some(ProfileCommand(match k.code {
                Enter => MENU[*index].0,
                F(2) => C::Tabs,
                F(3) => C::Star,
                Char('n') => C::NewQuery,
                Char('r') => C::Recover,
                Char('d') => C::Browse,
                Char('e') => C::Edit,
                Char('t') => C::Test,
                _ => return None,
            }));
        }
        None
    }
}

impl Panel {
    pub fn creating(&self) -> bool {
        self.setup && self.form.as_ref().is_some_and(|f| f.original.is_none())
    }

    pub(super) fn overlay_action(&mut self, action: Action) -> bool {
        let Some(view) = &mut self.overlay else {
            return false;
        };
        match action {
            Dismiss => {
                self.overlay = None;
                self.job = None;
                self.clear_feedback();
            }
            ProfileCommand(C::Step(d)) => {
                let (cursor, count) = match view {
                    Overlay::Menu(index) => (index, MENU.len()),
                    Overlay::Tabs { rows, cursor, .. } => (cursor, rows.len()),
                };
                *cursor = cursor.saturating_add_signed(d).min(count.saturating_sub(1));
            }
            ProfileCommand(cmd)
                if matches!(view, Overlay::Menu(_)) && MENU.iter().any(|(c, _)| *c == cmd) =>
            {
                self.overlay = None;
                return false;
            }
            _ => {}
        }
        true
    }

    pub(super) fn preview(&mut self) {
        let id = self.profiles[self.selected].id.clone();
        let profiles = self.profiles.clone();
        self.clear_feedback();
        self.show_tabs(Vec::new());
        self.job = Some(start(move || {
            Workspace::preview(&id, &profiles).map(Update::Tabs)
        }));
    }

    pub(super) fn show_tabs(&mut self, rows: Vec<PreviewTab>) {
        let selected = &self.profiles[self.selected];
        let prod = selected.environment == Environment::Prod
            || rows.iter().any(|r| {
                r.profile
                    .is_some_and(|i| self.profiles[i].environment == Environment::Prod)
            });
        let different = rows
            .iter()
            .any(|r| r.profile != Some(self.selected) || r.database != selected.database);
        self.overlay = Some(Overlay::Tabs {
            rows,
            cursor: 0,
            prod,
            different,
        });
    }
}
