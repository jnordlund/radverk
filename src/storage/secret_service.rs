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
    find_for_operator(&service, profile)?
        .ok_or(MISSING)?
        .set_secret(password.as_bytes(), "text/plain")
        .map_err(|_| "Secret Service could not update the password.".into())
}

pub(super) fn remove(profile: &Profile) -> Result<()> {
    let service = service()?;
    if let Some(item) = find_for_operator(&service, profile)? {
        item.delete()
            .map_err(|_| "Could not delete the Secret Service entry.")?;
    }
    Ok(())
}
