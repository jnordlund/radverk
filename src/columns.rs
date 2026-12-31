//! Per-result presentation only. Commands address source column indices.
use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};

pub const PAGE: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select(usize),
    DropAt(usize, usize),
    Remember,
    Forget,
    Step(isize),
    Toggle(usize),
    Move(bool),
    Pin,
    Reset,
    Undo,
    Mark,
    Only,
    Fit,
    FitAll,
    Header,
    Field(Input),
    View,
    Apply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Search,
    Width,
    Save,
    Load,
}
#[derive(Default)]
pub struct Panel {
    undo: Option<crate::grid::Layout>,
    pub marked: Vec<usize>,
    pub field: Option<Input>,
    pub value: String,
    pub search: String,
    pub view: usize,
    pub column: usize,
    pub message: &'static str,
}

impl Panel {
    pub fn new(column: usize) -> Self {
        Self {
            column,
            ..Default::default()
        }
    }
    pub fn visible(&self, g: &crate::grid::Grid) -> Vec<usize> {
        let q = self.search.to_lowercase();
        g.columns()
            .into_iter()
            .filter(|&i| {
                let c = &g.cols[i];
                (self.view == 0 || self.view == 1 && c.hidden || self.view == 2 && c.pinned)
                    && (q.is_empty()
                        || c.name.to_lowercase().contains(&q)
                        || c.kind.to_lowercase().contains(&q))
            })
            .collect()
    }
    pub fn key(&mut self, key: KeyEvent) -> Option<Action> {
        if self.field.is_some() {
            return match key.code {
                Esc => {
                    self.field = None;
                    None
                }
                Enter => Some(ColumnCommand(Command::Apply)),
                _ => crate::dialog::input::text_key(key, &mut 0, || Some(&mut self.value)),
            };
        }
        let cmd = match key.code {
            Esc => return Some(Dismiss),
            Enter => return Some(Confirm),
            Up | BackTab => Command::Step(-1),
            Down | Tab => Command::Step(1),
            PageUp => Command::Step(-(PAGE as isize)),
            PageDown => Command::Step(PAGE as isize),
            Home => Command::Step(isize::MIN),
            End => Command::Step(isize::MAX),
            Left | Right => Command::Move(key.code == Right),
            _ if key.modifiers != Mods::NONE => return None,
            Char(' ') => Command::Toggle(self.column),
            Char('p') => Command::Pin,
            Char('/') => Command::Field(Input::Search),
            Char('w') => Command::Field(Input::Width),
            Char('s') => Command::Field(Input::Save),
            Char('l') => Command::Field(Input::Load),
            Char('u') => Command::Undo,
            Char('m') => Command::Mark,
            Char('a') => Command::Fit,
            Char('t') => Command::Header,
            Char('o') => Command::Only,
            F(2) => Command::View,
            F(3) => Command::FitAll,
            F(4) => Command::Remember,
            F(5) => Command::Forget,
            Char('r') => Command::Reset,
            _ => return None,
        };
        Some(ColumnCommand(cmd))
    }
}

