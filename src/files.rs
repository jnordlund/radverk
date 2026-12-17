use radverk::storage::Result;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub struct Document {
    pub path: PathBuf,
    pub original: String,
}

pub fn load(path: PathBuf) -> Result<Document> {
    let path = path.canonicalize().map_err(|_| "Cannot open file.")?;
    if !path.is_file() {
        return Err("Choose a regular file.");
    }
    let original = fs::read_to_string(&path).map_err(|_| "Cannot read UTF-8 file.")?;
    Ok(Document { path, original })
}

pub fn save(path: PathBuf, expected: Option<String>, text: String) -> Result<Document> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let err = "Cannot write file.";
    let mut next = tempfile::NamedTempFile::new_in(dir).map_err(|_| err)?;
    next.write_all(text.as_bytes()).map_err(|_| err)?;
    if let Some(before) = expected {
        if fs::read_to_string(&path).ok().as_deref() != Some(&before) {
            return Err("File changed on disk. Save to another path.");
        }
        next.as_file()
            .set_permissions(fs::metadata(&path).map_err(|_| err)?.permissions())
            .map_err(|_| err)?;
        next.persist(&path).map_err(|_| err)?;
    } else {
        next.persist_noclobber(&path)
            .map_err(|_| "Cannot create file. Choose a new path.")?;
    }
    Ok(Document {
        path: path.canonicalize().map_err(|_| err)?,
        original: text,
    })
}
