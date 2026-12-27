//! The visible tree is a projection. Source indices belong to tabs and must stay stable.
use crate::app::{App, Pane};
use radverk::storage::{GroupColors, Profile, ProfileColor, Result};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Connections {
    pub stars: BTreeSet<String>,
    pub saving_stars: Option<crate::workspace::Job<BTreeSet<String>>>,
    pub colors: GroupColors,
    pub collapsed: BTreeSet<String>,
    pub group: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Row<'a> {
    Group(&'a str),
    Source(usize),
}

pub fn valid(path: &str) -> bool {
    path.split('/')
        .all(|s| !s.trim().is_empty() && s.trim() == s)
        && !path.chars().any(char::is_control)
}

// Treat legacy names with empty components as a single, still reachable group.
pub fn paths(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    let nested = valid(path);
    path.match_indices('/')
        .filter(move |_| nested)
        .map(|(i, _)| &path[..i])
        .chain((!path.is_empty()).then_some(path))
}

pub fn under(path: &str, parent: &str) -> bool {
    path == parent
        || (valid(path)
            && path
                .strip_prefix(parent)
                .is_some_and(|s| s.starts_with('/')))
}

pub fn color(colors: &GroupColors, path: &str) -> Option<ProfileColor> {
    paths(path).rev().find_map(|p| colors.get(p).copied())
}

impl Connections {
    pub fn marker(&self, p: &Profile) -> Option<ProfileColor> {
        p.color.or_else(|| color(&self.colors, &p.group))
    }

    pub fn reveal(&mut self, path: &str) {
        self.group = None;
        for key in paths(path) {
            self.collapsed.remove(key);
        }
    }
}

impl App {
    pub fn connection_rows(&self) -> (Vec<Row<'_>>, usize) {
        let mut sources: Vec<_> = self
            .sources
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.retired)
            .map(|(i, s)| (paths(&s.profile.group).collect::<Vec<_>>(), i))
            .collect();
        sources.sort_by(|(left, i), (right, j)| {
            left.cmp(right).then_with(|| {
                self.sources[*i]
                    .profile
                    .name
                    .cmp(&self.sources[*j].profile.name)
            })
        });
        let mut rows = Vec::new();
        let mut shown = BTreeSet::new();
        'profile: for (groups, i) in sources {
            for path in groups {
                if shown.insert(path) {
                    rows.push(Row::Group(path));
                }
                if self.connections.collapsed.contains(path) {
                    continue 'profile;
                }
            }
            rows.push(Row::Source(i));
        }
        let current = self
            .connections
            .group
            .as_deref()
            .map_or(Row::Source(self.target), Row::Group);
        let selected = rows.iter().position(|&r| r == current).unwrap_or_default();
        (rows, selected)
    }

    pub fn browse_connections(&mut self, delta: isize) {
        let (rows, selected) = self.connection_rows();
        if let Some(row) = rows.get(
            selected
                .saturating_add_signed(delta)
                .min(rows.len().saturating_sub(1)),
        ) {
            match *row {
                Row::Group(path) => self.connections.group = Some(path.to_owned()),
                Row::Source(i) => self.select_target(i),
            }
        }
    }

    pub fn toggle_group(&mut self, row: Option<usize>) {
        let (rows, selected) = self.connection_rows();
        if let Some(Row::Group(path)) = rows.get(row.unwrap_or(selected)) {
            let path = path.to_string();
            self.focus(Pane::Connections);
            if !self.connections.collapsed.remove(&path) {
                self.connections.collapsed.insert(path.clone());
            }
            self.connections.group = Some(path);
        }
    }

    pub fn branch(&mut self, expand: bool) {
        let current = self.connections.group.as_deref();
        if let Some(path) = current
            && self.connections.collapsed.contains(path) == expand
        {
            self.toggle_group(None);
        } else if expand && current.is_some() {
            self.browse_connections(1);
        } else if !expand {
            let path = current.unwrap_or(&self.sources[self.target].profile.group);
            let parent = paths(path)
                .rev()
                .nth(usize::from(current.is_some()))
                .map(str::to_owned);
            if parent.is_some() {
                self.connections.group = parent;
            }
        }
    }
}

pub struct Edit {
    pub from: String,
    pub to: String,
    pub color: Option<ProfileColor>,
}

impl Edit {
    pub fn validate(&self, profiles: &[Profile], colors: &GroupColors) -> Result<usize> {
        if self.from.is_empty() || !valid(&self.to) {
            return Err(
                "Use a path like Team/Operations with no empty names or outer spaces.".into(),
            );
        }
        let count = profiles
            .iter()
            .filter(|p| under(&p.group, &self.from))
            .count();
        if count == 0 {
            return Err("Group no longer exists.".into());
        }
        if self.from != self.to
            && (under(&self.to, &self.from)
                || profiles.iter().any(|p| under(&p.group, &self.to))
                || colors.keys().any(|p| under(p, &self.to)))
        {
            return Err("Choose a new path outside this group and existing destinations.".into());
        }
        Ok(count)
    }

    pub fn renamed(&self, path: &str) -> String {
        if under(path, &self.from) {
            format!("{}{}", self.to, &path[self.from.len()..])
        } else {
            path.to_owned()
        }
    }

    pub fn apply(&self, profiles: &mut [Profile], colors: &mut GroupColors) -> Result<()> {
        self.validate(profiles, colors)?;
        for p in profiles {
            p.group = self.renamed(&p.group);
        }
        *colors = std::mem::take(colors)
            .into_iter()
            .map(|(path, c)| (self.renamed(&path), c))
            .collect();
        if let Some(c) = self.color {
            colors.insert(self.to.clone(), c);
        } else {
            colors.remove(&self.to);
        }
        Ok(())
    }
}
