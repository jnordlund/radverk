//! One wrapped row for the visible inspector. Never rebuild it for a scroll event.
use crate::{
    document::Document,
    grid::{Grid, Row, Value},
    workspace::{Job, poll, start},
};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub struct Inspector {
    row: Weak<Row>,
    width: u16,
    raw: bool,
    order: Vec<usize>,
    document: Option<Document>,
    pending: Option<Job<Option<Document>>>,
    cancel: Arc<AtomicBool>,
}

impl Inspector {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.pending) {
            self.document = result.ok().flatten();
        }
    }

    pub fn prepare(&mut self, grid: &Grid, width: u16) -> Option<&Document> {
        let row = &grid.rows[grid.visible[grid.row]];
        let order = grid.detail_order();
        let raw = grid.raw_detail;
        let changed = self.raw != raw
            || self.order != order
            || self.width != width
            || !self.row.ptr_eq(&Arc::downgrade(row));
        // Let the old worker stop before allocating another full index.
        if self.busy() {
            if changed {
                self.cancel.store(true, Ordering::Relaxed);
            }
            return None;
        }
        if changed || self.document.is_none() {
            self.row = Arc::downgrade(row);
            self.width = width;
            self.order = order;
            self.raw = raw;
            self.document = None;
            let headings: Vec<_> = self
                .order
                .iter()
                .map(|&i| {
                    let c = &grid.cols[i];
                    (i, format!("{}  {}", c.name, c.kind))
                })
                .collect();
            let bytes = row
                .iter()
                .map(|v| match v {
                    Value::Text(s) => s.len(),
                    _ => 40,
                })
                .sum::<usize>()
                + headings.iter().map(|(_, s)| s.len()).sum::<usize>();
            if bytes > 8192 || row.len() > 128 {
                let row = Arc::clone(row);
                self.cancel.store(false, Ordering::Relaxed);
                let cancel = self.cancel.clone();
                self.pending = Some(start(move || {
                    Ok(Document::inspect_until(&row, headings, width, raw, || {
                        cancel.load(Ordering::Relaxed)
                    }))
                }));
            } else {
                self.document = Some(Document::inspect(row, headings, width, raw));
            }
        }
        self.document.as_ref()
    }
}

use crate::app::{App, Dialog};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    PinField,
    MaxValue,
    Find,
    Name,
    Value,
    Both,
    Row(radverk::export::RowFormat),
}

#[derive(Default)]
pub struct Search {
    pub text: String,
    pub job: Option<Job<Option<usize>>>,
    pub error: &'static str,
    row: Weak<Row>,
}
impl App {
    pub fn field_tool(&mut self, tool: Tool) {
        use Tool::*;
        let g = &mut self.active().grid;
        if !g.detail_visible() {
            return;
        }
        let col = g.col;
        match tool {
            PinField => {
                if let Some(i) = g.detail_pins.iter().position(|&i| i == col) {
                    g.detail_pins.remove(i);
                } else {
                    g.detail_pins.push(col);
                }
                g.scroll = None;
            }
            MaxValue => {
                g.detail_max ^= true;
                g.scroll = None;
            }
            Find => {
                self.dialog = Some(Dialog::FindField(Search {
                    text: g.detail_search.clone(),
                    ..Default::default()
                }))
            }
            Row(format) => {
                if let Some(view) = radverk::export::View::current_row(g) {
                    self.copy_row(view, format)
                }
            }
            _ => {
                let name = g.cols[col].name.clone();
                let row = g.rows[g.visible[g.row]].clone();
                self.copy_report(move || match tool {
                    Name => name,
                    Both => format!("{name} = {}", row[col].label()),
                    _ => row[col].raw(),
                });
            }
        }
    }
    pub fn find_field(&mut self, mut s: Search) {
        let g = &self.tab().grid;
        let Some(&id) = g.visible.get(g.row) else {
            return;
        };
        let row = g.rows[id].clone();
        s.row = Arc::downgrade(&row);
        let mut order = g.order();
        let offset = order.iter().position(|&i| i == g.col).unwrap_or_default();
        let count = order.len();
        order.rotate_left((offset + 1) % count);
        let fields: Vec<_> = order
            .into_iter()
            .map(|i| (i, g.cols[i].name.clone()))
            .collect();
        let term = s.text.to_lowercase();
        s.job = Some(start(move || {
            Ok(fields.into_iter().find_map(|(i, name)| {
                (name.to_lowercase().contains(&term) || row[i].raw().to_lowercase().contains(&term))
                    .then_some(i)
            }))
        }));
        self.dialog = Some(Dialog::FindField(s));
    }
    pub fn poll_field(&mut self) {
        let Some(Dialog::FindField(s)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut s.job) else {
            return;
        };
        let g = &mut self.tabs[self.current].grid;
        if !g
            .visible
            .get(g.row)
            .is_some_and(|&id| s.row.ptr_eq(&Arc::downgrade(&g.rows[id])))
        {
            self.dialog = None;
            self.notice = "Row changed. Search again.".into();
            return;
        }
        match result {
            Ok(Some(i)) => {
                g.select(g.row, i, false);
                g.detail_search.clone_from(&s.text);
                self.dialog = None
            }
            _ => s.error = "No matching field.",
        }
    }
}
