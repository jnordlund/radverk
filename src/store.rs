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
    Span,
    Shift(i32),
    Refresh,
    Cancel,
    Back,
}

enum Loaded {
    Board(Board),
    Detail(Document),
}

pub struct Panel {
    pub profile: Profile,
    login: Login,
    pub filter: Filter,
    pub board: Option<Board>,
    pub selected: usize,
    pub detail: Option<Document>,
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
        self.job.is_some()
    }

    fn load(&mut self, request: Request) {
        let profile = self.profile.clone();
        let login = self.login;
        self.stop = CancellationToken::new();
        let stop = self.stop.clone();
        self.message = "Reading Query Store…";
        self.job = Some(start(move || {
            Ok(match store::fetch(&profile, login, stop, request)? {
                Response::Ranked(board) => Loaded::Board(board),
                Response::Details(detail) => Loaded::Detail(describe(detail)),
            })
        }));
    }

    fn rank(&mut self) {
        self.selected = 0;
        self.board = None;
        self.load(Request::Rank(self.filter));
    }

    pub fn tick(&mut self) {
        if let Some(response) = poll(&mut self.job) {
            self.message = "";
            match response {
                Ok(Loaded::Board(board)) => {
                    self.filter.end = Some(board.windows.end);
                    self.board = Some(board);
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
            Tab | BackTab => C::Period,
            Left => C::Shift(-1),
            Right => C::Shift(1),
            _ => return None,
        }))
    }

    pub fn command(&mut self, cmd: Command) -> bool {
        use Command::*;
        if cmd == Back {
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
        if let Some(doc) = &self.detail {
            if let Move(d) = cmd {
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

pub fn describe(detail: Detail) -> Document {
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
    for (older, category, ms) in detail.waits {
        writeln!(text, "{}  {category}  {ms} ms", side(older)).unwrap();
    }
    text.push_str("\nRuntime intervals · UTC · newest first\n");
    if detail.clipped {
        text.push_str("Clipped to 100 plan/interval rows per window.\n");
    }
    if detail.intervals.is_empty() {
        text.push_str("No intervals available.\n");
    }
    for i in detail.intervals {
        let v = |m| number(i.totals.value(m, true));
        writeln!(
            text,
            "{}  {} – {}  Plan {}\n   {} runs · avg {} ms · CPU {} ms · {} pages/run",
            side(i.older),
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
    write!(text, "\nSQL text\n{}", detail.sql).unwrap();
    Document::plain(&text, REVIEW_WIDTH, Format::Value)
}
