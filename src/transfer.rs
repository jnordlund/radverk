//! Export and clipboard transfer.
mod clipboard;
use crate::{
    app::{App, Dialog, Pane, Status},
    workspace::{poll, start},
};
use clipboard::Clipboard;
use radverk::export::{Destination, Options, Progress, Separator, View};

fn row_count(n: usize) -> String {
    let unit = if n == 1 { "row" } else { "rows" };
    format!("{n} {unit}")
}

fn column_count(n: usize) -> String {
    let unit = if n == 1 { "column" } else { "columns" };
    format!("{n} {unit}")
}

pub struct Formats {
    pub presets: crate::settings::Local<[Option<Options>; 3]>,
    pub options: Options,
    pub slot: usize,
    pub progress: Progress,
    pub running: bool,
    pub suggestion: String,
    retry: Option<ExportRetry>,
}

// Keep the typed path (including a leading ~) through the destination check
// and the asynchronous write. A later result must not inherit the retry.
struct ExportRetry {
    path: String,
    tab: uuid::Uuid,
    start: std::time::Instant,
    result: usize,
}
impl Default for Formats {
    fn default() -> Self {
        Self {
            presets: crate::settings::Local::new("exports.json"),
            options: Options::default(),
            slot: 0,
            progress: Progress::default(),
            running: false,
            suggestion: String::new(),
            retry: None,
        }
    }
}

impl App {
    pub fn format_option(&mut self, key: u8) {
        let f = &mut self.formats;
        let o = &mut f.options;
        match key {
            3 => {
                o.separator = match o.separator {
                    Separator::Comma => Separator::Semicolon,
                    Separator::Semicolon => Separator::Tab,
                    Separator::Tab => Separator::Comma,
                }
            }
            4 => o.omit_headers ^= true,
            5 => o.bom ^= true,
            6 => o.compact ^= true,
            7 => f.slot = (f.slot + 1) % 3,
            8 => {
                let mut all = *f.presets.latest();
                all[f.slot] = Some(*o);
                f.presets.save(all)
            }
            9 => {
                if let Some(v) = f.presets.data[f.slot] {
                    *o = v;
                    f.presets.status = "Loaded".into()
                } else {
                    f.presets.status = "Empty profile".into()
                }
            }
            _ => {}
        }
    }
    pub fn export_estimate_kib(&self) -> u64 {
        let g = &self.tab().grid;
        let (cols, count, first) = if self.export_selection && !g.visible.is_empty() {
            let (rows, cols) = g.selection();
            (cols, rows.clone().count(), *rows.start())
        } else {
            (g.order(), g.visible.len(), 0)
        };
        // Bound the sample independently of the size of the result or LOBs.
        let mut bytes = 0;
        for &r in g.visible.iter().skip(first).take(count.min(16)) {
            for &i in cols.iter().take(128) {
                let value = &g.rows[r][i];
                bytes += value
                    .stored_text()
                    .map_or_else(|| value.raw().len() + 1, |s| s.len() + 3);
            }
        }
        let estimate = bytes as u64 * count as u64 * cols.len() as u64
            / (count.clamp(1, 16) * cols.len().clamp(1, 128)) as u64;
        estimate.div_ceil(1024)
    }
}

impl App {
    pub fn export_scope(&self) -> String {
        let t = self.tab();
        let g = &t.grid;
        let source = if t.preview && t.cell.object.is_some() {
            let filter = if !t.cell.page.filters.is_empty() {
                " · Server filter"
            } else {
                ""
            };
            let sort = if t.cell.page.sorts.is_empty() {
                ""
            } else {
                " · Server sort"
            };
            format!(
                "Table preview · Page {} only{filter}{sort}",
                t.cell.page.number()
            )
        } else if t.preview {
            "Table preview · up to 100 rows".to_owned()
        } else {
            format!(
                "Result {} of {}",
                t.query.current + 1,
                t.query.sets.len().max(1)
            )
        };
        let status = if g.partial {
            " · Partial · Only loaded rows are available"
        } else if t.status == Status::Partial {
            " · Other results partial or omitted"
        } else {
            ""
        };
        let filter = if g.filter.is_empty() {
            "all loaded rows"
        } else {
            "filtered rows"
        };
        if self.export_selection && !g.visible.is_empty() {
            let (rows, cols) = g.selection();
            let first = rows.start() + 1;
            let last = rows.end() + 1;
            let position = if first == last {
                format!("Visible row {first}")
            } else {
                format!("Visible rows {first}–{last}")
            };
            return format!(
                "{source}{status}\nSelection only · {} × {} · {filter}\n{position} in current order",
                row_count(rows.count()),
                column_count(cols.len()),
            );
        }
        let columns = g.order().len();
        let hidden = g.cols.len() - columns;
        let excluded = if hidden == 0 {
            String::new()
        } else {
            format!(" · {hidden} hidden excluded")
        };
        format!(
            "{source}{status}\n{} of {} · {}{excluded} · {filter}\nCurrent row and column order, including pinned columns",
            g.visible.len(),
            row_count(g.rows.len()),
            column_count(columns),
        )
    }

