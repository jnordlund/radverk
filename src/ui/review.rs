use super::*;
use crate::{query::Review, rows};
use radverk::db::execution::{RowLimit, Transaction};

impl Modal for kind::RowWrite {
    type State = Box<crate::rows::Review>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Review(&mut p.body);
    const JOBS: Jobs<Self::State> = Jobs::Review(|p| &p.body);
    const KEY: Key<Self> = |p, k, _| {
        if k.code == crossterm::event::KeyCode::F(6) {
            Some(RowTemplate)
        } else {
            input::review_key(k, p.body.page)
        }
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::template_action);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.write_row(*review);
    const DRAW: Draw<Self> = |p, ui, _, r| {
        ui.row_review(p, r);
        if !matches!(p.change, rows::Change::Import(_)) {
            ui.button(
                3,
                r.bottom() - 1,
                " F6 SQL template ",
                ink(CYAN),
                RowTemplate,
            )
        }
    };
}

impl Modal for kind::Approve {
    type State = Box<crate::query::Review>;
    type Screen = (crate::script_review::View, usize, bool);
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            p.inspector.view,
            p.inspector.cursor,
            p.inspector.input.is_some(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Review(&mut p.body);
    const JOBS: Jobs<Self::State> = Jobs::Review(|p| &p.body);
    const KEY: Key<Self> = |p, k, _| {
        if p.script.is_some() {
            p.inspector.key(k, p.body.page)
        } else {
            input::review_key(k, p.body.page)
        }
    };
    const PASTE: Paste<Self> = |p, s| {
        if let Some(v) = &mut p.inspector.input
            && v.len() + s.len() <= 4096
            && !s.chars().any(char::is_control)
        {
            v.push_str(&s)
        }
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::script_action);
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.approve(*review);
    const DRAW: Draw<Self> = |review, ui, app, r| {
        if review.script.is_some()
            && matches!(
                review.inspector.view,
                crate::script_review::View::Files | crate::script_review::View::Variables
            )
        {
            return ui.script_browser(review, r);
        }
        if review.snapshot.proposal.is_some() {
            let prod = review.snapshot.mode != Mode::Estimate
                && app.environment(app.tab().target) == Environment::Prod;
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
            Change::Insert { .. } => (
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
        let warning = format!("PROD · {scope}");
        let scope = if review.snapshot.target.starts_with("PROD") {
            &warning
        } else {
            scope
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
        let scope = if review.rerun {
            "Previous SQL · New tab and session · Standard limits".into()
        } else {
            review.snapshot.selection.map_or_else(
                || "Entire script".into(),
                |(line, col)| format!("Selection from line {line}, column {col}"),
            )
        };
        let large = review.snapshot.limit == RowLimit::Large;
        let (title, description, submit) = match review.snapshot.mode {
            Mode::Run if large => (
                " Run large result · Writes can commit! ",
                format!("{scope} · 100,000 rows/set · 64 MiB total"),
                " y  Run SQL ",
            ),
            Mode::Run => (
                if review.snapshot.target.starts_with("PROD") {
                    " Confirm SQL · PROD "
                } else {
                    " Confirm SQL "
                },
                scope,
                " y  Run SQL ",
            ),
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
        let script = review.script.is_some();
        let title = if review.quick.is_some() && !review.snapshot.target.starts_with("PROD") {
            " Quick Query · Review execution "
        } else {
            title
        };
        let description = if review.mismatch {
            "Objects differs from the original tab · Review the target below".into()
        } else {
            description
        };
        let locked = script
            && (review.inspector.masked
                || review.inspector.view != crate::script_review::View::Sql);
        self.review_sql(
            &mut review.body,
            r,
            title,
            if review.inspector.masked {
                "Masked · F7 reveals values for review before approval"
            } else if review.warnings.destructive && review.snapshot.mode != Mode::Estimate {
                match (review.mismatch, review.warnings.unfiltered) {
                    (true, true) => {
                        "Target differs · DROP/TRUNCATE and UPDATE/DELETE without WHERE"
                    }
                    (false, true) => "Check for DROP/TRUNCATE and UPDATE/DELETE without WHERE",
                    (true, false) => "Target differs · DROP or TRUNCATE may remove objects or data",
                    (false, false) => "DROP or TRUNCATE may remove objects or data",
                }
            } else if review.warnings.unfiltered && review.snapshot.mode != Mode::Estimate {
                if review.mismatch {
                    "Target differs · Possible UPDATE or DELETE without WHERE"
                } else {
                    "Check for UPDATE or DELETE without WHERE · may affect all rows"
                }
            } else {
                &description
            },
            if locked { "" } else { submit },
        );
        if script {
            self.script_bar(review, r)
        }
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
            if title.contains("SQLCMD") || title.contains("Quick Query") {
                self.sql_line(x, sql_y + i as u16, width, line)
            } else {
                self.put(x, sql_y + i as u16, width, line, ink(FG));
            }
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
        if submit.is_empty() {
            review.can_approve = false;
            return;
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

use crate::script_review::{Cmd as S, View as V};
impl Canvas<'_, '_> {
    fn script_bar(&mut self, review: &Review, r: Rect) {
        let x = (r.width - 74) / 2 + 2;
        let y = r.bottom() - 1;
        self.button(x, y, " F2 Files ", ink(CYAN), S::View(V::Files));
        self.button(x + 11, y, " F3 Vars ", ink(CYAN), S::View(V::Variables));
        self.button(
            x + 21,
            y,
            if review.inspector.view == V::Compare {
                " F6 SQL "
            } else {
                " F6 Diff "
            },
            ink(CYAN),
            S::View(if review.inspector.view == V::Compare {
                V::Sql
            } else {
                V::Compare
            }),
        );
        self.button(
            x + 31,
            y,
            if review.inspector.revealed {
                " F7 Mask "
            } else {
                " F7 Reveal "
            },
            ink(GOLD),
            S::Reveal,
        );
        self.button(x + 43, y, " F8 Batch ", ink(CYAN), S::Batch(1));
        if !review.inspector.masked && review.inspector.view == V::Sql {
            self.button(x + 54, y, " Ctrl+O Copy ", ink(CYAN), S::Expanded)
        }
    }
    fn script_browser(&mut self, review: &Review, r: Rect) {
        let s = review.script.as_ref().unwrap();
        let p = &review.inspector;
        let files = p.view == V::Files;
        let b = self.sheet(
            r,
            if files {
                " SQLCMD · Include tree "
            } else {
                " SQLCMD · Variables "
            },
        );
        let (x, y, w) = (b.x, b.y, b.width);
        let count = if files {
            s.sources.includes.len() + 1
        } else {
            s.variables.len()
        };
        self.put(x, y, w, &display_text(&review.snapshot.target), ink(GOLD));
        self.put(
            x,
            y + 1,
            w,
            if files {
                "File ID · source · included from file:line"
            } else {
                "Name · value · defined at file:line · uses"
            },
            ink(DIM),
        );
        let first = (p.cursor + 1).saturating_sub(8);
        for i in first..(first + 8).min(count) {
            let label = if files {
                if !p.revealed && s.sources.hidden_path(i) {
                    let (parent, line) = s.sources.parents[i - 1];
                    format!("↳ {i}  ••• · {parent}:{line}")
                } else if i == 0 {
                    format!("0  {}", s.sources.label(0))
                } else {
                    let (parent, line) = s.sources.parents[i - 1];
                    let mut depth = 1;
                    let mut j = parent;
                    while j != 0 {
                        depth += 1;
                        j = s.sources.parents[j - 1].0
                    }
                    format!(
                        "{}↳ {i}  {} · {parent}:{line}",
                        "  ".repeat(depth),
                        s.sources.includes[i - 1]
                            .0
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                }
            } else {
                let v = &s.variables[i];
                let (file, line) = v.defined;
                let value = if v.hidden && !p.revealed {
                    "•••"
                } else {
                    &v.value
                };
                format!(
                    "{} = {} · {file}:{line} · {}",
                    v.name,
                    clip(value, 23),
                    if v.uses.is_empty() {
                        "unused".into()
                    } else {
                        format!("{} uses", v.uses.len())
                    }
                )
            };
            self.button(
                x,
                y + 2 + (i - first) as u16,
                &clip(&display_text(&label), w),
                if i == p.cursor { selected() } else { ink(FG) },
                S::Select(i),
            );
        }
        if files {
            self.put(
                x,
                y + 11,
                w,
                &display_text(&s.sources.review_label(p.cursor, p.revealed)),
                ink(FG),
            );
            if p.cursor == 0 {
                self.put(
                    x,
                    b.bottom() - 2,
                    38,
                    "Choose an included file to open it.",
                    ink(DIM),
                )
            } else if !p.revealed && s.sources.hidden_path(p.cursor) {
                self.put(
                    x,
                    b.bottom() - 2,
                    38,
                    "Reveal paths with F7 to open.",
                    ink(GOLD),
                )
            } else {
                self.button(x, b.bottom() - 2, " F4 Open source ", ink(CYAN), S::Open);
            }
        } else if let Some(v) = s.variables.get(p.cursor) {
            let uses = v
                .uses
                .iter()
                .skip(p.use_page * 4)
                .take(4)
                .map(|(i, l)| format!("{i}:{l}"))
                .collect::<Vec<_>>()
                .join("  ");
            self.put(x, y + 11, w, &format!("Used at  {uses}"), ink(DIM));
            if v.uses.len() > 4 && p.input.is_none() {
                self.button(x, y + 12, " ← Previous ", ink(CYAN), S::Uses(-1));
                self.put(
                    x + 14,
                    y + 12,
                    21,
                    &format!("{} / {}", p.use_page + 1, v.uses.len().div_ceil(4)),
                    ink(DIM),
                );
                self.button(x + 36, y + 12, " → Next ", ink(CYAN), S::Uses(1));
            }
            if let Some(input) = &p.input {
                let value = if p.revealed {
                    input_tail(input, 30)
                } else {
                    "•".repeat(input.chars().count().min(30))
                };
                self.put(
                    x,
                    y + 13,
                    w,
                    &format!("Override all definitions for this run  {value}▏"),
                    ink(GOLD),
                );
            }
            self.button(
                x,
                b.bottom() - 2,
                if p.input.is_none() {
                    " Enter Set value for this run "
                } else {
                    " Enter Expand again "
                },
                selected(),
                S::Edit,
            );
        }
        self.button(
            x + w - 18,
            b.bottom() - 2,
            " Esc Back to SQL ",
            ink(CYAN),
            S::View(V::Sql),
        );
        if p.input.is_none() {
            self.script_bar(review, r)
        }
    }
}
