use radverk::db::provision::progress::{Kind, Update};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const LIMIT: usize = 500;

pub struct Activity {
    pub start: Instant,
    pub elapsed: Option<u64>,
    pub entries: VecDeque<Update>,
    pub phase: String,
    phase_start: Instant,
    // Outer steps can span more events than the retained history.
    running: Vec<(String, Instant)>,
    sample: Option<Update>,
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
            phase_start: start,
            running: Vec::new(),
            sample: None,
            page: 1,
            pinned: None,
            discarded: 0,
        };
        log.push(Update::new(Kind::Phase, phase));
        log
    }

    pub fn report(&self) -> String {
        let mut lines = vec![format!(
            "Activity · {} earlier entries omitted",
            self.discarded
        )];
        lines.extend(self.entries.iter().map(|u| {
            format!(
                "{}s · {:?} · {}",
                u.at.saturating_duration_since(self.start).as_secs(),
                u.kind,
                u.text
            )
        }));
        lines.join("\n")
    }
    pub fn seconds(&self) -> u64 {
        self.elapsed
            .unwrap_or_else(|| self.start.elapsed().as_secs())
    }

    pub fn current(&self) -> (&str, Duration) {
        let (label, at) = self
            .running
            .last()
            .map_or((self.phase.as_str(), self.phase_start), |(label, at)| {
                (label.as_str(), *at)
            });
        (label, at.elapsed())
    }

    pub fn quiet(&self) -> Option<(u64, &str)> {
        let gap = self.entries.back()?.at.elapsed().as_secs();
        if self.elapsed.is_some() || gap < 3 {
            return None;
        }
        let server = self
            .sample
            .as_ref()
            .filter(|s| s.at.elapsed() < Duration::from_secs(5))
            .map_or("Unavailable", |s| s.text.as_str());
        Some((gap, server))
    }

    pub fn push(&mut self, mut update: Update) {
        if update.kind == Kind::Server {
            self.sample = Some(update);
            return;
        }
        self.sample = None;
        match update.kind {
            Kind::Phase => {
                self.complete_phase(update.at);
                self.running.clear();
                self.phase_start = update.at;
                self.phase.clone_from(&update.text);
            }
            Kind::Started if self.running.len() < LIMIT => {
                self.running.push((update.text.clone(), update.at));
            }
            Kind::Completed | Kind::Error => {
                if let Some(pos) = self
                    .running
                    .iter()
                    .rposition(|(name, _)| name == &update.text)
                {
                    let (_, start) = self.running.remove(pos);
                    update.duration = Some(update.at.saturating_duration_since(start));
                }
            }
            _ => {}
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

    fn complete_phase(&mut self, at: Instant) {
        if let Some(last) = self
            .entries
            .iter_mut()
            .rev()
            .find(|e| e.kind == Kind::Phase)
        {
            last.kind = Kind::Completed;
            last.duration = Some(at.saturating_duration_since(last.at));
        }
    }

    pub fn finish(&mut self, result: Result<(), &str>) {
        self.elapsed = Some(self.seconds());
        let kind = match result {
            Ok(()) => {
                self.complete_phase(Instant::now());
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
