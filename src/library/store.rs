//! The only index is the object list. SQL stays in ordinary UTF-8 files.
use super::Section;
use crate::files;
use radverk::storage::IoContext;
use radverk::{
    db::{Kind, Object},
    storage::{Profile, Result},
};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    profile: String,
    database: String,
    schema: String,
    name: String,
    kind: String,
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Table => "Table",
        Kind::View => "View",
        Kind::Procedure => "Procedure",
        Kind::Function => "Function",
    }
}

impl Favorite {
    pub fn new(p: &Profile, o: &Object) -> Self {
        Self {
            profile: p.id.clone(),
            database: p.database.clone(),
            schema: o.schema.clone(),
            name: o.name.clone(),
            kind: kind_label(o.kind).into(),
        }
    }

    pub fn matches(&self, o: &Object) -> bool {
        self.schema == o.schema && self.name == o.name && self.kind == kind_label(o.kind)
    }

    pub fn label(&self) -> String {
        if self.schema.contains('.') || self.name.contains('.') {
            format!(
                "{}.{}  ·  {}",
                radverk::db::quote(&self.schema),
                radverk::db::quote(&self.name),
                self.kind
            )
        } else {
            format!("{}.{}  ·  {}", self.schema, self.name, self.kind)
        }
    }
}

pub struct Entry {
    pub label: String,
    pub object: Option<Favorite>,
}

const READ: &str = "Cannot read favorites. Check library/favorites.json.";
const WRITE: &str = "Cannot save favorites. Check folder permissions.";

fn favorites(root: &Path) -> Result<(Vec<Favorite>, Option<String>)> {
    match fs::read_to_string(root.join("favorites.json")) {
        Ok(s) => Ok((serde_json::from_str(&s).map_err(|_| READ)?, Some(s))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((vec![], None)),
        Err(e) => Err(radverk::storage::Error::io(READ, e)),
    }
}

pub fn update(root: &Path, favorite: Favorite, add: bool) -> Result<()> {
    fs::create_dir_all(root).io_context(WRITE)?;
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .open(root.join("favorites.lock"))
        .io_context(WRITE)?;
    lock.try_lock()
        .io_context("Favorites are busy. Try again.")?;
    let (mut entries, previous) = favorites(root)?;
    if add {
        if entries.contains(&favorite) {
            return Err("Already a favorite.".into());
        }
        entries.push(favorite);
    } else {
        entries.retain(|entry| entry != &favorite);
    }
    let text = serde_json::to_string_pretty(&entries).map_err(|_| WRITE)?;
    files::save(root.join("favorites.json"), previous, text)?;
    Ok(())
}

pub fn list(root: &Path, section: Section, scope: Option<(String, String)>) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    if section == Section::Favorites {
        if let Some((id, db)) = scope {
            for f in favorites(root)?.0 {
                if f.profile == id && f.database == db {
                    entries.push(Entry {
                        label: f.label(),
                        object: Some(f),
                    });
                }
            }
        }
    } else {
        let dir = root.join(section.folder());
        let error = "Cannot list SQL files. Check folder permissions.";
        let files = match fs::read_dir(dir) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(entries),
            Err(e) => return Err(radverk::storage::Error::io(error, e)),
        };
        for item in files {
            let item = item.io_context(error)?;
            if item.file_type().io_context(error)?.is_file()
                && let Ok(name) = item.file_name().into_string()
                && !name.chars().any(char::is_control)
                && name.to_ascii_lowercase().ends_with(".sql")
            {
                entries.push(Entry {
                    label: name,
                    object: None,
                });
            }
        }
    }
    entries.sort_by_cached_key(|e| e.label.to_lowercase());
    Ok(entries)
}

pub fn file_name(input: &str) -> Result<String> {
    let name = input.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\'])
        || input.chars().any(char::is_control)
    {
        return Err("Enter a file name without directories or a leading dot.".into());
    }
    Ok(if name.to_ascii_lowercase().ends_with(".sql") {
        name.into()
    } else {
        format!("{name}.sql")
    })
}

pub fn save(dir: &Path, name: &str, sql: String) -> Result<()> {
    let name = file_name(name)?;
    fs::create_dir_all(dir).io_context("Cannot create library folder.")?;
    files::save(dir.join(name), None, sql)?;
    Ok(())
}
