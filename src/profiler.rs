mod files;
mod input;
use crate::{
    app::{Action, App, Dialog},
    document::{Document, Format},
    query::{REVIEW_WIDTH, ReviewBody},
    workspace::{Job, poll, start},
};
use radverk::{
    db::{
        Database,
        profiler::{Event, Settings, Snapshot, Template, Trace},
    },
    storage::{Profile, Result},
};
use std::{
    fmt::Write,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Template,
    Duration,
    Limit,
    New,
    Select(usize),
    Filter,
    Field(usize),
    Export,
    Pause,
    Minimize,
    ToggleSql,
    Sort,
    Summary,
    Threshold,
    Slot,
    Save,
    Load,
    Slow,
    Radverk,
    Scroll(isize),
}

#[derive(Default, Clone, PartialEq)]
pub struct Filter(pub [String; 4]);

impl Filter {
    fn validate(&self) -> Result<()> {
        let [session, _, ms, _] = &self.0;
        if self
            .0
            .iter()
            .any(|field| field.len() > 1024 || field.chars().any(char::is_control))
        {
            return Err("Use at most 1024 bytes per filter.".into());
        }
        if !session.is_empty() && !session.parse::<i32>().is_ok_and(|id| id > 0) {
            return Err("Use a positive session ID.".into());
        }
        if !ms.is_empty() && ms.parse::<u32>().is_err() {
            return Err("Use whole milliseconds.".into());
        }
        Ok(())
    }
    fn matches(&self, e: &Event) -> bool {
        let [session, app, ms, text] = &self.0;
        let contains =
            |s: &str, q: &str| q.is_empty() || s.to_lowercase().contains(&q.to_lowercase());
        (session.is_empty() || e.session == session.parse().ok())
            && (ms.is_empty()
                || e.duration_us
                    .is_some_and(|us| us >= ms.parse::<i64>().unwrap_or_default() * 1000))
            && contains(&e.application, app)
            && contains(&e.sql, text)
    }
    pub fn active(&self) -> bool {
        self.0.iter().any(|s| !s.is_empty())
    }
}

pub enum Form {
    Filter(Filter, usize),
    Export(String, Arc<Snapshot>),
    Open(String),
}

pub struct View {
    pub document: Document,
    pub count: usize,
    pub clipped: usize,
    pub data: Arc<Snapshot>,
}
#[derive(Clone, Copy, Default)]
pub struct DisplayOptions {
    pub order: usize,
    pub hide_sql: bool,
    pub summary: bool,
    pub threshold: usize,
}
pub const ORDERS: [&str; 5] = ["Time", "Duration", "CPU", "Reads", "App"];
pub const THRESHOLDS: [i64; 4] = [1000, 2500, 5000, 100];

fn view(data: Arc<Snapshot>, filter: Filter, options: DisplayOptions) -> View {
    let mut text = String::new();
    let mut count = 0;
    let mut clipped = 0;
    let mut events = data
        .events
        .iter()
        .filter(|e| filter.matches(e))
        .collect::<Vec<_>>();
    match options.order {
        1 => events.sort_by_key(|e| std::cmp::Reverse(e.duration_us)),
        2 => events.sort_by_key(|e| std::cmp::Reverse(e.cpu_us)),
        3 => events.sort_by_key(|e| std::cmp::Reverse(e.reads)),
        4 => events.sort_by_key(|e| &e.application),
        _ => {}
    }
    if options.summary && !events.is_empty() {
        writeln!(text, "Summary · {} matching retained events", events.len()).unwrap();
        for (i, label) in ["Longest", "Highest CPU", "Most reads"].iter().enumerate() {
            let metric = |e: &Event| [e.duration_us, e.cpu_us, e.reads][i];
            if let Some((n, e)) = events
                .iter()
                .filter_map(|e| metric(e).map(|v| (v, e)))
                .max_by_key(|(v, _)| *v)
            {
                let value = if i == 2 {
                    n.to_string()
                } else {
                    format!("{:.2} ms", n as f64 / 1000.)
                };
                writeln!(
                    text,
                    "{label} · {value} · {} · {}",
                    e.utc,
                    e.application.replace(char::is_control, " ")
                )
                .unwrap();
                if !options.hide_sql {
                    writeln!(text, "{}", e.sql.replace(char::is_control, " ")).unwrap();
                }
            }
        }
    }
    for event in events {
        count += 1;
        clipped += usize::from(event.clipped);
        if options.summary {
            continue;
        }
        let name = match event.name.as_str() {
            "sql_batch_completed" => "Batch",
            "rpc_completed" => "RPC",
            other => other,
        };
        let ms = |v: Option<i64>| {
            v.map(|n| format!("{:.2}", n as f64 / 1000.))
                .unwrap_or("—".into())
        };
        let num = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or("—".into());
        let stamp = event.utc.get(..23).unwrap_or(&event.utc);
        writeln!(
            text,
            "{stamp} {name} #{} · {}\n{}{} ms · CPU {} ms · {} reads{}",
            num(event.session.map(i64::from)),
            event.application.replace(char::is_control, " "),
            if event
                .duration_us
                .is_some_and(|d| d >= THRESHOLDS[options.threshold] * 1000)
            {
                "Slow · "
            } else {
                ""
            },
            ms(event.duration_us),
            ms(event.cpu_us),
            num(event.reads),
            if event.clipped { " · [clipped]" } else { "" },
        )
        .unwrap();
        if !options.hide_sql {
            writeln!(text, "{}", event.sql.replace(char::is_control, " ")).unwrap();
        }
    }
    if count == 0 {
        text.push_str("No matching events in the retained buffer.");
    }
    View {
        document: Document::plain(&text, REVIEW_WIDTH, Format::Value),
        count,
        clipped,
        data,
    }
}

