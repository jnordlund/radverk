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
    restricted: bool,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    access: Option<super::rex::SnapshotAccess>,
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
        let mut preview = Self::empty(recipient);
        preview.parts = [
            sql,
            content::schema(app),
            content::plan(app.tab()),
            content::cells(app),
            content::connection(app),
            content::databases(app),
            content::messages(app),
            history,
            content::profiles(app),
        ];
        preview.raw_sql = raw_sql;
        preview.raw_history = raw_history;
        preview
    }

    pub(super) fn pair(recipient: &str, report: String) -> Self {
        let mut preview = Self::empty(recipient);
        preview.restricted = true;
        preview.parts[2] = Some(report);
        preview.included[2] = true;
        preview.rebuild();
        preview
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn operator(
        client: &super::Client,
        report: &str,
        sources: &[crate::workspace::Source],
        tab: &crate::app::Tab,
    ) -> Option<Self> {
        let access = client.database.operator_access(sources, tab)?;
        let mut preview = Self::pair(&client.label(), report.to_owned());
        preview.access = Some(access);
        Some(preview)
    }

    pub(super) fn error(
        tab: &crate::app::Tab,
        sources: &[crate::workspace::Source],
        recipient: &super::Client,
    ) -> Option<Self> {
        let mut preview = Self::empty(&recipient.label());
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if recipient.rex.is_some() {
            preview.access = Some(recipient.database.error_access(sources, tab)?);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let _ = sources;
        preview.restricted = true;
        preview.parts[6] = Some(format!(
            "Please analyze this error without running SQL.\nSelected error (unmasked)\n{}",
            content::visible(tab.selected_error()?)
        ));
        preview.included[6] = true;
        if let Some(sql) = tab.submitted_sql().filter(|s| s.len() <= LIMIT) {
            let masked = content::masked(sql, 0..sql.chars().count());
            preview.parts[0] = Some(format!(
                "Submitted SQL (masked)\n{}",
                content::visible(&masked)
            ));
            preview.raw_sql = Some(format!("Submitted SQL\n{}", content::visible(sql)));
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(access) = &preview.access {
            if !access.sql {
                preview.parts[0] = None;
            }
            if !access.sql || access.mask {
                preview.raw_sql = None;
            }
        }
        preview.rebuild();
        Some(preview)
    }

    pub(super) fn snapshot(
        &self,
        text: String,
        client: &super::Client,
        sources: &[crate::workspace::Source],
        tab: &crate::app::Tab,
    ) -> Option<super::Snapshot> {
        if self.restricted && self.included[2] && !client.accepts_pair() {
            return None;
        }
        let mut snapshot = super::Snapshot::new(std::time::Instant::now(), text);
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(access) = &self.access {
            let current = if access.operator {
                client.database.operator_access(sources, tab)
            } else {
                client.database.error_access(sources, tab)
            };
            if current.as_ref() != Some(access) {
                return None;
            }
            let mut required = access.clone();
            required.sql = self.included[0];
            required.mask = self.mask;
            snapshot.access = Some(required);
        }
        Some(snapshot)
    }

    fn operator_summary(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            self.access.as_ref().is_some_and(|a| a.operator)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            false
        }
    }

    fn empty(recipient: &str) -> Self {
        Self {
            recipient: recipient.replace(char::is_control, "�"),
            restricted: false,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            access: None,
            parts: Default::default(),
            raw_sql: None,
            raw_history: None,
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
                if self.parts[i].is_some() && (!self.restricted || i == 0) {
                    self.included[i] = !self.included[i];
                    if matches!(i, 0 | 7) {
                        self.mask = true;
                    }
                    self.rebuild();
                }
            }
            Char('r' | 'R')
                if (self.included[0] || self.included[7])
                    && (!self.restricted || self.raw_sql.is_some())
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
        if self.restricted && self.included[2] {
            line(
                2,
                if self.operator_summary() {
                    "[x]  Selected operator only"
                } else {
                    "[x]  Selected plans A and B · structural summaries"
                },
                accent,
            );
            line(3, "No SQL, paths, object names or parameter values", fg);
        } else if self.restricted {
            line(2, "[x]  Selected error · unmasked", accent);
            line(
                3,
                if self.parts[0].is_none() {
                    "Submitted SQL unavailable for this run"
                } else if self.included[0] {
                    "1  [x] Submitted SQL"
                } else {
                    "1  [ ] Submitted SQL"
                },
                fg,
            );
            line(
                4,
                if !self.included[0] {
                    "Check the error for secrets before sharing."
                } else if self.raw_sql.is_none() {
                    "Submitted SQL · Masking required"
                } else if self.mask {
                    "R  Mask submitted SQL   ON"
                } else {
                    "R  Mask submitted SQL   OFF · Check all values"
                },
                warn,
            );
        } else {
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
        }
        if !self.restricted && self.mask {
            line(
                11,
                "R  Mask selection and history SQL   ON",
                if self.included[0] || self.included[7] {
                    accent
                } else {
                    dim
                },
            );
        } else if !self.restricted {
            line(
                11,
                "R  Mask selection and history SQL   OFF · Check all values",
                warn,
            );
        }

        let preview_y = if self.restricted { 6 } else { 13 };
        self.page = (h - preview_y - 4) as usize;
        self.top = self.top.min(self.document.lines.saturating_sub(self.page));
        if self.payload.is_empty() {
            line(13, "Choose what to include with 1–9.", dim);
        } else if self.payload.len() > LIMIT {
            line(
                preview_y,
                "Over 64 KiB. Choose fewer items or a smaller selection.",
                warn,
            );
        } else {
            line(
                preview_y - 1,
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
                line(preview_y + i as u16, text, fg);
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