impl App {
    pub fn column_action(&mut self, action: Action) {
        if matches!(action, ColumnCommand(Command::Remember | Command::Forget))
            && let Some(Dialog::Columns(panel)) = &mut self.dialog
            && panel.field.is_none()
        {
            let t = &self.tabs[self.current];
            let Some(key) = scope(t, &self.sources, &t.grid, t.query.current) else {
                panel.message = if !self.sources.is_empty()
                    && t.query.result_context(t.query.current).is_none()
                {
                    "Source unconfirmed. Cannot match a saved layout."
                } else {
                    "Open a table preview or saved query first."
                };
                return;
            };
            let mut data = self.result_layouts.latest().clone();
            if action == ColumnCommand(Command::Remember) {
                data.insert(key, t.grid.layout_snapshot());
            } else {
                data.remove(&key);
            }
            self.result_layouts.save(data);
            panel.message = "";
            return;
        }
        let Some(Dialog::Columns(panel)) = &mut self.dialog else {
            return;
        };
        let g = &mut self.tabs[self.current].grid;
        panel.message = "";
        use Command::*;
        let chosen = if panel.marked.is_empty() {
            vec![panel.column]
        } else {
            panel.marked.clone()
        };
        let snapshot = || g.layout_snapshot();
        if panel.field.is_some() && action != ColumnCommand(Apply) && action != Dismiss {
            return;
        }
        if matches!(
            action,
            ColumnCommand(
                Move(_) | DropAt(..) | Pin | Reset | Toggle(_) | Only | Fit | FitAll | Header
            )
        ) {
            panel.undo = Some(snapshot());
        }
        if panel.visible(g).is_empty()
            && !matches!(
                action,
                Dismiss | ColumnCommand(View | Reset | Field(Input::Search) | Apply | Undo)
            )
        {
            return;
        }
        match action {
            Dismiss if panel.field.is_some() => panel.field = None,
            Dismiss => self.dialog = None,
            Confirm => {
                if !g.cols[panel.column].hidden && panel.column != g.col {
                    g.select(g.row, panel.column, false);
                }
                self.dialog = None;
            }
            ColumnCommand(command) => match command {
                Command::Select(i) if i < g.cols.len() => panel.column = i,
                Field(field) => {
                    panel.value = if field == Input::Search {
                        panel.search.clone()
                    } else {
                        String::new()
                    };
                    panel.field = Some(field);
                }
                Apply => match panel.field.take() {
                    Some(Input::Width) => match panel.value.parse::<u16>() {
                        Ok(n @ 5..=60) => {
                            panel.undo = Some(snapshot());
                            for i in chosen {
                                g.cols[i].set_width(n)
                            }
                        }
                        _ => {
                            panel.field = Some(Input::Width);
                            panel.message = "Enter a width from 5 to 60."
                        }
                    },
                    Some(Input::Search) => {
                        panel.search = panel.value.clone();
                        panel.view = 0;
                    }
                    Some(Input::Save) => {
                        if panel.value.trim().is_empty()
                            || g.layouts.len() >= 32
                            || g.layouts.contains_key(&panel.value)
                        {
                            panel.message = "Choose a new layout name (32 per result)."
                        } else {
                            g.layouts.insert(panel.value.clone(), snapshot());
                            panel.message = "Layout saved in this result.";
                        }
                    }
                    Some(Input::Load) => {
                        if let Some(layout) = g.layouts.get(&panel.value).cloned() {
                            panel.undo = Some(snapshot());
                            g.restore_layout(layout);
                            panel.column = g.col;
                        } else {
                            panel.message = "Unknown layout."
                        }
                    }
                    None => {}
                },
                View => {
                    panel.view = (panel.view + 1) % 3;
                    panel.search.clear();
                }
                Mark => {
                    if let Some(i) = panel.marked.iter().position(|&i| i == panel.column) {
                        panel.marked.remove(i);
                    } else {
                        panel.marked.push(panel.column)
                    }
                }
                Undo => {
                    if let Some(layout) = panel.undo.take() {
                        g.restore_layout(layout);
                        panel.column = g.col;
                        panel.view = 0;
                        panel.search.clear()
                    }
                }
                FitAll => {
                    for i in 0..g.cols.len() {
                        g.fit(i)
                    }
                }
                Header => {
                    use unicode_width::UnicodeWidthStr;
                    for i in chosen {
                        let w = (g.cols[i].name.width() + 4).min(60) as u16;
                        g.cols[i].set_width(w)
                    }
                }
                Fit => {
                    for i in chosen {
                        g.fit(i)
                    }
                }
                Toggle(i) if i < g.cols.len() => {
                    panel.column = i;
                    let ids = if panel.marked.contains(&i) {
                        chosen
                    } else {
                        vec![i]
                    };
                    let hide = !g.cols[i].hidden;
                    if let Err(e) = g.set_columns_hidden(&ids, hide) {
                        panel.message = e.message();
                    }
                }
                Only => {
                    if let Err(e) = g.show_only(&chosen) {
                        panel.message = e.message();
                    }
                }
                Command::Step(d) => {
                    let order = panel.visible(g);
                    if order.is_empty() {
                        return;
                    }
                    let pos = order.iter().position(|&c| c == panel.column).unwrap();
                    panel.column = order[pos.saturating_add_signed(d).min(order.len() - 1)];
                }
                DropAt(from, to) if from == panel.column && to < g.cols.len() => {
                    if g.cols[from].pinned != g.cols[to].pinned {
                        panel.message = "Drag within the same pin group.";
                    } else {
                        let order = g.columns();
                        let a = order.iter().position(|&i| i == from).unwrap();
                        let b = order.iter().position(|&i| i == to).unwrap();
                        for _ in 0..a.abs_diff(b) {
                            if g.move_column(from, a < b).is_err() {
                                break;
                            }
                        }
                    }
                }
                Command::Move(right) => {
                    if let Err(e) = g.move_column(panel.column, right) {
                        panel.message = e.message();
                    }
                }
                Command::Pin => {
                    let pin = !g.cols[panel.column].pinned;
                    for i in chosen {
                        if g.cols[i].pinned != pin {
                            g.toggle_pin(i)
                        }
                    }
                }
                Command::Reset => {
                    g.reset_columns();
                    panel.marked.clear();
                    panel.view = 0;
                    panel.search.clear();
                }
                _ => {}
            },
            _ => {}
        }
        if let Some(Dialog::Columns(p)) = &mut self.dialog {
            let order = p.visible(g);
            if !order.contains(&p.column)
                && let Some(i) = order.first()
            {
                p.column = *i;
            }
        }
    }
}

