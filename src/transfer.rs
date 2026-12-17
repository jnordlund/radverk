//! Export and clipboard transfer.
use crate::{
    app::{App, Dialog},
    workspace::{poll, start},
};
use radverk::export::{Destination, View};
use std::io::{BufWriter, Write};
use std::process::{Command, Stdio};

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
        if let Some(error) = self.export_error() {
            self.notice = error.into();
        } else {
            self.dialog = Some(Dialog::Export(String::new()));
        }
    }

    pub fn check_export(&mut self, path: String) {
        self.dialog = Some(Dialog::Checking(Some(start(move || {
            Destination::check(path.into())
        }))));
    }

    pub fn save_export(&mut self, dest: Destination) {
        let grid = &self.tab().grid;
        let view = View::all(grid);
        // The user may switch results while the file is being written.
        let warning = if grid.partial { " · Partial" } else { "" };
        self.exporting = Some(start(move || {
            let n = dest.save(view)?;
            let unit = if n == 1 { "row" } else { "rows" };
            Ok(format!("Exported {n} {unit}{warning}"))
        }));
        self.notice = "Exporting…".into()
    }

    pub fn poll_transfer(&mut self) {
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
        if let Some(result) = poll(&mut self.exporting) {
            self.notice = result.unwrap_or_else(String::from);
        }
        if let Some(result) = poll(&mut self.clipboard) {
            self.notice = result.map_or_else(String::from, |_| "Copied".into())
        }
    }

    pub fn copy(&mut self) {
        if self.clipboard.is_some() {
            return;
        }
        let data = if self.focus == 3 {
            self.tab().editor.selected().map(Clipboard::Sql)
        } else {
            View::selection(&self.tab().grid).map(Clipboard::Cells)
        };
        if let Some(data) = data {
            self.clipboard = Some(start(move || {
                let err = "Clipboard unavailable";
                let mut proc = Command::new("pbcopy")
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|_| err)?;
                let write = {
                    let mut out = BufWriter::new(proc.stdin.take().unwrap());
                    data.write(&mut out).and_then(|_| out.flush())
                };
                if proc.wait().is_ok_and(|s| s.success()) && write.is_ok() {
                    Ok(())
                } else {
                    Err(err)
                }
            }));
        }
    }
}

enum Clipboard {
    Sql(String),
    Cells(View),
}

impl Clipboard {
    fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        match self {
            Self::Sql(s) => out.write_all(s.as_bytes()),
            Self::Cells(view) => view.clipboard(out),
        }
    }
}
