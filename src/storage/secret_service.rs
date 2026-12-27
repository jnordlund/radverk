//! Linux desktop credentials. Only the CLI and background workers call D-Bus.
use super::{Profile, Result, Secret};
use secret_service::{
    EncryptionType, Error,
    blocking::{Item, SecretService},
};
use std::collections::HashMap;

const UNAVAILABLE: crate::storage::Error = crate::storage::Error::SecretServiceUnavailable;
const LOCKED: &str = "Secret Service is locked. Unlock your desktop keyring and retry.";
const MISSING: &str = "Password missing from Secret Service. Edit the profile to save it again.";
const AMBIGUOUS: &str = "Multiple Secret Service entries match this profile. Check your keyring.";

fn service() -> Result<SecretService<'static>> {
    SecretService::connect(EncryptionType::Dh).map_err(|_| UNAVAILABLE)
}

// Attributes are searchable metadata. Never include a password or a connection string.
fn attributes(account: &str) -> HashMap<&str, &str> {
    HashMap::from([("service", "radverk.sql-login"), ("account", account)])
}

// A change of default keyring must not hide a previous credential during deletion.
fn find<'a>(service: &'a SecretService<'_>, account: &str) -> Result<Option<Item<'a>>> {
    let mut items = service
        .search_items(attributes(account))
        .map_err(|_| UNAVAILABLE)?;
    if items.unlocked.len() + items.locked.len() > 1 {
        return Err(AMBIGUOUS.into());
    }
    if !items.locked.is_empty() {
        return Err(LOCKED.into());
    }
    Ok(items.unlocked.pop())
}

pub(super) fn set(account: &str, password: &Secret) -> Result<()> {
    let service = service()?;
    if find(&service, account)?.is_some() {
        return Err("A Secret Service entry already exists for this account.".into());
    }
    create(&service, account, password)
}

fn create(service: &SecretService<'_>, account: &str, password: &Secret) -> Result<()> {
    let collection = service
        .get_default_collection()
        .map_err(|_| "Secret Service needs a default keyring. Configure one and retry.")?;
    match service.get_collection_by_alias("session") {
        Ok(session) if session.collection_path == collection.collection_path => {
            return Err("Choose a persistent default keyring in Secret Service.".into());
        }
        Ok(_) | Err(Error::NoResult) => {}
        Err(_) => return Err(UNAVAILABLE),
    }
    if collection.is_locked().map_err(|_| UNAVAILABLE)? {
        return Err(LOCKED.into());
    }
    collection
        .create_item(
            "Radverk SQL login",
            attributes(account),
            password.as_bytes(),
            false,
            "text/plain",
        )
        .map_err(|_| "Secret Service could not save the password.")?;
    Ok(())
}

fn find_for_operator<'a>(
    service: &'a SecretService<'_>,
    profile: &Profile,
) -> Result<Option<Item<'a>>> {
    match find(service, &profile.account())? {
        Some(item) => Ok(Some(item)),
        None => find(service, &profile.legacy_account()),
    }
}

pub(super) fn get_for_operator(profile: &Profile) -> Result<Secret> {
    let service = service()?;
    password(find_for_operator(&service, profile)?.ok_or(MISSING)?)
}

pub(super) fn get(account: &str) -> Result<Secret> {
    let service = service()?;
    password(find(&service, account)?.ok_or(MISSING)?)
}

fn password(item: Item<'_>) -> Result<Secret> {
    let bytes = item
        .get_secret()
        .map_err(|_| "Secret Service denied password access.")?;
    let password = Secret::new(String::from_utf8(bytes).map_err(|_| MISSING)?);
    if password.is_empty() {
        return Err(MISSING.into());
    }
    Ok(password)
}

pub(super) fn replace(profile: &Profile, password: &Secret) -> Result<()> {
    let service = service()?;
    let account = profile.account();
    let legacy = profile.legacy_account();
    let obsolete = if let Some(item) = find(&service, &account)? {
        item.set_secret(password.as_bytes(), "text/plain")
            .map_err(|_| "Secret Service could not update the password.")?;
        find(&service, &legacy)?
    } else {
        // Keep the original entry until the environment-specific save succeeds.
        let item = find(&service, &legacy)?.ok_or(MISSING)?;
        create(&service, &account, password)?;
        Some(item)
    };
    delete(obsolete)
}

