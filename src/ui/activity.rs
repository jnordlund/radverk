use super::*;
use crate::provision::Activity;
use radverk::db::provision::progress::Kind;

impl Canvas<'_, '_> {
    pub(super) fn activity(&mut self, log: &mut Activity, area: Rect) {
        let Rect {
            x,
            y,
            width,
            height,
        } = area;
        let running = log.elapsed.is_none();
        log.page = usize::from(height - 2);
        let top = log.top();
        let count = log.entries.len();
        let state = match (running, log.pinned.is_some()) {
            (true, false) => "● LIVE",
            (true, true) => "Paused",
            (false, _) => "Finished",
        };
        let position = format!(
            "Log position {} / {}  {state}",
            log.discarded + (top + log.page).min(count),
            log.discarded + count
        );
        let title = if log.discarded > 0 {
            "Activity · Latest 500"
        } else {
            "Activity"
        };
        self.put(x, y, width, title, ink(CYAN).bold());
        self.put(
            area.right() - position.width() as u16,
            y,
            width,
            &position,
            ink(if log.pinned.is_some() && running {
                GOLD
            } else {
                DIM
            }),
        );
        for (i, event) in log.entries.iter().skip(top).take(log.page).enumerate() {
            let row = y + 1 + i as u16;
            let seconds = event.at.saturating_duration_since(log.start).as_secs();
            let stamp = format!(
                "{:02}:{:02}:{:02}",
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            );
            let (icon, color) = match event.kind {
                Kind::Phase | Kind::Info | Kind::Started => ("›", CYAN),
                Kind::Completed => ("✓", MINT),
                Kind::Warning => ("!", GOLD),
                Kind::Error => ("×", RED),
                Kind::Server => unreachable!("server samples stay outside the log"),
            };
            self.put(x, row, 10, &stamp, ink(DIM));
            self.put(x + 11, row, 1, icon, ink(color).bold());
            let duration = event.duration.map(|d| query_time(d.as_millis()));
            let available = if let Some(time) = duration {
                let len = time.width() as u16;
                self.put(area.right() - len, row, len, &time, ink(DIM));
                width.saturating_sub(14 + len)
            } else {
                width - 13
            };
            self.put(
                x + 13,
                row,
                available,
                &clip(&event.text, available),
                ink(match event.kind {
                    Kind::Error | Kind::Warning => color,
                    _ => FG,
                }),
            );
        }
        let bottom = area.bottom() - 1;
        self.button(
            x + 25,
            bottom,
            " ↑ PgUp ",
            ink(CYAN),
            ScrollActivity(-(log.page as isize)),
        );
        self.button(
            x + 34,
            bottom,
            " ↓ PgDn ",
            ink(CYAN),
            ScrollActivity(log.page as isize),
        );
        self.button(
            area.right() - 13,
            bottom,
            if running {
                " End  Follow "
            } else {
                " End  Latest "
            },
            ink(CYAN),
            ScrollActivity(isize::MAX),
        );
    }
}
