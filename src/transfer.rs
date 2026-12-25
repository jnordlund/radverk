//! Export and clipboard transfer.
mod clipboard;
use crate::{
    app::{App, Dialog, Pane},
    workspace::{poll, start},
};
use clipboard::Clipboard;
use radverk::export::{Destination, View};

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
        } else if t.status == "Partial" {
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
            return format!(
                "{source}{status}\nSelection only · {} rows × {} columns · {filter}\nVisible rows {}–{} in current order",
                rows.clone().count(),
                cols.len(),
                rows.start() + 1,
                rows.end() + 1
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
            "{source}{status}\n{} of {} rows · {columns} columns{excluded} · {filter}\nCurrent row and column order, including pinned columns",
            g.visible.len(),
            g.rows.len()
        )
    }

    pub fn export_error(&self) -> Option<&'static str> {
        let t = self.tab();
        if self.exporting.is_some() {
            Some("An export is already running")
        } else if t.read.is_some()
            || t.cell.pending.is_some()
            || t.job.is_some()
            || t.query.run.is_some()
        {
            Some("Wait for the query to finish or cancel it")
        } else if t.grid.messages
            || (self.live() && t.query.sets.is_empty() && t.status != "Table preview")
            || (!self.live() && t.last_sql.is_empty())
        {
            Some("Select a result grid to export")
        } else {
            None
        }
    }

    pub fn begin_export(&mut self) {
        self.export_selection = false;
        if let Some(error) = self.export_error() {
            self.notice = error.into();
        } else {
            self.dialog = Some(Dialog::Export(Default::default()));
        }
    }

    pub fn check_export(&mut self, path: String) {
        self.dialog = Some(Dialog::Checking(Some(start(move || {
            Destination::check(path.into())
        }))));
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
        self.exporting = Some(start(move || {
            let n = dest.save(view)?;
            let unit = if n == 1 { "row" } else { "rows" };
            Ok(format!("Exported {n} {unit}{warning}"))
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
                Err(e) => self.notice = e.into(),
            }
        }
    }

    pub fn poll_transfer(&mut self) {
        if let Some(result) = poll(&mut self.exporting) {
            self.notice = result.unwrap_or_else(String::from);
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
