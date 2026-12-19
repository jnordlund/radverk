use super::*;
use crate::{library, sql_tools};
use radverk::storage::Profile;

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
            display_text(&t.name)
        );
        Self::new(" Transaction status ", body, " Esc Close ", color)
            .with_buttons(Buttons::Transactions(state.actions()))
    }

    pub(super) fn scripts(menu: &scripting::Menu, p: &Profile) -> Self {
        let hint = if menu.job.is_some() {
            "Reading metadata…"
        } else {
            menu.error
                .unwrap_or("Open in a new query tab without running SQL.")
        };
        let body = format!(
            "{} · {} · {}:{} / {}\n{}\n\n{hint}",
            p.environment,
            p.name,
            p.host,
            p.port,
            p.database,
            menu.object.label()
        );
        Self::new(
            " Script as ",
            body,
            " Esc  Close ",
            env_color(&p.environment),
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

    pub(super) fn demo_run(sql: &str) -> Self {
        Self::new(
            " Confirm simulated run · PROD ",
            format!("prod-sql / Demo · PROD\n\n{sql}"),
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
