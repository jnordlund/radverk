use super::*;
use crate::{
    library,
    object_search::{DatabaseSearch, DatabaseSearchState},
    sql_tools,
};
use radverk::storage::Profile;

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

impl Modal for kind::TargetDetails {
    type State = ();
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| {
        use crossterm::event::{KeyCode::Char, KeyEventKind};
        if k.kind == KeyEventKind::Press && k.modifiers.is_empty() {
            match k.code {
                Char('m') => return Some(Messages),
                Char('p') => return Some(PlanTree),
                Char('h') => return Some(History),
                Char('r') => return Some(ReviewRerun),
                _ => {}
            }
        }
        input::message_key(k, scroll)
    };
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if matches!(action, Messages | History | PlanTree | ReviewRerun) {
            if app.tab().query.outcome.is_some()
                && (action != PlanTree || app.tab().has_plan())
                && (action != ReviewRerun || app.can_rerun())
            {
                app.dialog = None;
                app.act(action);
            }
        } else {
            app.prompt_action(action)
        }
    });
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let target = TargetLine::active(app);
        let source =
            TargetLine::result(app).map_or_else(|| "No recorded result".into(), |s| s.text);
        let mut body = format!("Active SQL tab\n{}\n\nResults\n{source}", target.text);
        let t = &app.tabs[app.current];
        if t.query.outcome.is_some() {
            let rows = t.query.sets.iter().map(|g| g.rows.len()).sum::<usize>()
                + if t.query.sets.is_empty() {
                    0
                } else {
                    t.grid.rows.len()
                };
            let size = t.query.origin.as_ref().map_or_else(
                || "Size unknown".into(),
                |o| format!("{} bytes retained", o.retained_bytes),
            );
            let warnings = t.query.review.warning_count();
            body.push_str(&format!(
                "\n{} · {} ms · {rows} rows · {size}\n{warnings} warnings · {}",
                t.status, t.ms, t.query.submitted_scope
            ));
            if t.query.lost || t.query.transaction {
                body.push_str(if t.query.lost {
                    " · Session lost"
                } else {
                    " · Open transaction"
                });
            }
        }
        if let Some(selected) = app.sources.get(app.target) {
            let p = &selected.profile;
            body.push_str(&format!(
                "\n\nSelected connection for new tabs\n{}\n{}\nObjects · {} · {}",
                TargetLine::new(p, &p.database).text,
                crate::profiles::authentication(p),
                selected.schema_check().label(),
                selected.status
            ));
        }
        if let Some(s) = app.sources.get(app.target) {
            let p = &s.profile;
            let tls = if p.server_certificate.is_some() {
                "Pinned leaf"
            } else if p.trust_server_certificate {
                "Certificate unchecked"
            } else {
                "System verification"
            };
            body.push_str(&format!("\nTLS · {tls} · F4 View certificate"));
            if p.kerberos {
                body.push_str("\nKerberos · F2 Check local ticket and account");
            }
            if p.entra.is_some() {
                body.push_str(if radverk::entra::signed_in(p) {
                    "\nEntra · Signed in"
                } else {
                    "\nEntra · Sign-in needed · F2 in Connections"
                });
            }
        }
        let sharing = app
            .sharing_label()
            .unwrap_or_else(|| format!("Check session access with {}", app.assigned_keys()[3]));
        body.push_str(&format!("\n\nAgents · {}", display_text(&sharing)));
        let message = Message::new(
            " Run target and result origin ",
            body,
            " Enter Close ",
            target.color,
        )
        .with_buttons(Buttons::Close);
        ui.message(r, &mut app.dialog_scroll, message);
        if t.query.outcome.is_some() {
            let x = r.x + r.width.saturating_sub(72) / 2;
            let y = r.bottom() - 1;
            ui.button(x, y, " m Messages ", ink(CYAN), Messages);
            ui.button(x + 14, y, " h History ", ink(CYAN), History);
            if t.has_plan() {
                ui.button(x + 27, y, " p Plan ", ink(CYAN), PlanTree);
            }
            if app.can_rerun() {
                ui.button(x + 37, y, " r Review rerun ", ink(GOLD), ReviewRerun);
            }
        }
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
                crossterm::event::KeyCode::Left => return Some(TxStep(-1)),
                crossterm::event::KeyCode::Right => return Some(TxStep(1)),
                Char('o') => return Some(TxOpen),
                Char('x') => return Some(TxCopy),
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
        if let TxStep(d) = action {
            let tab = app.active();
            tab.query.tx_cursor = tab
                .query
                .tx_cursor
                .saturating_add_signed(d)
                .min(tab.tx_log.len().saturating_sub(1));
            app.dialog_scroll = 0;
        } else if matches!(action, TxOpen | TxCopy) {
            let t = app.tab();
            if let Some(sql) = t
                .tx_log
                .iter()
                .rev()
                .nth(t.query.tx_cursor)
                .and_then(|e| e.sql.clone())
            {
                let target = t.target;
                app.dialog = None;
                if action == TxCopy {
                    app.copy_name(sql)
                } else {
                    app.sidebar_draft(target, "Transaction SQL", &sql)
                }
            }
        } else if let ReviewTransaction(cmd) = action {
            app.review_transaction(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::transactions(app);
        ui.message(r, &mut app.dialog_scroll, message);
        let t = app.tab();
        if let Some(entry) = t.tx_log.iter().rev().nth(t.query.tx_cursor) {
            let x = (r.width - 72) / 2;
            let y = r.bottom() - 1;
            ui.button(x, y, " ← Newer ", ink(CYAN), TxStep(-1));
            ui.button(x + 10, y, " → Older ", ink(CYAN), TxStep(1));
            if entry.sql.is_some() {
                ui.button(x + 21, y, " o Open copy ", ink(CYAN), TxOpen);
                ui.button(x + 36, y, " x Copy SQL ", ink(CYAN), TxCopy);
            }
        }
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
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_quick);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.paste(&s);
    const ACTION: Actions<Self::State> = Actions::Local(|p, a| {
        if let QuickField(i) = a
            && i < p.fields.len()
        {
            p.cursor = i;
        }
        ModalOutcome::prompt(a)
    });
    const SUBMIT: fn(&mut App, Self::State) = |app, p| app.prepare_quick(*p);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        if !p.busy() {
            return ui.parameters(p, r);
        }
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
    type State = DatabaseSearch;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterSources(
        |p| p.state == DatabaseSearchState::Waiting,
        App::poll_database_search,
    );
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(p.edit()));
    const PASTE: Paste<Self> = |p, text| input::paste_text(p.edit(), &text);
    const SUBMIT: fn(&mut App, Self::State) = App::find_database;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::find_database(p, app);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Message {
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
        use std::fmt::Write;
        let mut body = body;
        if let Some(start) = t.query.tx_since {
            let _ = write!(
                body,
                "\n{}Open for {} s · depth and XACT_STATE checked on Commit",
                if t.tx_overdue(
                    app.settings
                        .seconds(app.settings_id(), crate::settings::Item::Warn)
                ) {
                    "LONG · "
                } else {
                    ""
                },
                start.elapsed().as_secs()
            );
        }
        let open = app
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.query.transaction)
            .map(|(i, _)| (i + 1).to_string())
            .collect::<Vec<_>>();
        if !open.is_empty() {
            let _ = write!(body, "\nOpen in tabs  {}", open.join(", "));
        }
        if let Some(entry) = t.tx_log.iter().rev().nth(t.query.tx_cursor) {
            let _ = write!(
                body,
                "\n\nRecent submissions · {} of {} · newest first\n{}",
                t.query.tx_cursor + 1,
                t.tx_log.len(),
                display_text(&entry.summary)
            );
        }
        Self::new(
            " Transaction status ",
            body,
            " Esc Close ",
            if t.tx_overdue(
                app.settings
                    .seconds(app.settings_id(), crate::settings::Item::Warn),
            ) {
                RED
            } else {
                color
            },
        )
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
            " Checking SQL ",
            "Reading scripts… No SQL sent.".into(),
            " Enter Cancel ",
            CYAN,
        )
    }

    pub(super) fn sqlcmd_error(error: &str) -> Self {
        Self::new(
            if error.starts_with("Quick Query") {
                " Quick Query · No SQL sent "
            } else {
                " SQLCMD · No SQL sent "
            },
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

    pub(super) fn find_database(search: &DatabaseSearch, app: &App) -> Self {
        let hint = match &app.databases {
            Some(dbs) if dbs.job.is_some() && search.state == DatabaseSearchState::Waiting => {
                "Loading databases… Search will run when the list is ready."
            }
            Some(dbs) if dbs.entries.is_empty() => dbs.status,
            _ if search.state == DatabaseSearchState::NoMatch => "No matching database",
            _ => "Search visible databases.",
        };
        Self::new(
            " Find database ",
            format!("Name    {}▏\n\n{hint}", search.name),
            " Enter  Find ",
            CYAN,
        )
    }
}
