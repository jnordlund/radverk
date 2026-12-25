use super::*;
use crate::{app::Tab, demo};

impl Tab {
    fn protected(&self) -> bool {
        self.busy() || self.restoring.is_some() || self.query.transaction || self.editor.dirty()
    }
}

impl App {
    pub fn tab_target(&self, index: usize) -> String {
        let t = &self.tabs[index];
        if let Some(s) = self.sources.get(t.target) {
            let p = &s.profile;
            format!(
                "{} · {} · {} / {}",
                p.environment,
                p.name,
                p.endpoint(),
                t.query.database.as_ref().unwrap_or(&p.database)
            )
        } else {
            let (env, name) = demo::TARGETS[t.target];
            format!("{env} · {name} / Demo")
        }
    }

    pub(crate) fn sidebar_draft(&mut self, target: usize, name: &str, sql: &str) {
        if self.sources.get(target).is_some_and(|s| s.retired) {
            self.notice = "Profile changed. Reopen it first.".into();
            return;
        }
        let mut tab = self.blank(target, name, "");
        if !sql.is_empty() {
            tab.editor.insert(sql);
        }
        self.tabs.push(tab);
        self.act(Switch(self.tabs.len() - 1));
        self.act(Editor);
    }

    pub(crate) fn copy_sql_tab(&mut self, i: usize) {
        self.draft_from_tab(i, true);
    }

    fn draft_from_tab(&mut self, i: usize, copy: bool) {
        let tab = &self.tabs[i];
        let mut target = tab.target;
        let sql = if copy {
            tab.editor.file_text()
        } else {
            String::new()
        };
        if let Some(db) = tab.query.database.clone() {
            let id = self.sources[target].profile.id.clone();
            let Some(t) = self.database_target(&id, &db) else {
                self.notice = "Database unavailable.".into();
                return;
            };
            target = t;
        }
        self.sidebar_draft(target, "untitled", &sql);
    }

