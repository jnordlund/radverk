//! Interactive authentication belongs to one profile. No editor request is resumed.
use crate::{
    app::{
        Action::{self, *},
        App, Dialog,
    },
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind};
use radverk::{
    db::{self, kerberos::Ticket},
    diagnostics::Diagnostics,
    entra::{self, SignIn},
    storage::Profile,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Local,
    SignInAgain,
    SignOut,
    Test,
    Copy,
    Open,
    Details,
}
pub struct Panel {
    pub profile: Profile,
    pub previous: Vec<String>,
    pub ticket: Option<Ticket>,
    pub flow: SignIn,
    pub details: bool,
    pub status: &'static str,
    pub job: Option<Job<Option<Ticket>>>,
    pub operation: Option<Command>,
}
impl Panel {
    pub fn new(app: &App) -> Self {
        let profile = app.sources[app.target].profile.clone();
        let previous = app
            .tabs
            .iter()
            .filter(|t| app.sources[t.target].profile.id == profile.id)
            .filter_map(|t| {
                t.query
                    .session
                    .as_ref()?
                    .ticket_at_login()
                    .map(str::to_owned)
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut panel = Self {
            profile,
            previous,
            ticket: None,
            details: false,
            flow: SignIn::default(),
            status: "Sign in here, then test access separately. No editor SQL will run.",
            job: None,
            operation: None,
        };
        if panel.profile.kerberos {
            panel.begin(Command::Local)
        }
        panel
    }
    pub fn key(&self, k: KeyEvent) -> Option<Action> {
        if k.kind != KeyEventKind::Press {
            return None;
        }
        Some(match k.code {
            Esc => Dismiss,
            F(2) => Identity(Command::Details),
            Char('y') => Identity(Command::Copy),
            Char('o') => Identity(Command::Open),
            Char('s') => Identity(Command::SignOut),
            Char('t') => Identity(Command::Test),
            Char('r') => Identity(if self.profile.kerberos {
                Command::Local
            } else {
                Command::SignInAgain
            }),
            _ => return None,
        })
    }
    fn begin(&mut self, cmd: Command) {
        self.flow.cancel();
        self.flow = SignIn::with_diagnostics(Diagnostics::new(true));
        self.details = false;
        self.operation = Some(cmd);
        let flow = self.flow.clone();
        let p = self.profile.clone();
        self.status = match cmd {
            Command::Local => "Checking local ticket and GSSAPI. No server connection.",
            Command::Test => "Testing database access…",
            _ => "Waiting for identity provider…",
        };
        self.job = Some(start(move || {
            match cmd {
                Command::Local => return db::kerberos::local_status(&flow.diagnostics),
                Command::Test => {
                    db::read_cancellable(
                        &p,
                        |p| db::profile_test_login(p, &flow.diagnostics),
                        flow.stop.clone(),
                        async |_| Ok(()),
                    )?;
                }
                Command::SignInAgain => flow.authenticate(&p, |_| {})?,
                _ => unreachable!(),
            }
            Ok(None)
        }));
    }
    pub fn tick(&mut self) {
        let Some(result) = poll(&mut self.job) else {
            return;
        };
        self.status = match result {
            Err(e) => e.message(),
            Ok(ticket) if self.operation == Some(Command::Local) => {
                self.ticket = ticket;
                "Local ticket and GSSAPI available. No database connection made."
            }
            Ok(_) if self.operation == Some(Command::Test) => {
                "Database login verified. Existing tabs are unchanged."
            }
            Ok(_) => "Signed in. Press t to test database access.",
        };
        self.operation = None;
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.flow.cancel();
    }
}
impl App {
    pub(crate) fn device_code_action(&mut self, cmd: Command, challenge: Option<entra::Challenge>) {
        let Some(challenge) = challenge.filter(|c| c.deadline > std::time::Instant::now()) else {
            return;
        };
        if cmd == Command::Copy {
            self.copy_secret(challenge.code)
        } else if cmd == Command::Open {
            let url = challenge.url;
            std::thread::spawn(move || {
                use std::process::{Command, Stdio};
                let program = if cfg!(target_os = "macos") {
                    "/usr/bin/open"
                } else {
                    "xdg-open"
                };
                let _ = Command::new(program)
                    .arg(url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
        }
    }

    pub fn identity_action(&mut self, action: Action) {
        let Some(Dialog::Identity(p)) = &mut self.dialog else {
            return;
        };
        if action == Dismiss {
            self.dialog = None;
            return;
        }
        let Identity(cmd) = action else { return };
        let kerb = p.profile.kerberos;
        let idle = p.job.is_none();
        match cmd {
            Command::Details => p.details = !p.details,
            Command::Local if kerb && idle => {
                p.ticket = None;
                p.begin(cmd)
            }
            Command::SignInAgain if !kerb && (idle || p.flow.challenge().is_some()) => p.begin(cmd),
            Command::SignOut if !kerb && idle && entra::signed_in(&p.profile) => {
                entra::sign_out(&p.profile.id);
                p.flow = SignIn::default();
                p.details = false;
                p.status = "Radverk token cleared. Existing SQL sessions and Azure CLI unchanged.";
            }
            Command::Test if idle && (kerb || entra::signed_in(&p.profile)) => p.begin(cmd),
            Command::Copy if kerb => self.copy_name("klist".into()),
            Command::Copy | Command::Open if !kerb => {
                let challenge = p.flow.challenge();
                self.device_code_action(cmd, challenge);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{key, paint, query_fixture};

    #[test]
    fn changed_cache_warns_without_touching_a_session_or_running_sql() {
        let mut app = query_fixture("DEV");
        app.active().editor.insert("SELECT 17;");
        let mut profile = app.sources[0].profile.clone();
        profile.kerberos = true;
        profile.user.clear();
        profile.host = "test.example.invalid".into();
        let panel = Panel {
            profile,
            previous: vec!["old@TEST".into()],
            ticket: Some(Ticket {
                principal: "other@TEST".into(),
                expires: Some(chrono::Local::now() + chrono::Duration::minutes(10)),
            }),
            flow: SignIn::default(),
            details: false,
            status: "Test cache",
            job: None,
            operation: None,
        };
        app.dialog = Some(Dialog::Identity(Box::new(panel)));
        let screen = paint(&mut app, 80, 24);
        for label in [
            "other@TEST",
            "old@TEST",
            "Account changed",
            "minutes left",
            "credential delegation",
            "MSSQLSvc/test.example.invalid:1433",
        ] {
            assert!(screen.contains(label), "{screen}");
        }
        key(&mut app, Esc);
        assert!(app.history.is_empty() && !app.busy());
        assert_eq!(app.tab().editor.text(), "SELECT 17;");
    }
}