    pub fn export_error(&self) -> Option<&'static str> {
        let t = self.tab();
        if self.exporting.is_some() {
            Some("An export is already running")
        } else if t.grid.pending_filter().is_some() {
            Some("Wait for the local filter or cancel it")
        } else if t.read.is_some()
            || t.cell.pending.is_some()
            || t.job.is_some()
            || t.query.run.is_some()
        {
            Some("Wait for the query to finish or cancel it")
        } else if t.grid.messages
            || (self.live() && t.query.sets.is_empty() && t.status != Status::TablePreview)
            || (!self.live() && (t.last_sql.is_empty() || t.status == Status::Unsupported))
        {
            Some("Select a result grid to export")
        } else {
            None
        }
    }

    pub fn begin_export(&mut self) {
        if let Some(error) = self.export_error() {
            self.notice = error.into();
        } else {
            self.export_selection = false;
            self.formats.retry = None;
            let name: String = self
                .tab_label(self.current)
                .chars()
                .take(48)
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect();
            self.formats.suggestion =
                format!("~/{name}-{}.csv", chrono::Local::now().format("%Y-%m-%d"));
            self.dialog = Some(Dialog::Export(Default::default()));
        }
    }

    pub fn check_export(&mut self, path: String) {
        let path = if path.is_empty() {
            self.formats.suggestion.clone()
        } else {
            path
        };
        let tab = self.tab();
        self.formats.retry = Some(ExportRetry {
            path: path.clone(),
            tab: tab.id,
            start: tab.start,
            result: tab.query.current,
        });
        self.dialog = Some(Dialog::Checking(Some(start(move || {
            Destination::check(path.into())
        }))));
    }

    pub(crate) fn leave_export(&mut self) {
        if self.formats.running {
            self.formats.retry = None;
        }
    }

    fn export_failed(&mut self, error: radverk::storage::Error) {
        self.notice = error.into();
        if let Some(retry) = self.formats.retry.take()
            && self.dialog.is_none()
            && !self.editing
            && self.tab().id == retry.tab
            && self.tab().start == retry.start
            && self.tab().query.current == retry.result
            && self.export_error().is_none()
        {
            self.dialog = Some(Dialog::retry_export(retry.path, self.notice.clone()));
        }
    }

    pub fn save_export(&mut self, dest: Destination) {
        let grid = &self.tab().grid;
        let view = if self.export_selection {
            let Some(view) = View::selection(grid) else {
                self.notice = "Selection unavailable.".into();
                return;
            };
            view
        } else {
            View::all(grid)
        };
        // The user may switch results while the file is being written.
        let warning = if grid.partial { " · Partial" } else { "" };
        self.formats.progress = Progress::default();
        self.formats.running = true;
        let progress = self.formats.progress.clone();
        let options = self.formats.options;
        self.exporting = Some(start(move || {
            let n = dest.save_with(view, options, progress)?;
            Ok(format!("Exported {}{warning}", row_count(n)))
        }));
        self.notice = "Exporting…".into()
    }

    pub fn poll_destination(&mut self) {
        if let Some(Dialog::Checking(job)) = &mut self.dialog
            && let Some(result) = poll(job)
        {
            self.dialog = None;
            match result {
                Ok(dest) if dest.exists() => self.dialog = Some(Dialog::Overwrite(dest)),
                Ok(dest) => self.save_export(dest),
                Err(e) => self.export_failed(e),
            }
        }
    }

    pub fn export_active(&self) -> bool {
        self.exporting.is_some() && self.formats.running
    }

    pub fn poll_transfer(&mut self) {
        self.formats.presets.tick();
        if self.formats.running {
            let n = self.formats.progress.rows();
            self.notice = if n == usize::MAX {
                "Cancelling export…".into()
            } else {
                format!("Exporting · {}", row_count(n))
            };
        }
        if let Some(result) = poll(&mut self.exporting) {
            self.formats.running = false;
            match result {
                Err(e) if self.formats.progress.rows() != usize::MAX => self.export_failed(e),
                other => {
                    self.formats.retry = None;
                    self.notice = other.unwrap_or_else(String::from);
                }
            }
        }
        if let Some(result) = poll(&mut self.clipboard) {
            self.notice = result.map_or_else(String::from, |_| "Copied".into())
        }
    }

    pub fn copy_secret(&mut self, secret: radverk::storage::Secret) {
        if self.clipboard.is_none() {
            self.clipboard = Some(start(move || Clipboard::Secret(secret).copy()));
        }
    }
    pub fn copy_report(&mut self, report: impl FnOnce() -> String + Send + 'static) {
        if self.clipboard.is_none() {
            self.clipboard = Some(start(move || Clipboard::Sql(report()).copy()));
        }
    }
    pub fn copy_name(&mut self, name: String) {
        if self.clipboard.is_none() {
            self.clipboard = Some(start(move || Clipboard::Sql(name).copy()));
        }
    }

    pub fn copy(&mut self) {
        if self.clipboard.is_some() {
            return;
        }
        let data = if self.focus == Pane::Editor {
            self.tab().editor.selected().map(Clipboard::Sql)
        } else {
            View::selection(&self.tab().grid).map(Clipboard::Cells)
        };
        if let Some(data) = data {
            self.clipboard = Some(start(move || data.copy()));
        }
    }
}

impl App {
    pub fn copy_row(&mut self, view: View, format: radverk::export::RowFormat) {
        if self.clipboard.is_none() {
            self.clipboard = Some(start(move || Clipboard::Sql(view.row_text(format)?).copy()))
        }
    }
}
