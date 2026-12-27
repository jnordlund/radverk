//! A profile authorizes one leaf certificate, never whatever happens to be at a path.
use super::Result;
use crate::storage::IoContext;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use x509_parser::{parse_x509_certificate, pem::parse_x509_pem};

const INVALID: &str = "Use one public X.509 server certificate in PEM or DER format.";
const READ: &str = "Cannot read server certificate. Check the file path and permissions.";
const SNAPSHOT: &str = "Cannot prepare server certificate. Check temporary directory access.";
const LIMIT: u64 = 256 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerCertificate {
    pub path: String,
    pub sha256: String,
}

fn check_path(path: &str) -> Result<()> {
    if !Path::new(path).is_absolute() || path.chars().any(char::is_control) {
        return Err("Use an absolute path for the server certificate.".into());
    }
    Ok(())
}

fn read_der(path: &str) -> Result<Vec<u8>> {
    check_path(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).io_context(READ)?;
    if !file.metadata().io_context(READ)?.is_file() {
        return Err(READ.into());
    }
    let mut data = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut data)
        .io_context(READ)?;
    if data.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    if data
        .trim_ascii_start()
        .starts_with(b"-----BEGIN CERTIFICATE-----")
    {
        let (rest, pem) = parse_x509_pem(data.trim_ascii_start()).map_err(|_| INVALID)?;
        if !rest.trim_ascii().is_empty() || pem.label != "CERTIFICATE" {
            return Err(INVALID.into());
        }
        data = pem.contents;
    }
    let (rest, cert) = parse_x509_certificate(&data).map_err(|_| INVALID)?;
    if !rest.is_empty() {
        return Err(INVALID.into());
    }
    if !cert.validity().is_valid() {
        return Err(
            "Server certificate expired or not yet valid. Check the file and system clock.".into(),
        );
    }
    Ok(data)
}

pub struct CertificateInfo {
    pub pin: ServerCertificate,
    pub subject: String,
    pub issuer: String,
    pub names: String,
    pub validity: String,
    pub days: i64,
}

