use crate::{
    demo,
    editor::Editor,
    files::{self, Document},
    grid::{Grid, Row},
    workspace::{Job, poll, start},
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::Instant,
};

pub struct Tab {
    pub id: uuid::Uuid,
    pub origin: Option<uuid::Uuid>,
    pub query: crate::query::Query,
    pub designed: bool,
    pub sqlcmd: bool,
    pub name: String,
    pub target: usize,
    pub editor: Editor,
    pub grid: Grid,
    pub status: &'static str,
    pub last_sql: String,
    pub preview: bool,
    pub job: Option<Receiver<Vec<Row>>>,
    pub start: Instant,
    pub ms: u128,
    pub read: Option<crate::browse::Pending>,
    pub cell: crate::cell::State,
    pub file: Option<Document>,
    pub missing_file: Option<PathBuf>,
    pub restoring: Option<Job<Document>>,
    pub saving: Option<Job<Document>>,
}
impl Tab {
    pub(super) fn new(name: &str, target: usize, sql: &str, table: usize, count: usize) -> Self {
        let grid = Grid::new(demo::schema(table), demo::rows(table, 0..count));
        Self {
            id: uuid::Uuid::new_v4(),
            origin: None,
            query: Default::default(),
            designed: false,
            sqlcmd: false,
            name: name.into(),
            target,
            editor: Editor::new(sql),
            grid,
            status: if count == 0 { "Ready" } else { "Simulated" },
            last_sql: if count == 0 {
                String::new()
            } else {
                sql.into()
            },
            preview: false,
            job: None,
            start: Instant::now(),
            ms: 0,
            read: None,
            cell: Default::default(),
            file: None,
            missing_file: None,
            restoring: None,
            saving: None,
        }
    }
    pub fn can_arrange(&self) -> bool {
        !self.query_running()
            && self.read.is_none()
            && self.cell.pending.is_none()
            && !self.grid.messages
            && !self.grid.cols.is_empty()
            && (!self.grid.rows.is_empty()
                || !self.query.sets.is_empty()
                || self.status == "Table preview")
    }
    pub(crate) fn finish_restore(&mut self, result: radverk::storage::Result<Document>) {
        let Some(path) = self.missing_file.as_ref() else {
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if self.editor.revision != 0 || self.editor.dirty() || self.saving.is_some() {
            self.name = format!("Draft · {name}");
        } else if let Ok(doc) = result {
            let mut editor = Editor::new(&doc.original.replace("\r\n", "\n"));
            editor.catalog = self.editor.catalog.take();
            self.editor = editor;
            self.document(doc);
        } else {
            self.name = format!("Missing · {name}");
        }
    }
    pub(super) fn document(&mut self, doc: Document) {
        self.restoring = None;
        self.name = doc
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.editor.original = doc.original.replace("\r\n", "\n");
        self.file = Some(doc);
        self.missing_file = None;
    }
    pub(super) fn save(&mut self, path: PathBuf, expected: Option<String>) {
        let mut text = self.editor.text();
        if self
            .file
            .as_ref()
            .is_some_and(|doc| doc.original.contains("\r\n"))
        {
            text = text.replace('\n', "\r\n");
        }
        self.saving = Some(start(move || files::save(path, expected, text)));
    }
    pub(super) fn execute(&mut self, sql: String) {
        assert!(
            self.editor.catalog.is_none(),
            "Live tabs cannot execute simulated SQL"
        );
        let lower = sql.to_lowercase().replace(['[', ']'], "");
        let table = demo::TABLES
            .iter()
            .position(|t| lower.contains(&format!("dbo.{}", t.to_lowercase())))
            .unwrap_or(0);
        self.start = Instant::now();
        self.preview = false;
        self.last_sql = sql;
        self.grid = Grid::new(demo::schema(table), vec![]);
        if self.last_sql.trim() == demo::SAMPLE {
            self.grid = demo::sample_grid();
            self.status = "Simulated";
        } else if table == 3 {
            self.status = "Streaming";
            self.job = Some(demo::stream(table));
        } else {
            self.grid.append(demo::rows(table, 0..100));
            self.status = "Simulated";
        }
        self.ms = self.start.elapsed().as_millis();
    }

    pub(super) fn query_running(&self) -> bool {
        self.job.is_some() || self.query.run.is_some()
    }

    pub(super) fn busy(&self) -> bool {
        self.query_running()
            || self.read.is_some()
            || self.cell.pending.is_some()
            || self.saving.is_some()
    }

    pub(super) fn poll_save(&mut self) -> Option<String> {
        Some(match poll(&mut self.saving)? {
            Ok(doc) => {
                self.document(doc);
                format!("Saved {}", self.name)
            }
            Err(e) => e.into(),
        })
    }

    pub(super) fn tick_demo(&mut self) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(rows) => self.grid.append(rows),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.grid.partial = true;
                    self.status = "Partial"
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            self.ms = self.start.elapsed().as_millis()
        }
    }
}
