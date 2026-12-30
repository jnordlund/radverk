//! Session inputs and explicit disk sets share the same scope and reconciliation.
use super::*;
use radverk::{
    db::procedure::Argument,
    storage::{Profiles, Result, lock_replacement},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

const INVALID: &str = "Cannot read this set. Check the target and file.";
const SAVE: &str = "Cannot save set. Use a new name or replace a set with F3.";
const CHANGED: &str = "Set changed. Reopen the list before continuing.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Saved {
    scope: String,
    stamp: String,
    #[serde(default)]
    args: Option<Vec<Argument>>,
    inputs: Vec<Input>,
}

#[derive(Default)]
pub(crate) struct Session(HashMap<String, Saved>);

impl Session {
    pub(crate) fn remember(&mut self, p: &Panel) {
        let saved = p.snapshot(false);
        self.0.insert(saved.scope.clone(), saved);
    }
    pub(super) fn restore(&self, p: &Panel, s: &Signature) -> Option<Restored> {
        self.0
            .get(&scope(&p.profile, &p.object))
            .map(|saved| saved.restore(s))
    }
}

impl Panel {
    pub(super) fn snapshot(&self, selected_only: bool) -> Saved {
        let s = self.signature.as_ref().unwrap();
        Saved {
            scope: scope(&self.profile, &self.object),
            stamp: s.stamp.clone(),
            args: Some(s.args.clone()),
            inputs: self
                .inputs
                .iter()
                .zip(&self.include)
                .map(|(v, keep)| {
                    if !selected_only || *keep {
                        v.clone()
                    } else {
                        Input::Missing
                    }
                })
                .collect(),
        }
    }
}

pub(super) struct Restored {
    pub inputs: Vec<Input>,
    pub review: Vec<bool>,
    pub changed: bool,
}

impl Saved {
    fn restore(&self, s: &Signature) -> Restored {
        // Only a matching 0.9.4 catalog hash proves the positional mapping.
        let old = match &self.args {
            Some(args) => args.as_slice(),
            None if self.stamp == s.legacy_stamp => &s.args,
            None => &[],
        };
        let by_name: HashMap<_, _> = old
            .iter()
            .zip(&self.inputs)
            .map(|(a, v)| (&a.name, (a, v)))
            .collect();
        let mut changed = old != s.args || old.len() != self.inputs.len();
        let mut review = Vec::new();
        let mut inputs = Vec::new();
        for a in &s.args {
            let compatible = by_name.get(&a.name).filter(|(prev, value)| {
                a.kind == prev.kind
                    && a.output == prev.output
                    && a.builtin == prev.builtin
                    && (**value == Input::Missing || a.validate(value).is_ok())
            });
            review.push(compatible.is_none());
            changed |= compatible.is_none();
            inputs.push(compatible.map_or(Input::Missing, |(_, v)| (*v).clone()));
        }
        Restored {
            inputs,
            review,
            changed,
        }
    }
}

fn scope(profile: &Profile, object: &Object) -> String {
    // Preserve the 0.9.4 directory key. Preferences do not change the destination.
    let bytes = serde_json::to_vec(&(
        &profile.id,
        profile.environment,
        &profile.host,
        profile.port,
        &profile.instance,
        &profile.database,
        &profile.user,
        profile.kerberos,
        &profile.entra,
        &object.schema,
        &object.name,
    ))
    .expect("serializable profile fields");
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn directory(p: &Panel) -> Result<PathBuf> {
    Ok(Profiles::path()?
        .with_file_name("procedure-sets")
        .join(scope(&p.profile, &p.object)))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub changed: bool,
    digest: [u8; 32],
}

fn bytes(file: &fs::File) -> Result<Vec<u8>> {
    let meta = file.metadata().map_err(|_| INVALID)?;
    const LIMIT: u64 = 20 * 1024 * 1024;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(INVALID.into());
    }
    let mut data = vec![];
    file.take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    Ok(data)
}
fn decode(dir: &Path, data: &[u8]) -> Result<Saved> {
    let saved: Saved = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if dir.file_name().and_then(|n| n.to_str()) != Some(&saved.scope)
        || saved
            .args
            .as_ref()
            .is_some_and(|args| args.len() != saved.inputs.len())
        || saved
            .inputs
            .iter()
            .any(|v| matches!(v, Input::Value(s) if !valid_text(s)))
    {
        return Err(INVALID.into());
    }
    Ok(saved)
}

