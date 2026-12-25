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
    pub publications: VecDeque<String>,
    pub background: bool,
    last_alert: Option<std::time::Instant>,
}
pub struct Notice {
    tab: Uuid,
    text: String,
}
// Do not interpolate query text, outcomes, target names or paths into any
// external command. Suppress output so helpers cannot write to the terminal.
fn local_command(program: &str, args: &[&str]) -> Option<bool> {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let now = Instant::now();
    while now.elapsed() < Duration::from_secs(3) {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.success()),
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}
impl Inbox {
    pub fn alert(&mut self, enabled: bool) {
        if !enabled
            || !self.background
            || self.last_alert.is_some_and(|t| t.elapsed().as_secs() < 10)
        {
            return;
        }
        self.last_alert = Some(std::time::Instant::now());
        let _ = start(|| {
            #[cfg(target_os = "macos")]
            local_command(
                "/usr/bin/osascript",
                &[
                    "-e",
                    r#"display notification "A query finished. Check Jobs for details." with title "Radverk""#,
                ],
            );
            #[cfg(not(target_os = "macos"))]
            local_command(
                "/usr/bin/notify-send",
                &["Radverk", "A query finished. Check Jobs for details."],
            );
            Ok(())
        });
    }
    pub fn record_publish(&mut self, form: &crate::provision::Form, ok: bool) {
        let package = std::path::Path::new(&form.file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("DACPAC");
        self.publications.push_front(format!(
            "{} · {} · {} · {}\n{:?} → {:?} / {:?}",
            chrono::Local::now().format("%F %T"),
            form.profile.environment,
            if form.selected.is_some() {
                "UPDATE"
            } else {
                "CREATE"
            },
            if ok {
                "Completed"
            } else {
                "Not confirmed · check target"
            },
            package,
            form.profile.name,
            form.name
        ));
        self.publications.truncate(50);
    }
    pub fn finished(&mut self, tab: Uuid, status: &str, ms: u128) {
        self.notices.push_front(Notice {
            tab,
            text: format!("{status} · {ms} ms"),
        });
        self.notices.truncate(50);
        self.unread = (self.unread + 1).min(self.notices.len());
    }
}
#[cfg(target_os = "macos")]
fn signature() -> &'static str {
    use security_framework::os::macos::code_signing::{
        Flags, SecCode, SecRequirement, SecStaticCode,
    };
    if crate::about::replaced() {
        return "Replaced · restart";
    }
    let Ok(req) = "anchor apple generic".parse::<SecRequirement>() else {
        return "Unavailable";
    };
    let Ok(code) = SecCode::for_self(Flags::NONE)
        .and_then(|c| c.path(Flags::NONE))
        .and_then(|url| SecStaticCode::from_path(&url, Flags::NONE))
    else {
        return "Unavailable";
    };
    if code
        .check_validity(Flags::STRICT_VALIDATE | Flags::NO_NETWORK_ACCESS, &req)
        .is_ok()
        && !crate::about::replaced()
    {
        "Apple chain verified offline"
    } else {
        "Apple chain not verified"
    }
}
#[cfg(not(target_os = "macos"))]
fn signature() -> &'static str {
    "Not applicable"
}

pub fn report(json: bool) -> String {
    selected_report(json, true, true)
}
fn selected_report(json: bool, system: bool, tools: bool) -> String {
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
    let mut fields = vec![("Radverk", crate::cli::VERSION.to_string())];
    if system {
        let binaries = std::env::var_os("PATH")
            .map(|p| {
                std::env::split_paths(&p)
                    .filter(|d| d.is_absolute())
                    .filter_map(|dir| {
                        let path = dir.join("radverk");
                        path.is_file().then(|| path.canonicalize().ok()).flatten()
                    })
                    .collect::<std::collections::HashSet<_>>()
                    .len()
            })
            .unwrap_or_default();
        fields.extend([
            ("Installation", crate::about::installation().into()),
            ("Code signature", signature().into()),
            ("Distinct Radverk files on PATH", binaries.to_string()),
            (
                "Platform",
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
            ("Config directory", config.to_string()),
        ]);
    }
    if tools {
        fields.extend([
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
        ]);
    }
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
    System,
    Tools,
    Copy,
}
#[derive(Default)]
pub struct Panel {
    pub selected: usize,
    pub page: usize,
    pub rows: Vec<(String, Source)>,
    pub preview: Option<String>,
    pub hide_system: bool,
    pub hide_tools: bool,
    pub job: Option<Job<String>>,
}
impl Panel {
    fn refresh(&mut self) {
        self.preview = None;
        let (system, tools) = (!self.hide_system, !self.hide_tools);
        self.job = Some(start(move || Ok(selected_report(false, system, tools))));
    }
    pub fn key(&self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        Some(Action::JobCommand(match k.code {
            Esc => C::Back,
            Char('s') if self.preview.is_some() => C::System,
            Char('t') if self.preview.is_some() => C::Tools,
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
            C::System | C::Tools if p.preview.is_some() => {
                if cmd == C::System {
                    p.hide_system = !p.hide_system
                } else {
                    p.hide_tools = !p.hide_tools
                }
                p.refresh();
            }
            C::Copy if let Some(text) = p.preview.clone() => self.copy_report(move || text),
            _ if p.preview.is_some() || p.job.is_some() => {}
            C::Doctor => p.refresh(),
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

#[test]
fn desktop_alerts_require_background_and_opt_in_and_coalesce() {
    let mut app = App::new();
    app.inbox.alert(true);
    app.input(crossterm::event::Event::FocusLost);
    assert!(app.inbox.background && !app.settings.alerts());
    app.inbox.alert(false);
    assert!(app.inbox.last_alert.is_none());
    let last = std::time::Instant::now();
    app.inbox.last_alert = Some(last);
    app.inbox.alert(true);
    assert_eq!(app.inbox.last_alert, Some(last));
    app.input(crossterm::event::Event::FocusGained);
    assert!(!app.inbox.background);
}
