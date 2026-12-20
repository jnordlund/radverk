use super::*;
use crate::{query::Review, rows};
use radverk::db::execution::{RowLimit, Transaction};

impl Modal for kind::RowWrite {
    type State = Box<crate::rows::Review>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Review(&mut p.body);
    const JOBS: Jobs<Self::State> = Jobs::Review(|p| &p.body);
    const KEY: Key<Self> = |p, k, _| input::review_key(k, p.body.page);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.write_row(*review);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.row_review(p, r);
}

impl Modal for kind::Approve {
    type State = Box<crate::query::Review>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Review(&mut p.body);
    const JOBS: Jobs<Self::State> = Jobs::Review(|p| &p.body);
    const KEY: Key<Self> = |p, k, _| input::review_key(k, p.body.page);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.approve(*review);
    const DRAW: Draw<Self> = |review, ui, app, r| {
        if review.snapshot.proposal.is_some() {
            let prod = review.snapshot.mode != Mode::Estimate
                && app.sources[app.tab().target].profile.environment == "PROD";
            ui.agent_review(review, r, prod);
        } else {
            ui.query_review(review, r);
        }
    };
}

impl Canvas<'_, '_> {
    pub(super) fn row_review(&mut self, review: &mut rows::Review, r: Rect) {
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

    pub(super) fn agent_review(&mut self, review: &mut Review, r: Rect, prod: bool) {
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
        } else if prod {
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
    }

    fn transaction_review(&mut self, review: &mut Review, r: Rect, control: Transaction) {
        use Transaction::*;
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
    }

    pub(super) fn query_review(&mut self, review: &mut Review, r: Rect) {
        if let Some(control) = review.snapshot.control {
            return self.transaction_review(review, r, control);
        }
        let scope = review.snapshot.selection.map_or_else(
            || "Entire script".into(),
            |(line, col)| format!("Selection from line {line}, column {col}"),
        );
        let large = review.snapshot.limit == RowLimit::Large;
        let (title, description, submit) = match review.snapshot.mode {
            Mode::Run if large => (
                " Run large result · Writes can commit! ",
                format!("{scope} · 100,000 rows/set · 64 MiB total"),
                " y  Run SQL ",
            ),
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
                Mode::Run if large => " SQLCMD · Run large result · Writes can commit! ",
                Mode::Run => " SQLCMD · Review execution ",
                Mode::Estimate => " SQLCMD · Estimated plan ",
                Mode::Profile => " SQLCMD · Query Profiler ",
            }
        } else {
            title
        };
        self.review_sql(&mut review.body, r, title, &description, submit);
    }

    pub(super) fn review_sql(
        &mut self,
        review: &mut crate::query::ReviewBody,
        r: Rect,
        title: &str,
        scope: &str,
        submit: &str,
    ) {
        self.review_with_color(review, r, title, scope, submit, RED);
    }

    pub(super) fn review_with_color(
        &mut self,
        review: &mut crate::query::ReviewBody,
        r: Rect,
        title: &str,
        scope: &str,
        submit: &str,
        accent: Color,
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
                .border_style(ink(accent))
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
            self.put(x, y + i as u16, width, line, ink(accent).bold());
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
        self.button(x + 48, footer, submit, ink(accent).bold(), Confirm);
    }
}