impl ServerCertificate {
    pub fn inspect(path: &str) -> Result<CertificateInfo> {
        let path = crate::expand_home(path.into())?;
        let path = path.to_str().ok_or(READ)?;
        let der = read_der(path)?;
        let (_, cert) = parse_x509_certificate(&der).map_err(|_| INVALID)?;
        let validity = cert.validity();
        let names = cert
            .subject_alternative_name()
            .map_err(|_| INVALID)?
            .map(|ext| {
                ext.value
                    .general_names
                    .iter()
                    .filter_map(|name| match name {
                        x509_parser::extensions::GeneralName::DNSName(name) => Some(*name),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let now = chrono::Utc::now().timestamp();
        Ok(CertificateInfo {
            pin: Self {
                path: path.into(),
                sha256: format!("{:x}", Sha256::digest(&der)),
            },
            subject: cert.subject().to_string(),
            issuer: cert.issuer().to_string(),
            validity: format!(
                "{} – {} UTC",
                validity.not_before.to_datetime().date(),
                validity.not_after.to_datetime().date()
            ),
            days: (validity.not_after.timestamp() - now) / 86400,
            names,
        })
    }

    pub fn verify_file(&self) -> Result<()> {
        if Self::from_file(&self.path)? != *self {
            return Err("Certificate file changed. Inspect it and verify SHA-256 again.".into());
        }
        Ok(())
    }

    pub fn from_file(path: &str) -> Result<Self> {
        let path = crate::expand_home(path.into())?;
        let path = path.to_str().ok_or(READ)?;
        let der = read_der(path)?;
        Ok(Self {
            path: path.into(),
            sha256: format!("{:x}", Sha256::digest(der)),
        })
    }

    pub(super) fn validate(&self) -> Result<()> {
        check_path(&self.path)?;
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("Invalid server certificate fingerprint. Edit the profile.".into());
        }
        Ok(())
    }

    // The driver reopens a path during the handshake. Give it only the bytes
    // we checked, even if the original file is replaced during login.
    pub(crate) fn snapshot(&self) -> Result<NamedTempFile> {
        let der = read_der(&self.path)?;
        if format!("{:x}", Sha256::digest(&der)) != self.sha256 {
            return Err(
                "Server certificate file changed. Verify its fingerprint and edit the profile."
                    .into(),
            );
        }
        let mut file = NamedTempFile::new().io_context(SNAPSHOT)?;
        file.write_all(&der).io_context(SNAPSHOT)?;
        Ok(file)
    }
}

impl super::Profile {
    /// Rotate an existing pin without reading the old (possibly expired) file.
    /// The caller must supply the independently verified replacement digest.
    pub fn repin(&self, path: &str, expected: &str) -> Result<Self> {
        let current = self
            .server_certificate
            .as_ref()
            .ok_or("This profile has no certificate pin.")?;
        let pin = ServerCertificate::from_file(path)?;
        if !pin.sha256.eq_ignore_ascii_case(expected) {
            return Err("Certificate does not match the expected SHA-256 fingerprint.".into());
        }
        if pin.sha256 == current.sha256 {
            return Err("This certificate is already pinned.".into());
        }
        let mut next = self.clone();
        next.id = uuid::Uuid::new_v4().to_string();
        next.server_certificate = Some(pin);
        next.validate()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Environment;
    use crate::{db, storage::Profile};
    use std::fs;

    const CERT: &[u8] = include_bytes!("../../tests/fixtures/server.pem");

    #[test]
    fn replacement_after_review_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("leaf.pem");
        fs::write(&file, CERT).unwrap();
        let info = ServerCertificate::inspect(file.to_str().unwrap()).unwrap();
        assert!(!info.subject.is_empty() && !info.issuer.is_empty());
        info.pin.verify_file().unwrap();
        fs::write(&file, b"broken replacement").unwrap();
        assert!(info.pin.verify_file().is_err() && info.pin.snapshot().is_err());
    }
    #[test]
    fn rotation_requires_an_existing_pin_and_an_independent_digest() {
        let path = std::path::absolute("tests/fixtures/server.pem").unwrap();
        let path = path.to_str().unwrap();
        let (mut p, _) = Profile::import(
            "lab".into(),
            Environment::Dev,
            "Test".into(),
            "Server=sql.example.test;Database=Lab;UID=reader;Pwd=synthetic",
        )
        .unwrap();
        let pin = ServerCertificate::from_file(path).unwrap();
        assert!(p.repin(path, &pin.sha256).is_err());
        p.server_certificate = Some(ServerCertificate {
            path: path.into(),
            sha256: "0".repeat(64),
        });
        assert!(p.repin(path, &"1".repeat(64)).is_err());
        let next = p.repin(path, &pin.sha256.to_ascii_uppercase()).unwrap();
        assert!(next.repin(path, &pin.sha256).is_err());
        assert_ne!(p.id, next.id);
        assert_ne!(p.account(), next.account());
        p.id.clone_from(&next.id);
        p.server_certificate = Some(pin);
        assert!(p == next);
    }

    #[test]
    fn exact_pin_round_trip_identity_and_file_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("public cert.pem");
        fs::write(&path, CERT).unwrap();
        let input = format!(
            "Server=sql.example.test;Database=Lab;UID=reader;Pwd=synthetic;ServerCertificate='{}'",
            path.display()
        );
        let import = |s: &str| Profile::import("lab".into(), Environment::Prod, String::new(), s);
        let (p, secret) = import(&input).unwrap();
        let saved = toml::to_string(&p).unwrap();
        assert!(toml::from_str::<Profile>(&saved).unwrap() == p);
        assert!(p.validate().is_ok());
        assert!(import(&format!("{input};Server Certificate={}", path.display())).is_err());
        let mut edited = p.clone();
        edited.server_certificate = None;
        assert!(!edited.same_connection(&p));
        assert_ne!(edited.account(), p.account());
        edited = p.clone();
        edited.server_certificate.as_mut().unwrap().path.push('2');
        assert!(!edited.same_connection(&p));
        assert_ne!(edited.account(), p.account());
        edited = p.clone();
        edited.server_certificate.as_mut().unwrap().sha256 = "0".repeat(64);
        assert!(!edited.same_connection(&p));
        assert_ne!(edited.account(), p.account());
        assert!(
            matches!(db::config(&edited, &secret), Err(e) if e.to_string().contains("changed"))
        );
        edited.server_certificate.as_mut().unwrap().sha256.clear();
        assert!(edited.validate().is_err());
        edited = p.clone();
        edited.host = "localhost".into();
        edited.environment = Environment::Dev;
        edited.trust_server_certificate = true;
        assert!(edited.validate().is_err());

        let cfg = db::config(&p, &secret).unwrap();
        let tls = cfg.to_client_context().encryption_options;
        let snapshot = tls.server_certificate.unwrap();
        assert!(!tls.trust_server_certificate);
        assert_ne!(snapshot, path);
        let der = parse_x509_pem(CERT).unwrap().1.contents;
        fs::write(&path, &der).unwrap();
        assert!(db::config(&p, &secret).is_ok());
        fs::write(&path, [CERT, CERT].concat()).unwrap();
        assert!(db::config(&p, &secret).is_err());
        fs::remove_file(&path).unwrap();
        assert!(p.validate().is_ok()); // still possible to edit or remove a broken profile
        assert!(matches!(
            db::config(&p, &secret),
            Err(super::super::Error::Io {
                kind: std::io::ErrorKind::NotFound,
                ..
            })
        ));
        assert_eq!(fs::read(&snapshot).unwrap(), der);
        drop(cfg);
        assert!(!snapshot.exists());
    }
}
