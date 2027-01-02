use super::Status;
use crate::{
    demo,
    editor::Editor,
    files::{self, Document},
    grid::{Grid, Row},
    workspace::{Job, poll, start},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Instant,
};

pub struct Tab {
    pub id: uuid::Uuid,
    pub origin: Option<uuid::Uuid>,
    pub relation: Option<crate::relations::Step>,
    pub query: crate::query::Query,
    pub designed: bool,
    pub sqlcmd: bool,
    pub name: String,
    pub alias: Option<String>,
    pub pinned: bool,
    pub agent_edits_locked: bool,
    pub agent_revision: Option<u64>,
    pub target: usize,
    pub editor: Editor,
    pub grid: Grid,
    pub status: Status,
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
    pub tx_log: std::collections::VecDeque<crate::query::Submission>,
    pub restore_position: [usize; 4],
    // Keep a failed destination for conflict review or correction on retry.
    pub saving_path: Option<PathBuf>,
    pub save_error: Option<radverk::storage::Error>,
    pub saving: Option<Job<Document>>,
    pub(super) saved_at: Option<Instant>,
    queued_save: Option<String>,
    retiring_copy: bool,
}

impl super::App {
    // Derive labels from the open documents. Save As, close and background
    // restores can all change which parent folders are needed.
    pub(crate) fn tab_label(&self, index: usize) -> String {
        let tab = &self.tabs[index];
        if let Some(label) = &tab.alias {
            return label.clone();
        }
        let name = tab.name.replace(char::is_control, "�");
        let Some(path) = tab.document_path() else {
            return name;
        };
        let mut depth = 1;
        for (i, other) in self.tabs.iter().enumerate() {
            if i == index || other.name != tab.name {
                continue;
            }
            let Some(other) = other.document_path() else {
                depth = depth.max(2);
                continue;
            };
            if path == other {
                // A longer path cannot distinguish two targets for the same file.
                continue;
            }
            let shared = path
                .components()
                .rev()
                .zip(other.components().rev())
                .take_while(|(a, b)| a == b)
                .count();
            depth = depth.max(shared + 1);
        }
        if depth == 1 {
            return name;
        }
        let mut parts: Vec<_> = path
            .components()
            .rev()
            .take(depth)
            .map(|part| match part {
                std::path::Component::RootDir => "".into(),
                _ => part.as_os_str().to_string_lossy(),
            })
            .collect();
        parts.reverse();
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let status = tab.name.strip_suffix(file.as_ref()).unwrap_or_default();
        format!("{status}{}", parts.join("/")).replace(char::is_control, "�")
    }
}

impl Tab {
    pub(crate) fn document_path(&self) -> Option<&Path> {
        self.file
            .as_ref()
            .map(|doc| doc.path.as_path())
            .or(self.missing_file.as_deref())
    }

