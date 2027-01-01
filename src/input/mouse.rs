use crate::app::{
    Action::{self, *},
    App, Pane,
};
use crossterm::event::{
    KeyCode::{Down, Up},
    KeyEvent, KeyModifiers as Mods, MouseButton, MouseEvent,
    MouseEventKind::{
        Down as Press, Drag, ScrollDown, ScrollLeft, ScrollRight, ScrollUp, Up as Release,
    },
};
use std::time::{Duration, Instant};

impl App {
    pub(crate) fn hit(&self, x: u16, y: u16) -> Option<(ratatui::layout::Rect, Action)> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains((x, y).into()))
            .copied()
    }
    pub(super) fn mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        let hit = self.hit(x, y);
        match m.kind {
            Press(MouseButton::Right) => {
                let Some(i) = self.panels.iter().position(|r| r.contains((x, y).into())) else {
                    return;
                };
                self.last_click = None;
                let opener = (self.focus, self.editing);
                let pane = Pane::ALL[i];
                if pane != self.focus {
                    self.focus(pane);
                }
                match hit.map(|(_, a)| a) {
                    Some(SelectTarget(i)) => self.select_target(i),
                    Some(Target(i)) if !self.live() => self.select_target(i),
                    Some(ToggleGroup(Some(i))) => {
                        if let Some(crate::connections::Row::Group(path)) =
                            self.connection_rows().0.get(i)
                        {
                            self.connections.group = Some((*path).into());
                        }
                    }
                    Some(Table(i)) => self.table = i,
                    Some(Switch(i)) => self.tab_cursor = i,
                    Some(Cell(row, col)) => self.active().grid.select(row, col, false),
                    Some(Sort(col)) => {
                        let row = self.tab().grid.row;
                        self.active().grid.select(row, col, false);
                    }
                    _ => {}
                }
                self.open_context_menu(Some(opener));
            }
            Press(MouseButton::Left) => {
                self.drag = None;
                let Some((area, a)) = hit else { return };
                // Expanding a table collapses the previous branch. A second press
                // at the same point must still open the original table.
                let previous = self.last_click.take().filter(|(t, _, u, v)| {
                    (*u, *v) == (x, y) && t.elapsed() < Duration::from_millis(450)
                });
                if let Some((_, Table(i), _, _)) = previous {
                    self.act(Preview(i));
                    return;
                }
                let double = previous.is_some_and(|(_, b, _, _)| a == b);
                if !double {
                    self.last_click = Some((Instant::now(), a, x, y))
                }
                if !matches!(
                    a,
                    Complete(_)
                        | CompletionInline
                        | CompletionDetails
                        | CompletionPage(_)
                        | Palette
                ) {
                    self.active().editor.cancel_choices()
                }
                match a {
                    Sort(i) if m.modifiers.contains(Mods::SHIFT) => self.act(AddSort(i)),
                    SelectTarget(i) if double => self.act(Target(i)),
                    SelectTarget(_) => {
                        self.act(a);
                        // Changing sources clears the previous object's click.
                        self.last_click = Some((Instant::now(), a, x, y));
                    }
                    Cell(row, col)
                        if double
                            && self.live()
                            && self.tab().grid.row == row
                            && self.tab().grid.col == col
                            && self.tab().editable().is_ok() =>
                    {
                        self.act(Edit)
                    }
                    Cell(..) if double => self.act(Detail),
                    Switch(_) => {
                        // Moving the cursor scrolls the tab list. Keep the hit target
                        // at the same position until release or an actual drag.
                        self.drag = Some((a, x, y, 0));
                    }
                    Divider(i) if double => self.act(Fit(i)),
                    Divider(i) => self.drag = Some((a, x, y, self.tab().grid.cols[i].width)),
                    Resize(split) => self.drag = Some((a, x, y, split.size(&self.panels))),
                    Cell(..) | Editor => {
                        self.act(a);
                        self.drag = Some((a, area.x, area.y, 0));
                        if a == Editor {
                            self.active().editor.click(
                                (x - area.x) as usize,
                                (y - area.y) as usize,
                                false,
                            )
                        }
                    }
                    _ => self.act(a),
                }
            }
            Drag(MouseButton::Left) => {
                self.last_click = None;
                if let Some((a, sx, sy, start)) = self.drag {
                    let delta = |p: u16, s: u16| {
                        (start as i32 + p as i32 - s as i32).clamp(0, 65535) as u16
                    };
                    match a {
                        Switch(i) => {
                            if let Some((_, Switch(j))) = hit
                                && i != j
                                && self.tabs[i].pinned == self.tabs[j].pinned
                            {
                                self.reorder_tab(i, j);
                                self.drag = Some((Switch(j), sx, sy, 1));
                            }
                        }
                        Divider(i) => self.active().grid.cols[i].set_width(delta(x, sx)),
                        Resize(split) => {
                            use crate::layout::Split;
                            let size = match split {
                                Split::Sidebar => delta(x, sx),
                                Split::Queries => delta(sy, y),
                                _ => delta(y, sy),
                            };
                            self.resize_split(split, size);
                        }
                        Cell(..) => {
                            if let Some((_, Cell(r, c))) = hit {
                                self.active().grid.select(r, c, true)
                            }
                        }
                        Editor => self.active().editor.click(
                            x.saturating_sub(sx) as usize,
                            y.saturating_sub(sy) as usize,
                            true,
                        ),
                        _ => {}
                    }
                }
            }
            Release(MouseButton::Left) => {
                if let Some((Switch(i), _, _, 0)) = self.drag
                    && matches!(hit,Some((_,Switch(j))) if i==j)
                {
                    self.act(Switch(i));
                }
                // The Queries title doubles as the grip for the lower sidebar split.
                if let Some((Resize(crate::layout::Split::Queries), sx, sy, _)) = self.drag.take()
                    && (sx, sy) == (x, y)
                {
                    self.act(Focus(Pane::Queries));
                }
            }
            ScrollLeft | ScrollRight
                if self.panels[4].contains((x, y).into())
                    && !self.tab().grid.messages
                    && self.tab().query.stats.is_none() =>
            {
                self.act(Move(if m.kind == ScrollLeft { -1 } else { 1 }, 0))
            }
            ScrollUp | ScrollDown => {
                let d = if m.kind == ScrollUp { -1 } else { 1 };
                if matches!(hit, Some((_, Complete(_)))) {
                    self.active()
                        .editor
                        .key(KeyEvent::new(if d < 0 { Up } else { Down }, Mods::empty()))
                } else if matches!(hit, Some((_, Inspector | ScrollDetail(_)))) {
                    self.act(ScrollDetail(2 * d))
                } else if self.panels[0].contains((x, y).into()) {
                    self.act(Browse(d))
                } else if self.panels[1].contains((x, y).into()) {
                    self.act(ScrollObjects(d))
                } else if self.panels[2].contains((x, y).into()) {
                    self.act(ScrollTabs(d))
                } else if self.panels[4].contains((x, y).into()) {
                    if self.tab().query.stats.is_some() {
                        self.act(ScrollStats(3 * d))
                    } else if self.tab().grid.messages {
                        self.act(ScrollMessages(3 * d as i16))
                    } else {
                        self.act(Move(0, 3 * d))
                    }
                } else if self.panels[3].contains((x, y).into()) {
                    self.active()
                        .editor
                        .key(KeyEvent::new(if d < 0 { Up } else { Down }, Mods::empty()))
                }
            }
            _ => {}
        }
    }
}
