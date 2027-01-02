use super::*;
use crate::document::{Document, Format as TextFormat};
use radverk::export::{Format, Separator};
use ratatui::text::Line;
use std::path::Path;

#[derive(Default)]
pub struct ExportForm {
    path: input::PathInput,
    error: Option<String>,
    // Keep the caret in view across resizes until the user scrolls up.
    above_end: usize,
}

impl Dialog {
    pub(crate) fn retry_export(path: String, error: String) -> Self {
        Self::Export(ExportForm {
            path: input::PathInput {
                value: path,
                rejected: false,
            },
            error: Some(error),
            above_end: 0,
        })
    }
}

impl ExportForm {
    fn destination<'a>(&'a self, app: &'a App) -> &'a str {
        if self.path.value.is_empty() {
            &app.formats.suggestion
        } else {
            &self.path.value
        }
    }

    fn format(&self, app: &App) -> Option<Format> {
        Format::from_path(Path::new(self.destination(app)))
    }

    fn can_export(&self, app: &App) -> bool {
        !self.path.rejected && self.format(app).is_some()
    }
}

impl Modal for kind::Export {
    type State = ExportForm;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, app| p.can_export(app);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, s| {
        use crossterm::event::KeyCode::F;
        match k.code {
            F(2) => Some(ToggleExportScope),
            F(n @ 3..=9) => Some(ExportOption(n)),
            code if let Some(delta) = input::scroll_delta(code, 2) => {
                p.above_end = p.above_end.saturating_add_signed(delta.saturating_neg());
                None
            }
            _ => {
                p.above_end = 0;
                p.error = None;
                p.path.key(k, s)
            }
        }
    };
    const PASTE: Paste<Self> = |p, text| {
        p.error = None;
        p.path.paste(text);
        p.above_end = 0;
    };
    const WHEEL: Wheel<Self> = |p, delta, _, _| {
        p.above_end = p.above_end.saturating_add_signed(delta.saturating_neg());
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, a| {
        if let ExportOption(n) = a {
            app.format_option(n)
        } else if a == ToggleExportScope {
            if !app.tab().grid.visible.is_empty() {
                app.export_selection ^= true;
            }
        } else if a != Confirm
            || matches!(&app.dialog, Some(Dialog::Export(p)) if p.can_export(app))
        {
            app.prompt_action(a);
        }
    });
    const SUBMIT: fn(&mut App, Self::State) = |app, p| app.check_export(p.path.value);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.export_form(app, p, r);
}

impl Canvas<'_, '_> {
    fn export_form(&mut self, app: &App, p: &mut ExportForm, r: Rect) {
        let w = (r.width - 4).min(88);
        let width = w - 4;
        let warning = app.tab().grid.partial || app.tab().status == crate::app::Status::Partial;
        let scope = app.export_scope();
        let lines = scope
            .lines()
            .enumerate()
            .map(|(i, line)| {
                Line::styled(
                    line,
                    match i {
                        0 if warning => ink(GOLD).bold(),
                        1 => ink(FG).bold(),
                        _ => ink(DIM),
                    },
                )
            })
            .collect::<Vec<_>>();
        let scope = Paragraph::new(lines).wrap(Wrap { trim: false });
        let rows = scope.line_count(width) as u16;
        let h = (17 + rows).min(r.height - 2);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        self.dialog_frame(b, " Export result ");
        if !app.tab().grid.visible.is_empty() {
            self.button(
                b.right() - 24,
                b.y,
                if app.export_selection {
                    " F2 Use all visible "
                } else {
                    " F2 Use selection "
                },
                ink(CYAN),
                ToggleExportScope,
            );
        }
        self.f
            .render_widget(scope, Rect::new(x, b.y + 1, width, rows));
        let y = b.bottom() - 14;
        self.put(
            x,
            y - 2,
            width,
            &format!(
                "Estimated data ~{} KiB (sample, before format overhead)",
                app.export_estimate_kib()
            ),
            ink(DIM),
        );

        let suggested = p.path.value.is_empty();
        let path = if suggested {
            p.destination(app).to_owned()
        } else {
            format!("{}▏", p.path.value)
        };
        let doc = Document::plain(&path, width, TextFormat::Value);
        let last = doc.lines.saturating_sub(2);
        p.above_end = p.above_end.min(last);
        self.put(
            x,
            y,
            width,
            if suggested {
                "Suggested path · Type to replace"
            } else {
                "Path · Ctrl+U restores suggestion"
            },
            ink(MINT).bold(),
        );
        self.put(x + width - 21, y, 21, ".csv · .json · .xlsx", ink(DIM));
        for (i, (_, line)) in doc.page(last - p.above_end, 2).enumerate() {
            self.put(
                x,
                y + 1 + i as u16,
                width,
                line,
                if suggested { ink(FG) } else { selected() },
            );
        }
        if doc.lines > 2 {
            self.put(x + 35, y, 15, "↑ ↓ Scroll", ink(CYAN));
        }
        let format = p.format(app);
        if p.path.rejected {
            self.put(
                x,
                y + 3,
                width,
                "Paste rejected · Remove tabs, line breaks or other control characters",
                ink(RED),
            );
        } else if let Some(error) = &p.error {
            self.put(x, y + 3, width, error, ink(RED));
        } else if format.is_none() {
            self.put(
                x,
                y + 3,
                width,
                "End the path with .csv, .json or .xlsx to export.",
                ink(GOLD),
            );
        }

        self.export_formats(app, format, x, y + 5);
        let f = &app.formats;
        self.put(x, y + 9, 8, "Preset", ink(FG).bold());
        let state = if f.presets.data[f.slot].is_some() {
            "saved"
        } else {
            "empty"
        };
        self.button(
            x + 8,
            y + 9,
            &format!(" F7 Slot {} · {state} ", f.slot + 1),
            ink(CYAN),
            ExportOption(7),
        );
        self.button(x + 31, y + 9, " F8 Save ", ink(CYAN), ExportOption(8));
        self.button(x + 44, y + 9, " F9 Load ", ink(CYAN), ExportOption(9));
        self.put(x, y + 10, width, &f.presets.status, ink(GOLD));
        self.button(x, y + 12, " Esc Cancel ", ink(CYAN), Dismiss);
        if p.can_export(app) {
            self.button(
                x + width - 15,
                y + 12,
                " Enter  Export ",
                selected(),
                Confirm,
            );
        }
    }

