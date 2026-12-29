//! One private file per explicitly saved set. Bind both its location and
//! contents to the connection settings, procedure and catalog snapshot.
use super::*;
use radverk::storage::{Profiles, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};

const INVALID: &str = "Cannot read this set. Check the name, target and file.";
const SAVE: &str = "Cannot save this set. Use a new name and check permissions.";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    scope: String,
    stamp: String,
    inputs: Vec<Input>,
}

pub(super) fn path(profile: &Profile, object: &Object, name: &str) -> Result<std::path::PathBuf> {
    if name.is_empty()
        || name.len() > 48
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("Use 1–48 letters A–Z, digits, hyphens or underscores.".into());
    }
    // Display and editor preferences do not change the destination.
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
    .map_err(|_| INVALID)?;
    let scope = format!("{:x}", Sha256::digest(bytes));
    Ok(Profiles::path()?
        .with_file_name("procedure-sets")
        .join(scope)
        .join(format!("{name}.json")))
}
fn scope(path: &Path) -> Result<String> {
    Ok(path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .ok_or(INVALID)?
        .to_string())
}
pub(super) fn save(path: &Path, signature: &Signature, inputs: Vec<Input>) -> Result<()> {
    let dir = path.parent().ok_or(SAVE)?;
    fs::create_dir_all(dir).map_err(|_| SAVE)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| SAVE)?;
    let saved = Saved {
        scope: scope(path)?,
        stamp: signature.stamp.clone(),
        inputs,
    };
    serde_json::to_writer(&mut tmp, &saved).map_err(|_| SAVE)?;
    tmp.persist_noclobber(path).map_err(|_| SAVE)?;
    Ok(())
}
pub(super) fn recall(path: &Path, signature: &Signature) -> Result<Vec<Input>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| INVALID)?;
    if !file.metadata().map_err(|_| INVALID)?.is_file() {
        return Err(INVALID.into());
    }
    let saved: Saved = serde_json::from_reader(file.take(20 * 1024 * 1024)).map_err(|_| INVALID)?;
    if saved.scope != scope(path)?
        || saved.stamp != signature.stamp
        || saved.inputs.len() != signature.args.len()
    {
        return Err("Set is stale or belongs to another target. Enter values again.".into());
    }
    if saved
        .inputs
        .iter()
        .any(|v| matches!(v,Input::Value(s) if !valid_text(s)))
    {
        return Err(INVALID.into());
    }
    Ok(saved.inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_replacement_copy_and_signature_change() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("first/example.json");
        let mut s = crate::inspection::fixtures::procedure_signature();
        let values = vec![Input::Missing, Input::Null];
        save(&file, &s, values.clone()).unwrap();
        assert!(save(&file, &s, vec![]).is_err());
        assert!(recall(&file, &s).unwrap() == values);
        let other = d.path().join("second/example.json");
        fs::create_dir(other.parent().unwrap()).unwrap();
        fs::copy(&file, &other).unwrap();
        assert!(recall(&other, &s).is_err());
        s.stamp = "B".repeat(64);
        assert!(recall(&file, &s).is_err());
    }
}
