use super::*;
use crate::app::Tab;
use std::sync::mpsc::{self, Receiver};

pub(super) struct Kept {
    pub document: Uuid,
    pub revision: u64,
    pub copy: Uuid,
}

impl App {
    pub fn keeping(&self, t: &Tab) -> bool {
        self.recovery
            .kept
            .get(&t.id)
            .is_some_and(|k| k.document == t.editor.document_id && k.revision == t.editor.revision)
    }

    // Keep the locks on the exact copies until the close plan commits or is
    // cancelled. Other windows use the same lock before deleting a draft.
    pub(crate) fn prepare_close(&mut self, indices: &[usize]) -> Option<Receiver<Vec<File>>> {
        let mut tabs = Vec::new();
        let mut copies = Vec::new();
        for &i in indices {
            let tab = &self.tabs[i];
            if self.recovery.has_live(tab.id) {
                tabs.push(tab.id);
            }
            if tab.editor.dirty() && self.keeping(tab) {
                copies.push(self.recovery.kept[&tab.id].copy);
            }
        }
        if tabs.is_empty() && copies.is_empty() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        self.recovery.update(move |store| {
            let mut guards = Vec::new();
            for copy in copies {
                guards.push(store.lock_kept(copy)?);
            }
            store.retire_closed(&tabs)?;
            let _ = tx.send(guards);
            Ok(())
        });
        Some(rx)
    }
}

impl Store {
    fn lock_kept(&mut self, copy: Uuid) -> Result<File> {
        const MISSING: &str = "Draft unavailable. Save, Keep or Discard again.";
        let name = format!("{copy}.json");
        let index = self
            .copies
            .iter()
            .position(|(path, _)| path.file_name() == Some(name.as_ref()))
            .ok_or(MISSING)?;
        let (path, expected) = &self.copies[index];
        if let Ok(file) = radverk::storage::lock_replacement(path, MISSING)
            && let Ok(current) = serde_json::from_reader::<_, Draft>(BufReader::new(&file))
            && current == *expected
        {
            return Ok(file);
        }
        self.copies.remove(index);
        Err(MISSING.into())
    }
}
