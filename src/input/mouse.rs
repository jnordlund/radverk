use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crate::{
    provision::Command::ScrollActivity, relations::Command::SelectRelation, rows::Command::RowField,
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
        if self.dialog.is_some() {
            match m.kind {
                Press(MouseButton::Left) => {
                    if let Some((_, a)) = hit {
                        self.act(a)
                    }
                }
                ScrollDown | ScrollUp if matches!(&self.dialog, Some(Dialog::Profiles(p)) if p.review.is_none()) =>
                {
                    self.act(ProfileCommand(crate::profiles::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if let Some(Dialog::Objects(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Docker(_))) => self
                    .act(DockerCommand(crate::containers::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Project)) => {
                    self.act(ProjectCommand(crate::project::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::NewCsv(_))) => self
                    .act(CsvCommand(crate::csv_create::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Designer(_))) => self
                    .act(DesignCommand(crate::designer::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Schema(_))) => self
                    .act(SchemaCommand(crate::schema_compare::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    ))),
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Store(_))) => {
                    self.act(StoreCommand(crate::store::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Plan(_))) => {
                    self.act(PlanCommand(crate::plan::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )))
                }
                ScrollDown | ScrollUp if let Some(Dialog::QuickMenu(menu)) = &mut self.dialog => {
                    menu.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if let Some(Dialog::Palette(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Help(_))) => {
                    use crate::help::Command;
                    let delta = if m.kind == ScrollUp { -1 } else { 1 };
                    let category = matches!(hit, Some((_, Shortcuts(Command::Choose(_)))))
                        && matches!(&self.dialog, Some(Dialog::Help(panel)) if panel.query.is_none());
                    self.act(Shortcuts(if category {
                        Command::Move(delta)
                    } else {
                        Command::Scroll(2 * delta)
                    }));
                }
                ScrollDown | ScrollUp if matches!(&self.dialog, Some(Dialog::Database(f)) if f.show_activity) =>
                {
                    self.act(ScrollActivity(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Metadata(_))) => {
                    self.act(ScrollMetadata(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Library(_))) => {
                    self.act(LibraryCommand(crate::library::Command::Move(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Relations(_))) => {
                    self.act(SelectRelation(if m.kind == ScrollUp { -1 } else { 1 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Compare(_))) => {
                    self.act(CompareCommand(crate::compare::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Columns(_))) => {
                    self.act(ColumnCommand(crate::columns::Command::Step(
                        if m.kind == ScrollUp { -1 } else { 1 },
                    )));
                }
                ScrollDown | ScrollUp if let Some(Dialog::History(panel)) = &mut self.dialog => {
                    panel.step(if m.kind == ScrollUp { -1 } else { 1 });
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Insert(_))) => {
                    self.act(RowField(if m.kind == ScrollUp { -1 } else { 1 }));
                }
                ScrollDown | ScrollUp
                    if self.dialog.as_mut().and_then(Dialog::review).is_some() =>
                {
                    self.act(ScrollReview(if m.kind == ScrollUp { -2 } else { 2 }));
                }
                ScrollDown | ScrollUp if matches!(self.dialog, Some(Dialog::Profiler(_))) => self
                    .act(ProfilerCommand(crate::profiler::Command::Scroll(
                        if m.kind == ScrollUp { -2 } else { 2 },
                    ))),
                ScrollDown => self.dialog_scroll = self.dialog_scroll.saturating_add(2),
                ScrollUp => self.dialog_scroll = self.dialog_scroll.saturating_sub(2),
                _ => {}
            }
            return;
        }
        match m.kind {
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
                if !matches!(a, Complete(_) | Palette) {
                    self.active().editor.choices.clear()
                }
                match a {
                    Cell(..) if double => self.act(Detail),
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
                        Divider(i) => self.active().grid.cols[i].width = delta(x, sx).clamp(5, 60),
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
                // The Queries title doubles as the grip for the lower sidebar split.
                if let Some((Resize(crate::layout::Split::Queries), sx, sy, _)) = self.drag.take()
                    && (sx, sy) == (x, y)
                {
                    self.act(Focus(2));
                }
            }
            ScrollLeft | ScrollRight if self.panels[4].contains((x, y).into()) => {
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
