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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Generate,
    CopyGenerated,
    Verify,
    Retry,
    Session,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Edit,
    Change,
    Verify,
    Store,
    RetryStore,
    Uncertain,
    Unsaved,
}
pub struct Change {
    pub step: Step,
    pub generated: bool,
    pending: Secret,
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
            step: Step::Edit,
            generated: false,
            pending: Secret::default(),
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

    pub fn mask(&self, field: usize) -> String {
        "•".repeat(self.secrets[field].chars().count().min(128))
    }
    pub fn matches(&self) -> bool {
        !self.secrets[0].is_empty() && self.secrets[0] == self.secrets[1]
    }
    pub fn draft(&self) -> Option<&Secret> {
        self.parent
            .as_ref()?
            .form
            .as_ref()
            .map(|f| &f.secret)
            .filter(|s| !s.is_empty())
    }
    fn generate(&mut self) {
        use rand::RngExt;
        let mut rng = rand::rng();
        let alphabet = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%_-+";
        let mut password = Secret::new(String::with_capacity(24));
        loop {
            password.zeroize();
            for _ in 0..24 {
                password.push(alphabet[rng.random_range(0..alphabet.len())] as char);
            }
            if password.chars().any(|c| c.is_ascii_uppercase())
                && password.chars().any(|c| c.is_ascii_lowercase())
                && password.chars().any(|c| c.is_ascii_digit())
                && password.chars().any(|c| c.is_ascii_punctuation())
            {
                break;
            }
        }
        self.secrets = [password.clone(), password];
        self.generated = true;
        self.error = "";
    }

