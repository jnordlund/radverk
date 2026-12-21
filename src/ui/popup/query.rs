use super::*;
use crate::{library, sql_tools};
use radverk::storage::Profile;

#[cfg(target_os = "linux")]
impl Modal for kind::Password {
    type State = crate::password::Prompt;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(radverk::storage::Secret::new(text));
    const SUBMIT: fn(&mut App, Self::State) = App::accept_password;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::password(p, &app.sources[p.target].profile);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Transactions {
    type State = ();
    type Screen = crate::query::TransactionState;
    const SCREEN: ScreenKey<Self> = |_, app| app.tab().transaction_state();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| {
        use crossterm::event::{KeyCode::Char, KeyEventKind};
        if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
            match k.code {
                Char('b') => return Some(ReviewTransaction(Transaction::Begin)),
                Char('c') => return Some(ReviewTransaction(Transaction::Commit)),
                Char('r') => return Some(ReviewTransaction(Transaction::Rollback)),
                _ => {}
            }
        }
        input::message_key(k, scroll)
    };
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let ReviewTransaction(cmd) = action {
            app.review_transaction(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::transactions(app);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Sql {
    type State = crate::sql_tools::Pending;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|_| true, App::poll_sql_tool);
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::sql(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Sqlcmd {
    type State = Option<crate::workspace::Job<Result<crate::query::Review, String>>>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|_| true, App::poll_sqlcmd);
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::sqlcmd();
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::SqlcmdError {
    type State = String;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::sqlcmd_error(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Syntax {
    type State = String;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::syntax(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Scripts {
    type State = Box<crate::scripting::Menu>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|p| p.job.is_some(), App::poll_script);
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let Generate(cmd) = action {
            app.generate_script(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::scripts(p, &app.sources[p.target].profile);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Quick {
    type State = Box<crate::library::quick::Pending>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|_| true, App::poll_quick);
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::quick(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Prod {
    type State = String;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::confirmation_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = App::execute_demo;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::demo_run(p, demo::TARGETS[app.tab().target].1);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::FindDatabase {
    type State = String;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(p));
    const PASTE: Paste<Self> = |p, text| input::paste_text(p, &text);
    const SUBMIT: fn(&mut App, Self::State) = |app, name| app.find_database(&name);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::find_database(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Message {
    #[cfg(target_os = "linux")]
    pub(super) fn password(p: &crate::password::Prompt, profile: &Profile) -> Self {
        Self::new(
            " SQL password · This session only ",
            p.body(profile),
            " Enter  Sign in ",
            CYAN,
        )
    }

    pub(super) fn transactions(app: &App) -> Self {
        use crate::query::TransactionState::*;
        let t = app.tab();
        let state = t.transaction_state();
        let (status, color) = match state {
            Ready => (
                "No open transaction. Begin applies to SQL run in this tab.",
                CYAN,
            ),
            Open => (
                "Open transaction. Commit requires one committable level.\nRollback discards all levels in this session.",
                GOLD,
            ),
            Busy => ("Request in progress. Check again when it finishes.", DIM),
            Unavailable => (
                "Previews and diagnostics use separate sessions. Open a query tab.",
                DIM,
            ),
            Closed => ("Session closed. Open a new query tab.", GOLD),
            Unknown => (
                "Session unavailable. Outcome unknown. Verify changes separately.",
                RED,
            ),
        };
        let body = format!(
            "{}\nTab {} · {}\n\n{status}",
            display_text(&app.query_target()),
            app.current + 1,
            app.tab_label(app.current)
        );
        Self::new(" Transaction status ", body, " Esc Close ", color)
            .with_buttons(Buttons::Transactions(state.actions()))
    }

    pub(super) fn scripts(menu: &scripting::Menu, p: &Profile) -> Self {
        let hint = if menu.job.is_some() {
            "Reading metadata…"
        } else {
            menu.error
                .as_deref()
                .unwrap_or("Open in a new query tab without running SQL.")
        };
        let body = format!(
            "{} · {} · {} / {}\n{}\n\n{hint}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database,
            menu.object.label()
        );
        Self::new(
            " Script as ",
            body,
            " Esc  Close ",
            env_color(p.environment),
        )
        .with_buttons(Buttons::Scripts(menu.choices()))
    }

    pub(super) fn syntax(text: &str) -> Self {
        Self::new(
            " ScriptDom · Local syntax ",
            text.into(),
            " Enter Close ",
            GOLD,
        )
        .with_buttons(Buttons::Close)
    }

    pub(super) fn quick(p: &library::quick::Pending) -> Self {
        Self::new(
            " Quick Query ",
            display_text(&format!(
                "{} · {} / {}\nReading {}…",
                p.profile.environment, p.profile.name, p.profile.database, p.file
            )),
            " Enter Cancel ",
            CYAN,
        )
    }

    pub(super) fn sqlcmd() -> Self {
        Self::new(
            " SQLCMD ",
            "Reading scripts… No SQL sent.".into(),
            " Enter Cancel ",
            CYAN,
        )
    }

    pub(super) fn sqlcmd_error(error: &str) -> Self {
        Self::new(
            " SQLCMD · No SQL sent ",
            display_text(error),
            " Enter Close ",
            RED,
        )
    }

    pub(super) fn sql(pending: &sql_tools::Pending) -> Self {
        Self::new(
            " SQL Server · Local analysis ",
            if pending.format {
                "Formatting SQL…"
            } else {
                "Finding the current statement…"
            }
            .into(),
            " Enter  Cancel ",
            CYAN,
        )
    }

    pub(super) fn demo_run(sql: &str, server: &str) -> Self {
        Self::new(
            " Confirm simulated run · PROD ",
            format!("{server} / Demo · PROD\n\n{sql}"),
            " Y  Run simulation ",
            RED,
        )
    }

    pub(super) fn find_database(s: &str) -> Self {
        Self::new(
            " Find database ",
            format!("Name    {s}▏\n\nSearch visible databases."),
            " Enter  Find ",
            CYAN,
        )
    }
}
