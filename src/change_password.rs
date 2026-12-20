//! A password change may resume sign-in, never a pending SQL operation.
use crate::{
    app::{
        Action::{self, *},
        App, Dialog,
    },
    profiles::Panel,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::{
    db::password,
    storage::{Profile, Secret},
};
use zeroize::Zeroize;

pub const SUCCESS: &str = "Password changed. Signed in.";

pub struct Change {
    pub profile: Profile,
    pub reason: &'static str,
    pub error: &'static str,
    pub field: usize,
    secrets: [Secret; 2],
    parent: Option<Box<Panel>>,
    job: Option<Job<Secret>>,
}

impl Change {
    pub fn new(profile: Profile, reason: &'static str, parent: Option<Box<Panel>>) -> Self {
        Self {
            profile,
            reason,
            error: "",
            field: 0,
            secrets: Default::default(),
            parent,
            job: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn mask(&self, field: usize) -> &'static str {
        if self.secrets[field].is_empty() {
            ""
        } else {
            "••••••••"
        }
    }

    pub fn paste(&mut self, text: Secret) {
        if self.busy() {
            return;
        }
        if text.chars().any(char::is_control) {
            self.error = "Paste a single line without control characters.";
            return;
        }
        self.secrets[self.field].push_str(&text);
        self.error = "";
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if self.busy() {
            return None;
        }
        match k.code {
            Esc => return Some(Dismiss),
            Tab | BackTab | Up | Down => self.field ^= 1,
            Enter if k.kind == KeyEventKind::Press && k.modifiers.is_empty() => {
                if self.field == 1 {
                    return Some(Confirm);
                }
                self.field = 1;
            }
            Backspace => {
                self.secrets[self.field].pop();
            }
            Char('u') if k.modifiers == Mods::CONTROL => self.secrets[self.field].zeroize(),
            Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                self.secrets[self.field].push(c);
            }
            _ => return None,
        }
        self.error = "";
        None
    }

    fn submit(&mut self) {
        if let Err(message) = password::validate(&self.secrets[0], &self.secrets[1]) {
            self.error = message.message();
            self.field = usize::from(!self.secrets[0].is_empty());
            self.secrets[1].zeroize();
            return;
        }
        let profile = self.profile.clone();
        let draft = self
            .parent
            .as_ref()
            .and_then(|p| p.form.as_ref())
            .filter(|f| !f.secret.is_empty())
            .map(|f| f.secret.clone());
        let [new, _] = std::mem::take(&mut self.secrets);
        self.error = "";
        self.job = Some(start(move || {
            password::change(&profile, draft.as_ref(), &new)?;
            Ok(new)
        }));
    }
}

impl App {
    pub fn change_action(&mut self, action: Action) {
        let Some(Dialog::ChangePassword(change)) = &mut self.dialog else {
            return;
        };
        if change.busy() {
            return;
        }
        match action {
            PasswordField(i @ 0..=1) => change.field = i,
            Confirm => change.submit(),
            Dismiss => {
                self.dialog = change.parent.take().map(Dialog::Profiles);
                self.notice = "Password change cancelled.".into();
            }
            _ => {}
        }
    }

    pub fn poll_password_change(&mut self) {
        let Some(Dialog::ChangePassword(change)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut change.job) else {
            return;
        };
        if let Err(message @ (password::POLICY | password::REUSED)) = result {
            change.field = 0;
            change.error = message.message();
            return;
        }
        let message = match &result {
            Ok(_) => SUCCESS,
            Err(radverk::storage::Error::WorkerStopped) => password::UNKNOWN.message(),
            Err(e) => e.message(),
        };
        if let Some(mut panel) = change.parent.take() {
            panel.error = result.is_err();
            panel.message = message;
            if let Ok(new) = result
                && let Some(form) = &mut panel.form
                && !form.secret.is_empty()
            {
                form.secret = new;
                panel.message = "Password changed. Save the profile to keep this change locally.";
            }
            self.dialog = Some(Dialog::Profiles(panel));
        } else {
            self.dialog = None;
            if result.is_ok() {
                self.act(Refresh);
            }
            self.notice = message.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{query_fixture, settle};

    #[test]
    fn successful_change_refreshes_metadata_without_submitting_editor_text() {
        let mut app = query_fixture("DEV");
        let p = app.sources[0].profile.clone();
        app.sources[0].login = |_| Err("Catalog requested".into());
        app.active().editor.insert("SELECT 123;");
        let mut change = Change::new(p, password::EXPIRED.message(), None);
        change.job = Some(start(|| Ok(Secret::new("changed".into()))));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        app.act(Dismiss);
        assert!(app.dialog.is_some());
        settle(&mut app);
        assert!(app.dialog.is_none());
        assert_eq!(app.sources[0].status, "Catalog requested");
        assert!(app.notice.contains(SUCCESS));
        assert!(app.history.is_empty() && app.tab().query.session.is_none());
    }

    #[test]
    fn successful_draft_test_returns_the_new_secret_to_the_form_only() {
        let mut app = query_fixture("DEV");
        let profile = app.sources[0].profile.clone();
        let mut panel = Panel::default();
        panel.profiles.push(profile.clone());
        panel.loaded = true;
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        app.act(ProfileCommand(crate::profiles::Command::Edit));
        let Some(Dialog::Profiles(mut parent)) = app.dialog.take() else {
            panic!()
        };
        parent.form.as_mut().unwrap().secret = Secret::new("original".into());
        let mut change = Change::new(profile, password::REQUIRED.message(), Some(parent));
        change.job = Some(start(|| Ok(Secret::new("changed".into()))));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        let Some(Dialog::Profiles(panel)) = app.dialog else {
            panic!()
        };
        assert!(!panel.error && panel.message.contains("Save the profile"));
        assert!(*panel.form.unwrap().secret == "changed");
    }

    #[test]
    fn disconnected_worker_leaves_the_password_change_unconfirmed() {
        let mut app = query_fixture("DEV");
        let mut change = Change::new(
            app.sources[0].profile.clone(),
            password::REQUIRED.message(),
            None,
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        change.job = Some(receiver);
        drop(sender);
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        assert!(app.dialog.is_none() && !app.busy());
        assert_eq!(app.notice, password::UNKNOWN.message());
    }

    #[test]
    fn unconfirmed_change_stops_without_a_refresh() {
        let mut app = query_fixture("DEV");
        let mut change = Change::new(
            app.sources[0].profile.clone(),
            password::REQUIRED.message(),
            None,
        );
        change.job = Some(start(|| Err(password::UNKNOWN)));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        assert!(app.dialog.is_none() && !app.busy());
        assert_eq!(app.notice, password::UNKNOWN.message());
    }
}
