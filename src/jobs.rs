//! Reports are built from an allowlist, never from SQL, profile data or raw errors.
use crate::{
    app::{Action, App, Dialog, Status},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent};
use radverk::helper::Helper;
use std::collections::VecDeque;
use std::time::Instant;
use uuid::Uuid;

#[derive(Default)]
pub struct Inbox {
    pub notices: VecDeque<Notice>,

    pub publications: VecDeque<String>,
    pub background: bool,
    last_alert: Option<std::time::Instant>,
}
pub struct Notice {
    id: Uuid,
    unread: bool,
    attention: bool,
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
    pub fn unread(&self) -> usize {
        self.notices.iter().filter(|n| n.unread).count()
    }
    pub fn finished(&mut self, tab: Uuid, status: Status, ms: u128) {
        self.notices.push_front(Notice {
            id: Uuid::new_v4(),
            unread: true,
            attention: matches!(
                status,
                Status::Failed
                    | Status::Disconnected
                    | Status::TimedOut
                    | Status::Partial
                    | Status::CancelledPartial
            ),
            tab,
            text: format!("{status} · {ms} ms"),
        });
        self.notices.truncate(50);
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
    Run(Uuid, Instant),
    Notice(Uuid, Uuid),
    Transfer(Instant),
    Project(Option<Instant>),
    Capture(Instant),
    Agent,
    AgentQuery(Uuid),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Back,
    Move(isize),
    Open(Source),
    Read,
    Mark(Source),
    Cancel(Source),
    Filter(Filter),
    Doctor,
    System,
    Tools,
    Copy,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Filter {
    #[default]
    All,
    Running,
    Attention,
    Unread,
}
pub struct Row {
    pub text: String,
    pub source: Source,
    pub cancel: bool,
    pub unread: bool,
}
#[derive(Default)]
pub struct Panel {
    pub filter: Filter,
    pub message: &'static str,
    pub selected: usize,
    pub page: usize,
    pub rows: Vec<Row>,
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
            Char('M') => C::Read,
            Char('m') if k.modifiers.is_empty() => {
                C::Mark(self.rows.get(self.selected).filter(|r| r.unread)?.source)
            }
            F(6) if k.modifiers.is_empty() && k.kind == crossterm::event::KeyEventKind::Press => {
                C::Cancel(self.rows.get(self.selected).filter(|r| r.cancel)?.source)
            }
            Char('a') => C::Filter(Filter::All),
            Char('r') => C::Filter(Filter::Running),
            Char('!') => C::Filter(Filter::Attention),
            Char('u') => C::Filter(Filter::Unread),
            Up => C::Move(-1),
            Down => C::Move(1),
            PageUp => C::Move(-(self.page as isize)),
            PageDown => C::Move(self.page as isize),
            Enter => C::Open(self.rows.get(self.selected)?.source),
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
    // Counters and filtered lists share the same classification. Format labels
    // only when the panel actually needs them.
    fn visit_jobs(
        &self,
        mut visit: impl FnMut(Source, Filter, bool, bool, std::fmt::Arguments<'_>),
    ) {
        use Filter::*;
        if let Some(b) = &self.bacpac
            && let Some(log) = &b.activity
        {
            let stopping =
                matches!(&b.state,crate::provision::State::Running{stop,..} if stop.is_cancelled());
            let status = if stopping {
                "cancel requested"
            } else if b.running() {
                "running"
            } else {
                "review outcome"
            };
            visit(
                Source::Transfer(log.start),
                if b.running() { Running } else { Attention },
                false,
                b.running() && !stopping,
                format_args!("BACPAC · {status}"),
            );
        }
        let pending = self.agents.pending_count();
        if pending > 0 {
            visit(
                Source::Agent,
                Attention,
                false,
                false,
                format_args!("Agent Inbox · {pending} awaiting review"),
            )
        }
        if self.project.busy() || self.project.files.is_some() {
            let p = &self.project;
            visit(
                Source::Project(p.started),
                if p.busy() {
                    Running
                } else if !p.issues.is_empty() {
                    Attention
                } else {
                    All
                },
                false,
                p.started.is_some() && p.status != "Cancelling…",
                format_args!("SQL project · {}", p.status),
            )
        }
        if let Some(p) = &self.minimized_profiler {
            for c in &p.captures {
                let stopping = c.running() && c.stop.is_cancelled();
                visit(
                    Source::Capture(c.start),
                    if c.running() { Running } else { All },
                    false,
                    c.running() && !stopping,
                    format_args!(
                        "Profiler · {} · {}",
                        c.name,
                        if stopping {
                            "cancel requested"
                        } else {
                            c.status
                        }
                    ),
                )
            }
        }
        for (i, t) in self.tabs.iter().enumerate() {
            if t.save_error.is_some() {
                visit(
                    Source::Tab(t.id),
                    Attention,
                    false,
                    false,
                    format_args!("Tab {} · Save failed · review", i + 1),
                )
            }
            if t.query_running() {
                let cancelling = t.status == Status::Cancelling;
                visit(
                    Source::Run(t.id, t.start),
                    Running,
                    false,
                    !cancelling,
                    format_args!(
                        "Tab {} · {} · {} s",
                        i + 1,
                        if cancelling {
                            "cancel requested"
                        } else {
                            t.status.label()
                        },
                        t.start.elapsed().as_secs()
                    ),
                );
            } else if t.busy() {
                visit(
                    Source::Tab(t.id),
                    Running,
                    false,
                    false,
                    format_args!(
                        "Tab {} · {}",
                        i + 1,
                        if t.saving.is_some() {
                            "Saving"
                        } else {
                            "Working"
                        }
                    ),
                )
            }
        }
        for (id, number, tool, time, status, running) in self.agents.query_jobs() {
            let group = if running {
                Running
            } else if matches!(
                status,
                "failed"
                    | "partial"
                    | "timeout"
                    | "forbidden"
                    | "unknown"
                    | "disconnected"
                    | "permission_denied"
            ) {
                Attention
            } else {
                All
            };
            visit(
                Source::AgentQuery(id),
                group,
                false,
                running && status != "cancel requested",
                format_args!("Agent #{number} · {tool} · {time} · {status}"),
            );
        }
        for n in &self.inbox.notices {
            let mark = if n.unread { "●" } else { " " };
            let source = Source::Notice(n.id, n.tab);
            let group = if n.attention { Attention } else { All };
            if let Some(i) = self.tabs.iter().position(|t| t.id == n.tab) {
                visit(
                    source,
                    group,
                    n.unread,
                    false,
                    format_args!("{mark} Tab {} · {}", i + 1, n.text),
                )
            } else {
                visit(
                    source,
                    group,
                    n.unread,
                    false,
                    format_args!("{mark} Closed tab · {}", n.text),
                )
            }
        }
    }
    pub fn job_counts(&self) -> [usize; 3] {
        let mut totals = [0, 0, self.inbox.unread()];
        self.visit_jobs(|_, group, _, _, _| {
            totals[0] += usize::from(group == Filter::Running);
            totals[1] += usize::from(group == Filter::Attention);
        });
        totals
    }
    pub fn job_rows(&self, filter: Filter) -> Vec<Row> {
        let mut rows = vec![];
        self.visit_jobs(|source, group, unread, cancel, label| {
            if filter == Filter::All || group == filter || (filter == Filter::Unread && unread) {
                rows.push(Row {
                    text: label.to_string(),
                    source,
                    cancel,
                    unread,
                })
            }
        });
        rows
    }
    fn cancel_selected(&mut self, source: Source) -> bool {
        match source {
            Source::Run(id, start) => {
                let Some(i) = self.tabs.iter().position(|t| {
                    t.id == id
                        && t.start == start
                        && t.query_running()
                        && t.status != Status::Cancelling
                }) else {
                    return false;
                };
                self.cancel_tab_query(i);
            }
            Source::AgentQuery(id) => return self.agents.cancel_job(id),
            Source::Project(Some(time))
                if self.project.started == Some(time) && self.project.busy() =>
            {
                self.project_action(crate::project::Command::Cancel)
            }
            Source::Transfer(time)
                if let Some(b) = &mut self.bacpac
                    && b.running()
                    && b.activity.as_ref().is_some_and(|a| a.start == time) =>
            {
                b.cancel_running()
            }
            Source::Capture(time)
                if let Some(c) = self
                    .minimized_profiler
                    .as_ref()
                    .and_then(|p| p.captures.iter().find(|c| c.start == time && c.running())) =>
            {
                c.stop.cancel()
            }
            _ => return false,
        }
        true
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
            C::Read => {
                for n in &mut self.inbox.notices {
                    n.unread = false
                }
            }
            C::Mark(source @ Source::Notice(id, _))
                if p.rows
                    .get(p.selected)
                    .is_some_and(|r| r.source == source && r.unread) =>
            {
                if let Some(n) = self.inbox.notices.iter_mut().find(|n| n.id == id) {
                    n.unread = false
                }
            }
            C::Filter(filter) => {
                p.filter = filter;
                p.rows.clear();
                p.selected = 0;
                p.message = "";
            }
            C::Cancel(source)
                if p.rows
                    .get(p.selected)
                    .is_some_and(|r| r.source == source && r.cancel) =>
            {
                p.rows[p.selected].cancel = false;
                let sent = self.cancel_selected(source);
                if let Some(Dialog::Jobs(p)) = &mut self.dialog {
                    p.message = if sent {
                        "Stop requested · Check outcome and possible partial changes."
                    } else {
                        "Job ended or cancellation unavailable."
                    };
                }
            }
            C::Move(d) => {
                p.message = "";
                if p.selected >= p.rows.len() {
                    p.selected = if d >= 0 {
                        0
                    } else {
                        p.rows.len().saturating_sub(1)
                    };
                    return;
                }
                p.selected = p
                    .selected
                    .saturating_add_signed(d)
                    .min(p.rows.len().saturating_sub(1))
            }
            C::Open(source) if p.rows.iter().any(|r| r.source == source) => {
                let action = match source {
                    Source::Tab(id) | Source::Run(id, _) | Source::Notice(_, id) => self
                        .tabs
                        .iter()
                        .position(|t| t.id == id)
                        .map(Action::Switch),
                    Source::Transfer(time) => self
                        .bacpac
                        .as_ref()
                        .is_some_and(|b| b.activity.as_ref().is_some_and(|a| a.start == time))
                        .then_some(Action::ResumeBacpac),
                    Source::AgentQuery(id) => {
                        self.dialog = None;
                        self.open_agent_job(id);
                        return;
                    }
                    Source::Capture(time) => self.minimized_profiler.as_mut().and_then(|p| {
                        p.selected = p.captures.iter().position(|c| c.start == time)?;
                        Some(Action::LiveProfiler)
                    }),
                    Source::Agent => {
                        (self.agents.pending_count() > 0).then_some(Action::AgentInbox)
                    }
                    Source::Project(time) => {
                        (time == self.project.started).then_some(Action::Project)
                    }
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
