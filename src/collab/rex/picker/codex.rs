//! Only the explicitly confirmed, dedicated Codex pane gets this profile.
//! Never change config.toml or grant access to a directory of sockets.
use super::{Process, Result};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tempfile::TempPath;

const SOCKET: &str = "Check your local Rex server. Codex needs a user-owned Unix socket.";
const CONFIG: &str = "Cannot create a private Codex profile. Check CODEX_HOME and permissions.";

fn local_socket(endpoint: &str) -> Result<PathBuf> {
    let path = endpoint
        .strip_prefix("unix://")
        .or_else(|| endpoint.strip_prefix("unix:"))
        .ok_or(SOCKET)?;
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(SOCKET);
    }
    let path = fs::canonicalize(path).map_err(|_| SOCKET)?;
    let meta = fs::symlink_metadata(&path).map_err(|_| SOCKET)?;
    // SAFETY: geteuid has no arguments or preconditions.
    if !meta.file_type().is_socket() || meta.uid() != unsafe { libc::geteuid() } {
        return Err(SOCKET);
    }
    Ok(path)
}

pub(super) struct Profile {
    pub name: String,
    pub home: PathBuf,
    pub server: String,
    file: TempPath,
}

impl Profile {
    pub fn new(endpoint: &str) -> Result<Self> {
        let home = env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|p| p.join(".codex")))
            .ok_or(CONFIG)?;
        Self::create(&home, endpoint)
    }

    fn create(home: &Path, endpoint: &str) -> Result<Self> {
        let socket = local_socket(endpoint)?;
        let socket = socket.to_str().ok_or(SOCKET)?;
        if !home.is_absolute() {
            return Err(CONFIG);
        }
        let home = fs::canonicalize(home).map_err(|_| CONFIG)?;
        let meta = fs::metadata(&home).map_err(|_| CONFIG)?;
        // SAFETY: geteuid has no arguments or preconditions.
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err(CONFIG);
        }
        let mut file = tempfile::Builder::new()
            .prefix("radverk-rex-")
            .rand_bytes(24)
            .suffix(".config.toml")
            .tempfile_in(&home)
            .map_err(|_| CONFIG)?;
        let name = file
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(".config.toml"))
            .ok_or(CONFIG)?
            .to_owned();
        // A unique permission name avoids inheriting another profile's domains.
        // Network access without the proxy would allow direct outbound traffic.
        let config = serde_json::json!({
            "default_permissions": name,
            "features": {"network_proxy": true},
            "permissions": {(name.clone()): {
                "extends": ":read-only",
                "network": {
                    "enabled": true,
                    "proxy_url": "http://127.0.0.1:0",
                    "enable_socks5": false,
                    "unix_sockets": {(socket): "allow"}
                }
            }},
            "mcp_servers": {"radverk": {"command": "radverk", "enabled": false}}
        });
        let text = toml::to_string(&config).map_err(|_| CONFIG)?;
        file.write_all(text.as_bytes()).map_err(|_| CONFIG)?;
        Ok(Self {
            name,
            home,
            server: format!("unix://{socket}"),
            file: file.into_temp_path(),
        })
    }
}

// Codex reloads its profile between turns. Keep it even if the operator
// cancels SQL sharing. The pane and the SQL grant have different lifetimes.
#[derive(Clone, Default)]
pub(super) struct Profiles(Arc<Mutex<Vec<TempPath>>>);

impl Profiles {
    pub fn retain(&self, profile: Profile, process: Process) {
        let path = profile.file.to_path_buf();
        self.0.lock().unwrap().push(profile.file);
        let files = Arc::downgrade(&self.0);
        std::thread::spawn(move || {
            while files.strong_count() > 0 && process.alive() {
                std::thread::sleep(Duration::from_secs(1));
            }
            if let Some(files) = files.upgrade() {
                files.lock().unwrap().retain(|file| **file != path);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};

    #[test]
    fn private_profile_scopes_the_proxy_and_does_not_replace_user_settings() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().join("config.toml");
        fs::write(&base, "sandbox_mode = 'workspace-write'").unwrap();
        let socket = home.path().join("rex \"trial\".sock");
        let _server = UnixListener::bind(&socket).unwrap();
        let endpoint = format!("unix://{}", socket.display());
        let profile = Profile::create(home.path(), &endpoint).unwrap();
        let other = Profile::create(home.path(), &endpoint).unwrap();
        assert_ne!(profile.name, other.name);
        let path = profile.home.join(format!("{}.config.toml", profile.name));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        let conf: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            conf["default_permissions"].as_str(),
            Some(profile.name.as_str())
        );
        assert_eq!(conf["features"]["network_proxy"].as_bool(), Some(true));
        assert_eq!(
            conf["mcp_servers"]["radverk"]["enabled"].as_bool(),
            Some(false)
        );
        let policy = &conf["permissions"][&profile.name];
        assert_eq!(policy["extends"].as_str(), Some(":read-only"));
        let net = &policy["network"];
        assert_eq!(net["enabled"].as_bool(), Some(true));
        assert!(net.get("domains").is_none());
        let sockets = net["unix_sockets"].as_table().unwrap();
        assert_eq!(sockets.len(), 1);
        assert_eq!(
            sockets[fs::canonicalize(socket).unwrap().to_str().unwrap()].as_str(),
            Some("allow")
        );
        drop(profile);
        assert!(!path.exists());
        assert!(other.file.exists());
        assert_eq!(
            fs::read_to_string(base).unwrap(),
            "sandbox_mode = 'workspace-write'"
        );
    }

    #[test]
    fn no_profile_for_remote_endpoints_regular_files_or_shared_config_dirs() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("file");
        fs::write(&file, "").unwrap();
        for endpoint in [
            "unix:relative",
            "unix://server/remote",
            "tcp://localhost",
            &format!("unix:{}", file.display()),
        ] {
            assert!(Profile::create(home.path(), endpoint).is_err());
        }
        let socket = home.path().join("local.sock");
        let _server = UnixListener::bind(&socket).unwrap();
        fs::set_permissions(home.path(), fs::Permissions::from_mode(0o770)).unwrap();
        assert!(Profile::create(home.path(), &format!("unix:{}", socket.display())).is_err());
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 2);
    }
}
