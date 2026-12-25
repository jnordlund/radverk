//! Reports are built from an allowlist, never from SQL, profile data or raw errors.
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent};
use radverk::helper::Helper;
use std::collections::VecDeque;
use uuid::Uuid;

#[derive(Default)]
pub struct Inbox {
    pub notices: VecDeque<Notice>,
    pub unread: usize,
}
pub struct Notice {
    tab: Uuid,
    text: String,
}
impl Inbox {
    pub fn finished(&mut self, tab: Uuid, status: &str, ms: u128) {
        self.notices.push_front(Notice {
            tab,
            text: format!("{status} · {ms} ms"),
        });
        self.notices.truncate(50);
        self.unread = (self.unread + 1).min(self.notices.len());
    }
}
pub fn report(json: bool) -> String {
    let in_path = |name: &str| {
        std::env::var_os("PATH").is_some_and(|p| {
            std::env::split_paths(&p).any(|dir| dir.is_absolute() && dir.join(name).is_file())
        })
    };
    let config = radverk::storage::Profiles::path()
        .ok()
        .is_some_and(|p| p.parent().is_some_and(|d| d.is_dir()));
    let clipboard = ["pbcopy", "wl-copy", "xclip", "xsel"]
        .iter()
        .any(|name| in_path(name));
    let fields = [
        ("Radverk", crate::cli::VERSION.to_string()),
        (
            "Platform",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        ("Config directory", config.to_string()),
        ("SQL helper", Helper::Sql.executable().is_some().to_string()),
        (
            "DacFx helper",
            Helper::Bacpac.executable().is_some().to_string(),
        ),
        (".NET on PATH", in_path("dotnet").to_string()),
        ("Clipboard tool", clipboard.to_string()),
        (
            "Rex block detected",
            std::env::var_os("REX_BLOCK").is_some().to_string(),
        ),
    ];
    if json {
        serde_json::to_string(
            &fields
                .into_iter()
                .collect::<std::collections::BTreeMap<_, _>>(),
        )
        .unwrap()
    } else {
        fields
            .into_iter()
            .map(|(name, v)| format!("- {name}  {v}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Tab(Uuid),
    Transfer,
    Project,
    Agent,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Back,
    Move(isize),
    Open(Source),
    Read,
    Doctor,
    Copy,
}
#[derive(Default)]
pub struct Panel {
    pub selected: usize,
    pub page: usize,
    pub rows: Vec<(String, Source)>,
    pub preview: Option<String>,
    pub job: Option<Job<String>>,
}
impl Panel {
    pub fn key(&self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        Some(Action::JobCommand(match k.code {
            Esc => C::Back,
            Char('y') if self.preview.is_some() => C::Copy,
            _ if self.preview.is_some() => return None,
            Char('d') => C::Doctor,
            Char('m') => C::Read,
            Up => C::Move(-1),
            Down => C::Move(1),
            PageUp => C::Move(-(self.page as isize)),
            PageDown => C::Move(self.page as isize),
            Enter => C::Open(self.rows.get(self.selected)?.1),
            _ => return None,
        }))
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            self.preview = Some(result.unwrap_or_else(|_| "Local checks failed.".into()))
        }
    }
}
impl App {
    pub fn job_rows(&self) -> Vec<(String, Source)> {
        let mut rows = Vec::new();
        if let Some(b) = &self.bacpac {
            rows.push((
                if b.running() {
                    "BACPAC · running"
                } else {
                    "BACPAC · review outcome"
                }
                .to_owned(),
                Source::Transfer,
            ));
        }
        let pending = self.agents.pending_count();
        if pending > 0 {
            rows.push((
                format!("Agent Inbox · {pending} awaiting review"),
                Source::Agent,
            ))
        }
        if self.project.busy() || self.project.files.is_some() {
            rows.push((
                format!("SQL project · {}", self.project.status),
                Source::Project,
            ))
        }
        for (i, t) in self.tabs.iter().enumerate() {
            if t.busy() || t.save_error.is_some() {
                let status = if t.save_error.is_some() {
                    "Save failed · review"
                } else if t.saving.is_some() {
                    "Saving"
                } else {
                    "Working"
                };
                rows.push((format!("Tab {} · {status}", i + 1), Source::Tab(t.id)));
            }
        }
        for (n, result) in self.inbox.notices.iter().enumerate() {
            let mark = if n < self.inbox.unread { "●" } else { " " };
            let tab = self
                .tabs
                .iter()
                .position(|t| t.id == result.tab)
                .map_or_else(|| "Closed tab".into(), |i| format!("Tab {}", i + 1));
            rows.push((
                format!("{mark} {tab} · {}", result.text),
                Source::Tab(result.tab),
            ));
        }
        rows
    }
    pub fn job_action(&mut self, action: Action) {
        use Command as C;
        let (Some(Dialog::Jobs(p)), Action::JobCommand(cmd)) = (&mut self.dialog, action) else {
            return;
        };
        match cmd {
            C::Back if p.preview.is_some() => p.preview = None,
            C::Back => self.dialog = None,
            C::Copy if let Some(text) = p.preview.clone() => self.copy_report(move || text),
            _ if p.preview.is_some() || p.job.is_some() => {}
            C::Doctor => p.job = Some(start(|| Ok(report(false)))),
            C::Read => self.inbox.unread = 0,
            C::Move(d) => {
                p.selected = p
                    .selected
                    .saturating_add_signed(d)
                    .min(p.rows.len().saturating_sub(1))
            }
            C::Open(source) if p.rows.iter().any(|(_, s)| *s == source) => {
                let action = match source {
                    Source::Tab(id) => self
                        .tabs
                        .iter()
                        .position(|t| t.id == id)
                        .map(Action::Switch),
                    Source::Transfer => self.bacpac.is_some().then_some(Action::ResumeBacpac),
                    Source::Agent => {
                        (self.agents.pending_count() > 0).then_some(Action::AgentInbox)
                    }
                    Source::Project => Some(Action::Project),
                };
                self.dialog = None;
                if let Some(action) = action {
                    self.act(action)
                } else {
                    self.notice = "Job source closed.".into()
                }
            }
            _ => {}
        }
    }
}
