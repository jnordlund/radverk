//! Version checks are read-only and require an explicit request in About.
use crate::{
    cli::VERSION,
    document::{Document, Format},
    workspace::{Job, poll, start},
};
use radverk::storage::Result;
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};
const OFFLINE: &str = "Check unavailable · use the offline release notes below.";
static START: OnceLock<Option<(PathBuf, u64, u64)>> = OnceLock::new();
pub fn remember_binary() {
    START.get_or_init(|| {
        let path = std::env::current_exe().ok()?;
        let meta = path.metadata().ok()?;
        Some((path, meta.dev(), meta.ino()))
    });
}
pub fn installation() -> &'static str {
    remember_binary();
    if replaced() {
        return "Replaced · restart";
    }
    START
        .get()
        .and_then(Option::as_ref)
        .map_or("Unknown", |(path, _, _)| match Install::detect(path) {
            Install::Manual => "Manual or development",
            other => other.label(),
        })
}
pub fn replaced() -> bool {
    START
        .get()
        .and_then(Option::as_ref)
        .is_some_and(|(path, dev, ino)| {
            path.metadata()
                .is_ok_and(|m| m.dev() != *dev || m.ino() != *ino)
        })
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Install {
    Brew,
    Linux,
    Manual,
}
impl Install {
    fn detect(path: &Path) -> Self {
        let dir = path.parent().and_then(Path::parent);
        if dir
            .and_then(Path::parent)
            .is_some_and(|p| p.ends_with("Cellar/radverk"))
        {
            Self::Brew
        } else if cfg!(target_os = "linux") && path.ends_with(".local/bin/radverk") {
            Self::Linux
        } else {
            Self::Manual
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Brew => "Homebrew",
            Self::Linux => "Linux user install",
            Self::Manual => "Manual / development",
        }
    }
    fn guidance(self) -> &'static str {
        match self {
            Self::Brew => "brew update && brew upgrade jnordlund/radverk/radverk",
            Self::Linux => {
                "Repeat the Linux installer with --replace. Keep your --with-tools choice."
            }
            Self::Manual => "Use your original installation method. Keep matching helpers.",
        }
    }
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut v = s.trim_start_matches('v').split('.');
    let result = [
        v.next()?.parse().ok()?,
        v.next()?.parse().ok()?,
        v.next()?.parse().ok()?,
    ];
    v.next().is_none().then_some(result)
}
fn advice(
    install: Install,
    now: &str,
    latest: &str,
    formula: Option<&str>,
    changed: bool,
) -> String {
    if changed {
        return "Executable replaced · restart Radverk and check again.".into();
    }
    let (Some(a), Some(b)) = (version(now), version(latest)) else {
        return "Preview or custom build · compare stable versions manually.".into();
    };
    if a >= b {
        return "No newer stable version found.".into();
    }
    let release = format!("{}.{}.{}", b[0], b[1], b[2]);
    if install == Install::Brew && !formula.and_then(version).is_some_and(|f| f >= b) {
        return format!(
            "{release} available · wait for the Homebrew formula to catch up or check brew info."
        );
    }
    format!("{release} available · {}", install.guidance())
}
async fn fetch(client: &reqwest::Client, url: &str) -> Option<String> {
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.ok()? {
        if body.len() + bytes.len() > 256 * 1024 {
            return None;
        }
        body.extend_from_slice(&bytes);
    }
    String::from_utf8(body).ok()
}
fn check(install: Install) -> Result<String> {
    if replaced() {
        return Ok(advice(install, VERSION, "", None, true));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| OFFLINE)?;
    runtime.block_on(async{
    let client=reqwest::Client::builder().user_agent("radverk-version-check").https_only(true).redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(8)).build().map_err(|_|OFFLINE)?;
    let result=fetch(&client,"https://api.github.com/repos/jnordlund/radverk/releases/latest").await.ok_or(OFFLINE)?;
    let data:serde_json::Value=serde_json::from_str(&result).map_err(|_|OFFLINE)?;
    let latest=data["tag_name"].as_str().ok_or(OFFLINE)?;
    let brew=if install==Install::Brew{fetch(&client,"https://raw.githubusercontent.com/jnordlund/homebrew-radverk/main/Formula/radverk.rb").await}else{None};
    let formula=brew.as_deref().and_then(|s|s.lines().find_map(|l|l.trim().strip_prefix("version \"")?.strip_suffix('"')));
    Ok(advice(install,VERSION,latest,formula,replaced()))
 })
}
pub struct Panel {
    pub title: String,
    pub history: Document,
    pub top: usize,
    pub page: usize,
    pub message: String,
    pub job: Option<Job<String>>,
    install: Install,
}
impl Default for Panel {
    fn default() -> Self {
        let install = Install::detect(&std::env::current_exe().unwrap_or_default());
        Self {
            title: format!(
                "Radverk {VERSION} · {} {} · {}",
                std::env::consts::OS,
                std::env::consts::ARCH,
                install.label()
            ),
            history: Document::plain(include_str!("../CHANGELOG.md"), 70, Format::Value),
            top: 0,
            page: 1,
            message: install.guidance().into(),
            job: None,
            install,
        }
    }
}
impl Panel {
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            self.message = result.unwrap_or_else(|e| e.message().into());
        }
    }
    pub fn request(&mut self) {
        if self.job.is_none() {
            let install = self.install;
            self.message = "Checking stable release…".into();
            self.job = Some(start(move || check(install)))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_history_and_installation_specific_advice() {
        let p = Panel::default();
        assert!(p.job.is_none() && p.history.lines > 100);
        assert_eq!(
            Install::detect(Path::new("/opt/homebrew/Cellar/radverk/0.8.0/bin/radverk")),
            Install::Brew
        );
        assert!(advice(Install::Brew, "0.8.0", "v0.10.0", Some("0.9.0"), false).contains("wait"));
        assert!(
            advice(Install::Brew, "0.8.0", "v0.10.0", Some("0.10.0"), false)
                .contains("brew upgrade")
        );
        assert!(advice(Install::Linux, "0.8.0", "v0.10.0", None, true).contains("restart"));
        assert!(advice(Install::Linux, "0.8.0", "v0.10.0", None, false).contains("--with-tools"));
        assert!(advice(Install::Manual, "0.8.0", "v0.7.5", None, false).contains("No newer"));
    }
}