    pub fn reorder_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len()
            || to >= self.tabs.len()
            || self.tabs[from].pinned != self.tabs[to].pinned
        {
            return;
        }
        let active = self.tab().id;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.current = self.tabs.iter().position(|t| t.id == active).unwrap();
        self.tab_cursor = to;
        self.last_click = None;
    }

    pub(super) fn tab_command(&mut self, cmd: C) {
        let i = self.tab_cursor;
        let tab = &self.tabs[i];
        match cmd {
            C::TabInfo => {
                let mut lines = vec![self.tab_label(i), self.tab_target(i)];
                if let Some(s) = self.sources.get(tab.target) {
                    lines.push(format!(
                        "Authentication · {}",
                        crate::profiles::authentication(&s.profile)
                    ));
                }
                if let Some(f) = &tab.file {
                    lines.push(f.path.display().to_string());
                }
                lines.push(format!(
                    "{} · {} · {}",
                    tab.status,
                    if tab.editor.dirty() {
                        "Unsaved"
                    } else {
                        "Unchanged"
                    },
                    if tab.query.transaction {
                        "Open transaction"
                    } else {
                        "No open transaction reported"
                    }
                ));
                self.show_sidebar("Query details", Mode::Read, lines, vec![]);
            }
            C::Rename => self.show_sidebar(
                "Rename tab · Empty restores the original name",
                Mode::Rename,
                vec![self.tab_label(i)],
                vec![],
            ),
            C::MoveTab(d) => self.reorder_tab(i, i.saturating_add_signed(d)),
            C::PinTab => {
                let pinned = self.tabs.partition_point(|t| t.pinned);
                let pin = !tab.pinned;
                let to = if pin { pinned } else { pinned - 1 };
                self.reorder_tab(i, to);
                self.tabs[to].pinned = pin;
            }
            C::FindTab => self.find_tabs(),
            C::NewHere | C::Duplicate => self.draft_from_tab(i, cmd == C::Duplicate),
            C::TabSaveAs | C::SaveLibrary => {
                self.act(Switch(i));
                if cmd == C::TabSaveAs {
                    self.act(SaveAs);
                } else {
                    self.sidebar_library(false);
                }
            }
            C::CompareSql => {
                let ids: Vec<_> = (0..self.tabs.len()).filter(|&j| j != i).collect();
                if ids.is_empty() {
                    self.notice = "Open another query first.".into();
                    return;
                }
                let lines = ids
                    .iter()
                    .map(|&j| format!("{} · {}", self.tab_label(j), self.tab_target(j)))
                    .collect();
                self.show_sidebar(
                    format!("Compare {} with", self.tab_label(i)),
                    Mode::Compare,
                    lines,
                    ids,
                );
            }
            C::CloseRight | C::CloseSaved => {
                let ids = (0..self.tabs.len())
                    .filter(|&j| {
                        !self.tabs[j].pinned
                            && if cmd == C::CloseRight {
                                j > i
                            } else {
                                self.tabs[j].file.is_some() && !self.tabs[j].editor.dirty()
                            }
                    })
                    .collect();
                self.begin_close(false, ids)
            }
            C::CloseOthers => {
                let ids: Vec<_> = (0..self.tabs.len())
                    .filter(|&j| j != i && !self.tabs[j].pinned)
                    .collect();
                if ids.is_empty() {
                    self.notice = "No other unpinned tabs.".into();
                    return;
                }
                if self.agents.active() || ids.iter().any(|&j| self.tabs[j].protected()) {
                    self.begin_close(false, ids);
                    return;
                }
                let lines = ids
                    .iter()
                    .map(|&j| format!("{} · {}", self.tab_label(j), self.tab_target(j)))
                    .collect();
                self.show_sidebar("Close these unpinned tabs?", Mode::Close, lines, ids);
            }
            C::Retarget => {
                let ids: Vec<_> = self
                    .sources
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !s.retired)
                    .map(|(i, _)| i)
                    .collect();
                if ids.is_empty() {
                    return;
                }
                let lines = ids
                    .iter()
                    .map(|&j| {
                        let p = &self.sources[j].profile;
                        format!(
                            "{} · {} · {} / {}",
                            p.environment,
                            p.name,
                            p.endpoint(),
                            p.database
                        )
                    })
                    .collect();
                self.show_sidebar(
                    "Change connection · Choose a destination",
                    Mode::Targets,
                    lines,
                    ids,
                );
            }
            _ => {}
        }
    }

    pub(super) fn tab_choice(&mut self, p: &Panel) {
        let i = self.tab_cursor;
        match p.mode {
            Mode::Rename => {
                self.tabs[i].alias = (!p.input.trim().is_empty()).then(|| p.input.trim().to_owned())
            }
            Mode::Compare => {
                let j = p.indices[p.selected];
                let a = self.tabs[i].editor.file_text();
                let b = self.tabs[j].editor.file_text();
                let mut left = a.split('\n');
                let mut right = b.split('\n');
                let mut lines = vec![];
                for n in 1.. {
                    let pair = (left.next(), right.next());
                    if pair == (None, None) {
                        break;
                    }
                    if pair.0 != pair.1 {
                        if let Some(s) = pair.0 {
                            lines.push(format!("- {n}  {s}"));
                        }
                        if let Some(s) = pair.1 {
                            lines.push(format!("+ {n}  {s}"));
                        }
                    }
                    if lines.len() >= 1000 {
                        lines.push("Comparison truncated at 1,000 lines.".into());
                        break;
                    }
                }
                if lines.is_empty() {
                    lines.push("Identical SQL".into());
                }
                self.show_sidebar(
                    format!(
                        "Compare lines · − {}  + {}",
                        self.tab_label(i),
                        self.tab_label(j)
                    ),
                    Mode::Read,
                    lines,
                    vec![],
                );
            }
            Mode::Targets => self.show_sidebar(
                "Review connection",
                Mode::Change(p.indices[p.selected]),
                vec![
                    format!("From {}", self.tab_target(i)),
                    format!("To   {}", p.lines[p.selected]),
                    "Opens a new, unsaved copy. Original results and session stay in the old tab."
                        .into(),
                    "No SQL will run.".into(),
                ],
                vec![],
            ),
            Mode::Change(target) => {
                let sql = self.tabs[i].editor.file_text();
                self.sidebar_draft(target, "untitled", &sql);
            }
            Mode::Close => {
                if self.opening.is_some()
                    || self
                        .tabs
                        .iter()
                        .any(|t| !t.pinned && t.id != p.tab && t.protected())
                {
                    self.notice = "Tabs changed or busy. Review again.".into();
                    return;
                }
                self.act(Switch(i));
                self.tabs.retain(|t| t.pinned || t.id == p.tab);
                self.current = self.tabs.iter().position(|t| t.id == p.tab).unwrap();
                self.tab_cursor = self.current;
            }
            _ => {}
        }
    }
}