pub struct Capture {
    pub options: DisplayOptions,
    pub name: String,
    pub settings: Settings,
    pub filter: Filter,
    pub status: &'static str,
    pub stop: CancellationToken,
    pub view: Option<View>,
    frozen: Option<Arc<Snapshot>>,
    pub scroll: usize,
    pub page: usize,
    pub(crate) start: Instant,
    elapsed: Option<u64>,
    job: Option<Job<()>>,
    updates: Option<Receiver<Arc<Snapshot>>>,
    rendering: Option<Job<View>>,
    data: Arc<Snapshot>,
}

impl Capture {
    fn new(name: String, settings: Settings, filter: Filter) -> Self {
        Self {
            options: Default::default(),
            name,
            settings,
            filter,
            status: "Starting…",
            stop: Default::default(),
            view: None,
            frozen: None,
            scroll: 0,
            page: 1,
            start: Instant::now(),
            elapsed: None,
            job: None,
            updates: None,
            rendering: None,
            data: Default::default(),
        }
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn seconds(&self) -> u64 {
        self.elapsed
            .unwrap_or_else(|| self.start.elapsed().as_secs())
    }
    pub fn paused(&self) -> bool {
        self.frozen.is_some()
    }
    fn toggle_pause(&mut self) {
        if self.frozen.take().is_some() {
            self.scroll = 0;
            self.render();
        } else if let Some(view) = &self.view {
            self.rendering = None;
            self.frozen = Some(view.data.clone());
        }
    }
    fn render(&mut self) {
        let data = self.frozen.as_ref().unwrap_or(&self.data).clone();
        let filter = self.filter.clone();
        let options = self.options;
        self.rendering = Some(start(move || Ok(view(data, filter, options))));
    }
    fn tick(&mut self) {
        // Observe completion before draining the last published snapshot.
        let finished = poll(&mut self.job);
        if let Some(rx) = &self.updates
            && let Ok(data) = rx.try_recv()
        {
            self.data = data;
            self.status = "Live · UTC";
            if !self.paused() {
                self.render();
            }
        }
        if let Some(result) = finished {
            self.elapsed = Some(self.seconds());
            self.status = result.err().map_or(
                "Stopped · Session removed",
                radverk::storage::Error::message,
            );
            self.updates = None;
        }
        if let Some(Ok(view)) = poll(&mut self.rendering) {
            self.view = Some(view);
        }
    }
}

pub struct Panel {
    pub slot: usize,
    pub review: Option<ReviewBody>,
    pub form: Option<Form>,
    pub message: &'static str,
    pub settings: Settings,
    pub captures: Vec<Capture>,
    pub selected: usize,
    pub target: String,
    pub offline: bool,
    source: Option<(Profile, Database)>,
    trace: Option<Trace>,
    pub filter: Filter,
    opening: Option<Job<files::Batch>>,
    saving: Option<Job<()>>,
    cancel: CancellationToken,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.cancel();
        for c in &self.captures {
            c.stop.cancel();
        }
    }
}
impl Panel {
    fn new(source: Option<(Profile, Database)>) -> Self {
        let offline = source.is_none();
        let target = source
            .as_ref()
            .map(|(p, d)| {
                format!(
                    "{} · {} · {} / {}",
                    p.environment,
                    p.name,
                    p.endpoint(),
                    d.name
                )
            })
            .unwrap_or("Offline XEL".into());
        Self {
            slot: 0,
            source,
            target,
            offline,
            review: None,
            form: None,
            message: "",
            settings: Default::default(),
            captures: vec![],
            selected: 0,
            trace: None,
            filter: Default::default(),
            opening: None,
            saving: None,
            cancel: Default::default(),
        }
    }
    pub fn running(&self) -> bool {
        self.io()
            || self
                .captures
                .iter()
                .any(|c| c.running() || c.rendering.is_some())
    }
    pub fn io(&self) -> bool {
        self.opening.is_some() || self.saving.is_some()
    }
    pub fn tick(&mut self) {
        for c in &mut self.captures {
            c.tick();
        }
        if let Some(result) = poll(&mut self.opening) {
            match result {
                Ok(files::Batch {
                    data,
                    completed,
                    total,
                }) => {
                    let mut capture = Capture::new(
                        format!(
                            "Local XEL · {completed}/{total} files · up to 1000 events per file"
                        ),
                        Settings::default(),
                        Filter::default(),
                    );
                    capture.data = Arc::new(data);
                    capture.status = if completed == total {
                        "Offline · UTC"
                    } else {
                        "Partial · UTC · only completed files shown"
                    };
                    capture.render();
                    self.captures.push(capture);
                    self.form = None;
                    self.message = "";
                }
                Err(msg) => self.message = msg.message(),
            }
        }
        if let Some(result) = poll(&mut self.saving) {
            self.message = match result {
                Ok(()) => {
                    self.form = None;
                    "Exported filtered snapshot."
                }
                Err(msg) => msg.message(),
            };
        }
    }

