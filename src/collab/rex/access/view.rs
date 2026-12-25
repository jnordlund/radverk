use super::*;
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, Clear},
};
use unicode_width::UnicodeWidthStr;

const CYAN: Color = Color::Rgb(98, 229, 239);
const GOLD: Color = Color::Rgb(243, 216, 113);
const FG: Color = Color::Rgb(229, 234, 244);
const DIM: Color = Color::Rgb(149, 164, 185);
const BG: Color = Color::Rgb(16, 20, 29);
const ROWS: [(u16, u16, char, &str); 12] = [
    (META, 6, '1', "Explore databases, tables and schema"),
    (QUERY, 7, '2', "Run read-only queries"),
    (EXPLAIN, 8, '3', "Request estimated plans"),
    (SQL, 10, '4', "Read current SQL and selection"),
    (RESULTS, 11, '5', "Read result rows"),
    (MESSAGES, 12, '6', "Read errors and messages"),
    (HISTORY, 13, '7', "Read query history"),
    (CONNECTION, 14, '8', "Read connection and profile name"),
    (PLAN, 15, '9', "Read execution plan summaries"),
    (DRAFT, 17, 'd', "Send SQL drafts"),
    (EDIT, 18, 'e', "Edit SQL for this session"),
    (SELECTION, 19, 'l', "Read selection"),
];

fn visible(text: &str) -> String {
    text.replace(
        |c: char| c.is_control() || crate::collab::proposal::hidden(c),
        "�",
    )
}

impl Access {
    pub(super) fn target_lines(&self) -> (String, String, usize) {
        let (target, database) = self.grant.scope.profile().map_or_else(
            || ("Target   Demo · simulated data".into(), String::new()),
            |p| {
                (
                    format!("Target   {} · {}", p.environment, p.name),
                    format!("Database {}", p.database),
                )
            },
        );
        let needed = visible(&target)
            .width()
            .max(visible(&database).width())
            .max(9 + visible(&self.recipient).width())
            + 3;
        (target, database, needed)
    }

    fn toggle(&mut self, i: usize) {
        self.details = true;
        self.cursor = i;
        let bit = ROWS[i].0;
        if self.available & bit == 0 {
            return;
        }
        self.grant.bits ^= bit;
        match bit {
            EDIT if self.grant.allows(EDIT) => self.grant.bits |= SQL | SELECTION,
            SQL if self.grant.allows(SQL) => self.grant.bits |= SELECTION,
            SQL => self.grant.bits &= !(EDIT | SELECTION),
            SELECTION if !self.grant.allows(SELECTION) => self.grant.bits &= !(SQL | EDIT),
            _ => {}
        }
    }
    // Mouse buttons and keyboard shortcuts converge here. Repeat, modifiers
    // and paste cannot confirm a grant.
    pub(in crate::collab) fn input(&mut self, event: Event) -> bool {
        let key = match event {
            Event::Key(k)
                if k.kind == KeyEventKind::Press
                    && (k.modifiers.is_empty()
                        || k.modifiers == KeyModifiers::SHIFT && matches!(k.code, Char(_))) =>
            {
                k.code
            }
            Event::Mouse(m)
                if m.kind == MouseEventKind::Down(MouseButton::Left) && m.modifiers.is_empty() =>
            {
                let Some((_, key)) = self
                    .hits
                    .iter()
                    .find(|(r, _)| r.contains((m.column, m.row).into()))
                else {
                    return false;
                };
                *key
            }
            Event::Resize(..) => {
                self.hits.clear();
                return false;
            }
            _ => return false,
        };
        if key == Esc {
            return true;
        }
        if self.checking.is_some() {
            return false;
        }
        self.hits.clear();
        self.message.clear();
        if matches!(key, Up | Down | Tab | BackTab) {
            self.details = true;
        }
        match key {
            Up | BackTab => self.cursor = (self.cursor + ROWS.len() - 1) % ROWS.len(),
            Down | Tab => self.cursor = (self.cursor + 1) % ROWS.len(),
            Char(' ') => self.toggle(self.cursor),
            Char(key) => match key.to_ascii_lowercase() {
                'v' => self.details = !self.details,
                preset @ ('a' | 'm' | 'n' | 't' | 'o') => {
                    self.grant.bits = self.available
                        & match preset {
                            'a' => ALL,
                            'm' => META | DRAFT,
                            't' => DRAFT,
                            'o' => META | READ,
                            _ => 0,
                        };
                    self.grant.mask = true;
                    self.details = true;
                }
                'r' => self.grant.mask = !self.grant.mask,
                c => {
                    if let Some(i) = ROWS.iter().position(|&(_, _, key, _)| key == c) {
                        self.toggle(i)
                    }
                }
            },
            Enter if !self.clipped => self.check(true),
            _ => {}
        }
        false
    }

