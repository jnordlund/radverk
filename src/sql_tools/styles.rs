//! Only formatting preferences travel between teams. Defaults stay local.
use crate::files;
use radverk::storage::{IoContext, Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Style {
    pub lower: bool,
    pub indent: u8,
    pub columns: bool,
    pub leading: bool,
    pub join: bool,
    pub on: bool,
    pub predicates: bool,
    pub width: u8,
    pub align: bool,
}

impl Style {
    pub const STANDARD: Self = Self {
        lower: false,
        indent: 4,
        columns: false,
        leading: false,
        join: true,
        on: true,
        predicates: true,
        width: 0,
        align: false,
    };
    pub fn valid(self) -> bool {
        matches!(self.indent, 0 | 2 | 4) && matches!(self.width, 0 | 80 | 100 | 120)
    }
    pub fn change(&mut self, field: usize) {
        match field {
            0 => self.lower ^= true,
            1 => self.indent = (self.indent + 2) % 6,
            2 => self.columns ^= true,
            3 => self.leading ^= true,
            4 => self.join ^= true,
            5 => self.on ^= true,
            6 => self.predicates ^= true,
            7 => {
                self.width = match self.width {
                    0 => 80,
                    80 => 100,
                    100 => 120,
                    _ => 0,
                }
            }
            8 => self.align ^= true,
            _ => {}
        }
    }
}

pub const BUILTINS: [(&str, Style); 3] = [
    ("Standard", Style::STANDARD),
    (
        "Compact",
        Style {
            indent: 2,
            join: false,
            on: false,
            predicates: false,
            ..Style::STANDARD
        },
    ),
    (
        "Expanded",
        Style {
            columns: true,

            ..Style::STANDARD
        },
    ),
];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Styles {
    pub named: BTreeMap<String, Style>,
    pub global: Option<String>,
    pub profiles: BTreeMap<String, String>,
    #[serde(skip)]
    previous: Option<String>,
    #[serde(skip)]
    pub unavailable: bool,
}

const INVALID: &str = "Cannot read formatter styles. Check formatter.json.";
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.eq_ignore_ascii_case("Custom")
        && name.len() <= 24
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_".contains(c))
        && !BUILTINS.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
}
impl Styles {
    pub fn list(&self) -> impl Iterator<Item = (&str, Style)> {
        BUILTINS
            .into_iter()
            .chain(self.named.iter().map(|(n, s)| (n.as_str(), *s)))
    }
    pub fn chosen(&self, profile: Option<&str>) -> (&str, Style) {
        let name = profile
            .and_then(|id| self.profiles.get(id))
            .or(self.global.as_ref());
        self.list()
            .find(|(n, _)| Some(*n) == name.map(String::as_str))
            .unwrap_or(BUILTINS[0])
    }
    fn path() -> Result<PathBuf> {
        Ok(Profiles::path()?.with_file_name("formatter.json"))
    }
    pub fn load() -> Self {
        Self::path().and_then(Self::read).unwrap_or_else(|_| Self {
            unavailable: true,
            ..Self::default()
        })
    }
    fn read(path: PathBuf) -> Result<Self> {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= 65536 => {}
            _ => return Err(INVALID.into()),
        }
        let text = fs::read_to_string(path).map_err(|_| INVALID)?;
        let mut s: Self = serde_json::from_str(&text).map_err(|_| INVALID)?;
        if s.named.len() > 64
            || s.named.iter().any(|(n, v)| !valid_name(n) || !v.valid())
            || s.profiles
                .values()
                .chain(&s.global)
                .any(|n| !s.list().any(|(key, _)| key == n))
        {
            return Err(INVALID.into());
        }
        s.previous = Some(text);
        Ok(s)
    }
    pub fn save(self) -> Result<Self> {
        self.write(Self::path()?)
    }
    fn write(mut self, path: PathBuf) -> Result<Self> {
        let err = "Cannot save formatter styles.";
        if self.unavailable {
            return Err(INVALID.into());
        }
        let json = serde_json::to_string_pretty(&self).map_err(|_| err)?;
        if json.len() > 65536 || self.named.len() > 64 {
            return Err("Formatter style limit reached.".into());
        }
        fs::create_dir_all(path.parent().ok_or(err)?).io_context(err)?;
        self.previous = Some(files::save(path, self.previous, json)?.original);
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn styles_roundtrip_without_overwriting_concurrent_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("formatter.json");
        let mut s = Styles::default();
        s.named.insert("Team".into(), BUILTINS[1].1);
        s.global = Some("Team".into());
        s.profiles.insert("demo".into(), "Expanded".into());
        s.write(path.clone()).unwrap();
        let saved = Styles::read(path.clone()).unwrap();
        assert_eq!(saved.chosen(Some("demo")), BUILTINS[2]);
        assert_eq!(saved.chosen(None).0, "Team");
        fs::write(&path, "external").unwrap();
        assert!(saved.write(path.clone()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "external");
    }
}
