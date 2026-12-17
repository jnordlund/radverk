use radverk::db::provision::progress::{Kind, Update};
use std::{collections::VecDeque, time::Instant};

pub const LIMIT: usize = 500;

pub struct Activity {
    pub start: Instant,
    pub elapsed: Option<u64>,
    pub entries: VecDeque<Update>,
    pub phase: String,
    pub page: usize,
    pub pinned: Option<usize>,
    pub discarded: usize,
}

impl Activity {
    pub fn new(phase: &str) -> Self {
        let start = Instant::now();
        let mut log = Self {
            start,
            elapsed: None,
            entries: VecDeque::new(),
            phase: String::new(),
            page: 1,
            pinned: None,
            discarded: 0,
        };
        log.push(Update::new(Kind::Phase, phase));
        log
    }

    pub fn seconds(&self) -> u64 {
        self.elapsed
            .unwrap_or_else(|| self.start.elapsed().as_secs())
    }

    pub fn push(&mut self, update: Update) {
        if update.kind == Kind::Phase {
            self.complete_phase();
            self.phase.clone_from(&update.text);
        }
        if self.entries.len() == LIMIT {
            self.entries.pop_front();
            self.discarded += 1;
            if let Some(top) = &mut self.pinned {
                *top = top.saturating_sub(1);
            }
        }
        self.entries.push_back(update);
    }

    fn complete_phase(&mut self) {
        if let Some(last) = self
            .entries
            .iter_mut()
            .rev()
            .find(|e| e.kind == Kind::Phase)
        {
            last.kind = Kind::Completed;
        }
    }

    pub fn finish(&mut self, result: Result<(), &str>) {
        self.elapsed = Some(self.seconds());
        let kind = match result {
            Ok(()) => {
                self.complete_phase();
                Kind::Completed
            }
            Err(_) => Kind::Error,
        };
        self.push(Update::new(kind, result.err().unwrap_or("Completed")));
    }

    pub fn top(&self) -> usize {
        let end = self.entries.len().saturating_sub(self.page);
        self.pinned.unwrap_or(end).min(end)
    }

    pub fn scroll(&mut self, delta: isize) {
        let end = self.entries.len().saturating_sub(self.page);
        let top = self.top().saturating_add_signed(delta);
        self.pinned = (delta < 0 || top < end).then_some(top);
    }
}
