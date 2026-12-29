//! Object navigation stays outside query tabs. Each read owns a receiver and
//! cancellation token, so a late reply cannot populate a replacement view.
use crate::{
    app::{Action, App, Dialog, Pane},
    editor::{KEYWORDS, lex},
    workspace::{Catalog, Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use radverk::{
    db::{
        self,
        inspection::*,
        script::{self, Generated, Script},
    },
    storage::Profile,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Definition,
    Dependencies,
    Performance,
    Search,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Back,
    Cancel,
    Refresh,
    Open(usize),
    Move(isize),
    Pan(isize),
    Show(View),
    Field(bool),
    Type(isize),
    Submit,
    Find,
    Next,
    Copy,
    Parameters,
    Scripts,
    Generate(Script),
    History,
}
impl From<Command> for Action {
    fn from(c: Command) -> Self {
        Self::InspectionCommand(c)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Comment,
    Literal,
    Keyword,
}
pub struct Line {
    pub chars: Vec<(char, Tone)>,
}
pub struct Code {
    pub data: Definition,
    pub lines: Vec<Line>,
    pub needle: String,
    pub mark: Option<(usize, usize)>,
    pub finding: bool,
    pub params: bool,
    pub scripts: bool,
    pub saved: (usize, usize),
}
impl Code {
    pub fn new(data: Definition) -> Self {
        let mut state = lex::State::default();
        let lines = data
            .source
            .lines()
            .map(|line| {
                let text: Vec<_> = line.chars().collect();
                let mut chars = Vec::with_capacity(text.len());
                let mut i = 0;
                while i < text.len() {
                    let a = i;
                    let tone = match state.next(&text, &mut i) {
                        lex::Region::Comment => Tone::Comment,
                        lex::Region::String => Tone::Literal,
                        lex::Region::Code if text[a].is_alphanumeric() || text[a] == '_' => {
                            while i < text.len() && (text[i].is_alphanumeric() || text[i] == '_') {
                                i += 1
                            }
                            if i - a <= 32
                                && KEYWORDS.contains(
                                    &text[a..i]
                                        .iter()
                                        .collect::<String>()
                                        .to_ascii_uppercase()
                                        .as_str(),
                                )
                            {
                                Tone::Keyword
                            } else {
                                Tone::Plain
                            }
                        }
                        _ => Tone::Plain,
                    };
                    chars.extend(text[a..i].iter().map(|&c| (c, tone)));
                }
                Line { chars }
            })
            .collect();
        Self {
            data,
            lines,
            needle: String::new(),
            mark: None,
            finding: false,
            params: false,
            scripts: false,
            saved: (0, 0),
        }
    }
    fn find(&mut self, from: usize) -> Option<(usize, usize)> {
        self.finding = false;
        if self.needle.is_empty() {
            return None;
        }
        let mut first = None;
        for (row, line) in self.data.source.lines().enumerate() {
            if first.is_none()
                && let Some(byte) = line.find(&self.needle)
            {
                first = Some((row, line[..byte].chars().count()));
            }
            if row < from {
                continue;
            }
            let start = match self.mark {
                Some((r, col)) if r == row => line
                    .char_indices()
                    .nth(col + 1)
                    .map_or(line.len(), |(i, _)| i),
                _ => 0,
            };
            if let Some(offset) = line[start..].find(&self.needle) {
                return Some((row, line[..start + offset].chars().count()));
            }
        }
        first
    }
}

#[derive(Default)]
pub struct Search {
    pub filter: Filter,
    pub schema: bool,
    pub results: Option<Matches>,
}
impl Search {
    pub fn hit(&self, mut index: usize) -> Option<(&Group, &Hit)> {
        for group in &self.results.as_ref()?.groups {
            if index < group.hits.len() {
                return Some((group, &group.hits[index]));
            }
            index -= group.hits.len();
        }
        None
    }
}
pub enum Body {
    Loading,
    Source(Code),
    Links(Edges),
    Stats(Cache),
    Search(Search),
}
pub struct Page {
    pub view: View,
    pub item: Option<Item>,
    pub body: Body,
    pub selected: usize,
    pub left: usize,
    pub top: usize,
}
impl Page {
    fn new(view: View, item: Option<Item>) -> Self {
        Self {
            view,
            item,
            body: if view == View::Search {
                Body::Search(Search::default())
            } else {
                Body::Loading
            },
            selected: 0,
            left: 0,
            top: 0,
        }
    }
    pub fn count(&self) -> usize {
        match &self.body {
            Body::Source(c) if c.params => c.data.parameters.len(),
            Body::Source(c) => c.lines.len(),
            Body::Links(e) => link_rows(e).count(),
            Body::Search(s) => s.results.as_ref().map_or(0, |m| m.count),
            _ => 0,
        }
    }
    pub fn reveal(&mut self, size: usize) {
        self.selected = self.selected.min(self.count().saturating_sub(1));
        self.top = self
            .top
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(size));
    }
}
pub(crate) fn link_rows(edges: &Edges) -> impl Iterator<Item = (&'static str, &Item)> {
    [
        ("Depends on", &edges.outbound),
        ("Referenced by", &edges.inbound),
        ("Possible target", &edges.possible_outbound),
        ("Possible caller", &edges.possible_inbound),
    ]
    .into_iter()
    .flat_map(|(label, items)| items.iter().map(move |item| (label, item)))
}

enum Reply {
    Body(Box<Body>),
    Hits(Matches),
    Script(String, String),
}
struct Jump {
    line: usize,
    col: usize,
    digest: [u8; 32],
    needle: String,
}
pub struct Panel {
    target: usize,
    row: usize,
    catalog: Catalog,
    pub profile: Profile,
    login: db::Login,
    pub page: Page,
    pub previous: Vec<Page>,
    pub size: usize,
    pub message: &'static str,
    pub store: Option<Box<crate::store::Panel>>,
    job: Option<Job<Reply>>,
    stop: CancellationToken,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
impl App {
    pub fn explore(&mut self, view: View) {
        let Some(s) = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
        else {
            return;
        };
        let item = s.object(self.table).map(Item::from_object);
        if view != View::Search
            && item.as_ref().is_none_or(|o| match view {
                View::Performance => o.kind != "Procedure",
                View::Definition => o.kind == "Table",
                _ => false,
            })
        {
            self.notice = if view == View::Performance {
                "Select a procedure first."
            } else {
                "Select a supported object first."
            }
            .into();
            return;
        }
        let mut p = Panel {
            target: self.target,
            row: self.table,
            catalog: s.catalog.clone(),
            profile: s.profile.clone(),
            login: s.login,
            page: Page::new(view, item),
            previous: vec![],
            size: 10,
            message: "",
            store: None,
            job: None,
            stop: Default::default(),
        };
        if view != View::Search {
            p.load(None)
        }
        self.dialog = Some(Dialog::Inspection(Box::new(p)));
    }
    pub fn inspection_tick(&mut self) {
        let Some(Dialog::Inspection(p)) = &mut self.dialog else {
            return;
        };
        if !p.valid(self.target, self.table, &self.sources) || self.databases.is_some() {
            self.dialog = None;
            self.notice = "Objects changed. Reopen inspection.".into();
            return;
        }
        if let Some(store) = &mut p.store {
            store.tick()
        }
        let Some(reply) = poll(&mut p.job) else {
            return;
        };
        p.message = "";
        match reply {
            Err(e) => p.message = e.message(),
            Ok(Reply::Script(name, sql)) => {
                let target = p.target;
                self.dialog = None;
                self.tabs.push(self.blank(target, &name, &sql));
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.focus(Pane::Editor);
                self.notice = "Script opened · Not executed".into();
            }
            Ok(Reply::Hits(hits)) => {
                if let Body::Search(s) = &mut p.page.body {
                    s.results = Some(hits);
                    p.page.selected = 0;
                    p.page.top = 0;
                }
            }
            Ok(Reply::Body(body)) => p.install(*body),
        }
    }
    pub fn inspection_action(&mut self, action: Action) {
        let Some(Dialog::Inspection(p)) = &mut self.dialog else {
            return;
        };
        if !p.valid(self.target, self.table, &self.sources) || self.databases.is_some() {
            self.dialog = None;
            return;
        }
        if let Some(s) = &mut p.store {
            if let Some(plans) = &mut s.plans {
                use crate::plan::Command as P;
                if let Action::PlanCommand(cmd) = action
                    && !matches!(
                        cmd,
                        P::Import | P::SharePair | P::ShareOperator | P::CopyPair
                    )
                    && plans.command(cmd, &self.tabs, self.current)
                {
                    s.plans = None
                }
            } else if let Action::StoreCommand(cmd) = action
                && s.command(cmd)
            {
                p.store = None
            }
            return;
        }
        match action {
            Action::InspectionCommand(Command::Copy) => {
                if let Body::Source(c) = &p.page.body
                    && !c.data.source.is_empty()
                {
                    let sql = c.data.source.clone();
                    self.copy_name(sql)
                }
            }
            Action::InspectionCommand(cmd) if p.command(cmd) => self.dialog = None,
            _ => {}
        }
    }
}

impl Panel {
    fn valid(&self, target: usize, row: usize, sources: &[crate::workspace::Source]) -> bool {
        target == self.target
            && row == self.row
            && sources.get(target).is_some_and(|s| {
                !s.retired && s.profile == self.profile && Arc::ptr_eq(&s.catalog, &self.catalog)
            })
    }
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.store.as_ref().is_some_and(|s| s.busy())
    }
    fn cancel(&mut self) {
        self.stop.cancel();
        self.job = None;
        self.message = "Read cancelled."
    }
    fn read(
        &mut self,
        work: impl AsyncFnOnce(&mut mssql_rs::Client) -> radverk::storage::Result<Reply>
        + Send
        + 'static,
    ) {
        self.stop = CancellationToken::new();
        let (profile, login, stop) = (self.profile.clone(), self.login, self.stop.clone());
        self.message = "Reading…";
        self.job = Some(start(move || {
            db::read_cancellable(&profile, login, stop, work)
        }));
    }
    pub fn install(&mut self, body: Body) {
        let item = match &body {
            Body::Links(e) => &e.item,
            Body::Stats(c) => &c.item,
            Body::Source(c) => {
                if let Some((line, col)) = c.mark {
                    self.page.selected = line;
                    self.page.left = col.saturating_sub(12)
                }
                &c.data.item
            }
            _ => return,
        };
        self.page.item = Some(item.clone());
        self.page.body = body;
    }
    fn load(&mut self, jump: Option<Jump>) {
        #[cfg(test)]
        if fixtures::respond(self, &jump) {
            return;
        }
        let view = self.page.view;
        let item = self.page.item.clone();
        if let Body::Search(s) = &mut self.page.body {
            let filter = s.filter.clone();
            s.results = None;
            self.read(async move |db| search(db, &filter).await.map(Reply::Hits));
            return;
        }
        let Some(item) = item else { return };
        self.page.body = Body::Loading;
        self.read(async move |db| {
            Ok(Reply::Body(Box::new(match view {
                View::Definition => {
                    let mut c =
                        Code::new(definition(db, &item, jump.as_ref().map(|j| j.digest)).await?);
                    if let Some(j) = jump {
                        c.needle = j.needle;
                        c.mark = Some((j.line, j.col))
                    }
                    Body::Source(c)
                }
                View::Dependencies => Body::Links(dependencies(db, &item).await?),
                View::Performance => Body::Stats(cache(db, &item).await?),
                View::Search => unreachable!(),
            })))
        });
    }
    fn push(&mut self, view: View, item: Item, jump: Option<Jump>) {
        if self.previous.len() >= 32 {
            self.message = "History full · Esc to go back.";
            return;
        }
        self.previous.push(std::mem::replace(
            &mut self.page,
            Page::new(view, Some(item)),
        ));
        self.load(jump)
    }
    fn field(&mut self) -> Option<&mut String> {
        match &mut self.page.body {
            Body::Source(c) if c.finding => Some(&mut c.needle),
            Body::Search(s) if s.results.is_none() => Some(if s.schema {
                &mut s.filter.schema
            } else {
                &mut s.filter.term
            }),
            _ => None,
        }
    }
    pub fn paste(&mut self, text: &str) {
        if self.busy() || self.store.is_some() {
            return;
        }
        if let Some(field) = self.field() {
            for c in text.chars().filter(|c| !c.is_control()) {
                if field.encode_utf16().count() + c.len_utf16() > 128 {
                    break;
                }
                field.push(c)
            }
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        use KeyCode::*;
        if let Some(s) = &self.store {
            return if let Some(p) = &s.plans {
                p.key(k.code)
            } else {
                s.key(k.code)
            };
        }
        if k.code == Esc {
            return Some(C::Back.into());
        }
        if self.busy() {
            return (k.code == F(6)).then_some(C::Cancel.into());
        }
        if self.field().is_some() {
            let search = matches!(self.page.body, Body::Search(_));
            return match k.code {
                Enter => Some(C::Submit.into()),
                Tab | BackTab if search => {
                    Some(C::Field(matches!(&self.page.body,Body::Search(s) if !s.schema)).into())
                }
                Left | Right if search => Some(C::Type(if k.code == Left { -1 } else { 1 }).into()),
                Char('u') if k.modifiers == KeyModifiers::CONTROL => {
                    self.field()?.clear();
                    None
                }
                Char(c) if (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                    self.paste(&c.to_string());
                    None
                }
                Backspace => {
                    self.field()?.pop();
                    None
                }
                _ => None,
            };
        }
        if let Body::Source(c) = &self.page.body
            && c.scripts
        {
            return Script::options(c.data.item.object()?.kind)
                .iter()
                .copied()
                .find(|&s| k.code == Char(crate::scripting::Menu::shortcut(s)))
                .map(|s| C::Generate(s).into());
        }
        Some(
            match k.code {
                Up => C::Move(-1),
                Down => C::Move(1),
                Home => C::Move(isize::MIN),
                End => C::Move(isize::MAX),
                PageUp => C::Move(-(self.size as isize)),
                PageDown => C::Move(self.size as isize),
                Left => C::Pan(-12),
                Right => C::Pan(12),
                Enter if self.page.view == View::Performance => C::History,
                Enter => C::Open(self.page.selected),
                Char('r') => C::Refresh,
                Char('s') => C::Scripts,
                Char('L') => C::Show(View::Dependencies),
                Char('u') => C::Show(View::Performance),
                Char('o') => C::Show(View::Definition),
                Char('p') => C::Parameters,
                Char('/') => C::Find,
                Char('n') => C::Next,
                Char('y') => C::Copy,
                Tab => C::Field(false),
                _ => return None,
            }
            .into(),
        )
    }
    fn command(&mut self, cmd: Command) -> bool {
        use Command::*;
        if cmd == Back {
            if self.busy() {
                self.cancel()
            }
            self.message = "";
            if let Body::Source(c) = &mut self.page.body {
                if c.finding || c.scripts {
                    c.finding = false;
                    c.scripts = false;
                    return false;
                }
                if c.params {
                    return self.command(Parameters);
                }
            }
            if let Some(old) = self.previous.pop() {
                self.page = old;
                return false;
            }
            return true;
        }
        if self.busy() {
            if cmd == Cancel {
                self.cancel()
            }
            return false;
        }
        self.message = "";
        let p = &mut self.page;
        match cmd {
            Move(d) => {
                p.selected = p
                    .selected
                    .saturating_add_signed(d)
                    .min(p.count().saturating_sub(1))
            }
            Pan(d) => p.left = p.left.saturating_add_signed(d).min(1048576),
            Refresh => self.load(None),
            Show(view) if p.view != view && !matches!(p.body, Body::Search(_) | Body::Loading) => {
                if let Some(item) = p.item.clone()
                    && (view != View::Performance || item.kind == "Procedure")
                    && (view != View::Dependencies || !item.schema.is_empty())
                    && (view != View::Definition
                        || matches!(item.kind, "Procedure" | "Function" | "View" | "Trigger"))
                {
                    self.push(view, item, None)
                }
            }
            Open(index) if index < p.count() => {
                p.selected = index;
                match &p.body {
                    Body::Links(e) => {
                        let item = link_rows(e).nth(index).unwrap().1.clone();
                        self.push(View::Dependencies, item, None)
                    }
                    Body::Search(s) => {
                        let (g, h) = s.hit(index).unwrap();
                        let j = Jump {
                            digest: g.digest,
                            line: h.line,
                            col: h.column,
                            needle: s.filter.term.clone(),
                        };
                        let item = g.item.clone();
                        self.push(View::Definition, item, Some(j))
                    }
                    _ => {}
                }
            }
            History if matches!(p.body, Body::Stats(_)) => {
                let mut store = crate::store::Panel::new(self.profile.clone(), self.login);
                store.procedure = p.item.clone();
                #[cfg(test)]
                if fixtures::dashboard(self, &mut store) {
                    self.store = Some(Box::new(store));
                    return false;
                }
                store.rank();
                self.store = Some(Box::new(store))
            }
            Type(d) => {
                if let Body::Search(s) = &mut p.body {
                    s.results = None;
                    s.filter.kind =
                        (s.filter.kind as isize + d).rem_euclid(TYPES.len() as isize) as usize
                }
            }
            Field(schema) => {
                if let Body::Search(s) = &mut p.body {
                    s.results = None;
                    s.schema = schema
                }
            }
            Submit if p.view == View::Search => self.load(None),
            _ => {
                if let Body::Source(c) = &mut p.body {
                    match cmd {
                        Find if !c.params => {
                            c.finding = true;
                            c.needle.clear();
                            c.mark = None
                        }
                        Submit | Next if !c.params => {
                            c.mark = c.find(p.selected);
                            if let Some((row, col)) = c.mark {
                                p.selected = row;
                                p.left = col.saturating_sub(12)
                            } else {
                                self.message = "No match."
                            }
                        }
                        Parameters if matches!(c.data.item.kind, "Procedure" | "Function") => {
                            c.params = !c.params;
                            if c.params {
                                c.saved = (p.selected, p.left);
                                p.selected = 0;
                                p.left = 0
                            } else {
                                (p.selected, p.left) = c.saved
                            }
                            p.top = 0;
                        }
                        Scripts if c.data.item.object().is_some() => c.scripts = true,
                        Generate(action)
                            if c.scripts
                                && let Some(obj) = c.data.item.object() =>
                        {
                            let id = c.data.item.id;
                            self.read(async move |db| {
                                match script::generate_checked(db, &obj, action, id).await? {
                                    Generated::Sql(sql) => Ok(Reply::Script(
                                        format!("{} {}", action.label(), obj.label()),
                                        sql,
                                    )),
                                    _ => Err("Unsupported object.".into()),
                                }
                            })
                        }
                        _ => {}
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
pub(crate) mod fixtures;