    pub(in crate::collab) fn draw(&mut self, f: &mut Frame, r: Rect) {
        self.hits.clear();
        let (target, database, needed) = self.target_lines();
        let w = r.width.min(needed.max(92).min(u16::MAX as usize) as u16);
        self.clipped = needed > usize::from(w);
        let h = r.height.min(26);
        let area = Rect::new(r.x + (r.width - w) / 2, r.y + (r.height - h) / 2, w, h);
        let base = Style::new().bg(BG).fg(FG);
        f.render_widget(Clear, r);
        f.render_widget(Block::bordered().style(base).title(" Agent access "), area);
        let mut put =
            |x: u16, y: u16, text: &str, color: Color, key: Option<KeyCode>, focus: bool| {
                let text = visible(text);
                let width = (text.width().min(usize::from(w.saturating_sub(x + 1)))) as u16;
                let rect = Rect::new(area.x + x, area.y + y, width, 1);
                let style = if focus {
                    base.fg(BG).bg(CYAN).add_modifier(Modifier::BOLD)
                } else {
                    base.fg(color)
                };
                f.buffer_mut()
                    .set_stringn(rect.x, rect.y, text, width as usize, style);
                if let Some(k) = key {
                    self.hits.push((rect, k))
                }
            };
        put(
            2,
            1,
            &format!("Agent    {}", self.recipient),
            CYAN,
            None,
            false,
        );
        put(2, 2, &target, FG, None, false);
        put(2, 3, &database, FG, None, false);
        for (x, text, key) in [
            (2, "[ T Drafts ]", 't'),
            (15, "[ M Schema + drafts ]", 'm'),
            (37, "[ O Read only ]", 'o'),
            (53, "[ A Allow all ]", 'a'),
            (69, "[ N None ]", 'n'),
        ] {
            put(x, 4, text, CYAN, Some(Char(key)), false);
        }
        put(
            2,
            h - 3,
            if self.details {
                " V  Collapse permissions "
            } else {
                " V  Review permissions "
            },
            CYAN,
            Some(Char('v')),
            false,
        );
        if !self.details {
            put(
                2,
                6,
                "Selected access · nothing changes until Enter",
                GOLD,
                None,
                false,
            );
            let mut line = 7;
            for &(bit, _, _, label) in &ROWS {
                if self.grant.allows(bit) {
                    put(3, line, label, FG, None, false);
                    line += 1;
                }
            }
            if line == 7 {
                put(3, 7, "None · revoke this target", GOLD, None, false);
            }
        } else {
            for (y, title) in [
                (5, "DATABASE ACCESS"),
                (9, "WORKSPACE ACCESS"),
                (16, "EDITOR"),
            ] {
                put(2, y, title, GOLD, None, false);
            }
            for (i, &(bit, y, key, label)) in ROWS.iter().enumerate() {
                let on = self.grant.allows(bit);
                let enabled = self.available & bit != 0;
                let state = if !enabled {
                    "-"
                } else if on {
                    "x"
                } else {
                    " "
                };
                let label = if bit == SELECTION && enabled && !self.grant.mask {
                    "Read selection · unmasked"
                } else {
                    label
                };
                let text = format!(" {}  [{state}] {label}", key.to_ascii_uppercase());
                if bit == SELECTION {
                    put(
                        42,
                        y,
                        &text,
                        if enabled { FG } else { DIM },
                        Some(Char(key)),
                        self.cursor == i && enabled,
                    );
                    continue;
                }
                let hint = if !enabled {
                    if self.checking.is_some() {
                        ""
                    } else if self.blocked_sql && bit & (SQL | EDIT) != 0 {
                        "Other live session"
                    } else if self.grant.scope.profile().is_none() {
                        "Demo"
                    } else if bit & READ != 0 {
                        "Read grant required"
                    } else {
                        "Metadata grant required"
                    }
                } else if bit == EDIT {
                    "Includes SQL access"
                } else if bit & (META | QUERY | RESULTS | MESSAGES | CONNECTION | PLAN | EXPLAIN)
                    != 0
                    || !self.grant.mask && bit & (SQL | HISTORY) != 0
                {
                    "Unmasked"
                } else {
                    ""
                };
                put(
                    2,
                    y,
                    &text,
                    if enabled { FG } else { DIM },
                    Some(Char(key)),
                    self.cursor == i && enabled,
                );
                put(49, y, hint, if enabled { GOLD } else { DIM }, None, false);
            }
        }
        let mask = if self.grant.mask { "ON" } else { "OFF" };
        put(
            2,
            19,
            &format!(" R  Mask editor and history SQL   {mask}"),
            CYAN,
            Some(Char('r')),
            false,
        );
        let selected = self.grant.bits.count_ones();
        let summary = format!("{selected} selected");
        put(31, h - 3, &summary, FG, None, false);
        let message = if self.clipped {
            "Widen the terminal to see the full agent and target before confirming."
        } else if self.checking.is_some() {
            "Checking saved permissions…"
        } else if !self.message.is_empty() {
            &self.message
        } else if self.grant.allows(EDIT) {
            "Can replace SQL in the active tab without asking · No save or run"
        } else {
            "This session and target only · No database writes · No prompt per read"
        };
        put(2, h - 4, message, GOLD, None, false);
        put(2, h - 2, "↑ ↓ Move   Space Toggle", DIM, None, false);
        put(30, h - 2, "Esc Cancel", CYAN, Some(Esc), false);
        put(
            47,
            h - 2,
            if self.clipped {
                "Confirmation disabled"
            } else if self.new {
                "[ Enter  Connect ]"
            } else {
                "[ Enter  Apply ]"
            },
            CYAN,
            Some(Enter),
            false,
        );
    }
}
