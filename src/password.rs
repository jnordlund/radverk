//! Linux session sign-in. Only the UI thread collects credentials.
use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::storage::{Profile, Secret, vault};
use zeroize::Zeroize;

pub struct Prompt {
    pub target: usize,
    secret: Secret,
    error: &'static str,
    resume: Option<Action>,
}

impl Prompt {
    pub fn body(&self, profile: &Profile) -> String {
        let tls = if profile.server_certificate.is_some() {
            "TLS · Verify pinned server certificate"
        } else if profile.trust_server_certificate {
            "TLS · Server certificate NOT verified"
        } else {
            "TLS · Verify server certificate"
        };
        let mask = if self.secret.is_empty() {
            ""
        } else {
            "••••••••"
        };
        format!(
            "{} · {} · {}:{} / {}\nSQL user   {}\n{tls}\n\nPassword   {mask}▏\n{}\nCtrl+U clears input. Password stays in memory until exit.",
            profile.environment,
            profile.name,
            profile.host,
            profile.port,
            profile.database,
            profile.user,
            self.error
        )
    }

    pub fn paste(&mut self, text: Secret) {
        if text.chars().any(char::is_control) {
            self.error = "Paste a single line without control characters.";
            return;
        }
        self.secret.push_str(&text);
        self.error = "";
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        match k.code {
            Esc => return Some(Dismiss),
            Enter if k.kind == KeyEventKind::Press && k.modifiers.is_empty() => {
                return Some(Confirm);
            }
            Backspace => {
                self.secret.pop();
            }
            Char('u') if k.modifiers == Mods::CONTROL => self.secret.zeroize(),
            Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                self.secret.push(c)
            }
            _ => return None,
        }
        self.error = "";
        None
    }
}

impl App {
    pub fn prompt_query_password(&mut self) -> bool {
        self.tab().query.session.is_none() && self.prompt_password(self.tab().target, None)
    }

    pub fn prompt_password(&mut self, target: usize, action: Option<Action>) -> bool {
        let source = &self.sources[target];
        if !source.profile.uses_password() || source.retired || !self.prompt_passwords {
            return false;
        }
        let resume = match action {
            Some(SessionPassword) => Some(Refresh),
            _ if source.profile.secret_service || vault::contains(&source.profile.account()) => {
                return false;
            }
            Some(Refresh | ListDatabases) => action,
            _ => None,
        };
        self.dialog = Some(Dialog::Password(Prompt {
            target,
            secret: Secret::default(),
            error: "",
            resume,
        }));
        true
    }

    pub fn accept_password(&mut self, mut prompt: Prompt) {
        let profile = &self.sources[prompt.target].profile;
        if let Err(message) = vault::set(&profile.account(), &prompt.secret) {
            prompt.error = message;
            self.dialog = Some(Dialog::Password(prompt));
        } else if let Some(action) = prompt.resume {
            self.act(action);
        } else {
            // Signing in must never execute SQL or skip a production review.
            self.notice = "Session password set. Run the command again.".into();
        }
    }
}
