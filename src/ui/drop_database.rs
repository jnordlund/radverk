use super::*;
use crate::provision::{DROP_CHOICES, Form};

impl Canvas<'_, '_> {
    pub(super) fn drop_database(
        &mut self,
        form: &mut Form,
        area: Rect,
        target: &str,
        scroll: &mut u16,
    ) {
        let db = form.selected.as_ref().unwrap();
        let Rect { x, y, width, .. } = area;
        let footer = area.bottom() - 1;
        let details = footer - 14;
        let mut prompt = format!(
            "Drop '{}' from '{}'. This action cannot be undone.",
            db.name,
            form.profile.server()
        );
        if target.width() > width as usize {
            prompt = format!("{target}\n{prompt}");
        }
        // The complete target must remain readable even when the table clips a long name.
        let prompt = Paragraph::new(prompt)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let height = details - y;
        let max = prompt.line_count(width).saturating_sub(height as usize) as u16;
        *scroll = (*scroll).min(max);
        self.f
            .render_widget(prompt.scroll((*scroll, 0)), Rect::new(x, y, width, height));

        self.put(x, details, width, "Database Details", ink(FG).bold());
        let owner = width - 30;
        for (left, size, title, value) in [
            (0, owner - 2, "Name", db.name.as_str()),
            (owner, 18, "Owner", db.owner.as_str()),
            (width - 10, 10, "Status", db.status.as_str()),
        ] {
            self.put(x + left, details + 1, size, title, ink(DIM).bold());
            self.put(
                x + left,
                details + 2,
                size,
                &clip(&display_text(value), size),
                ink(FG),
            );
        }
        self.put(
            x,
            details + 4,
            width,
            "Drop Database Options",
            ink(FG).bold(),
        );
        let warning = Color::Rgb(56, 27, 31);
        self.f.render_widget(
            Block::bordered().style(ink(RED).bg(warning)),
            Rect::new(x, footer - 5, width, 3),
        );
        for (index, (row, checked, label, key)) in [
            (
                details + 5,
                form.delete.disconnect,
                "Drop active connections",
                "F3",
            ),
            (
                details + 7,
                form.delete.history,
                "Delete backup and restore history",
                "F4",
            ),
            (
                footer - 4,
                form.acknowledged,
                "I understand this action is permanent and irreversible",
                "",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let focused = form.drop_focus == index;
            let style = if index == 2 {
                ink(RED).bg(warning).bold()
            } else {
                ink(FG)
            };
            let mark = if checked { "x" } else { " " };
            self.put(x + 1, row, 1, if focused { "›" } else { " " }, style);
            self.put(
                x + 2,
                row,
                3,
                &format!("[{mark}]"),
                if checked {
                    ink(FG).bg(Color::Rgb(25, 114, 157)).bold()
                } else {
                    style.fg(CYAN)
                },
            );
            self.put(x + 6, row, width - 8, label, style);
            self.put(x + width - 5, row, 2, key, ink(CYAN));
            self.hits
                .push((Rect::new(x + 1, row, width - 2, 1), DROP_CHOICES[index]));
        }
        self.put(
            x + 6,
            details + 6,
            width - 6,
            if form.delete.disconnect {
                "Disconnect users and roll back open transactions."
            } else {
                "Active connections will block deletion."
            },
            ink(DIM),
        );
        self.put(
            x + 6,
            details + 8,
            width - 6,
            if form.delete.history {
                "Clear history for this name. Backup files are kept."
            } else {
                "Keep backup and restore history."
            },
            ink(DIM),
        );

        let hint = if !form.error.is_empty() {
            form.error
        } else if *scroll < max {
            "↓  Scroll to the end of the target to enable deletion"
        } else if max > 0 {
            "↑  Scroll target    Tab  Next option    Space  Toggle"
        } else {
            "Tab  Next option    Space  Toggle"
        };
        self.put(
            x,
            footer - 1,
            width,
            hint,
            ink(if *scroll < max || !form.error.is_empty() {
                GOLD
            } else {
                DIM
            }),
        );
        self.button(x, footer, " Esc  Cancel ", selected(), Dismiss);
        self.button(x + 17, footer, " s  View SQL ", ink(CYAN), PreviewDrop);
        let drop = " y  Drop Database ";
        let right = x + width - drop.width() as u16;
        form.can_approve = form.acknowledged && *scroll == max && form.error.is_empty();
        if form.can_approve {
            self.button(right, footer, drop, ink(RED).bg(warning).bold(), Confirm);
        } else {
            self.put(right, footer, 18, "    Drop Database ", ink(LINE));
        }
    }
}