    fn field(&mut self) -> Option<&mut String> {
        if self.io() {
            return None;
        }
        match self.form.as_mut()? {
            Form::Filter(filter, i) => Some(&mut filter.0[*i]),
            Form::Open(path) | Form::Export(path, _) => Some(path),
        }
    }

    fn review(&mut self) {
        let s = self.settings;
        let name = self.trace.as_ref().unwrap().name();
        let body = format!(
            "Create a server Extended Events session for this database.\n{name}\n\n{} · {} seconds · latest {} events · 1 MiB\nOther sessions may include sensitive SQL and literals.\nOnly start with permission. Filters apply after capture.\nSQL limited to 400 UTF-16 units. Events can be lost.\nF6 stops this session and requests removal.\nIf disconnected, check the session on the server.",
            s.template.label(),
            s.seconds,
            s.limit
        );
        self.review = Some(ReviewBody::new(&self.target, &body));
    }

    fn submit(&mut self, form: Form) {
        match form {
            Form::Filter(filter, i) => {
                if let Err(msg) = filter.validate() {
                    self.form = Some(Form::Filter(filter, i));
                    self.message = msg.message();
                    return;
                }
                if self.review.is_some() {
                    self.filter = filter;
                    self.review();
                } else {
                    let c = &mut self.captures[self.selected];
                    c.filter = filter;
                    c.scroll = 0;
                    c.view = None;
                    c.render();
                }
            }
            Form::Open(path) => {
                self.target = format!("Offline · {path}");
                let display = path.clone();
                self.cancel = Default::default();
                let stop = self.cancel.clone();
                self.opening = Some(start(move || files::batch(&path, stop)));
                self.form = Some(Form::Open(display));
                self.message = "Reading XEL…";
            }
            Form::Export(path, data) => {
                let c = &self.captures[self.selected];
                let frozen = data.clone();
                let display = path.clone();
                let filter = c.filter.clone();
                self.saving = Some(start(move || files::save(path.as_ref(), &data, &filter)));
                self.form = Some(Form::Export(display, frozen));
                self.message = "Exporting…";
            }
        }
    }
}