    fn export_formats(&mut self, app: &App, format: Option<Format>, x: u16, y: u16) {
        let o = app.formats.options;
        let separator = match o.separator {
            Separator::Comma => "Comma",
            Separator::Semicolon => "Semicolon",
            Separator::Tab => "Tab",
        };
        let style = |kind| {
            if format == Some(kind) {
                ink(CYAN).bold()
            } else {
                ink(DIM)
            }
        };
        for (i, (kind, name)) in [
            (Format::Csv, "CSV"),
            (Format::Json, "JSON"),
            (Format::Excel, "Excel"),
        ]
        .into_iter()
        .enumerate()
        {
            let marker = if format == Some(kind) { "›" } else { " " };
            self.put(x, y + i as u16, 8, &format!("{marker} {name}"), style(kind));
        }
        self.button(
            x + 8,
            y,
            &format!(" F3 Separator {separator} "),
            style(Format::Csv),
            ExportOption(3),
        );
        self.button(
            x + 34,
            y,
            if o.omit_headers {
                " F4 Header Off "
            } else {
                " F4 Header On "
            },
            style(Format::Csv),
            ExportOption(4),
        );
        self.button(
            x + 51,
            y,
            if o.bom {
                " F5 UTF-8 BOM On "
            } else {
                " F5 UTF-8 BOM Off "
            },
            style(Format::Csv),
            ExportOption(5),
        );
        self.button(
            x + 8,
            y + 1,
            if o.compact {
                " F6 Compact "
            } else {
                " F6 Indented "
            },
            style(Format::Json),
            ExportOption(6),
        );
        self.put(
            x + 9,
            y + 2,
            55,
            "Frozen header · Auto-filter for nonempty results",
            style(Format::Excel),
        );
    }
}

impl Modal for kind::Checking {
    type State = Option<crate::workspace::Job<radverk::export::Destination>>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|_| true, App::poll_destination);
    const KEY: Key<Self> = |_, k, _| (k.code == crossterm::event::KeyCode::Esc).then_some(Dismiss);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::checking();
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Overwrite {
    type State = radverk::export::Destination;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| input::confirmation_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = App::save_export;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::overwrite(app, p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Message {
    pub(super) fn checking() -> Self {
        Self::new(
            " Export result ",
            "Checking destination…".into(),
            " Cancel ",
            CYAN,
        )
    }

    pub(super) fn overwrite(app: &App, dest: &radverk::export::Destination) -> Self {
        Self::new(
            " Replace existing file? ",
            format!(
                "{}\n\n{}\n\nThis will replace the file. Enter or Esc cancels.",
                app.export_scope(),
                dest.path.display()
            ),
            " y  Replace ",
            RED,
        )
    }
}