pub(super) fn remove(profile: &Profile) -> Result<()> {
    let service = service()?;
    delete(find_for_operator(&service, profile)?)
}

fn delete(item: Option<Item<'_>>) -> Result<()> {
    if let Some(item) = item {
        item.delete()
            .map_err(|_| "Could not delete the Secret Service entry.")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/support/keyring.rs"]
mod keyring;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Environment, vault};

    #[test]
    #[ignore = "requires dbus-run-session and gnome-keyring-daemon"]
    fn password_change() {
        let (mut profile, original) = Profile::import(
            "fixture".into(),
            Environment::Dev,
            String::new(),
            "Server=localhost;Database=One;UID=test;Pwd=original",
        )
        .unwrap();
        profile.secret_service = true;
        match std::env::var("RADVERK_PRIVATE_KEYRING_TEST").as_deref() {
            Ok("replace") => replace_saved(profile, original),
            Ok("locked") => locked_destination(profile, original),
            _ => keyring::run(&["replace", "locked"]),
        }
    }

    fn replace_saved(profile: Profile, original: Secret) {
        let service = service().unwrap();
        let legacy = profile.legacy_account();
        let account = profile.account();
        let new = Secret::new("changed".into());
        set(&legacy, &original).unwrap();
        assert!(profile.password().is_ok_and(|s| s == original));
        assert!(profile.saved_password().is_err());

        // A temporary override must leave even a legacy credential untouched.
        vault::set(&account, &original).unwrap();
        profile.replace_password(&new).unwrap();
        vault::remove(&account).unwrap();
        assert!(get(&legacy).is_ok_and(|s| s == original));
        assert!(profile.saved_password().is_err());

        let mut other = profile.clone();
        other.environment = Environment::Stage;
        other.save_password(&original).unwrap();
        profile.replace_password(&new).unwrap();
        assert!(!vault::contains(&account));
        assert!(profile.password().is_ok_and(|s| s == new));
        assert!(profile.saved_password().is_ok_and(|s| s == new));
        assert!(find(&service, &legacy).unwrap().is_none());

        // Subsequent password changes update the same v2 item.
        let item = find(&service, &account).unwrap().unwrap();
        let next = Secret::new("changed again".into());
        profile.replace_password(&next).unwrap();
        assert!(find(&service, &account).unwrap().unwrap() == item);
        assert!(profile.saved_password().is_ok_and(|s| s == next));

        // A previous cleanup failure can leave both keys in the keyring.
        set(&legacy, &original).unwrap();
        profile.replace_password(&new).unwrap();
        assert!(find(&service, &account).unwrap().unwrap() == item);
        assert!(profile.saved_password().is_ok_and(|s| s == new));
        assert!(find(&service, &legacy).unwrap().is_none());
        assert!(other.saved_password().is_ok_and(|s| s == original));

        // Ambiguous legacy entries must report a cleanup error after updating v2.
        set(&legacy, &original).unwrap();
        create(&service, &legacy, &original).unwrap();
        assert_eq!(profile.replace_password(&next), Err(AMBIGUOUS.into()));
        assert!(profile.saved_password().is_ok_and(|s| s == next));
        assert_eq!(find(&service, &legacy).err(), Some(AMBIGUOUS.into()));
    }

    fn locked_destination(profile: Profile, original: Secret) {
        let service = service().unwrap();
        let legacy = profile.legacy_account();
        // Keep the source readable while the default keyring refuses new entries.
        let session = service.get_collection_by_alias("session").unwrap();
        session
            .create_item(
                "Legacy",
                attributes(&legacy),
                original.as_bytes(),
                false,
                "text/plain",
            )
            .unwrap();
        service.get_default_collection().unwrap().lock().unwrap();
        assert!(profile.password().is_ok_and(|s| s == original));
        let new = Secret::new("changed".into());
        assert_eq!(profile.replace_password(&new), Err(LOCKED.into()));
        assert!(get(&legacy).is_ok_and(|s| s == original));
        assert!(find(&service, &profile.account()).unwrap().is_none());
    }
}
