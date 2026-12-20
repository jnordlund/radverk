//! Explain what reached disk and which actions are safe after a confirmed save.
use super::{CHANGED, SaveError};

pub struct SaveProblem {
    pub title: &'static str,
    pub summary: &'static str,
    pub reason: &'static str,
    pub help: &'static str,
    pub retry: bool,
    pub session: bool,
}

impl SaveProblem {
    pub(super) fn failed(error: SaveError, editing: bool, persistent: bool) -> Self {
        let mut problem = Self {
            title: "Profile not saved",
            summary: if editing {
                "Your existing profile is unchanged."
            } else {
                "No profile was added."
            },
            reason: error.cause().message(),
            help: "Check write access to the settings folder and available disk space.",
            retry: true,
            session: false,
        };
        match error {
            SaveError::Rejected(_) => {
                problem.retry = false;
                problem.help = "Go back and check the profile settings.";
            }
            SaveError::Write(_) => {}
            SaveError::Credential(cause) if persistent => {
                problem.reason = "Could not save the password in Secret Service.";
                problem.help = match cause {
                    radverk::storage::Error::SecretServiceUnavailable => {
                        "Check that your desktop keyring is unlocked and your D-Bus session is available. Session only keeps the password in memory until exit."
                    }
                    _ => cause.message(),
                };
                problem.session = true;
            }
            SaveError::Credential(_) => {
                problem.help = if cfg!(target_os = "macos") {
                    "Unlock macOS Keychain and allow Radverk to save the password."
                } else {
                    "Check session password storage and try again."
                };
            }
            SaveError::Previous(_) => {
                problem.summary = "Previous settings restored. Could not remove the old password.";
                problem.help = "Unlock your desktop keyring and check the previous entry.";
            }
            SaveError::Cleanup(_) => {
                problem.summary = "The new password may still be in the credential store.";
                problem.help = "Check saved credentials and file permissions before saving again.";
                problem.retry = false;
            }
        }
        problem
    }

    // A lock or load failure cannot establish the previous profile state.
    pub(super) fn unavailable(reason: radverk::storage::Error) -> Self {
        let mut problem = Self {
            title: "Profile not saved",
            summary: "Radverk could not update the profile settings.",
            reason: reason.message(),
            help: "Check file permissions and close other settings editors.",
            retry: true,
            session: false,
        };
        match reason {
            CHANGED => {
                problem.retry = false;
                problem.help = "Reopen Profiles to review the latest saved settings.";
            }
            radverk::storage::Error::WorkerStopped => {
                problem.title = "Profile save status unknown";
                problem.summary = "Check the saved profile before making another change.";
                problem.retry = false;
            }
            _ => {}
        }
        problem
    }

    pub(super) fn saved(reason: &'static str) -> Self {
        Self {
            title: "Profile saved with a warning",
            summary: "The updated profile is saved. Do not repeat the save.",
            reason,
            help: "Check the saved settings and any previous credential in your keyring or Keychain.",
            retry: false,
            session: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{App, Dialog},
        profiles::{Command, Form, NAME, PASSWORD, Panel},
        tests::{key, paint},
    };
    use crossterm::event::{Event, KeyCode::*};

    #[test]
    fn only_a_failed_write_can_claim_the_existing_profile_is_unchanged() {
        let failed = SaveProblem::failed(SaveError::Write("Write denied".into()), true, false);
        assert!(failed.summary.contains("unchanged") && failed.retry && !failed.session);
        let keychain = SaveProblem::failed(
            SaveError::Credential("Keychain access denied".into()),
            false,
            false,
        );
        assert!(keychain.retry && !keychain.session && keychain.summary.contains("No profile"));
        let previous =
            SaveProblem::failed(SaveError::Previous("Keyring locked".into()), true, true);
        assert!(previous.summary.contains("restored") && !previous.session);
        let locked = SaveProblem::unavailable("Settings locked".into());
        assert!(locked.retry && !locked.summary.contains("unchanged"));
    }

    #[test]
    fn incomplete_cleanup_and_uncertain_outcomes_cannot_repeat_the_save() {
        for problem in [
            SaveProblem::failed(SaveError::Cleanup("Check credentials".into()), true, true),
            SaveProblem::unavailable(CHANGED),
            SaveProblem::unavailable(radverk::storage::Error::WorkerStopped),
            SaveProblem::saved("Previous credential still present"),
        ] {
            let mut app = App::new();
            let mut panel = Panel::welcome(Default::default());
            let title = problem.title;
            panel.save_problem = Some(problem);
            app.dialog = Some(Dialog::Profiles(Box::new(panel)));
            let screen = paint(&mut app, 80, 24);
            assert!(screen.contains(title) && !screen.contains("unchanged"));
            assert!(!screen.contains("Enter Retry") && !screen.contains("S Session only"));
            for code in [Enter, Char('s'), Char('y')] {
                key(&mut app, code);
                assert!(!app.busy() && paint(&mut app, 80, 24).contains(title));
            }
            key(&mut app, Esc);
            assert!(paint(&mut app, 80, 24).contains("Welcome to Radverk"));
        }
    }

    #[test]
    fn back_preserves_the_masked_draft_and_ignores_paste_behind_the_error() {
        let mut app = App::new();
        let mut panel = Panel::welcome(Default::default());
        let mut form = Form::new(None, false);
        form.fields[NAME] = "lab".into();
        form.field = PASSWORD;
        form.secret.push_str("synthetic107");
        panel.form = Some(form);
        panel.save_problem = Some(SaveProblem::failed(
            SaveError::Write("Write denied".into()),
            false,
            false,
        ));
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Profile not saved") && screen.contains("Write denied"));
        app.input(Event::Paste("never append".into()));
        key(&mut app, Esc);
        let screen = paint(&mut app, 80, 24);
        assert!(
            screen.contains("lab")
                && screen.contains("••••••••")
                && !screen.contains("synthetic107")
        );
        let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
            panic!()
        };
        assert_eq!(panel.form.as_ref().unwrap().secret.as_str(), "synthetic107");
        assert!(panel.command(Command::Step(1)).is_ok());
    }
}
