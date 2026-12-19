use super::*;

impl Canvas<'_, '_> {
    pub(super) fn review_sql(
        &mut self,
        review: &mut crate::query::ReviewBody,
        r: Rect,
        title: &str,
        scope: &str,
        submit: &str,
    ) {
        let width = crate::query::REVIEW_WIDTH;
        let w = width + 6;
        let lines = review.sql.as_ref().map_or(1, |sql| sql.lines);
        let total = review.target.lines + lines;
        let h = (total + 7).min(usize::from(r.height - 2)) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(RED))
                .title(title),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 2;
        self.put(x, y - 1, width, scope, ink(CYAN).bold());
        let height = usize::from(h - 7);
        // Keep the destination visible. Exceptionally long profile names
        // scroll off first, keeping the last eight target lines pinned.
        let pinned = review.target.lines.min(8);
        review.top = review.top.min(total.saturating_sub(height));
        let target_top = review.top.min(review.target.lines - pinned);
        let target_height = (review.target.lines - target_top).min(height);
        for (i, (_, line)) in review.target.page(target_top, target_height).enumerate() {
            self.put(x, y + i as u16, width, line, ink(RED).bold());
        }
        let footer = b.bottom() - 3;
        self.button(x, footer, " Esc  Cancel ", selected(), Dismiss);
        let sql_y = y + target_height as u16 + 1;
        let Some(sql) = &review.sql else {
            let status = if review.pending.is_some() {
                "Preparing SQL…"
            } else {
                "Cannot display SQL. Cancel and try again."
            };
            self.put(x, sql_y, width, status, ink(GOLD));
            return;
        };
        review.page = height - pinned;
        let sql_top = review.top - target_top;
        for (i, (_, line)) in sql.page(sql_top, height - target_height).enumerate() {
            self.put(x, sql_y + i as u16, width, line, ink(FG));
        }
        if total > height {
            let range = format!(
                "{}–{} / {}",
                review.top + 1,
                review.top + review.page,
                total - pinned
            );
            self.put(x, footer - 1, width, &range, ink(DIM));
            self.button(x + 16, footer, " Top ", ink(CYAN), ScrollReview(isize::MIN));
            self.button(
                x + 22,
                footer,
                " ↑ PgUp ",
                ink(CYAN),
                ScrollReview(-(review.page as isize)),
            );
            self.button(
                x + 31,
                footer,
                " ↓ PgDn ",
                ink(CYAN),
                ScrollReview(review.page as isize),
            );
            self.button(x + 40, footer, " End ", ink(CYAN), ScrollReview(isize::MAX));
        }
        review.can_approve =
            height > target_height && sql_top + height - target_height > review.sql_start;
        if !review.can_approve {
            self.put(x + 46, footer, 22, "Scroll to review SQL", ink(GOLD));
            return;
        }
        // Stay left of the grid's Delete button even at 80 columns. Changing
        // the panel height can put both buttons on the same terminal row.
        self.button(x + 48, footer, submit, ink(RED).bold(), Confirm);
    }
}