pub type Layouts = std::collections::BTreeMap<String, crate::grid::Layout>;
/// Persist only presentation indices, scoped to a target, object or saved
/// document, result number and the exact ordered schema. Never store SQL.
pub(crate) fn scope(
    t: &crate::app::Tab,
    sources: &[crate::workspace::Source],
    grid: &crate::grid::Grid,
    set: usize,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut field = |s: &[u8]| {
        hash.update((s.len() as u64).to_le_bytes());
        hash.update(s)
    };
    if !sources.is_empty() {
        let context = t.query.result_context(set)?;
        let p = context.profile;
        // Legacy keys used the final database and cannot prove which set they describe.
        field(b"result-context-v2");
        for s in [p.id.as_str(), p.host.as_str(), context.database] {
            field(s.as_bytes())
        }
        field(&p.port.unwrap_or_default().to_le_bytes());
        field(p.instance.as_deref().unwrap_or("").as_bytes());
    } else {
        field(b"demo");
        field(&(t.target as u64).to_le_bytes());
    }
    if t.preview
        && let Some(obj) = &t.cell.object
    {
        field(b"table");
        field(obj.schema.as_bytes());
        field(obj.name.as_bytes());
    } else {
        field(b"file");
        field(t.document_path()?.as_os_str().as_encoded_bytes());
    }
    field(&(set as u64).to_le_bytes());
    for c in &grid.cols {
        field(c.name.as_bytes());
        field(c.kind.as_bytes());
    }
    Some(format!("{:x}", hash.finalize()))
}

pub fn recall(tab: &mut crate::app::Tab, sources: &[crate::workspace::Source], data: &Layouts) {
    if let Some(key) = scope(tab, sources, &tab.grid, tab.query.current)
        && let Some(layout) = data.get(&key)
    {
        tab.grid.restore_layout(layout.clone())
    }
    for i in 0..tab.query.sets.len() {
        if i != tab.query.current
            && let Some(key) = scope(tab, sources, &tab.query.sets[i], i)
            && let Some(layout) = data.get(&key)
        {
            tab.query.sets[i].restore_layout(layout.clone());
        }
    }
}

pub struct FilterPanel {
    // A background reload may replace the columns while this draft is open.
    schema: Vec<(String, String)>,
    pub order: crate::grid::LocalOrder,
    pub name: Option<String>,
    pub status: String,
    pub next: usize,
    pub history: usize,
    pub first_column: usize,
    pub above_end: usize,
}
impl FilterPanel {
    pub const PAGE: usize = 8;