    pub(super) fn new(name: &str, target: usize, sql: &str, table: usize, count: usize) -> Self {
        let grid = Grid::new(demo::schema(table), demo::rows(table, 0..count));
        let editor = Editor::new(sql);
        let mut query = crate::query::Query::default();
        if count > 0 {
            query.document = Some(editor.document_id);
        }
        Self {
            id: uuid::Uuid::new_v4(),
            origin: None,
            relation: None,
            query,
            designed: false,
            sqlcmd: false,
            name: name.into(),
            alias: None,
            pinned: false,
            agent_edits_locked: false,
            agent_revision: None,
            target,
            editor,
            grid,
            status: if count == 0 {
                Status::Ready
            } else {
                Status::Simulated
            },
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
            tx_log: Default::default(),
            restore_position: [0; 4],
            saving_path: None,
            save_error: None,
            saving: None,
            saved_at: None,
            queued_save: None,
            retiring_copy: false,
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
                || self.status == Status::TablePreview)
    }
    pub(crate) fn finish_restore(&mut self, result: radverk::storage::Result<Document>) {
        let Some(path) = self.missing_file.as_ref() else {
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if self.editor.revision != 0 || self.editor.dirty() || self.saving.is_some() {
            self.name = format!("Draft · {name}");
        } else if let Ok(doc) = result {
            self.reload(doc, self.restore_position);
        } else {
            self.name = format!("Missing · {name}");
        }
    }
    pub(super) fn reload(&mut self, doc: Document, position: [usize; 4]) {
        let mut editor = Editor::new(doc.sql());
        editor.catalog = self.editor.catalog.take();
        editor.automatic = self.editor.automatic;
        editor.restore_position(position);
        self.editor = editor;
        self.agent_revision = None;
        self.save_error = None;
        self.saving_path = None;
        self.document(doc);
    }
    pub(super) fn document(&mut self, doc: Document) {
        self.restoring = None;
        self.name = doc
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.editor.set_original(doc.sql());
        self.file = Some(doc);
        self.missing_file = None;
    }
    /// False means the caller needs to ask for a destination.
    pub(crate) fn save_current(&mut self) -> bool {
        if self.saving.is_some() {
            // Coalesce requests, never edits made after the last request.
            self.queued_save = Some(self.editor.file_text());
        } else if let Some(doc) = &self.file {
            self.save(doc.path.clone(), Some(doc.original.clone()));
        } else {
            return false;
        }
        true
    }

    pub(crate) fn save(&mut self, path: PathBuf, expected: Option<String>) {
        self.write_snapshot(path, expected, self.editor.file_text());
    }

    fn write_snapshot(&mut self, path: PathBuf, expected: Option<String>, mut text: String) {
        let bom = self.file.as_ref().is_some_and(Document::has_bom);
        self.saving_path = Some(path.clone());
        self.save_error = None;
        self.saving = Some(start(move || {
            if bom {
                text.insert(0, '\u{feff}');
            }
            files::save(radverk::expand_home(path)?, expected, text)
        }));
    }
    pub(super) fn execute(&mut self, sql: String) {
        assert!(
            self.editor.catalog.is_none(),
            "Live tabs cannot execute simulated SQL"
        );
        self.start = Instant::now();
        self.preview = false;
        self.last_sql = sql;
        self.query.submitted_scope = if self.editor.has_selection() {
            "Selection"
        } else {
            "Script"
        };
        self.query.scroll = 0;
        self.query.document = Some(self.editor.document_id);
        self.query.revision = self.editor.revision;
        let sql = &self.last_sql;
        if demo::matches(sql, demo::SAMPLE) {
            self.grid = demo::sample_grid();
            self.status = Status::Simulated;
        } else if demo::matches(sql, demo::WIDE) {
            self.grid = Grid::new(demo::schema(3), vec![]);
            self.status = Status::Streaming;
            self.job = Some(demo::stream(3));
        } else if let Some(table) =
            (0..demo::TABLES.len()).find(|&i| demo::matches(sql, &demo::preview(i)))
        {
            self.grid = Grid::new(demo::schema(table), demo::rows(table, 0..100));
            self.status = Status::Simulated;
        } else {
            // Grid navigation needs a current column even without a result.
            self.grid = Grid::new(vec![crate::grid::Column::new("Result", "", 16)], vec![]);
            self.status = Status::Unsupported;
        }
        self.ms = self.start.elapsed().as_millis();
    }

    pub fn query_running(&self) -> bool {
        self.job.is_some() || self.query.run.is_some()
    }

    pub(crate) fn busy(&self) -> bool {
        self.query_running()
            || self.read.is_some()
            || self.cell.pending.is_some()
            || self.saving.is_some()
    }

    pub(super) fn poll_save(&mut self, recovery: &mut crate::recovery::Recovery) -> Option<String> {
        // A copy in flight may still publish an older snapshot for this tab.
        if recovery.job.is_some() {
            return None;
        }
        let result = match poll(&mut self.saving)? {
            Ok(doc)
                if !self.retiring_copy
                    && recovery.has_live(self.id)
                    && self.editor.matches_file(doc.sql()) =>
            {
                self.retiring_copy = true;
                self.saving = Some(recovery.retire_saved(self.id, doc));
                return None;
            }
            other => other,
        };
        let cleanup_failed = std::mem::take(&mut self.retiring_copy) && recovery.has_live(self.id);
        let queued = self.queued_save.take();
        Some(match result {
            Ok(doc) => {
                self.saved_at = Some(Instant::now());
                self.document(doc);
                if let (Some(text), Some(doc)) = (queued, &self.file) {
                    // Recheck the exact bytes just written, including the BOM.
                    self.write_snapshot(doc.path.clone(), Some(doc.original.clone()), text);
                    return None;
                }
                if self.editor.dirty() {
                    format!("Newer edits unsaved · Saved {}", self.name)
                } else if cleanup_failed {
                    format!(
                        "Saved {} · Could not remove older automatic copy",
                        self.name
                    )
                } else {
                    format!("Saved {}", self.name)
                }
            }
            Err(e) => {
                self.save_error = Some(e);
                e.into()
            }
        })
    }

    pub(super) fn tick_demo(&mut self) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(rows) => self.grid.append(rows),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.grid.partial = true;
                    self.status = Status::Partial
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            self.ms = self.start.elapsed().as_millis()
        }
    }
}
