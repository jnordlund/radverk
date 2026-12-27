use super::*;
use crate::provision::Plan;

impl Canvas<'_, '_> {
    // Only the frame displaying a confirmation button may enable keyboard approval.
    pub(super) fn database_review(
        &mut self,
        form: &Form,
        plan: &Plan,
        area: Rect,
        target: &str,
        scroll: &mut u16,
    ) -> bool {
        let Rect { x, y, width, .. } = area;
        let bottom = area.bottom();
        let (mut body, approve) = self.database_review_text(form, plan, area);
        // Keep the full destination scrollable when it does not fit in the header.
        if target.width() > width as usize {
            body = format!("{target}\n\n{body}");
        }
        let para = Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let top = y + if form.operation == Operation::Publish {
            4
        } else {
            3
        };
        let page = Rect::new(x, top, width, bottom - top - 2);
        let max = para.line_count(width).saturating_sub(page.height as usize) as u16;
        *scroll = (*scroll).min(max);
        self.f.render_widget(para.scroll((*scroll, 0)), page);

        if form.operation == Operation::Delete {
            if max > 0 {
                self.put(x, bottom - 2, width, "↑ ↓  Scroll SQL preview", ink(GOLD));
            }
            self.button(x, bottom, approve, selected(), Dismiss);
            return false;
        }
        if let Plan::Publish(deployment) = plan {
            self.publish_notice(
                area,
                *scroll,
                max,
                deployment.blocked(),
                form.needs_target_check(),
            );
            if !deployment.blocked() && form.needs_target_check() {
                let prompt = if form.typed_target == form.name {
                    "PROD · Enter to verify name · Esc cancels".to_owned()
                } else {
                    format!(
                        "PROD · Type database name   {}▏",
                        input_tail(&form.typed_target, width.saturating_sub(30) as usize)
                    )
                };
                self.put(
                    x,
                    bottom - 2,
                    width,
                    &clip(&prompt, width),
                    ink(GOLD).bold(),
                );
                return false;
            }
            if deployment.blocked() {
                return false;
            }
        } else {
            let hint = if max > 0 {
                "↑ ↓  Scroll review     Enter or Esc cancels."
            } else {
                "Enter or Esc cancels."
            };
            self.put(x, bottom - 2, width, hint, ink(GOLD));
            self.button(x, bottom, CANCEL, selected(), Dismiss);
        }
        if *scroll < max
            && matches!(
                plan,
                Plan::Publish(_)
                    | Plan::Extract(_)
                    | Plan::Compare(..)
                    | Plan::Change(_)
                    | Plan::Restore(_)
                    | Plan::Backup(_)
            )
        {
            self.put(
                x + 22,
                bottom,
                width - 22,
                "Scroll to the end to confirm",
                ink(GOLD),
            );
            return false;
        }
        // Separate the submit target from Review to avoid double-click approval.
        self.button(x + 22, bottom, approve, ink(RED).bold(), Confirm);
        true
    }

    fn publish_notice(&mut self, area: Rect, scroll: u16, max: u16, blocked: bool, checking: bool) {
        let Rect { x, width, .. } = area;
        let bottom = area.bottom();
        if max > 0 {
            self.put(
                x,
                bottom - 1,
                width,
                &format!("↑ ↓  Scroll report · {} / {}", scroll + 1, max + 1),
                ink(DIM),
            );
        }
        self.button(x, bottom, CANCEL, selected(), Dismiss);
        if blocked {
            self.put(
                x,
                bottom - 2,
                width,
                "! Publish blocked · Potential data loss or deployment alert",
                ink(RED).bold(),
            );
        } else if !checking {
            self.put(
                x,
                bottom - 2,
                width,
                "Data loss protection on · Enter or Esc cancels",
                ink(GOLD),
            );
        }
    }

    fn database_review_text(
        &mut self,
        form: &Form,
        plan: &Plan,
        area: Rect,
    ) -> (String, &'static str) {
        let Rect { x, y, width, .. } = area;
        match plan {
            Plan::PreparePublish(_) => unreachable!(),
            Plan::Publish(plan) => {
                let mode = if form.selected.is_some() {
                    "UPDATE"
                } else {
                    "CREATE"
                };
                let destination = format!("{mode}  {}", form.name);
                self.put(
                    x,
                    y + 2,
                    width,
                    &clip(&destination, width),
                    ink(GOLD).bold(),
                );
                let mut report = format!(
                    "Package  {}\n{}",
                    display_text(&plan.path().to_string_lossy()),
                    plan.summary()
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
                    "{}Backup   {}\nFile     {}\nNew DB   {}\n\nVerify, then restore to new files in the server default folders.\nUse trusted backups only. A failure can leave a partial database.",
                    form.sample
                        .as_ref()
                        .map(|s| format!("Docker   {} · AdventureWorks\n", s.name()))
                        .unwrap_or_default(),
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
                    script.as_ref().map_or_else(String::new, |p| format!(
                        "\nSave SQL  {}\nReview before use. The script may drop objects or data.",
                        p.display()
                    ))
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
            Plan::Import(file) => (
                format!(
                    "New DB   {}\nFile     {}\n\nDacFx will create the database and import schema and data.\nUse a trusted file only. A failed import may leave a partial database.",
                    form.name,
                    file.display()
                ),
                " y  Import ",
            ),
            Plan::Change(change) if form.operation == Operation::Delete => {
                (delete_preview(form, change), " Esc  Back ")
            }
            Plan::Change(change) => (
                format!(
                    "Check the old and new names. Open tabs keep their targets.\n\n{}\nSaved profiles are unchanged.",
                    change.statement()
                ),
                " y  Rename ",
            ),
            Plan::Create(sql) => (sql.clone(), " y  Create "),
        }
    }
}

fn delete_preview(form: &Form, change: &radverk::db::provision::Change) -> String {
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
    body
}
