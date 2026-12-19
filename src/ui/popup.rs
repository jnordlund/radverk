use super::*;

impl Canvas<'_, '_> {
    pub(super) fn popup(&mut self, app: &mut App, r: Rect) {
        let Some(dialog) = &app.dialog else {
            let e = &app.tab().editor;
            if app.editing
                && !e.choices.is_empty()
                && let Some(p) = e.cursor()
            {
                let width = (r.width.saturating_mul(2) / 3).clamp(48, 72);
                let x = p.x.min(r.right() - width);
                let height = e.choices.len().min(6) as u16;
                let y = if p.y + height < r.bottom() - 2 {
                    p.y + 1
                } else {
                    p.y.saturating_sub(height)
                };
                let start = (e.choice + 1).saturating_sub(6);
                let label = (width * 2 / 5).min(28);
                for (i, s) in e.choices.iter().enumerate().skip(start).take(6) {
                    let row = Rect::new(x, y + (i - start) as u16, width, 1);
                    self.f.render_widget(Clear, row);
                    let style = if i == e.choice {
                        selected()
                    } else {
                        ink(FG).bg(ROW)
                    };
                    self.f.buffer_mut().set_style(row, style);
                    if i == e.choice {
                        self.put(x, row.y, 1, "›", style);
                    }
                    if i == start && start > 0 {
                        self.put(row.right() - 1, row.y, 1, "↑", style);
                    } else if i == start + 5 && i + 1 < e.choices.len() {
                        self.put(row.right() - 1, row.y, 1, "↓", style);
                    }
                    self.put(x + 1, row.y, label, &clip(&s.label, label), style);
                    let space = width - label - 4;
                    self.put(
                        x + label + 3,
                        row.y,
                        space,
                        &clip(&s.detail, space),
                        style.fg(if i == e.choice { MINT } else { DIM }),
                    );
                    self.hits.push((row, Complete(i)));
                }
            }
            return;
        };
        self.hits.clear();
        let (title, body, action, color) = match dialog {
            Dialog::Agents => {
                app.agents.draw(self.f, r);
                return;
            }
            Dialog::ChangePassword(change) => {
                self.change_password(change, r);
                return;
            }
            #[cfg(target_os = "linux")]
            Dialog::Password(p) => (
                " SQL password · This session only ",
                p.body(&app.sources[p.target].profile),
                " Enter  Sign in ",
                CYAN,
            ),
            Dialog::Profiles(_) => {
                if let Some(Dialog::Profiles(p)) = &mut app.dialog {
                    self.profiles(p, r, !app.sources.is_empty());
                }
                return;
            }
            Dialog::Transactions => {
                use crate::query::TransactionState::*;
                let t = app.tab();
                let (status, color) = match t.transaction_state() {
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
                (" Transaction status ", body, " Esc Close ", color)
            }
            Dialog::Compare(panel) => return self.compare(panel, r),
            Dialog::Columns(panel) => return self.columns(&app.tab().grid, panel, r),
            Dialog::Summary(_, text) => {
                (" Selection summary ", text.clone(), " Enter Close ", MINT)
            }
            Dialog::Palette(panel) => return self.palette(app, panel, r),
            Dialog::Docker(p) => return self.docker(p, r),
            Dialog::Project => return self.project(app, r),
            Dialog::NewCsv(_) => {
                if let Some(Dialog::NewCsv(p)) = &mut app.dialog {
                    self.new_csv(p, r);
                }
                return;
            }
            Dialog::Designer(_) => {
                if let Some(Dialog::Designer(p)) = &mut app.dialog {
                    self.designer(p, r);
                }
                return;
            }
            Dialog::Schema(_) => {
                if let Some(Dialog::Schema(p)) = &mut app.dialog {
                    self.schema_compare(p, r);
                }
                return;
            }
            Dialog::Store(_) => {
                if let Some(Dialog::Store(panel)) = &mut app.dialog {
                    self.store(panel, r);
                }
                return;
            }
            Dialog::Plan(_) => {
                if let Some(Dialog::Plan(panel)) = &mut app.dialog {
                    self.plan_tree(panel, app.tabs[app.current].query.mode, r);
                }
                return;
            }
            Dialog::QuickMenu(menu) => return self.quick_menu(app, menu, r),
            Dialog::Library(panel) => return self.library(app, panel, r),
            Dialog::Layout(split) => return self.layout_dialog(app, *split, r),
            Dialog::Tools(panel) => {
                let results = if app.maximized {
                    Rect::new(0, r.height - 13, r.width, 10)
                } else {
                    app.panels[4]
                };
                return self.editor_tools(panel, results);
            }
            Dialog::Database(_) => {
                if let Some(Dialog::Database(form)) = &mut app.dialog {
                    self.database(r, form, &mut app.dialog_scroll);
                }
                return;
            }
            Dialog::Csv(form) if form.job.is_some() => (
                " Import CSV ",
                "Validating file… No SQL sent.".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::Csv(form) => (
                " Import CSV ",
                format!(
                    "{}\n\nPath   {}▏\n\nUTF-8 · comma or semicolon · exact column names in the header.\nUse NULL for SQL NULL. Empty fields are empty text.\nOmit generated columns. Missing optional fields use defaults.\n\n{}",
                    form.target.label(),
                    input_tail(&form.path, 58),
                    if form.error.is_empty() {
                        "Append rows after review. Ctrl+U clears the path."
                    } else {
                        &form.error
                    }
                ),
                " Enter  Review ",
                if form.error.is_empty() { CYAN } else { GOLD },
            ),
            Dialog::Insert(form) => return self.insert_form(form, r),
            Dialog::PreparingDelete(_) => (
                " Delete row ",
                "Preparing row review…".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::RowWrite(_) => {
                if let Some(Dialog::RowWrite(review)) = &mut app.dialog {
                    use crate::rows::Change;
                    let description;
                    let (title, scope, button) = match &review.change {
                        Change::Delete(..) => (
                            " Confirm row deletion ",
                            "Permanently delete one row. Enter or Esc cancels.",
                            " y  Delete ",
                        ),
                        Change::Insert(_) => (
                            " Confirm row insertion ",
                            "Insert one row. Enter or Esc cancels.",
                            " y  Insert ",
                        ),
                        Change::Import(plan) => {
                            let unit = if plan.count == 1 { "row" } else { "rows" };
                            description = format!(
                                "Append {} {unit} in one transaction. Enter or Esc cancels.",
                                plan.count
                            );
                            (" Confirm CSV import ", description.as_str(), " y  Import ")
                        }
                    };
                    self.review_sql(&mut review.body, r, title, scope, button);
                }
                return;
            }
            Dialog::Cell(d) => (
                " Edit cell ",
                format!(
                    "{}\n{}\n\nOld   {}\nNew   {}\n\n{}",
                    d.destination(),
                    d.label,
                    d.old(),
                    if d.null {
                        "NULL".into()
                    } else {
                        format!("{}▏", d.text)
                    },
                    if d.error.is_empty() {
                        "Ctrl+U clears the value. Ctrl+N toggles SQL NULL."
                    } else {
                        d.error
                    }
                ),
                " Enter  Review ",
                if d.error.is_empty() { CYAN } else { GOLD },
            ),
            Dialog::Write(change) => (
                " Confirm cell update ",
                format!(
                    "{}\n{}\n\nEnter or Esc cancels. Scroll with ↑ ↓.",
                    change.draft.destination(),
                    change.plan.review
                ),
                " y  Update ",
                RED,
            ),
            Dialog::History(panel) => return self.history(app, r, panel),
            Dialog::Export(path) => (
                " Export result ",
                format!(
                    "{}\n\nPath    {path}▏\n\nUse .csv, .json or .xlsx. ~/ starts in your home folder.",
                    app.export_scope()
                ),
                " Enter  Export ",
                if app.tab().grid.partial { GOLD } else { CYAN },
            ),
            Dialog::Scripts(menu) => {
                let p = &app.sources[menu.target].profile;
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
                (
                    " Script as ",
                    body,
                    " Esc  Close ",
                    env_color(&p.environment),
                )
            }
            Dialog::Metadata(_) => {
                if let Some(Dialog::Metadata(panel)) = &mut app.dialog {
                    self.metadata(panel, r);
                }
                return;
            }
            Dialog::Syntax(text) => (
                " ScriptDom · Local syntax ",
                text.clone(),
                " Enter Close ",
                GOLD,
            ),
            Dialog::Quick(p) => (
                " Quick Query ",
                display_text(&format!(
                    "{} · {} / {}\nReading {}…",
                    p.profile.environment, p.profile.name, p.profile.database, p.file
                )),
                " Enter Cancel ",
                CYAN,
            ),
            Dialog::Sqlcmd(_) => (
                " SQLCMD ",
                "Reading scripts… No SQL sent.".into(),
                " Enter Cancel ",
                CYAN,
            ),
            Dialog::SqlcmdError(error) => (
                " SQLCMD · No SQL sent ",
                display_text(error),
                " Enter Close ",
                RED,
            ),
            Dialog::Sql(pending) => (
                " SQL Server · Local analysis ",
                if pending.format {
                    "Formatting SQL…"
                } else {
                    "Finding the current statement…"
                }
                .into(),
                " Enter  Cancel ",
                CYAN,
            ),
            Dialog::Checking(_) => (
                " Export result ",
                "Checking destination…".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::Overwrite(dest) => (
                " Replace existing file? ",
                format!(
                    "{}\n\n{}\n\nThis will replace the file. Enter or Esc cancels.",
                    app.export_scope(),
                    dest.path.display()
                ),
                " y  Replace ",
                RED,
            ),
            Dialog::Profiler(_) => {
                if let Some(Dialog::Profiler(panel)) = &mut app.dialog {
                    self.profiler(r, panel);
                }
                return;
            }
            Dialog::Approve(_) => {
                if let Some(Dialog::Approve(review)) = &mut app.dialog {
                    if review.snapshot.proposal.is_some() {
                        // An agent may append more statements below the fold. Enable
                        // approval only on a page that shows the end of the draft.
                        if let Some(sql) = &review.body.sql {
                            review.body.sql_start = sql.lines.saturating_sub(1);
                        }
                        let estimate = review.snapshot.mode == Mode::Estimate;
                        let (title, scope, submit) = if estimate {
                            (
                                " Agent proposal · Estimated plan ",
                                "Separate session · No execution",
                                " y  Estimate ",
                            )
                        } else if app.sources[app.tabs[app.current].target]
                            .profile
                            .environment
                            == "PROD"
                        {
                            (
                                " Confirm SQL · PROD · Agent proposal ",
                                "New session · Writes can commit!",
                                " y  Run SQL ",
                            )
                        } else {
                            (
                                " Confirm SQL · Agent proposal ",
                                "New session · Writes can commit!",
                                " y  Run SQL ",
                            )
                        };
                        self.review_sql(&mut review.body, r, title, scope, submit);
                        return;
                    }
                    if let Some(control) = review.snapshot.control {
                        use radverk::db::execution::Transaction::*;
                        let (title, scope, submit) = match control {
                            Begin => (
                                " Begin transaction ",
                                "Start a transaction for editor SQL in this tab.",
                                " y  Begin ",
                            ),
                            Commit => (
                                " Commit transaction ",
                                "Save pending changes in this tab's SQL session.",
                                " y  Commit ",
                            ),
                            Rollback => (
                                " Rollback transaction ",
                                "Discard ALL pending changes, including nested transactions.",
                                " y  Rollback ",
                            ),
                        };
                        self.review_sql(&mut review.body, r, title, scope, submit);
                        return;
                    }
                    let scope = review.snapshot.selection.map_or_else(
                        || "Entire script".into(),
                        |(line, col)| format!("Selection from line {line}, column {col}"),
                    );
                    let (title, description, submit) = match review.snapshot.mode {
                        Mode::Run
                            if review.snapshot.limit == radverk::db::execution::RowLimit::Large =>
                        {
                            (
                                " Run large result · Writes can commit! ",
                                format!("{scope} · 100,000 rows/set · 64 MiB total"),
                                " y  Run SQL ",
                            )
                        }
                        Mode::Run => (" Confirm SQL · PROD ", scope, " y  Run SQL "),
                        Mode::Estimate => (
                            " Estimated plan · PROD ",
                            format!("{scope} · Separate session · No execution"),
                            " y  Estimate ",
                        ),
                        Mode::Profile => (
                            " Query Profiler · Run SQL ",
                            format!("Writes can commit! · New session · {scope}"),
                            " y  Profile ",
                        ),
                    };
                    let title = if review.script.is_some() {
                        match review.snapshot.mode {
                            Mode::Run
                                if review.snapshot.limit
                                    == radverk::db::execution::RowLimit::Large =>
                            {
                                " SQLCMD · Run large result · Writes can commit! "
                            }
                            Mode::Run => " SQLCMD · Review execution ",
                            Mode::Estimate => " SQLCMD · Estimated plan ",
                            Mode::Profile => " SQLCMD · Query Profiler ",
                        }
                    } else {
                        title
                    };
                    self.review_sql(&mut review.body, r, title, &description, submit);
                }
                return;
            }
            Dialog::Prod(sql) => (
                " Confirm simulated run · PROD ",
                format!("prod-sql / Demo · PROD\n\n{sql}"),
                " Y  Run simulation ",
                RED,
            ),
            Dialog::Path(save, s) => (
                if *save {
                    " Save SQL as "
                } else {
                    " Open UTF-8 SQL or .sqlproj "
                },
                format!("Path    {s}▏\n\nCtrl+U clears the path."),
                if *save {
                    " Enter  Save "
                } else {
                    " Enter  Open "
                },
                CYAN,
            ),
            Dialog::Objects(panel) => return self.object_search(panel, r),
            Dialog::FindDatabase(s) => (
                " Find database ",
                format!("Name    {s}▏\n\nSearch visible databases."),
                " Enter  Find ",
                CYAN,
            ),
            Dialog::Relations(panel) => return self.relations(app, panel, r),
            Dialog::Server(d) => return self.server_rules(app, d, r),
            Dialog::Filter(s) => (
                " Filter loaded rows ",
                format!("Contains    {s}▏\n\nCtrl+U clears the filter."),
                " Enter  Apply ",
                CYAN,
            ),
            Dialog::Discard(quit)
                if app.tab().query.transaction
                    || *quit && app.tabs.iter().any(|t| t.query.transaction) =>
            {
                (
                    " Open transaction ",
                    format!(
                        "{} will disconnect sessions with open transactions and discard unsaved changes. Review COMMIT or ROLLBACK first.",
                        if *quit {
                            "Quitting"
                        } else {
                            "Closing this tab"
                        }
                    ),
                    " y  Disconnect ",
                    RED,
                )
            }
            Dialog::Discard(quit) => (
                " Discard unsaved SQL? ",
                if *quit {
                    "Quit and lose all edits?"
                } else {
                    "Close this tab and lose its edits?"
                }
                .into(),
                " Y  Discard ",
                GOLD,
            ),
            Dialog::Help(_) => {
                if let Some(Dialog::Help(panel)) = &mut app.dialog {
                    self.help(panel, r);
                }
                return;
            }
        };
        let w = (r.width - 6).min(76);
        let p = Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let lines = p.line_count(w - 6);
        let h = (lines + 6).min((r.height - 2) as usize) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(color))
                .title(title),
            b,
        );
        app.dialog_scroll = app
            .dialog_scroll
            .min(lines.saturating_sub((h - 6) as usize) as u16);
        self.f.render_widget(
            p.scroll((app.dialog_scroll, 0)),
            Rect::new(b.x + 3, b.y + 2, w - 6, h - 6),
        );
        let y = b.bottom() - 3;
        self.button(
            if matches!(dialog, Dialog::Write(_) | Dialog::Csv(_)) {
                b.x + 26
            } else {
                b.right() - 3 - action.width() as u16
            },
            y,
            action,
            ink(color).bold(),
            Confirm,
        );
        if matches!(dialog, Dialog::Transactions) {
            use radverk::db::execution::Transaction::*;
            let mut x = b.x + 3;
            for &action in app.tab().transaction_state().actions() {
                let label = match action {
                    Begin => " b Begin ",
                    Commit => " c Commit ",
                    Rollback => " r Rollback ",
                };
                self.button(x, y, label, ink(CYAN).bold(), ReviewTransaction(action));
                x += label.len() as u16 + 2;
            }
        } else if let Dialog::Scripts(menu) = dialog {
            let mut x = b.x + 3;
            for &action in menu.choices() {
                let label = format!(
                    " {}  {} ",
                    crate::scripting::Menu::shortcut(action),
                    action.label()
                );
                let color = if action == radverk::db::script::Script::Drop {
                    RED
                } else {
                    CYAN
                };
                self.button(x, y, &label, ink(color).bold(), Generate(action));
                x += label.len() as u16 + 2;
            }
        } else {
            self.button(
                b.x + 3,
                y,
                if matches!(dialog, Dialog::Summary(..) | Dialog::Syntax(_)) {
                    " Esc Close "
                } else {
                    " Esc  Cancel "
                },
                selected(),
                Dismiss,
            );
            if let Dialog::Cell(d) = dialog {
                self.button(b.x + 20, y, " Clear ", ink(CYAN), ClearValue);
                self.button(
                    b.x + 29,
                    y,
                    if d.null { " Use value " } else { " Set NULL " },
                    ink(CYAN),
                    ToggleNull,
                );
            }
        }
    }
}
