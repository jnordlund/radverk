//! Store only stable profile IDs, independently of credentials and database overrides.
use crate::{app::App, files, workspace::start};
use radverk::storage::{Error, Result};
use std::{collections::BTreeSet, fs, io::ErrorKind, path::Path};

const INVALID: &str = "Cannot read profile favorites. Original file kept.";

fn read(path: &Path) -> Result<(BTreeSet<String>, Option<String>)> {
    match fs::read_to_string(path) {
        Ok(text) => Ok((
            serde_json::from_str(&text).map_err(|_| INVALID)?,
            Some(text),
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(Error::io(INVALID, e)),
    }
}

impl App {
    // Called at startup, before the event loop.
    pub fn load_profile_stars(&mut self) {
        if let Ok(root) = &self.library_root {
            match read(&root.join("profiles.json")) {
                Ok((ids, _)) => self.connections.stars = ids,
                Err(e) => self.notice = e.into(),
            }
        }
    }

    pub fn star_profile(&mut self, id: String) {
        if self.connections.saving_stars.is_some() {
            return;
        }
        let Ok(root) = self.library_root.clone() else {
            self.notice = "Cannot locate the library.".into();
            return;
        };
        let remove = self.connections.stars.contains(&id);
        self.connections.saving_stars = Some(start(move || {
            fs::create_dir_all(&root).map_err(|e| Error::io("Cannot create library.", e))?;
            let path = root.join("profiles.json");
            let (mut ids, previous) = read(&path)?;
            if remove {
                ids.remove(&id);
            } else {
                ids.insert(id);
            }
            files::save(
                path,
                previous,
                serde_json::to_string(&ids).map_err(|_| INVALID)?,
            )?;
            Ok(ids)
        }));
    }
}
