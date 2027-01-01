pub mod picker;
use radverk::storage::IoContext;
use radverk::storage::Result;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub struct Document {
    pub path: PathBuf,
    pub original: String,
}

pub fn strip_bom(sql: &mut String) {
    if sql.starts_with('\u{feff}') {
        sql.remove(0);
    }
}

impl Document {
    // Keep the exact on-disk bytes in original for optimistic save checks.
    pub fn sql(&self) -> &str {
        self.original
            .strip_prefix('\u{feff}')
            .unwrap_or(&self.original)
    }

    pub fn has_bom(&self) -> bool {
        self.original.starts_with('\u{feff}')
    }
}

pub fn load(path: PathBuf) -> Result<Document> {
    let path = path.canonicalize().io_context("Cannot open file.")?;
    if !path.metadata().io_context("Cannot open file.")?.is_file() {
        return Err("Choose a regular file.".into());
    }
    let original = fs::read_to_string(&path).io_context("Cannot read UTF-8 file.")?;
    Ok(Document { path, original })
}

const CHANGED: &str = "File changed on disk. Save to another path.";
pub fn conflict(error: radverk::storage::Error) -> bool {
    use radverk::storage::Error;
    matches!(
        error,
        Error::Message(CHANGED)
            | Error::Io {
                kind: std::io::ErrorKind::AlreadyExists,
                ..
            }
    )
}
pub fn save(path: PathBuf, expected: Option<String>, text: String) -> Result<Document> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let err = "Cannot write file.";
    let mut next = tempfile::NamedTempFile::new_in(dir).io_context(err)?;
    next.write_all(text.as_bytes()).io_context(err)?;
    if let Some(before) = expected {
        let mut locked = radverk::storage::lock_replacement(&path, CHANGED)?;
        let mut current = String::new();
        locked
            .read_to_string(&mut current)
            .io_context("Cannot reread file.")?;
        if current != before {
            return Err(CHANGED.into());
        }
        next.as_file()
            .set_permissions(locked.metadata().io_context(err)?.permissions())
            .io_context(err)?;
        next.persist(&path).io_context(err)?;
    } else {
        next.persist_noclobber(&path)
            .io_context("Cannot create file. Choose a new path.")?;
    }
    Ok(Document {
        path: path.canonicalize().io_context(err)?,
        original: text,
    })
}

use crate::{
    app::{App, Dialog},
    dialog::ApprovalPage,
    workspace::{Job, poll, start},
};
pub struct Conflict {
    pub path: PathBuf,
    pub disk: Option<Document>,
    pub suggestion: Option<PathBuf>,
    job: Option<Job<(Document, Option<PathBuf>)>>,
    pub message: String,
    pub approval: ApprovalPage,
    pub offered: bool,
    source: (uuid::Uuid, uuid::Uuid, u64),
}
impl Conflict {
    pub fn new(app: &App, path: PathBuf) -> Self {
        let t = app.tab();
        let p = path.clone();
        let job = start(move || {
            if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                return Err("Use Save As for missing files or links.".into());
            }
            let doc = load(p)?;
            let stem = doc.path.file_stem().unwrap_or_default().to_string_lossy();
            let suggestion = (2..=101)
                .map(|i| doc.path.with_file_name(format!("{stem}-{i}.sql")))
                .find(|p| matches!(p.try_exists(), Ok(false)));
            Ok((doc, suggestion))
        });
        Self {
            path,
            disk: None,
            suggestion: None,
            job: Some(job),
            message: "Reading current disk version…".into(),
            source: (t.id, t.editor.document_id, t.editor.revision),
            offered: false,
            approval: Default::default(),
        }
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            match result {
                Ok((doc, next)) => {
                    self.disk = Some(doc);
                    self.suggestion = next;
                    self.message =
                        "− Disk   + Editor   ·   Replace only if disk is still unchanged".into()
                }
                Err(e) => self.message = e.into(),
            }
        }
    }
}
impl App {
    pub(crate) fn review_conflict(&mut self, path: PathBuf) {
        self.dialog_scroll = 0;
        self.dialog = Some(Dialog::Conflict(Box::new(Conflict::new(self, path))));
    }

    pub fn conflict_action(&mut self, a: crate::app::Action) {
        use crate::app::Action::*;
        let Some(Dialog::Conflict(p)) = self.dialog.as_ref() else {
            return;
        };
        let t = self.tab();
        if (t.id, t.editor.document_id, t.editor.revision) != p.source || t.saving.is_some() {
            self.dialog = None;
            self.notice = "Document changed. Review again.".into();
            return;
        }
        match a {
            Confirm if p.approval.allows(self.dialog_scroll) => {
                if let Some(d) = &p.disk {
                    let path = d.path.clone();
                    let original = d.original.clone();
                    self.dialog = None;
                    self.active().save(path, Some(original))
                }
            }
            SaveAs => self.picker(true, false, None),
            Save if p.approval.allows(self.dialog_scroll) => {
                if let Some(path) = p.suggestion.clone() {
                    self.dialog = None;
                    self.active().save(path, None)
                }
            }
            Dismiss => self.dialog = None,
            _ => {}
        }
    }
}
