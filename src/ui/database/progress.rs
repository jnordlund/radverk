use super::*;
use crate::document::Document;

impl Canvas<'_, '_> {
    pub(super) fn database_activity(&mut self, form: &mut Form, area: Rect) {
        let Rect { x, y, width, .. } = area;
        let bottom = area.bottom();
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
                let mut top = y + 9;
                if matches!(form.state, State::Done(Err(_)))
                    && let Some(d) = form.diagnostics.detail()
                {
                    self.diagnostic(x, y + 8, width, d);
                    top = y + 13;
                }
                self.activity(log, Rect::new(x, top, width, bottom - top + 1));
            }
        }
    }

    pub(super) fn database_running(&mut self, form: &Form, area: Rect, cancelling: bool) {
        let Rect { x, y, width, .. } = area;
        let log = form.activity.as_ref().unwrap();
        if form.operation == Operation::Import && !cancelling {
            let (step, duration) = log.current();
            let time = format!("Step {}", elapsed(duration.as_secs()));
            let len = time.width() as u16;
            self.put(area.right() - len, y + 5, len, &time, ink(MINT));
            self.put(
                x,
                y + 5,
                width - len - 1,
                &clip(step, width - len - 1),
                ink(MINT).bold(),
            );
            if let Some((seconds, sample)) = log.quiet() {
                let status = format!(
                    "Last event {} ago · SQL Server · {sample}",
                    elapsed(seconds)
                );
                self.put(x, y + 6, width, &clip(&status, width), ink(GOLD));
            }
        } else {
            let label = if cancelling {
                "Cancelling…"
            } else {
                &log.phase
            };
            self.put(x, y + 5, width, label, ink(MINT).bold());
        }
        let (hint, button) = match form.operation {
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
            Operation::Compare => ("Read only. No changes applied.", " F6  Cancel comparison "),
            Operation::Extract | Operation::Export => (
                "The file is saved after the package has been checked.",
                " F6  Cancel export ",
            ),
        };
        self.put(x, y + 7, width, hint, ink(GOLD));
        if matches!(form.operation, Operation::Import | Operation::Export) {
            self.button(
                area.right() - 27,
                area.y + 4,
                " m Minimize ",
                ink(CYAN),
                crate::provision::Command::Minimize,
            );
            self.button(
                area.right() - 14,
                area.y + 4,
                " y Copy log ",
                ink(CYAN),
                crate::provision::Command::CopyActivity,
            );
        }
        if !cancelling {
            self.button(x, area.bottom(), button, ink(CYAN), Cancel);
        }
    }

    pub(super) fn database_report(
        &mut self,
        form: &Form,
        report: &Document,
        area: Rect,
        scroll: &mut u16,
    ) {
        let Rect { x, y, width, .. } = area;
        let bottom = area.bottom();
        if form.show_activity {
            self.put(
                x,
                y + 5,
                width,
                "Comparison complete · No changes applied",
                ink(MINT),
            );
            self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
            self.button(x, y + 7, " Tab  Report ", ink(CYAN).bold(), ToggleActivity);
            return;
        }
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

    pub(super) fn database_done(
        &mut self,
        form: &Form,
        result: radverk::storage::Result<()>,
        area: Rect,
    ) {
        let Rect { x, y, width, .. } = area;
        let operation = form.operation;
        let (label, color) = match result {
            Ok(()) if operation == Operation::Backup => ("Backup written and verified", MINT),
            Ok(()) if operation == Operation::Restore => ("Database restored", MINT),
            Ok(()) if operation == Operation::Rename => ("Database renamed", MINT),
            Ok(()) if operation == Operation::Delete && form.delete.history => (
                "Database deleted. Backup and restore history cleared.",
                MINT,
            ),
            Ok(()) if operation == Operation::Delete => ("Database deleted", MINT),
            Err(crate::provision::HISTORY_WARNING) => {
                (crate::provision::HISTORY_WARNING.message(), GOLD)
            }
            Ok(()) if operation == Operation::Publish => ("DACPAC published", MINT),
            Ok(()) if operation == Operation::Extract => ("DACPAC exported", MINT),
            Ok(()) if operation == Operation::Export => ("BACPAC exported", MINT),
            Ok(()) if operation == Operation::Import => ("BACPAC imported", MINT),
            Ok(()) => ("Database created", MINT),
            Err(e) => (e.message(), RED),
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
        if form.activity.is_some() {
            self.button(
                area.right() - 14,
                area.y + 4,
                " y Copy log ",
                ink(CYAN),
                crate::provision::Command::CopyActivity,
            );
        }
        self.button(x, area.bottom(), " Enter  Close ", selected(), Dismiss);
    }
}
