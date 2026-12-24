//! Freeze only the chosen tab's shareable text. Neither drawing nor confirming
//! consults live state again, even if a job completes while the dialog is open.
pub(super) mod content;

use crate::{
    app::App,
    document::{Document, Format},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Clear},
};

const LIMIT: usize = 64 * 1024;
const WIDTH: u16 = 72;

pub enum Decision {
    Stay,
    Cancel,
    Share(String),
}

pub struct Preview {
    recipient: String,
    parts: [Option<String>; 9],
    raw_sql: Option<String>,
    raw_history: Option<String>,
    included: [bool; 9],
    mask: bool,
    payload: String,
    document: Document,
    top: usize,
    page: usize,
    shown: bool,
}

impl Preview {
    pub fn new(app: &App, recipient: &str) -> Self {
        let (sql, raw_sql) = content::selection(&app.tab().editor).unzip();
        let (history, raw_history) = content::history(app).unzip();
        Self {
            recipient: recipient.replace(char::is_control, "�"),
            parts: [
                sql,
                content::schema(app),
                content::plan(app.tab()),
                content::cells(app),
                content::connection(app),
                content::databases(app),
                content::messages(app),
                history,
                content::profiles(app),
            ],
            raw_sql,
            raw_history,
            included: [false; 9],
            mask: true,
            payload: String::new(),
            document: Document::default(),
            top: 0,
            page: 0,
            shown: false,
        }
    }

    fn rebuild(&mut self) {
        self.shown = false;
        self.top = 0;
        self.payload.clear();
        for (i, &included) in self.included.iter().enumerate() {
            if included {
                let part = match (i, self.mask) {
                    (0, false) => &self.raw_sql,
                    (7, false) => &self.raw_history,
                    _ => &self.parts[i],
                };
                if !self.payload.is_empty() {
                    self.payload.push_str("\n\n");
                }
                self.payload.push_str(part.as_deref().unwrap());
            }
        }
        self.document = if self.payload.len() <= LIMIT {
            Document::plain(&self.payload, WIDTH, Format::Sql)
        } else {
            Document::default()
        };
    }

    pub fn key(&mut self, key: KeyEvent) -> Decision {
        use KeyCode::*;
        if key.kind == KeyEventKind::Release {
            return Decision::Stay;
        }
        match key.code {
            Esc => return Decision::Cancel,
            Char('s')
                if key.modifiers == KeyModifiers::CONTROL
                    && self.shown
                    && key.kind == KeyEventKind::Press =>
            {
                self.shown = false;
                return Decision::Share(std::mem::take(&mut self.payload));
            }
            Char(c @ '1'..='9') if key.kind == KeyEventKind::Press && key.modifiers.is_empty() => {
                let i = (c as u8 - b'1') as usize;
                if self.parts[i].is_some() {
                    self.included[i] = !self.included[i];
                    if matches!(i, 0 | 7) {
                        self.mask = true;
                    }
                    self.rebuild();
                }
            }
            Char('r' | 'R')
                if (self.included[0] || self.included[7])
                    && key.kind == KeyEventKind::Press
                    && key.modifiers.difference(KeyModifiers::SHIFT).is_empty() =>
            {
                self.mask = !self.mask;
                self.rebuild();
            }
            Up => self.top = self.top.saturating_sub(1),
            Down => self.top += 1,
            PageUp => self.top = self.top.saturating_sub(self.page),
            PageDown => self.top += self.page,
            Home => self.top = 0,
            End => self.top = self.document.lines,
            _ => {}
        }
        self.top = self.top.min(self.document.lines.saturating_sub(self.page));
        Decision::Stay
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect) {
        self.shown = false;
        if area.width < 80 || area.height < 24 {
            return;
        }
        let h = (area.height - 2).min(42);
        let b = Rect::new(
            area.x + (area.width - WIDTH - 6) / 2,
            area.y + (area.height - h) / 2,
            WIDTH + 6,
            h,
        );
        let fg = Color::Rgb(229, 234, 244);
        let accent = Color::Rgb(98, 229, 239);
        let warn = Color::Rgb(243, 216, 113);
        let dim = Color::Rgb(151, 168, 191);
        let style = Style::new().fg(fg).bg(Color::Rgb(16, 20, 29));
        f.render_widget(Clear, b);
        f.render_widget(
            Block::bordered()
                .style(style)
                .border_style(style.fg(accent))
                .title(" Share context "),
            b,
        );
        let mut line = |y, s: &str, color| {
            f.buffer_mut()
                .set_stringn(b.x + 3, b.y + y, s, WIDTH as usize, style.fg(color));
        };
        line(1, &format!("To  {}", self.recipient), accent);
        for (i, (name, hint)) in [
            ("SQL selection", "Select SQL in this tab (up to 64 KiB)"),
            ("Schema object", "Focus an object in this tab's database"),
            ("Plan summary", "Open a completed estimate or profile tab"),
            (
                "Result cells · unmasked",
                "Select up to 100 cells in Results",
            ),
            ("Tab connection", "Choose an active profile"),
            ("Database names", "Open Databases for this tab’s profile"),
            (
                "Errors & messages · unmasked",
                "No diagnostics for this tab",
            ),
            (
                "Query history · last 5",
                "No runs for this profile and database",
            ),
            ("Profile names", "No loaded profiles"),
        ]
        .into_iter()
        .enumerate()
        {
            let (title, color) = if self.parts[i].is_none() {
                (format!("[-]  {name} · {hint}"), dim)
            } else if self.included[i] {
                (format!("[x]  {name}"), accent)
            } else {
                (format!("[ ]  {name}"), fg)
            };
            line(2 + i as u16, &format!("{}  {title}", i + 1), color);
        }
        if self.mask {
            line(
                11,
                "R  Mask selection and history SQL   ON",
                if self.included[0] || self.included[7] {
                    accent
                } else {
                    dim
                },
            );
        } else {
            line(
                11,
                "R  Mask selection and history SQL   OFF · Check all values",
                warn,
            );
        }

        self.page = (h - 17) as usize;
        self.top = self.top.min(self.document.lines.saturating_sub(self.page));
        if self.payload.is_empty() {
            line(13, "Choose what to include with 1–9.", dim);
        } else if self.payload.len() > LIMIT {
            line(
                13,
                "Over 64 KiB. Choose fewer items or a smaller selection.",
                warn,
            );
        } else {
            line(
                12,
                &format!(
                    "Exact preview · {} bytes · lines {}–{} of {}",
                    self.payload.len(),
                    self.top + 1,
                    (self.top + self.page).min(self.document.lines),
                    self.document.lines
                ),
                accent,
            );
            for (i, (_, text)) in self.document.page(self.top, self.page).enumerate() {
                line(13 + i as u16, text, fg);
            }
            self.shown = true;
        }
        line(
            h - 4,
            "Check for secrets. Messages, result cells and names are unmasked.",
            warn,
        );
        line(
            h - 3,
            "Expires in 5 min. Revoking cannot recall delivered copies.",
            warn,
        );
        line(
            h - 2,
            if self.shown {
                "↑↓ PgUp PgDn Home End  Scroll     Esc  Cancel     Ctrl+S  Share"
            } else {
                "Esc  Cancel"
            },
            accent,
        );
    }
}

#[cfg(test)]
mod tests;
