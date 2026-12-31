use super::*;
use crate::{cell, columns::FilterPanel, rows::CsvForm};

impl Modal for kind::Summary {
    type State = (Option<crate::workspace::Job<String>>, String);
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(
        |p| p.0.is_some(),
        |(job, text)| {
            if let Some(result) = crate::workspace::poll(job) {
                *text = result.unwrap_or_else(String::from);
            }
        },
    );
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::summary(&p.1);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Cell {
    type State = Box<crate::cell::Draft>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| match action {
        Dismiss if p.warn_discard() => ModalOutcome::Keep,
        RowCommand(cmd) => {
            p.command(cmd);
            ModalOutcome::Keep
        }
        _ => ModalOutcome::prompt(action),
    });
    const SUBMIT: fn(&mut App, Self::State) = App::review_cell;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        if p.bit() {
            ui.button(
                3,
                r.bottom() - 1,
                " F2 Toggle bit ",
                ink(CYAN),
                RowCommand(crate::rows::Command::ToggleBit),
            )
        }
        ui.button(
            22,
            r.bottom() - 1,
            " F3 Reset all ",
            ink(CYAN),
            RowCommand(crate::rows::Command::ResetAll),
        );
        let message = Message::cell(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Csv {
    type State = Box<crate::rows::CsvForm>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.job.is_some(), App::poll_row_review);
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Workspace(App::append_action);
    const SUBMIT: fn(&mut App, Self::State) = App::prepare_csv;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::csv(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::PreparingDelete {
    type State = Option<crate::workspace::Job<crate::rows::Review>>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|_| true, App::poll_row_review);
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::preparing_delete();
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Write {
    type State = Box<crate::cell::Review>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| {
        if k.code == crossterm::event::KeyCode::F(6) {
            Some(RowTemplate)
        } else {
            input::confirmation_key(k, scroll)
        }
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::template_action);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.write_cell(*review);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        ui.button(
            3,
            r.bottom() - 1,
            " F6 SQL template ",
            ink(CYAN),
            RowTemplate,
        );
        let message = Message::write(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Filter {
    type State = FilterPanel;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.name.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| {
        use crossterm::event::KeyCode::*;
        match k.code {
            F(n @ 2..=6) => Some(LocalFilter(n)),
            PageUp | PageDown if p.name.is_none() => Some(Page(k.code == PageDown)),
            Up | Down => {
                p.above_end = p
                    .above_end
                    .saturating_add_signed(if k.code == Up { 1 } else { -1 });
                None
            }
            _ => input::text_key(k, scroll, || Some(p.input())),
        }
    };
    const WHEEL: Wheel<Self> = |p, delta, _, _| {
        p.above_end = p.above_end.saturating_add_signed(-delta);
        None
    };
    const PASTE: Paste<Self> = |p, s| input::paste_text(p.input(), &s);
    const ACTION: Actions<Self::State> = Actions::Workspace(App::local_filter_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.local_filter(p, app, r);
}

impl Canvas<'_, '_> {
    fn local_filter(&mut self, p: &mut FilterPanel, app: &App, r: Rect) {
        let grid = &app.tab().grid;
        if !p.matches_grid(grid) {
            let message = Message::new(
                " Filter loaded rows ",
                "Columns changed. Reopen the filter with /.".into(),
                " Enter Close ",
                GOLD,
            )
            .with_buttons(Buttons::Close);
            self.message(r, &mut 0, message);
            return;
        }
        let saving = p.name.is_some();
        let columns = grid.cols.len();
        let rows = columns.min(FilterPanel::PAGE).div_ceil(2) as u16;
        let w = (r.width - 4).min(94);
        let h = if saving { 13 } else { 14 + rows };
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let right = x + width;
        let bottom = b.bottom() - 2;
        self.dialog_frame(
            b,
            if saving {
                " Save filter in this result "
            } else {
                " Filter loaded rows "
            },
        );
        let count = grid.rows.len();
        let unit = if count == 1 { "row" } else { "rows" };
        let page = if app.tab().preview {
            " · Page only"
        } else {
            ""
        };
        let partial = if grid.partial { " · Partial" } else { "" };
        self.put(
            x,
            y,
            width - 15,
            &format!("{count} loaded {unit}{partial}{page} · No SQL runs"),
            ink(if grid.partial { GOLD } else { DIM }),
        );
        self.button(right - 14, y, " Ctrl+U Clear ", ink(CYAN), Action::Clear);

        let text = &p.order.text;
        let rules = text.starts_with(':') && !text.starts_with("::");
        let label = if rules { "Rules" } else { "Contains" };
        self.filter_input(p, label, Rect::new(x, y, width, 6));
        if !saving {
            let hint = if rules {
                "Use && for AND, || for OR and :! for case-sensitive rules."
            } else if columns > 1 {
                "Search all columns, even hidden ones. Try :2 starts A for a rule."
            } else {
                "Search loaded values. Try :1 starts A for a column rule."
            };
            self.put(x, y + 3, width, hint, ink(DIM));
            self.filter_columns(grid, p.first_column, Rect::new(x, y + 5, width, rows + 1));
            let mut left = x;
            for (i, label) in [
                " F2 Save ",
                " F3 Load ",
                " F4 Recent ",
                " F5 Undo ",
                " F6 Copy SQL ",
            ]
            .into_iter()
            .enumerate()
            {
                self.button(left, bottom - 2, label, ink(CYAN), LocalFilter(i as u8 + 2));
                left += label.len() as u16 + 2;
            }
        }

        let sort = if p.order.keys.is_empty() {
            "None".to_owned()
        } else {
            p.order
                .keys
                .iter()
                .map(|&(i, desc)| {
                    let dir = if desc { "↓" } else { "↑" };
                    format!("{} {dir} {}", i + 1, display_text(&grid.cols[i].name))
                })
                .collect::<Vec<_>>()
                .join("  ·  ")
        };
        // Keep secondary keys legible when a long alias would crowd them out.
        let sort = if sort.width() > usize::from(width - 10) && p.order.keys.len() > 1 {
            p.order
                .keys
                .iter()
                .map(|&(i, desc)| format!("{}{}", i + 1, if desc { "↓" } else { "↑" }))
                .collect::<Vec<_>>()
                .join("  ")
        } else {
            sort
        };
        let sort_y = if saving { y + 7 } else { bottom - 5 };
        self.put(x, sort_y, 10, "Sort", ink(DIM));
        self.put(
            x + 10,
            sort_y,
            width - 10,
            &clip(&sort, width - 10),
            ink(FG),
        );
        self.f.render_widget(
            Paragraph::new(p.status.as_str())
                .wrap(Wrap { trim: false })
                .style(ink(GOLD)),
            Rect::new(x, sort_y + 1, width, 2),
        );
        self.button(
            x,
            bottom,
            if saving { " Esc Back " } else { " Esc Cancel " },
            ink(CYAN),
            Dismiss,
        );
        let confirm = if saving {
            " Enter Save "
        } else {
            " Enter Apply "
        };
        self.button(
            right - confirm.len() as u16,
            bottom,
            confirm,
            selected(),
            Confirm,
        );
    }

    fn filter_input(&mut self, p: &mut FilterPanel, label: &str, area: Rect) {
        use crate::document::{Document, Format};
        let (x, y, width) = (area.x, area.y, area.width);
        let saving = p.name.is_some();
        let field = if let Some(name) = &p.name {
            self.put(x, y + 1, 10, "Name", ink(FG).bold());
            self.put(
                x + 10,
                y + 1,
                width - 10,
                &format!("{}▏", input_tail(name, usize::from(width - 11))),
                selected(),
            );
            self.put(
                x,
                y + 2,
                width,
                "Saves this filter and sort in memory. Enter returns to the filter.",
                ink(DIM),
            );
            y + 4
        } else {
            y + 1
        };
        self.put(x, field, 10, label, ink(FG).bold());
        // Scroll relative to the end so a pasted rule always reveals the caret.
        let draft = if saving {
            p.order.text.clone()
        } else {
            format!("{}▏", p.order.text)
        };
        let doc = Document::plain(&draft, width - 10, Format::Value);
        let last = doc.lines.saturating_sub(2);
        p.above_end = p.above_end.min(last);
        let first = last - p.above_end;
        let style = if saving { ink(FG) } else { selected() };
        self.f.buffer_mut().set_style(
            Rect::new(x + 10, field, width - 10, doc.lines.min(2) as u16),
            style,
        );
        for (i, (_, line)) in doc.page(first, 2).enumerate() {
            self.put(x + 10, field + i as u16, width - 10, line, style);
        }
        if last > 0 {
            self.put(x, field + 1, 10, "↑↓ Scroll", ink(CYAN));
        }
    }

    fn filter_columns(&mut self, grid: &Grid, start: usize, area: Rect) {
        let (x, y, width, right) = (area.x, area.y, area.width, area.right());
        let columns = grid.cols.len();
        let end = (start + FilterPanel::PAGE).min(columns);
        self.put(x, y, width, "Source columns", ink(CYAN).bold());
        if columns > FilterPanel::PAGE {
            self.put(
                x + 16,
                y,
                width - 42,
                &format!("{}–{end} of {columns}", start + 1),
                ink(DIM),
            );
            for (offset, action, label, enabled) in [
                (25, Page(false), " PgUp Prev ", start > 0),
                (12, Page(true), " PgDn Next ", end < columns),
            ] {
                if enabled {
                    self.button(right - offset, y, label, ink(CYAN), action);
                } else {
                    self.put(right - offset, y, 12, label, ink(DIM));
                }
            }
        }
        for (offset, col) in grid
            .cols
            .iter()
            .skip(start)
            .take(FilterPanel::PAGE)
            .enumerate()
        {
            let i = start + offset;
            let left = x + (offset % 2) as u16 * (width / 2);
            let line = y + 1 + (offset / 2) as u16;
            let name = if col.name.is_empty() {
                "(unnamed)"
            } else {
                &col.name
            };
            let hidden = if col.hidden { " (hidden)" } else { "" };
            let prefix = format!("{:>3}  ", i + 1);
            let space = width / 2 - 1 - prefix.len() as u16 - hidden.len() as u16;
            self.put(left, line, width / 2, &prefix, ink(CYAN));
            self.put(
                left + prefix.len() as u16,
                line,
                width / 2 - 1,
                &format!("{}{hidden}", clip(&display_text(name), space)),
                ink(if col.hidden { DIM } else { FG }),
            );
        }
    }
}

impl Message {
    pub(super) fn summary(text: &str) -> Self {
        Self::new(" Selection summary ", text.into(), " Enter Close ", MINT)
            .with_buttons(Buttons::Close)
    }

    pub(super) fn csv(form: &CsvForm) -> Self {
        let prompt = if form.job.is_some() {
            Self::new(
                " Import CSV ",
                "Validating file… No SQL sent.".into(),
                " Cancel ",
                CYAN,
            )
        } else if let Some(m) = &form.mapping {
            let i = form.index;
            let name = m.choices[i].map_or("Skip", |j| m.destinations[j].as_str());
            Self::new(
                " Map CSV ",
                format!(
                    "{}\n\nSource {} / {}   {:?}\nSample   {:?}\nTarget   {:?}\n\n↑↓ Source   ←→ Target   x Skip\n{}",
                    form.target.label(),
                    i + 1,
                    m.headers.len(),
                    m.headers[i],
                    input_tail(m.sample[i].as_deref().unwrap_or("NULL"), 40),
                    name,
                    form.error
                ),
                " Enter  Review ",
                CYAN,
            )
        } else {
            Self::new(
                " Import CSV ",
                format!(
                    "{}\n\nPath   {}▏\n\nUTF-8 · comma or semicolon · exact headers or F2 Map columns.\nUse NULL for SQL NULL. Empty fields are empty text.\nOmit generated columns. Missing optional fields use defaults.\n\n{}",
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
            )
        };
        if form.job.is_some() {
            prompt.with_buttons(Buttons::OffsetConfirm)
        } else {
            prompt.with_buttons(Buttons::Append {
                mapped: form.mapping.is_some(),
                swedish: form.swedish,
                errors: !form.errors.is_empty(),
            })
        }
    }

    pub(super) fn preparing_delete() -> Self {
        Self::new(
            " Delete row ",
            "Preparing row review…".into(),
            " Cancel ",
            CYAN,
        )
    }

    pub(super) fn cell(d: &cell::Draft) -> Self {
        Self::new(
            " Edit cell ",
            format!(
                "{}\n{}\n\nOld   {}\nNew   {}\n\n{}\n{}",
                d.destination(),
                d.label,
                d.old(),
                if d.null {
                    "NULL".into()
                } else {
                    format!("{}▏", d.text)
                },
                d.summary(),
                if d.error.is_empty() {
                    "Ctrl+U clears the value. Ctrl+N toggles SQL NULL."
                } else {
                    d.error
                }
            ),
            " Enter  Review ",
            if d.error.is_empty() { CYAN } else { GOLD },
        )
        .with_buttons(Buttons::Cell { null: d.null })
    }

    pub(super) fn write(change: &cell::Review) -> Self {
        Self::new(
            " Confirm cell update ",
            format!(
                "{}\n{}\n\nEnter or Esc cancels. Scroll with ↑ ↓.",
                change.draft.destination(),
                change.plan.review
            ),
            " y  Update ",
            RED,
        )
        .with_buttons(Buttons::OffsetConfirm)
    }
}

impl Modal for kind::FindField {
    type State = crate::inspector::Search;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.job.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|p| p.job.is_some(), App::poll_field);
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(&mut p.text));
    const PASTE: Paste<Self> = |p, s| input::paste_text(&mut p.text, &s);
    const SUBMIT: fn(&mut App, Self::State) = App::find_field;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::new(
            " Find field or value ",
            format!("Visible fields · Ctrl+U Clear\n{}▏\n{}", p.text, p.error),
            " Enter Next ",
            CYAN,
        );
        ui.message(r, &mut app.dialog_scroll, message);
    };
}
