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

pub fn load(path: PathBuf) -> Result<Document> {
    let path = path.canonicalize().io_context("Cannot open file.")?;
    if !path.metadata().io_context("Cannot open file.")?.is_file() {
        return Err("Choose a regular file.".into());
    }
    let original = fs::read_to_string(&path).io_context("Cannot read UTF-8 file.")?;
    Ok(Document { path, original })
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
        const CHANGED: &str = "File changed on disk. Save to another path.";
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
