//! SQL stays in ordinary UTF-8 files. The catalog contains only labels and stars.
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

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Details {
    pub tags: String,
    pub description: String,
    pub star: bool,
}
#[derive(Default)]
pub struct Entry {
    pub details: Details,
    pub sql: Option<String>,
    pub search: String,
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
                        ..Default::default()
                    });
                }
            }
        }
    } else {
        walk(&root.join(section.folder()), "", 0, &mut entries)?;
    }
    entries.sort_by_cached_key(|e| e.label.to_lowercase());
    Ok(entries)
}

pub fn file_name(input: &str) -> Result<String> {
    let name = input.trim();
    if let Some((parent, base)) = name.rsplit_once('/') {
        if parent.split('/').count() > 12
            || parent.split('/').any(|p| {
                p.trim().is_empty()
                    || p.starts_with('.')
                    || p.contains('\\')
                    || p.chars().any(char::is_control)
            })
        {
            return Err("Enter a file name without directories starting with a dot.".into());
        }
        return Ok(format!("{parent}/{}", file_name(base)?));
    }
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
    let path = checked_path(dir, &name, true)?;
    files::save(path, None, sql)?;
    Ok(())
}

const BAD: &str = "Library file changed or unavailable. Reopen F3.";
const INDEX: &str = "Cannot read or save library/catalog.json.";
fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<Entry>) -> Result<()> {
    let error = "Cannot list SQL files. Check folder permissions.";
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        _ => return Err(error.into()),
    }
    for item in fs::read_dir(dir).io_context(error)? {
        let item = item.io_context(error)?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || name.contains('\\') || name.chars().any(char::is_control) {
            continue;
        }
        let kind = item.file_type().io_context(error)?;
        if kind.is_dir() && depth < 12 {
            walk(&item.path(), &format!("{prefix}{name}/"), depth + 1, out)?
        } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".sql") {
            out.push(Entry {
                label: format!("{prefix}{name}"),
                ..Default::default()
            });
        }
    }
    Ok(())
}
fn checked_path(dir: &Path, name: &str, create: bool) -> Result<std::path::PathBuf> {
    if file_name(name)? != name || !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(BAD.into());
    }
    let mut path = dir.to_owned();
    for part in name.split('/').take(name.matches('/').count()) {
        path.push(part);
        if create
            && let Err(e) = fs::create_dir(&path)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(BAD.into());
        }
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(BAD.into());
        }
    }
    Ok(dir.join(name))
}
pub(super) fn read(dir: &Path, name: &str, limit: usize) -> Result<String> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let file = fs::File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(checked_path(dir, name, false)?)
        .io_context(BAD)?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= limit as u64)
    {
        return Err("SQL file exceeds the preview limit.".into());
    }
    let mut sql = String::new();
    file.take(limit as u64 + 1)
        .read_to_string(&mut sql)
        .io_context(BAD)?;
    if sql.len() > limit {
        return Err(BAD.into());
    }
    Ok(sql)
}
type Index = std::collections::BTreeMap<String, Details>;
pub(super) fn catalog(root: &Path) -> Result<(Index, Option<String>)> {
    match fs::read_to_string(root.join("catalog.json")) {
        Ok(s) => Ok((serde_json::from_str(&s).map_err(|_| INDEX)?, Some(s))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((Index::new(), None)),
        _ => Err(INDEX.into()),
    }
}
pub(super) fn browse(
    root: &Path,
    section: Section,
    scope: Option<(String, String)>,
) -> Result<Vec<Entry>> {
    let mut entries = list(root, section, scope)?;
    if section == Section::Favorites {
        return Ok(entries);
    }
    let (mut index, _) = catalog(root)?;
    let dir = root.join(section.folder());
    let mut remaining = 32 * 1024 * 1024;
    for e in &mut entries {
        e.details = index
            .remove(&format!("{}/{}", section.folder(), e.label))
            .unwrap_or_default();
        if let Ok(sql) = read(&dir, &e.label, remaining.min(8 * 1024 * 1024)) {
            remaining -= sql.len();
            e.sql = Some(sql);
        }
        e.search = format!(
            "{} {} {}",
            e.details.tags,
            e.details.description,
            e.sql.as_deref().unwrap_or("")
        )
        .to_lowercase();
    }
    entries.sort_by_key(|e| !e.details.star);
    Ok(entries)
}

pub(super) fn change(
    root: &Path,
    section: Section,
    entry: Entry,
    op: super::Op,
    value: String,
) -> Result<String> {
    use super::Op::*;
    use std::io::Read;
    let dir = root.join(section.folder());
    let name = entry.label;
    let path = checked_path(&dir, &name, false)?;
    let mut lock = radverk::storage::lock_replacement(&path, BAD)?;
    let sql = entry.sql.ok_or(BAD)?;
    let mut current = String::new();
    (&mut lock)
        .take(sql.len() as u64 + 1)
        .read_to_string(&mut current)
        .io_context(BAD)?;
    if current != sql {
        return Err(BAD.into());
    }
    let key = |s: &str| format!("{}/{}", section.folder(), s);
    let (mut labels, old) = catalog(root)?;
    let mut details = labels.remove(&key(&name)).unwrap_or_default();
    if details != entry.details {
        return Err(BAD.into());
    }
    let mut next = name.clone();
    match op {
        Star => details.star ^= true,
        Tags => details.tags = value,
        Description => details.description = value,
        Duplicate | Rename | MoveFolder => {
            next = if op == MoveFolder {
                let base = name.rsplit('/').next().unwrap();
                if value.is_empty() {
                    base.into()
                } else {
                    file_name(&format!("{value}/{base}"))?
                }
            } else {
                file_name(&value)?
            };
            if next == name || labels.contains_key(&key(&next)) {
                return Err("Choose another file name.".into());
            }
            save(&dir, &next, sql)?;
            if op == Duplicate {
                labels.insert(key(&name), details.clone());
            }
        }
        Delete => {}
        _ => return Err(BAD.into()),
    }
    if op != Delete && details != Details::default() {
        labels.insert(key(&next), details);
    }
    let json = serde_json::to_string_pretty(&labels).map_err(|_| INDEX)?;
    if !labels.is_empty() || old.is_some() {
        files::save(root.join("catalog.json"), old, json)?;
    }
    if matches!(op, Delete | Rename | MoveFolder) {
        use std::os::unix::fs::MetadataExt;
        let m = lock.metadata().io_context(BAD)?;
        let now = path.symlink_metadata().io_context(BAD)?;
        if (m.dev(), m.ino()) != (now.dev(), now.ino())
            || fs::read_to_string(&path).io_context(BAD)? != current
        {
            return Err(BAD.into());
        }
        fs::remove_file(path).io_context(BAD)?;
    }
    Ok(next)
}
pub(super) fn diagnostics(dir: &Path) -> Result<()> {
    for (name, sql) in [
        (
            "Sessions",
            "SELECT session_id, status, cpu_time FROM sys.dm_exec_sessions WHERE is_user_process = 1;",
        ),
        (
            "Blocking",
            "SELECT session_id, blocking_session_id, wait_type FROM sys.dm_exec_requests WHERE blocking_session_id > 0;",
        ),
        (
            "Table sizes",
            "SELECT OBJECT_SCHEMA_NAME(object_id) AS [Schema], OBJECT_NAME(object_id) AS [Table], SUM(reserved_page_count) AS Pages FROM sys.dm_db_partition_stats GROUP BY object_id ORDER BY Pages DESC;",
        ),
        (
            "Indexes",
            "SELECT OBJECT_NAME(object_id) AS [Table], name, type_desc FROM sys.indexes WHERE index_id > 0;",
        ),
        (
            "Slow requests",
            "SELECT TOP (25) session_id, total_elapsed_time, status FROM sys.dm_exec_requests ORDER BY total_elapsed_time DESC;",
        ),
    ] {
        let file = format!("Diagnostics/{name}.sql");
        if !dir.join(&file).try_exists().io_context(BAD)? {
            save(dir, &file, sql.into())?
        }
    }
    Ok(())
}
