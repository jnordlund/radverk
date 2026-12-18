//! Prefer the tools installed next to this binary on Linux and macOS, even through a symlink.
use std::path::{Path, PathBuf};

pub enum Helper {
    Sql,
    Bacpac,
}

impl Helper {
    pub fn executable(&self) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        self.resolve(&exe, std::env::home_dir().as_deref())
    }

    fn resolve(&self, exe: &Path, home: Option<&Path>) -> Option<PathBuf> {
        let tool = match self {
            Self::Sql => "sql",
            Self::Bacpac => "bacpac",
        };
        let name = format!("radverk-{tool}");
        let bin = exe.parent()?;
        let prefix = bin.parent()?;
        let bundled = prefix.join("libexec/radverk");
        // A broken installation must not silently pass credentials to an old helper.
        let path = if bin.ends_with("bin") && bundled.is_dir() {
            bundled.join(name)
        } else {
            home.filter(|p| p.is_absolute())?
                .join(".local/share/radverk")
                .join(tool)
                .join(name)
        };
        path.is_file().then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn prefer_the_installed_pair_and_preserve_source_installs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("bin/radverk");
        let manual = root.join(".local/share/radverk/sql/radverk-sql");
        fs::create_dir_all(manual.parent().unwrap()).unwrap();
        fs::write(&manual, []).unwrap();
        assert_eq!(Helper::Sql.resolve(&exe, Some(root)), Some(manual));
        let bundled = root.join("libexec/radverk");
        fs::create_dir_all(&bundled).unwrap();
        assert_eq!(Helper::Sql.resolve(&exe, Some(root)), None);
        for (tool, name) in [
            (Helper::Sql, "radverk-sql"),
            (Helper::Bacpac, "radverk-bacpac"),
        ] {
            let expected = bundled.join(name);
            fs::write(&expected, []).unwrap();
            assert_eq!(tool.resolve(&exe, None), Some(expected));
        }
    }
}
