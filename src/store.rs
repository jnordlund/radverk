use crate::{
    app::{Action, App, Dialog},
    document::{Document, Format},
    query::REVIEW_WIDTH,
    workspace::{Job, poll, start},
};
use crossterm::event::KeyCode;
use radverk::{
    db::{
        Login,
        store::{self, Board, Detail, Filter, Metric, Request, Response},
    },
    storage::Profile,
};
use std::fmt::Write;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Move(isize),
    Open(usize),
    Sort(Metric),
    Average,
    Period,
    Plan(isize),
    Span,
    Shift(i32),
    Refresh,
    Plans,
    Cancel,
    Back,
}

enum Loaded {
    Board(Board),
    Plans(store::Plans),
    Detail(Details),
}

pub struct Panel {
    pub profile: Profile,
    pub procedure: Option<radverk::db::inspection::Item>,
    pub plans: Option<Box<crate::plan::Panel>>,
    login: Login,
    pub filter: Filter,
    pub board: Option<Board>,
    pub selected: usize,
    pub detail: Option<Details>,
    pub scroll: usize,
    pub page: usize,
    pub message: &'static str,
    job: Option<Job<Loaded>>,
    stop: CancellationToken,
}

impl App {
    pub fn open_store(&mut self) {
        let Some(db) = self
            .databases
            .as_ref()
            .and_then(|d| d.entries.get(self.table))
            .filter(|d| d.accessible)
        else {
            self.notice = "Select an accessible database first.".into();
            return;
        };
        let source = &self.sources[self.target];
        let mut profile = source.profile.clone();
        profile.database.clone_from(&db.name);
        let mut panel = Panel::new(profile, source.login);
        panel.rank();
        self.dialog = Some(Dialog::Store(Box::new(panel)));
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Panel {
    pub fn new(profile: Profile, login: Login) -> Self {
        Self {
            profile,
            procedure: None,
            plans: None,
            login,
            filter: Filter::default(),
            board: None,
            selected: 0,
            detail: None,
            scroll: 0,
            page: 1,
            message: "",
            job: None,
            stop: Default::default(),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || self.plans.as_ref().is_some_and(|p| p.busy())
    }

    fn load(&mut self, request: Request) {
        let profile = self.profile.clone();
        let login = self.login;
        self.stop = CancellationToken::new();
        let stop = self.stop.clone();
        self.message = "Reading Query Store…";
        let procedure = self.procedure.clone();
        self.job = Some(start(move || {
            Ok(
                match store::fetch_scoped(&profile, login, stop, request, procedure.as_ref())? {
                    Response::Ranked(board) => Loaded::Board(board),
                    Response::Details(detail) => Loaded::Detail(Details::new(detail)),
                },
            )
        }));
    }

    pub(crate) fn rank(&mut self) {
        self.selected = 0;
        self.board = None;
        self.load(Request::Rank(self.filter));
    }

    pub fn tick(&mut self) {
        if let Some(p) = &mut self.plans {
            p.tick()
        }
        if let Some(response) = poll(&mut self.job) {
            self.message = "";
            match response {
                Ok(Loaded::Board(board)) => {
                    self.filter.end = Some(board.windows.end);
                    self.board = Some(board);
                }
                Ok(Loaded::Plans(plans)) => {
                    let mut p = crate::plan::Panel::offline();
                    p.comparison = Some(crate::plan::comparison::Comparison::history(plans));
                    self.plans = Some(Box::new(p))
                }
                Ok(Loaded::Detail(doc)) => self.detail = Some(doc),
                Err(msg) => self.message = msg.message(),
            }
        }
    }

    pub fn key(&self, code: KeyCode) -> Option<Action> {
        use Command as C;
        use KeyCode::*;
        Some(Action::StoreCommand(match code {
            Esc => C::Back,
            Char('p') if self.procedure.is_some() => C::Plans,
            F(6) => C::Cancel,
            Char('r') => C::Refresh,
            Up => C::Move(-1),
            Down => C::Move(1),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageUp => C::Move(-(self.page as isize)),
            PageDown => C::Move(self.page as isize),
            Enter => C::Open(self.selected),
            Char('w') => C::Span,
            Char('d') => C::Sort(Metric::Duration),
            Char('c') => C::Sort(Metric::Cpu),
            Char('l') => C::Sort(Metric::Reads),
            Char('e') => C::Sort(Metric::Runs),
            Char('a') => C::Average,
            Tab if self.detail.is_some() => C::Plan(1),
            BackTab if self.detail.is_some() => C::Plan(-1),
            Tab | BackTab => C::Period,
            Left => C::Shift(-1),
            Right => C::Shift(1),
            _ => return None,
        }))
    }

    pub fn command(&mut self, cmd: Command) -> bool {
        use Command::*;
        if cmd == Back {
            if self.job.take().is_some() {
                self.stop.cancel();
                self.message = "";
            }
            if self.detail.take().is_some() {
                self.scroll = 0;
                return false;
            }
            return true;
        }
        if self.busy() {
            if cmd == Cancel {
                self.stop.cancel();
                self.job = None;
                self.message = "Read cancelled.";
            }
            return false;
        }
        if let Some(detail) = &mut self.detail {
            if cmd == Plans
                && let Some(item) = self.procedure.clone()
                && let Some(board) = &self.board
            {
                let query = board.queries[self.selected].id;
                let ids = detail.ids.clone();
                let profile = self.profile.clone();
                let login = self.login;
                self.stop = CancellationToken::new();
                let stop = self.stop.clone();
                self.message = "Reading captured plans…";
                self.job = Some(start(move || {
                    radverk::db::read_cancellable(&profile, login, stop, async |db| {
                        store::plans(db, &item, query, &ids)
                            .await
                            .map(Loaded::Plans)
                    })
                }));
            } else if let Plan(d) = cmd {
                detail.selected =
                    (detail.selected as isize + d).rem_euclid(detail.pages.len() as isize) as usize;
                self.scroll = 0;
            } else if let Move(d) = cmd {
                let doc = detail.document();
                self.scroll = self
                    .scroll
                    .saturating_add_signed(d)
                    .min(doc.lines.saturating_sub(self.page));
            }
            return false;
        }
        match cmd {
            Move(d) => {
                if let Some(b) = &self.board {
                    self.selected = self
                        .selected
                        .saturating_add_signed(d)
                        .min(b.queries.len().saturating_sub(1));
                }
                return false;
            }
            Open(i) => {
                if let Some(b) = &self.board
                    && let Some(q) = b.queries.get(i)
                {
                    self.selected = i;
                    self.load(Request::Inspect(b.windows, q.id));
                }
                return false;
            }
            Refresh => self.filter.end = None,
            Span => {
                let daily = self
                    .board
                    .as_ref()
                    .is_some_and(|b| b.interval_minutes == 1440);
                self.filter.hours = match self.filter.hours {
                    168 if daily => 24,
                    1 => 6,
                    6 => 24,
                    24 => 168,
                    _ => 1,
                };
                self.filter.end = None;
            }
            Period => self.filter.older = !self.filter.older,
            Sort(m) => self.filter.metric = m,
            Average if self.filter.metric != Metric::Runs => {
                self.filter.average = !self.filter.average
            }
            Shift(delta) => {
                let Some(b) = &self.board else {
                    return false;
                };
                let w = b.windows;
                if w.partial && delta > 0 {
                    return false;
                }
                let Some(end) = w.end.checked_add_signed((w.end - w.split) * delta) else {
                    return false;
                };
                self.filter.end = Some(end);
            }
            _ => return false,
        }
        self.rank();
        false
    }
}

pub fn number(value: Option<f64>) -> String {
    match value {
        None => "—".into(),
        Some(0.) => "0".into(),
        Some(n) if !(0.01..1e8).contains(&n) => format!("{n:.2e}"),
        Some(n) if n.fract() == 0. => format!("{n:.0}"),
        Some(n) => format!("{n:.2}"),
    }
}

pub struct Details {
    ids: Vec<i64>,
    pages: Vec<Document>,
    selected: usize,
}

impl Details {
    fn new(detail: Detail) -> Self {
        use std::collections::BTreeMap;
        let mut groups = BTreeMap::new();
        for row in &detail.intervals {
            groups
                .entry((row.older, row.plan))
                .or_insert_with(Vec::new)
                .push(row);
        }
        let mut pages = Vec::with_capacity(groups.len() + 1);
        pages.push(describe(&detail));
        for ((older, plan), rows) in groups {
            let side = if older { "B" } else { "A" };
            let mut text = format!("Window {side} · Plan {plan} · observed intervals only\n");
            if detail.clipped {
                text.push_str("Clipped to 100 plan/interval rows per window.\n");
            }
            for row in rows {
                interval(&mut text, row);
            }
            pages.push(Document::plain(&text, REVIEW_WIDTH, Format::Value));
        }
        let ids = detail
            .intervals
            .iter()
            .map(|i| i.plan)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        Self {
            ids,
            pages,
            selected: 0,
        }
    }

    pub fn document(&self) -> &Document {
        &self.pages[self.selected]
    }

    pub fn position(&self) -> (usize, usize) {
        (self.selected, self.pages.len() - 1)
    }
}

fn describe(detail: &Detail) -> Document {
    let mut text = String::new();
    let side = |older| if older { "B" } else { "A" };
    writeln!(
        text,
        "Waits · capture {} · total ms by category",
        detail.capture
    )
    .unwrap();
    let plans = |older| {
        detail
            .intervals
            .iter()
            .filter(|i| i.older == older)
            .map(|i| i.plan)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let (a, b) = (plans(false), plans(true));
    if !a.is_empty() && !b.is_empty() && a != b {
        writeln!(text, "Different observed plans · A {a:?} · B {b:?}").unwrap();
    }
    if detail.waits.is_empty() {
        text.push_str("No wait data available.\n");
    }
    for (older, category, ms) in &detail.waits {
        writeln!(text, "{}  {category}  {ms} ms", side(*older)).unwrap();
    }
    text.push_str("\nRuntime intervals · UTC · newest first\n");
    if detail.clipped {
        text.push_str("Clipped to 100 plan/interval rows per window.\n");
    }
    if detail.intervals.is_empty() {
        text.push_str("No intervals available.\n");
    }
    for i in &detail.intervals {
        interval(&mut text, i);
    }
    write!(text, "\nSQL text\n{}", detail.sql).unwrap();
    Document::plain(&text, REVIEW_WIDTH, Format::Value)
}

fn interval(text: &mut String, i: &store::Interval) {
    let v = |m| number(i.totals.value(m, true));
    writeln!(
        text,
        "{}  {} – {}  Plan {}\n   {} runs · avg {} ms · CPU {} ms · {} pages/run",
        if i.older { "B" } else { "A" },
        i.start,
        i.end,
        i.plan,
        i.totals.runs,
        v(Metric::Duration),
        v(Metric::Cpu),
        v(Metric::Reads)
    )
    .unwrap();
}

#[test]
fn same_plan_in_two_windows_has_separate_pages_and_no_query_wide_waits() {
    use store::{Interval, Totals};
    let row = |older, runs| Interval {
        older,
        plan: 7,
        start: "12:00".into(),
        end: "13:00".into(),
        totals: Totals {
            runs,
            ..Default::default()
        },
    };
    let pages = Details::new(Detail {
        intervals: vec![row(true, 2), row(false, 5), row(false, 3)],
        sql: "SELECT 10".into(),
        capture: "ON".into(),
        waits: vec![(false, "CPU wait".into(), 9)],
        clipped: true,
    });
    let text = |i: usize| {
        pages.pages[i]
            .page(0, 40)
            .map(|(_, s)| s)
            .collect::<String>()
    };
    assert_eq!(pages.position(), (0, 2));
    assert!(text(0).contains("CPU wait") && !text(0).contains("Different observed plans"));
    for (i, side, runs, other) in [(1, "A", "5 runs", "2 runs"), (2, "B", "2 runs", "5 runs")] {
        let s = text(i);
        assert!(
            s.contains(&format!("Window {side} · Plan 7"))
                && s.contains(runs)
                && s.contains("Clipped")
        );
        assert!(!s.contains(other) && !s.contains("CPU wait") && !s.contains("SELECT"));
    }
    assert!(text(1).contains("3 runs"));
}
