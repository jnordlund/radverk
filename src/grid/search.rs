//! Keep the committed view usable until a complete replacement is ready.
use super::{Grid, LocalOrder};
use tokio::sync::oneshot::{self, error::TryRecvError};

pub(super) struct Search {
    order: LocalOrder,
    result: oneshot::Receiver<Grid>,
}

impl Grid {
    pub fn pending_filter(&self) -> Option<&LocalOrder> {
        self.search.as_ref().map(|search| &search.order)
    }

    pub fn cancel_filter(&mut self) {
        // Dropping the receiver both signals cancellation and discards late results.
        self.search = None;
    }

    fn large_result(&self) -> bool {
        // Bound the size check itself, including on narrow grids with huge cells.
        if self.rows.len().saturating_mul(self.cols.len()) >= 8192 {
            return true;
        }
        let mut bytes = 0;
        for value in self.rows.iter().flat_map(|row| row.iter()) {
            if let Some(text) = value.stored_text() {
                bytes += text.len();
                if bytes >= 256 * 1024 {
                    return true;
                }
            }
        }
        false
    }

    pub fn request_filter(&mut self, order: LocalOrder) {
        self.cancel_filter();
        if order == self.local_order() {
            return;
        }
        if order.text.is_empty() || !self.large_result() {
            self.apply_order(order);
            return;
        }
        let snapshot = Grid {
            cols: self.cols.clone(),
            filter: order.text.clone(),
            sort: order.keys.first().copied(),
            secondary: order.keys.iter().skip(1).copied().collect(),
            ..Default::default()
        };
        self.search_from(order, snapshot);
    }

    fn search_from(&mut self, order: LocalOrder, mut snapshot: Grid) {
        let start = snapshot.rows.len();
        snapshot.rows.extend_from_slice(&self.rows[start..]);
        let (tx, result) = oneshot::channel();
        self.search = Some(Search { order, result });
        std::thread::spawn(move || {
            snapshot.extend_visible(start, None, || tx.is_closed());
            let _ = tx.send(snapshot);
        });
    }

    /// Return true when the visible rows change. Appends never mutate existing rows.
    pub fn poll_filter(&mut self) -> bool {
        let Some(search) = &mut self.search else {
            return false;
        };
        let snapshot = match search.result.try_recv() {
            Ok(grid) => grid,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Closed) => {
                self.cancel_filter();
                return false;
            }
        };
        let search = self.search.take().unwrap();
        if snapshot.rows.len() < self.rows.len() {
            // Catch up on streaming rows off-thread before publishing the new view.
            self.search_from(search.order, snapshot);
            return false;
        }
        let selected = self.visible.get(self.row).copied();
        self.filter = snapshot.filter;
        self.sort = snapshot.sort;
        self.secondary = snapshot.secondary;
        self.visible = snapshot.visible;
        self.hidden_match = snapshot.hidden_match;
        self.row = selected
            .and_then(|id| self.visible.iter().position(|&i| i == id))
            .unwrap_or(0);
        self.anchor = None;
        self.scroll = None;
        true
    }
}

#[cfg(test)]
mod properties;