    pub fn new(g: &crate::grid::Grid) -> Self {
        Self {
            schema: g
                .cols
                .iter()
                .map(|c| (c.name.clone(), c.kind.clone()))
                .collect(),
            order: g
                .pending_filter()
                .cloned()
                .unwrap_or_else(|| g.local_order()),
            name: None,
            status: String::new(),
            next: 0,
            history: 0,
            first_column: g.col / Self::PAGE * Self::PAGE,
            above_end: 0,
        }
    }
    pub fn matches_grid(&self, grid: &crate::grid::Grid) -> bool {
        self.schema
            .iter()
            .map(|(name, kind)| (name, kind))
            .eq(grid.cols.iter().map(|c| (&c.name, &c.kind)))
    }
    pub fn input(&mut self) -> &mut String {
        self.status.clear();
        self.above_end = 0;
        self.name.as_mut().unwrap_or(&mut self.order.text)
    }
}
impl App {
    pub fn filter_value(&mut self, op: &str) {
        let g = &self.tab().grid;
        let Some(&row) = g.visible.get(g.row) else {
            return;
        };
        let v = &g.rows[row][g.col];
        let value = v.raw();
        let col = g.col + 1;
        let mut draft = FilterPanel::new(g);
        draft.order.text = if matches!(v, crate::grid::Value::Null) && op == "=" {
            format!(":{col} null")
        } else if matches!(v, crate::grid::Value::Null)
            || value.contains(char::is_control)
            || value.trim() != value
            || value.len() > 8192
            || value.contains(" && ")
            || value.contains(" || ")
        {
            self.notice = "This value cannot be represented by one local rule.".into();
            return;
        } else {
            format!(":!{col} {op} {value}")
        };
        self.dialog = Some(Dialog::Filter(draft));
    }
    pub fn local_filter_action(&mut self, action: Action) {
        let Some(Dialog::Filter(p)) = &mut self.dialog else {
            return;
        };
        let g = &mut self.tabs[self.current].grid;
        if !p.matches_grid(g) {
            self.dialog = None;
            self.notice = "Columns changed. Reopen the filter with /.".into();
            return;
        }
        if action == Action::Clear {
            p.input().clear();
            return;
        }
        if let Some(name) = &p.name {
            match action {
                Dismiss => {
                    p.name = None;
                    p.status.clear();
                }
                Confirm => {
                    let name = name.trim().to_owned();
                    if name.is_empty()
                        || name.len() > 64
                        || g.filters.len() >= 32
                        || g.filters.contains_key(&name)
                    {
                        p.status = "Use a new name (1–64 bytes, 32 per result).".into();
                        return;
                    }
                    g.filters.insert(name.clone(), p.order.clone());
                    p.name = None;
                    p.status = format!("Saved {name}");
                    p.next = 0;
                }
                _ => {}
            }
            return;
        }
        match action {
            Page(next) => {
                if !next {
                    p.first_column = p.first_column.saturating_sub(FilterPanel::PAGE);
                } else if p.first_column + FilterPanel::PAGE < g.cols.len() {
                    p.first_column += FilterPanel::PAGE;
                }
            }
            LocalFilter(2) | Confirm if !g.valid_filter(&p.order.text) => {
                p.status =
                    "Invalid local filter. Use :1 contains text or :: for a literal colon.".into()
            }
            LocalFilter(2) => {
                p.name = Some(String::new());
                p.status.clear()
            }
            LocalFilter(3) => {
                if let Some((name, v)) = g.filters.iter().nth(p.next) {
                    p.order = v.clone();
                    p.above_end = 0;
                    p.status = format!("Loaded {name} · Enter applies");
                    p.next = (p.next + 1) % g.filters.len();
                } else {
                    p.status = "No saved filters in this result.".into()
                }
            }
            LocalFilter(4) => {
                if let Some(v) = g.recent_filters.get(p.history) {
                    p.order = v.clone();
                    p.above_end = 0;
                    p.status = format!("Recent {} · Enter applies", p.history + 1);
                    p.history = (p.history + 1) % g.recent_filters.len();
                } else {
                    p.status = "No earlier local view.".into()
                }
            }
            LocalFilter(5) => {
                if let Some(v) = g.recent_filters.pop_front() {
                    g.request_filter(v);
                    self.dialog = None
                } else {
                    p.status = "No earlier local view.".into()
                }
            }
            LocalFilter(6) => match g.order_sql(&p.order) {
                Ok(sql) => {
                    self.dialog = None;
                    self.copy_name(sql)
                }
                Err(e) => p.status = e.into(),
            },
            Confirm => {
                let order = std::mem::take(&mut p.order);
                if order != g.local_order() {
                    g.remember_order();
                }
                g.request_filter(order);
                self.dialog = None
            }
            _ => self.prompt_action(action),
        }
    }
}
