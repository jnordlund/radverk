use super::*;

impl Canvas<'_, '_> {
    pub(super) fn database(
        &mut self,
        r: Rect,
        form: &mut crate::provision::Form,
        scroll: &mut u16,
    ) {
        use crate::provision::{Operation, Plan, State};
        let p = &form.profile;
        let operation = form.operation;
        let title = match (&form.state, operation) {
            (State::Review { .. }, Operation::Backup) => " Confirm database backup ",
            (State::Review { .. }, Operation::Restore) => " Confirm database restore ",
            (State::Review { .. }, Operation::Extract) => " Confirm DACPAC export ",
            (State::Review { .. }, Operation::Compare) => " Confirm schema comparison ",
            (State::Review { .. }, Operation::Publish) => " Review DACPAC deployment ",
            (_, Operation::Publish) if form.selected.is_some() => {
                " Publish DACPAC · Update existing database "
            }
            (_, Operation::Publish) => " Publish DACPAC · Create new database ",
            (_, Operation::Extract) => " Export DACPAC ",
            (_, Operation::Compare) => " Schema Compare ",
            (_, Operation::Backup) => " Back up database ",
            (_, Operation::Restore) => " Restore database ",
            (State::Review { .. }, Operation::Rename) => " Confirm database rename ",
            (State::Review { .. }, Operation::Delete) => " Drop Database · SQL preview ",
            (_, Operation::Rename) => " Rename database ",
            (_, Operation::Delete) => " Drop Database ",
            (State::Review { .. }, Operation::Export) => " Confirm BACPAC export ",
            (State::Review { .. }, Operation::Import) => " Confirm BACPAC import ",
            (State::Review { .. }, Operation::Create) => " Confirm new database ",
            (_, Operation::Export) => " Export BACPAC ",
            (_, Operation::Import) => " Import BACPAC ",
            (_, Operation::Create) => " New database ",
        };
        let w = (r.width - 6).min(if form.editing_delete() { 96 } else { 82 });
        let h = (r.height - 2).min(if form.activity.is_some() {
            30
        } else if matches!(operation, Operation::Delete | Operation::Publish) {
            24
        } else {
            19
        });
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + if form.editing_delete() { 1 } else { 2 };
        let width = w - 6;
        let bottom = b.bottom() - 3;
        let color = env_color(&p.environment);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(if form.editing_delete() { RED } else { color }))
                .title(title),
            b,
        );
        let target = format!(
            "{} · {} · {}:{} · {}",
            p.environment,
            p.name,
            p.host,
            p.port,
            p.login_label()
        );
        self.put(x, y, width, &clip(&target, width), ink(color).bold());
        if p.trust_server_certificate {
            self.put(
                x,
                y + 1,
                width,
                "Local TLS certificate unchecked",
                ink(GOLD),
            );
        }
        let cancel = " Esc  Cancel ";
        form.can_approve = false;
        if form.editing_delete() {
            self.drop_database(
                form,
                Rect::new(x, y + 2, width, bottom - y),
                &target,
                scroll,
            );
            return;
        }
        if let Some(log) = &mut form.activity {
            let time = elapsed(log.seconds());
            self.put(
                x + width - time.width() as u16,
                y + 3,
                width,
                &time,
                ink(GOLD).bold(),
            );
            if form.show_activity {
                self.put(
                    x,
                    y + 3,
                    width - 20,
                    &clip(&form.name, width - 20),
                    ink(FG).bold(),
                );
                self.activity(log, Rect::new(x, y + 9, width, bottom - y - 8));
            }
        }
        match &form.state {
            State::Inspecting(_, start) => {
                self.put(
                    x,
                    y + 4,
                    width,
                    &format!(
                        "Reading backup header from SQL Server…   {}",
                        elapsed(start.elapsed().as_secs())
                    ),
                    ink(MINT),
                );
                self.button(x, bottom, cancel, selected(), Dismiss);
            }
            State::Edit => {
                let mut field = |row, label, value: &str, file| {
                    let active = file == form.editing_file;
                    let style = if active { selected() } else { ink(FG).bg(ROW) };
                    self.put(x, row, 11, label, ink(if active { MINT } else { DIM }));
                    let text = input_tail(value, (width - 15) as usize);
                    let cursor = if active { "▏" } else { "" };
                    let area = Rect::new(x + 11, row, width - 11, 1);
                    self.f.buffer_mut().set_style(area, style);
                    self.put(area.x, row, area.width, &format!(" {text}{cursor}"), style);
                    self.hits
                        .push((Rect::new(x, row, width, 1), DatabaseField(file)));
                };
                let hint = match operation {
                    Operation::Publish => {
                        field(y + 3, "DACPAC", &form.file, true);
                        let update = form.selected.is_some();
                        if update {
                            self.put(
                                x,
                                y + 5,
                                width,
                                &clip(&format!("Update     {}", form.name), width),
                                ink(GOLD).bold(),
                            );
                        } else {
                            field(y + 5, "New DB", &form.name, false);
                        }
                        self.button(
                            x,
                            y + 7,
                            if update {
                                " F3  Create new "
                            } else {
                                " F3  Update selected "
                            },
                            ink(CYAN),
                            TogglePublishMode,
                        );
                        if !update {
                            self.put(x + 24, y + 7, width - 24, "Tab  Switch field", ink(DIM));
                        }
                        "Trusted schema packages only. Review does not apply changes."
                    }
                    Operation::Delete => unreachable!(),
                    Operation::Rename => {
                        field(y + 8, "New name", &form.name, false);
                        let db = &form.selected.as_ref().unwrap().name;
                        self.f.render_widget(
                            Paragraph::new(format!("Database   {db}"))
                                .wrap(Wrap { trim: false })
                                .style(ink(FG).bold()),
                            Rect::new(x, y + 3, width, 5),
                        );
                        "Use a new name. Existing connections will not be forced closed."
                    }
                    Operation::Extract
                    | Operation::Compare
                    | Operation::Backup
                    | Operation::Export => {
                        let backup = operation == Operation::Backup;
                        field(
                            y + 5,
                            if backup {
                                "Server file"
                            } else if operation == Operation::Compare {
                                "DACPAC"
                            } else {
                                "Save to"
                            },
                            &form.file,
                            true,
                        );
                        if operation == Operation::Compare {
                            field(y + 7, "Save SQL", &form.script, false);
                        }
                        self.put(
                            x,
                            y + 3,
                            11,
                            if operation == Operation::Compare {
                                "Target"
                            } else {
                                "Source"
                            },
                            ink(DIM),
                        );
                        self.put(
                            x + 12,
                            y + 3,
                            width - 12,
                            &clip(&form.name, width - 12),
                            ink(FG).bold(),
                        );
                        if operation != Operation::Compare {
                            self.put(
                            x,
                            y + 7,
                            width,
                            if backup {
                                "Absolute path on SQL Server, inside the container if using Docker."
                            } else {
                                "Ctrl+U  Clear     ~/  Home directory"
                            },
                            ink(DIM),
                        );
                        }
                        if backup {
                            "Choose a new .bak file. The server must be able to write there."
                        } else {
                            match operation {
                                Operation::Compare => {
                                    "Trusted .dacpac only. Tab to save an optional .sql script."
                                }
                                Operation::Extract => {
                                    "Choose a new .dacpac file. Schema only, without table data."
                                }
                                _ => {
                                    "Choose a new .bacpac file. Existing files are never replaced."
                                }
                            }
                        }
                    }
                    Operation::Import | Operation::Restore => {
                        let restore = operation == Operation::Restore;
                        field(
                            y + 3,
                            if restore { "Server file" } else { "File" },
                            &form.file,
                            true,
                        );
                        field(y + 5, "Database", &form.name, false);
                        self.put(
                            x,
                            y + 7,
                            width,
                            if restore {
                                "Tab  Switch field     Ctrl+U  Clear     Enter  Read backup header"
                            } else {
                                "Tab  Switch field     Ctrl+U  Clear     ~/  Home directory"
                            },
                            ink(DIM),
                        );
                        if restore {
                            "Trusted .bak on SQL Server's local disk. Use a new database name."
                        } else {
                            "Use a new database name. Existing databases are never replaced."
                        }
                    }
                    Operation::Create => {
                        field(y + 3, "Database", &form.name, false);
                        "Use a new database name. Existing databases are never replaced."
                    }
                };
                self.put(x, y + 9, width, hint, ink(FG));
                self.put(x, y + 10, width, form.error, ink(GOLD));
                self.button(x, bottom, cancel, selected(), Dismiss);
                self.button(
                    b.right() - 19,
                    bottom,
                    if operation == Operation::Restore {
                        " Enter  Inspect "
                    } else {
                        " Enter  Review "
                    },
                    ink(CYAN).bold(),
                    Confirm,
                );
            }
            State::Review { plan } => {
                let (mut body, approve) = match plan {
                    Plan::PreparePublish(_) => unreachable!(),
                    Plan::Publish(plan) => {
                        let mode = if form.selected.is_some() { "UPDATE" } else { "CREATE" };
                        let destination = format!("{mode}  {}", form.name);
                        self.put(x, y + 2, width, &clip(&destination, width), ink(GOLD).bold());
                        let mut report = format!(
                            "Package  {}\n{}",
                            display_text(&plan.path().to_string_lossy()), plan.summary()
                        );
                        if destination.width() > width as usize {
                            report = format!("{destination}\n{report}");
                        }
                        (report, " y  Publish DACPAC ")
                    }
                    Plan::Backup(plan) => (
                        format!(
                            "{}\n\nFull copy-only backup on SQL Server. Verify after writing.\nKeep this file private. It contains database contents.",
                            plan.statement()
                        ),
                        " y  Backup ",
                    ),
                    Plan::Restore(plan) => (
                        format!(
                            "Backup   {}\nFile     {}\nNew DB   {}\n\nVerify, then restore to new files in the server default folders.\nUse trusted backups only. A failure can leave a partial database.",
                            plan.description(),
                            form.file,
                            form.name
                        ),
                        " y  Restore ",
                    ),
                    Plan::Extract(file) => (
                        format!(
                            "Source   {}\nSave to  {}\n\nExport schema only. No table data. Keep the file private.",
                            form.name,
                            file.display()
                        ),
                        " y  Export ",
                    ),
                    Plan::Compare(file, script) => (
                        format!(
                            "Source   {}\nTarget   {}\n\nCompare a trusted DACPAC. No changes will be applied.{}",
                            file.display(),
                            form.name,
                            script.as_ref().map_or(String::new(),|p|format!("\nSave SQL  {}\nReview before use. The script may drop objects or data.",p.display()))
                        ),
                        " y  Compare ",
                    ),
                    Plan::Export(file) => (
                        format!(
                            "Source   {}\nSave to  {}\n\nExport schema and data from the entire database.\nFor consistent data, pause writes or use a consistent copy.\nThe file may contain sensitive data. Keep it private.",
                            form.name,
                            file.display()
                        ),
                        " y  Export ",
                    ),
                    Plan::Import(sql, file) => (
                        format!(
                            "{sql}\n\nFile     {}\n\nImport schema and data from a trusted file only.\nFailure or cancellation may leave a partial database.",
                            file.display()
                        ),
                        " y  Import ",
                    ),
                    Plan::Change(change) if operation == Operation::Delete => {
                        let mut body = String::from("Permanent deletion. All data in this database will be lost.\n");
                        if form.delete.disconnect {
                            body.push_str("Disconnect all users and roll back open transactions.\n");
                        } else {
                            body.push_str("Active connections will block deletion.\n");
                        }
                        if change.history_statement().is_some() {
                            body.push_str("Delete all history for this database name. Keep backup files.\n");
                        } else {
                            body.push_str("Keep backup and restore history.\n");
                        }
                        body.push('\n');
                        body.push_str(change.statement());
                        if let Some(history) = change.history_statement() {
                            body.push_str("\n\nAfter successful deletion only\n");
                            body.push_str(history);
                        }
                        body.push_str("\nSaved profiles are unchanged.");
                        (body, " Esc  Back ")
                    }
                    Plan::Change(change) => (
                        format!("Check the old and new names. Open tabs keep their targets.\n\n{}\nSaved profiles are unchanged.",change.statement()),
                        " y  Rename ",
                    ),
                    Plan::Create(sql) => (sql.clone(), " y  Create "),
                };
                // Keep the full destination scrollable when it does not fit in the header.
                if target.width() > width as usize {
                    body = format!("{target}\n\n{body}");
                }
                let para = Paragraph::new(body)
                    .wrap(Wrap { trim: false })
                    .style(ink(FG));
                let top = if operation == Operation::Publish {
                    y + 4
                } else {
                    y + 3
                };
                let area = Rect::new(x, top, width, bottom - top - 2);
                let max = para.line_count(width).saturating_sub(area.height as usize) as u16;
                *scroll = (*scroll).min(max);
                self.f.render_widget(para.scroll((*scroll, 0)), area);
                if let Plan::Publish(plan) = plan {
                    if max > 0 {
                        self.put(
                            x,
                            bottom - 1,
                            width,
                            &format!("↑ ↓  Scroll report · {} / {}", *scroll + 1, max + 1),
                            ink(DIM),
                        );
                    }
                    self.button(x, bottom, cancel, selected(), Dismiss);
                    if plan.blocked() {
                        self.put(
                            x,
                            bottom - 2,
                            width,
                            "! Publish blocked · Potential data loss or deployment alert",
                            ink(RED).bold(),
                        );
                        return;
                    }
                    self.put(
                        x,
                        bottom - 2,
                        width,
                        "Data loss protection on · Enter or Esc cancels",
                        ink(GOLD),
                    );
                    if *scroll < max {
                        self.put(
                            x + 22,
                            bottom,
                            width - 22,
                            "Scroll to the end to confirm",
                            ink(GOLD),
                        );
                    } else {
                        form.can_approve = true;
                        self.button(x + 22, bottom, approve, ink(RED).bold(), Confirm);
                    }
                    return;
                }
                if operation == Operation::Delete {
                    if max > 0 {
                        self.put(x, bottom - 2, width, "↑ ↓  Scroll SQL preview", ink(GOLD));
                    }
                    self.button(x, bottom, approve, selected(), Dismiss);
                    return;
                }
                self.put(
                    x,
                    bottom - 2,
                    width,
                    if max > 0 {
                        "↑ ↓  Scroll review     Enter or Esc cancels."
                    } else {
                        "Enter or Esc cancels."
                    },
                    ink(GOLD),
                );
                self.button(x, bottom, cancel, selected(), Dismiss);
                if matches!(
                    plan,
                    Plan::Extract(_)
                        | Plan::Compare(..)
                        | Plan::Change(_)
                        | Plan::Restore(_)
                        | Plan::Backup(_)
                ) && *scroll < max
                {
                    self.put(
                        x + 22,
                        bottom,
                        width - 22,
                        "Scroll to the end to confirm",
                        ink(GOLD),
                    );
                    return;
                }
                form.can_approve = true;
                // Separate the submit target from Review to avoid double-click approval.
                self.button(x + 22, bottom, approve, ink(RED).bold(), Confirm);
            }
            State::Running { stop, .. } => {
                let label = if stop.is_cancelled() {
                    "Cancelling…"
                } else {
                    &form.activity.as_ref().unwrap().phase
                };
                self.put(x, y + 5, width, label, ink(MINT).bold());
                let (hint, button) = match operation {
                    Operation::Publish if form.preparing => {
                        ("Read only. No changes applied.", " F6  Cancel review ")
                    }
                    Operation::Publish => (
                        "Cancellation may leave partial changes. Check the target.",
                        " F6  Cancel publish ",
                    ),
                    Operation::Create | Operation::Rename | Operation::Delete => return,
                    Operation::Backup => (
                        "Cancellation may leave a partial backup on the server.",
                        " F6  Cancel backup ",
                    ),
                    Operation::Restore => (
                        "Cancellation may leave a partial database.",
                        " F6  Cancel restore ",
                    ),
                    Operation::Import => (
                        "Cancellation can leave a partial database.",
                        " F6  Cancel import ",
                    ),
                    Operation::Compare => {
                        ("Read only. No changes applied.", " F6  Cancel comparison ")
                    }
                    Operation::Extract | Operation::Export => (
                        "The file is saved after the package has been checked.",
                        " F6  Cancel export ",
                    ),
                };
                self.put(x, y + 7, width, hint, ink(GOLD));
                if !stop.is_cancelled() {
                    self.button(x, bottom, button, ink(CYAN), Cancel);
                }
            }
            State::Report(_) if form.show_activity => {
                self.put(
                    x,
                    y + 5,
                    width,
                    "Comparison complete · No changes applied",
                    ink(MINT),
                );
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
                self.button(x, y + 7, " Tab  Report ", ink(CYAN).bold(), ToggleActivity);
            }
            State::Report(report) => {
                self.button(
                    x + width - 16,
                    bottom,
                    " Tab  Activity ",
                    ink(CYAN).bold(),
                    ToggleActivity,
                );
                self.put(
                    x,
                    y + 2,
                    width,
                    &clip(&format!("Target   {}", form.name), width),
                    ink(FG).bold(),
                );
                self.put(
                    x,
                    y + 3,
                    width,
                    &clip(&format!("Source   {}", form.file), width - 20),
                    ink(DIM),
                );
                let height = usize::from(bottom - y - 6);
                let top = usize::from(*scroll).min(report.lines.saturating_sub(height));
                *scroll = top as u16;
                for (i, (_, line)) in report.page(top, height).enumerate() {
                    self.put(x, y + 5 + i as u16, width, line, ink(FG));
                }
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
                self.put(
                    x + 16,
                    bottom,
                    width - 16,
                    &format!(
                        "↑ ↓  {}/{}   No changes applied",
                        (top + height).min(report.lines),
                        report.lines
                    ),
                    ink(MINT),
                );
            }
            State::Done(result) => {
                let (label, color) = match result {
                    Ok(()) if operation == Operation::Backup => {
                        ("Backup written and verified", MINT)
                    }
                    Ok(()) if operation == Operation::Restore => ("Database restored", MINT),
                    Ok(()) if operation == Operation::Rename => ("Database renamed", MINT),
                    Ok(()) if operation == Operation::Delete && form.delete.history => (
                        "Database deleted. Backup and restore history cleared.",
                        MINT,
                    ),
                    Ok(()) if operation == Operation::Delete => ("Database deleted", MINT),
                    Err(crate::provision::HISTORY_WARNING) => {
                        (crate::provision::HISTORY_WARNING, GOLD)
                    }
                    Ok(()) if operation == Operation::Publish => ("DACPAC published", MINT),
                    Ok(()) if operation == Operation::Extract => ("DACPAC exported", MINT),
                    Ok(()) if operation == Operation::Export => ("BACPAC exported", MINT),
                    Ok(()) if operation == Operation::Import => ("BACPAC imported", MINT),
                    Ok(()) => ("Database created", MINT),
                    Err(e) => (*e, RED),
                };
                if form.activity.is_none() {
                    self.put(x, y + 3, width, &clip(&form.name, width), ink(FG));
                }
                self.f.render_widget(
                    Paragraph::new(label)
                        .wrap(Wrap { trim: false })
                        .style(ink(color).bold()),
                    Rect::new(x, y + 5, width, 3),
                );
                if matches!(
                    operation,
                    Operation::Extract | Operation::Export | Operation::Backup | Operation::Restore
                ) && result.is_ok()
                {
                    self.put(x, y + 7, width, &clip(&form.file, width), ink(FG));
                }
                if form.can_retry_delete() {
                    self.button(
                        x,
                        y + 7,
                        " r  Review delete options ",
                        ink(CYAN).bold(),
                        DeleteOptions,
                    );
                }
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
            }
        }
    }
}
