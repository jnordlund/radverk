//! One wrapped row for the visible inspector. Never rebuild it for a scroll event.
use crate::{
    document::Document,
    grid::{Grid, Row, Value},
    workspace::{Job, poll, start},
};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub struct Inspector {
    row: Weak<Row>,
    width: u16,
    order: Vec<usize>,
    document: Option<Document>,
    pending: Option<Job<Document>>,
}

impl Inspector {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.pending) {
            self.document = result.ok();
        }
    }

    pub fn prepare(&mut self, grid: &Grid, width: u16) -> Option<&Document> {
        // At most one worker, even when moving rapidly through large rows.
        if self.busy() {
            return None;
        }
        let row = &grid.rows[grid.visible[grid.row]];
        let order = grid.order();
        if self.order != order
            || self.width != width
            || !self.row.ptr_eq(&Arc::downgrade(row))
            || self.document.is_none()
        {
            self.row = Arc::downgrade(row);
            self.width = width;
            self.order = order;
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
                self.pending = Some(start(move || Ok(Document::new(&row, headings, width))));
            } else {
                self.document = Some(Document::new(row, headings, width));
            }
        }
        self.document.as_ref()
    }
}