    pub fn paste(&mut self, text: Secret) {
        if self.busy() || self.step != Step::Edit {
            return;
        }
        if text.chars().any(char::is_control) {
            self.error = "Paste a single line without control characters.";
            return;
        }
        self.generated = false;
        self.secrets[self.field].push_str(&text);
        self.error = "";
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if self.busy() {
            return None;
        }
        if k.kind != KeyEventKind::Press {
            return None;
        }
        if self.step != Step::Edit {
            return match (self.step, k.code) {
                (_, Esc) => Some(Dismiss),
                (Step::Uncertain, F(5)) => Some(PasswordStep(Command::Verify)),
                (Step::Unsaved, F(5)) => Some(PasswordStep(Command::Retry)),
                (Step::Unsaved, F(6)) => Some(PasswordStep(Command::Session)),
                _ => None,
            };
        }
        match k.code {
            F(4) => return Some(PasswordStep(Command::Generate)),
            F(2) => return Some(PasswordStep(Command::CopyGenerated)),
            Esc => return Some(Dismiss),
            Tab | BackTab | Up | Down => self.field ^= 1,
            Enter if k.kind == KeyEventKind::Press && k.modifiers.is_empty() => {
                if self.field == 1 {
                    return Some(Confirm);
                }
                self.field = 1;
            }
            Backspace => {
                self.generated = false;
                self.secrets[self.field].pop();
            }
            Char('u') if k.modifiers == Mods::CONTROL => {
                self.generated = false;
                self.secrets[self.field].zeroize()
            }
            Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                self.generated = false;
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
        let draft = self.draft().cloned();
        let [new, _] = std::mem::take(&mut self.secrets);
        self.pending = new.clone();
        self.error = "";
        self.step = Step::Change;
        self.job = Some(start(move || {
            if !password::change_server(&profile, draft.as_ref(), &new)? {
                return Err(password::UNKNOWN);
            }
            Ok(new)
        }));
    }

    fn resume(&mut self, step: Step) {
        self.step = step;
        self.error = "";
        let p = self.profile.clone();
        let secret = self.pending.clone();
        self.job = Some(start(move || {
            if step == Step::Verify {
                radverk::db::test_profile(&p, &secret)?;
            } else {
                password::store_changed(&p, &secret)?;
            }
            Ok(secret)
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
            PasswordField(i @ 0..=1) if change.step == Step::Edit => change.field = i,
            PasswordStep(Command::Generate) if change.step == Step::Edit => change.generate(),
            PasswordStep(Command::CopyGenerated)
                if change.generated && change.step == Step::Edit =>
            {
                let text = change.secrets[0].clone();
                self.copy_secret(text);
            }
            PasswordStep(Command::Verify) if change.step == Step::Uncertain => {
                change.resume(Step::Verify)
            }
            PasswordStep(Command::Retry) if change.step == Step::Unsaved => {
                change.resume(Step::RetryStore)
            }
            PasswordStep(Command::Session) if change.step == Step::Unsaved => {
                if let Err(e) = change.profile.use_session_recovery(&change.pending) {
                    change.error = e.message();
                    return;
                }
                let msg = "Password changed. Session only. Update the saved login separately.";
                if let Some(mut parent) = change.parent.take() {
                    parent.message = msg;
                    self.dialog = Some(Dialog::Profiles(parent));
                } else {
                    self.dialog = None;
                    self.notice = msg.into();
                }
            }
            Confirm if change.step == Step::Edit => change.submit(),
            Dismiss => {
                let msg = match change.step {
                    Step::Uncertain => password::UNKNOWN.message(),
                    Step::Unsaved => password::SAVE_FAILED,
                    _ => "Password change cancelled.",
                };
                self.dialog = change.parent.take().map(|mut p| {
                    p.message = msg;
                    Dialog::Profiles(p)
                });
                self.notice = msg.into();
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
        match (&result, change.step) {
            (Err(e), Step::Store | Step::RetryStore) => {
                change.step = Step::Unsaved;
                change.error = e.message();
                return;
            }
            (Err(e), Step::Verify) => {
                change.step = Step::Uncertain;
                change.error = e.message();
                return;
            }
            (Err(password::UNKNOWN | radverk::storage::Error::WorkerStopped), Step::Change) => {
                change.step = Step::Uncertain;
                change.error = password::UNKNOWN.message();
                return;
            }
            (Ok(_), Step::Change | Step::Verify) if change.draft().is_none() => {
                change.resume(Step::Store);
                return;
            }
            _ => {}
        }
        if let Err(message @ (password::POLICY | password::REUSED)) = result {
            change.step = Step::Edit;
            change.pending.zeroize();
            change.generated = false;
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
            let refresh = change.step != Step::RetryStore
                && result.is_ok()
                && self
                    .sources
                    .get(self.target)
                    .is_some_and(|s| s.profile == change.profile);
            self.dialog = None;
            if refresh {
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
        change.step = Step::Store;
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
        change.step = Step::Change;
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
    fn retry_after_local_failure_only_stores_the_new_secret() {
        let mut app = query_fixture("DEV");
        #[cfg(target_os = "macos")]
        {
            app.sources[0].profile.session_only = true;
        }
        app.sources[0].login = |_| panic!("retry must not reconnect");
        let profile = app.sources[0].profile.clone();
        let mut change = Change::new(profile.clone(), "Test", None);
        change.step = Step::Store;
        change.pending = Secret::new("temporary".into());
        change.job = Some(start(|| Err("Local save failed".into())));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        app.act(Confirm);
        assert!(!app.busy());
        app.act(PasswordStep(Command::Retry));
        app.act(Confirm);
        settle(&mut app);
        assert!(profile.password().is_ok_and(|s| s.as_str() == "temporary"));
        assert!(app.history.is_empty() && app.dialog.is_none());
        radverk::storage::session::remove(&profile.account()).unwrap();
    }
    #[test]
    fn unknown_outcome_can_only_verify_or_close() {
        let mut app = query_fixture("DEV");
        let mut change = Change::new(app.sources[0].profile.clone(), "Test", None);
        change.step = Step::Change;
        change.job = Some(start(|| Err(password::UNKNOWN)));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        app.act(Confirm);
        assert!(!app.busy());
        assert!(
            matches!(app.dialog,Some(Dialog::ChangePassword(ref c)) if c.step==Step::Uncertain)
        );
        assert!(app.sources[0].job.is_none());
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
        change.step = Step::Change;
        change.job = Some(receiver);
        drop(sender);
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        assert!(
            matches!(app.dialog,Some(Dialog::ChangePassword(ref c)) if c.step == Step::Uncertain)
        );
        app.act(Dismiss);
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
        change.step = Step::Change;
        change.job = Some(start(|| Err(password::UNKNOWN)));
        app.dialog = Some(Dialog::ChangePassword(Box::new(change)));
        settle(&mut app);
        assert!(
            matches!(app.dialog,Some(Dialog::ChangePassword(ref c)) if c.step == Step::Uncertain)
        );
        app.act(Dismiss);
        assert!(app.dialog.is_none() && !app.busy());
        assert_eq!(app.notice, password::UNKNOWN.message());
    }
}