impl App {
    pub fn open_xel(&mut self) {
        let mut p = Panel::new(None);
        p.form = Some(Form::Open(String::new()));
        self.dialog = Some(Dialog::Profiler(Box::new(p)));
    }
    pub fn profiler(&mut self) {
        if let Some(panel) = self.minimized_profiler.take() {
            self.dialog = Some(Dialog::Profiler(panel));
            return;
        }
        let Some(db) = self
            .databases
            .as_ref()
            .and_then(|d| d.entries.get(self.table))
        else {
            self.notice = "Select a database first.".into();
            return;
        };
        let trace = match Trace::new(db) {
            Ok(t) => t,
            Err(e) => {
                self.notice = e.into();
                return;
            }
        };
        let mut panel = Panel::new(Some((
            self.sources[self.target].profile.clone(),
            db.clone(),
        )));
        panel.trace = Some(trace);
        panel.review();
        self.dialog = Some(Dialog::Profiler(Box::new(panel)));
    }

    pub fn profiler_action(&mut self, action: Action) {
        use Action::{Cancel, Confirm, Dismiss, ProfilerCommand as Cmd};
        use Command as C;
        let Some(Dialog::Profiler(p)) = &mut self.dialog else {
            return;
        };
        if p.io() {
            if matches!(action, Cancel | Dismiss) {
                p.cancel.cancel();
            }
            return;
        }
        p.message = "";
        if let Some(Form::Filter(f, _)) = &mut p.form {
            match action {
                Cmd(C::Slot) => {
                    p.slot = (p.slot + 1) % 3;
                    return;
                }
                Cmd(C::Slow) => {
                    f.0[2] = "1000".into();
                    return;
                }
                Cmd(C::Radverk) => {
                    f.0[1] = "Radverk".into();
                    return;
                }
                Cmd(C::Save) => {
                    if let Err(e) = f.validate() {
                        p.message = e.message();
                    } else if !f.0[3].is_empty() {
                        p.message = "Clear SQL text before saving a filter profile.";
                    } else {
                        let mut slots = self.profiler_filters.latest().clone();
                        slots[p.slot] = Some(std::array::from_fn(|i| f.0[i].clone()));
                        self.profiler_filters.save(slots);
                    }
                    return;
                }
                Cmd(C::Load) => {
                    if let Some([session, app, ms]) = self.profiler_filters.data[p.slot].clone()
                        && let saved = Filter([session, app, ms, String::new()])
                        && saved.validate().is_ok()
                    {
                        *f = saved;
                        p.message = "Loaded filter profile · Enter to apply";
                    } else {
                        p.message = "No valid saved filter in this slot.";
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(form) = p.form.take() {
            match action {
                Dismiss if matches!(form, Form::Open(_)) => self.dialog = None,
                Dismiss => {}
                Confirm => p.submit(form),
                Cmd(C::Field(i))
                    if i < 4
                        && let Form::Filter(filter, _) = form =>
                {
                    p.form = Some(Form::Filter(filter, i))
                }
                _ => p.form = Some(form),
            }
            return;
        }
        if let Some(review) = &mut p.review {
            match action {
                Dismiss => {
                    if p.captures.is_empty() {
                        self.dialog = None;
                    } else {
                        p.review = None;
                        p.trace = None;
                    }
                }
                Cmd(C::Filter) => {
                    review.approval.invalidate();
                    p.form = Some(Form::Filter(p.filter.clone(), 0));
                }
                Cmd(cmd) => {
                    let s = &mut p.settings;
                    match cmd {
                        C::Template => {
                            s.template = match s.template {
                                Template::Requests => Template::Batches,
                                Template::Batches => Template::Rpc,
                                Template::Rpc => Template::Statements,
                                Template::Statements => Template::Requests,
                            }
                        }
                        C::Duration => {
                            s.seconds = match s.seconds {
                                60 => 300,
                                300 => 900,
                                900 => 10,
                                _ => 60,
                            }
                        }
                        C::Limit => {
                            s.limit = match s.limit {
                                100 => 256,
                                256 => 1000,
                                1000 => 25,
                                _ => 100,
                            }
                        }
                        _ => return,
                    }
                    p.review();
                }
                Confirm => {
                    let (profile, database) = p.source.as_ref().unwrap();
                    let source = &self.sources[self.target];
                    if source.profile != *profile
                        || self
                            .databases
                            .as_ref()
                            .and_then(|d| d.entries.get(self.table))
                            != Some(database)
                    {
                        p.review = None;
                        p.trace = None;
                        if p.captures.is_empty() {
                            self.dialog = None;
                            self.notice = "Target changed. Nothing sent.".into();
                        } else {
                            p.message = "Target changed. Nothing sent.";
                        }
                        return;
                    }
                    let trace = p.trace.take().unwrap();
                    let mut capture =
                        Capture::new(trace.name().to_owned(), p.settings, p.filter.clone());
                    let (tx, rx) = mpsc::sync_channel(1);
                    capture.updates = Some(rx);
                    let profile = profile.clone();
                    let login = source.login;
                    let stop = capture.stop.clone();
                    let settings = p.settings;
                    capture.job = Some(start(move || {
                        trace.run(profile, login, settings, stop, |data| {
                            !matches!(
                                tx.try_send(Arc::new(data)),
                                Err(mpsc::TrySendError::Disconnected(_))
                            )
                        })
                    }));
                    p.selected = p.captures.len();
                    p.captures.push(capture);
                    p.review = None;
                }
                _ => {}
            }
            return;
        }
        if action == Cmd(C::Minimize) && !p.offline {
            let Some(Dialog::Profiler(panel)) = self.dialog.take() else {
                unreachable!()
            };
            self.minimized_profiler = Some(panel);
            return;
        }
        let count = p.captures.len();
        let c = &mut p.captures[p.selected];
        match action {
            Cancel | Dismiss if c.running() => c.stop.cancel(),
            Confirm | Dismiss => {
                if p.captures.iter().any(Capture::running) {
                    p.message = "Stop each live capture before closing.";
                } else {
                    self.dialog = None;
                }
            }
            Cmd(C::Select(i)) if i < count => p.selected = i,
            Cmd(C::New) if !p.offline && count < 4 => {
                p.trace = Trace::new(&p.source.as_ref().unwrap().1).ok();
                p.filter = Filter::default();
                p.review();
            }
            Cmd(cmd @ (C::Summary | C::Sort | C::Threshold | C::ToggleSql)) => {
                let o = &mut c.options;
                match cmd {
                    C::Summary => o.summary = !o.summary,
                    C::Sort => {
                        o.summary = false;
                        o.order = (o.order + 1) % ORDERS.len();
                    }
                    C::Threshold => o.threshold = (o.threshold + 1) % THRESHOLDS.len(),
                    _ => o.hide_sql = !o.hide_sql,
                }
                c.scroll = 0;
                c.view = None;
                c.render();
            }
            Cmd(C::Pause) if !p.offline && (c.running() || c.paused()) => c.toggle_pause(),
            Cmd(C::Filter) => p.form = Some(Form::Filter(c.filter.clone(), 0)),
            Cmd(C::Export) if let Some(view) = &c.view => {
                p.form = Some(Form::Export(String::new(), view.data.clone()))
            }
            Cmd(C::Scroll(d)) => c.scroll = c.scroll.saturating_add_signed(d),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event() -> Event {
        Event {
            session: Some(42),
            application: "Warehouse".into(),
            duration_us: Some(12500),
            sql: "SELECT N'Malmö'\nFROM Items".into(),
            clipped: true,
            ..Default::default()
        }
    }

    #[test]
    fn summaries_sort_the_selected_snapshot_and_do_not_disclose_hidden_sql() {
        let data = Arc::new(Snapshot {
            events: vec![
                event(),
                Event {
                    sql: "Slow query".into(),
                    duration_us: Some(2_000_000),
                    reads: Some(99),
                    ..event()
                },
                Event {
                    session: Some(90),
                    sql: "not selected".into(),
                    cpu_us: Some(100_000),
                    ..event()
                },
            ],
            dropped: 4,
            ..Default::default()
        });
        let filter = Filter(["42", "", "", ""].map(String::from));
        let show = |options| {
            let v = view(data.clone(), filter.clone(), options);
            assert_eq!(v.count, 2);
            assert_eq!(v.data.dropped, 4);
            v.document
                .page(0, 100)
                .map(|(_, line)| line)
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut options = DisplayOptions {
            order: 1,
            ..Default::default()
        };
        let sorted = show(options);
        assert!(sorted.find("Slow query").unwrap() < sorted.find("Malmö").unwrap());
        assert!(sorted.contains("Slow · 2000.00 ms"));
        options.summary = true;
        let s = show(options);
        assert!(
            s.contains("Longest")
                && s.contains("Most reads · 99")
                && !s.contains("Highest CPU")
                && !s.contains("not selected")
        );
        options.hide_sql = true;
        assert!(!show(options).contains("Slow query"));
    }

    #[test]
    fn frozen_view_filters_and_exports_old_snapshot_while_data_advances() {
        let mut c = Capture::new("one".into(), Settings::default(), Filter::default());
        let snapshot = Arc::new(Snapshot {
            events: vec![event()],
            ..Default::default()
        });
        c.view = Some(view(
            snapshot.clone(),
            Filter::default(),
            Default::default(),
        ));
        c.toggle_pause();
        assert!(c.paused());
        c.data = Arc::new(Snapshot::default());
        c.render();
        assert!(Arc::ptr_eq(c.frozen.as_ref().unwrap(), &snapshot));
        c.toggle_pause();
        assert!(!c.paused());
        assert!(c.data.events.is_empty());
    }
    #[test]
    fn filters_combine_session_case_insensitive_text_and_minimum_milliseconds() {
        let mut f = Filter(["42", "house", "12", "MALMÖ"].map(String::from));
        assert!(f.validate().is_ok() && f.matches(&event()));
        for (i, s) in ["43", "other", "13", "drop"].iter().enumerate() {
            let mut other = f.clone();
            other.0[i] = s.to_string();
            assert!(!other.matches(&event()));
        }
        f.0[0] = "bad".into();
        assert!(f.validate().is_err());
        f.0[0].clear();
        f.0[2] = "-1".into();
        assert!(f.validate().is_err());
        f.0[2] = "0".into();
        assert!(!f.matches(&Event {
            duration_us: None,
            ..event()
        }));
    }

    #[test]
    fn export_preserves_loss_and_clipping_with_no_unmatched_events_or_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trace.json");
        let data = Snapshot {
            events: vec![
                event(),
                Event {
                    session: Some(66),
                    ..event()
                },
            ],
            dropped: 4,
            dropped_buffers: 1,
            omitted: 7,
            truncated: true,
        };
        let filter = Filter(["42", "", "", ""].map(String::from));
        files::save(&path, &data, &filter).unwrap();
        assert!(files::save(&path, &data, &Filter::default()).is_err());
        let saved: Snapshot = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved.events.len(), 1);
        assert!(saved.events[0].clipped && saved.truncated);
        assert_eq!(
            (saved.dropped, saved.dropped_buffers, saved.omitted),
            (4, 1, 7)
        );
        assert_eq!(saved.events[0].sql, event().sql);
    }

    #[test]
    fn minimizing_and_quitting_return_to_the_same_independent_recordings() {
        let mut app = App::new();
        let mut panel = Panel::new(None);
        panel.offline = false;
        for name in ["one", "two"] {
            let mut c = Capture::new(name.into(), Settings::default(), Filter::default());
            let stop = c.stop.clone();
            c.job = Some(start(move || {
                while !stop.is_cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Ok(())
            }));
            panel.captures.push(c);
        }
        let first = panel.captures[0].stop.clone();
        let second = panel.captures[1].stop.clone();
        panel.selected = 1;
        app.dialog = Some(Dialog::Profiler(Box::new(panel)));
        app.profiler_action(Action::ProfilerCommand(Command::Minimize));
        assert!(app.dialog.is_none() && app.busy());
        app.begin_close(true, vec![0]);
        assert!(
            app.minimized_profiler.is_none() && matches!(app.dialog, Some(Dialog::Profiler(_)))
        );
        app.profiler_action(Action::Cancel);
        assert!(second.is_cancelled() && !first.is_cancelled());
        drop(app);
        assert!(first.is_cancelled());
    }
    #[test]
    fn dropping_the_profiler_signals_each_remaining_job() {
        let mut panel = Panel::new(None);
        let tokens: Vec<_> = (0..2)
            .map(|i| {
                let c = Capture::new(i.to_string(), Settings::default(), Filter::default());
                let token = c.stop.clone();
                panel.captures.push(c);
                token
            })
            .collect();
        panel.captures[0].stop.cancel();
        assert!(!tokens[1].is_cancelled());
        drop(panel);
        assert!(tokens[1].is_cancelled());
    }
}