pub(super) fn list(dir: &Path, s: &Signature) -> Result<Vec<Entry>> {
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err(INVALID.into()),
    };
    let mut entries = Vec::new();
    for file in files {
        let file = file.map_err(|_| INVALID)?;
        let path = file.path();
        let Some(name) = path
            .file_stem()
            .and_then(|n| n.to_str())
            .filter(|n| valid_name(n))
        else {
            continue;
        };
        if path.extension().is_none_or(|e| e != "json")
            || !file.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let Ok(data) = options
            .open(&path)
            .map_err(|_| INVALID.into())
            .and_then(|f| bytes(&f))
        else {
            continue;
        };
        let changed = !decode(dir, &data).is_ok_and(|saved| !saved.restore(s).changed);
        entries.push(Entry {
            name: name.into(),
            changed,
            digest: Sha256::digest(data).into(),
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

impl Entry {
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.json", self.name))
    }
    fn checked(&self, dir: &Path) -> Result<(fs::File, Vec<u8>)> {
        let file = lock_replacement(&self.path(dir), CHANGED)?;
        let data = bytes(&file)?;
        if <[u8; 32]>::from(Sha256::digest(&data)) != self.digest {
            return Err(CHANGED.into());
        }
        Ok((file, data))
    }
    pub(super) fn recall(&self, dir: &Path, s: &Signature) -> Result<Restored> {
        let (_, data) = self.checked(dir)?;
        Ok(decode(dir, &data)?.restore(s))
    }
    pub(super) fn delete(&self, dir: &Path) -> Result<()> {
        let _lock = self.checked(dir)?;
        fs::remove_file(self.path(dir)).map_err(|_| "Cannot delete set. Check permissions.".into())
    }
}
pub(super) fn save(dir: &Path, name: &str, saved: Saved, replace: Option<&Entry>) -> Result<()> {
    if !valid_name(name) {
        return Err("Use 1–48 letters A–Z, digits, hyphens or underscores.".into());
    }
    fs::create_dir_all(dir).map_err(|_| SAVE)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| SAVE)?;
    serde_json::to_writer(&mut tmp, &saved).map_err(|_| SAVE)?;
    if let Some(entry) = replace {
        let _lock = entry.checked(dir)?;
        tmp.persist(entry.path(dir)).map_err(|_| SAVE)?;
    } else {
        tmp.persist_noclobber(dir.join(format!("{name}.json")))
            .map_err(|_| SAVE)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspection::fixtures::procedure_signature;

    fn example(s: &Signature) -> Saved {
        Saved {
            scope: "first".into(),
            stamp: s.stamp.clone(),
            args: Some(s.args.clone()),
            inputs: vec![Input::Value("North".into()), Input::Value("12.34".into())],
        }
    }

    #[test]
    fn recheck_size_scale_precision_and_direction_by_name() {
        let mut s = procedure_signature();
        let saved = example(&s);
        s.stamp = "B".repeat(64);
        assert!(!saved.restore(&s).changed);
        s.args.swap(0, 1);
        assert!(saved.restore(&s).inputs == [saved.inputs[1].clone(), saved.inputs[0].clone()]);
        s.args[0].precision = 3;
        s.args[1].bytes = 8;
        assert_eq!(saved.restore(&s).review, [true, true]);
        s.args[0].precision = 8;
        s.args[0].scale = 1;
        s.args[1].bytes = 10;
        assert_eq!(saved.restore(&s).review, [true, false]);
        s.args[0].scale = 2;
        s.args[0].output = false;
        s.args[1].name = "@other".into();
        assert_eq!(saved.restore(&s).review, [true, true]);
    }

    #[test]
    fn legacy_sets_require_exact_metadata_and_changes_require_new_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("first");
        let mut s = procedure_signature();
        let mut legacy = example(&s);
        legacy.args = None;
        save(&dir, "One", legacy, None).unwrap();
        assert!(save(&dir, "One", example(&s), None).is_err());
        let entry = list(&dir, &s).unwrap().remove(0);
        assert!(!entry.changed);
        assert!(entry.recall(&dir, &s).unwrap().inputs == example(&s).inputs);
        s.legacy_stamp = "B".repeat(64);
        assert!(list(&dir, &s).unwrap()[0].changed);
        assert!(entry.recall(&dir, &s).unwrap().inputs == [Input::Missing, Input::Missing]);
        let other = tmp.path().join("other");
        fs::create_dir(&other).unwrap();
        fs::copy(entry.path(&dir), entry.path(&other)).unwrap();
        assert!(entry.recall(&other, &s).is_err());
        save(&dir, "One", example(&s), Some(&entry)).unwrap();
        assert!(entry.delete(&dir).is_err());
        assert!(save(&dir, "One", example(&s), Some(&entry)).is_err());
        list(&dir, &s).unwrap()[0].delete(&dir).unwrap();
        assert!(list(&dir, &s).unwrap().is_empty());
    }
}
