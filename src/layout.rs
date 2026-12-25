//! Preferred split sizes in terminal cells. Only explicit adjustments change them.
use crate::app::{
    Action::{self, *},
    App, Dialog, Pane,
};
use crossterm::event::{KeyCode::*, KeyEvent};
use ratatui::layout::Rect;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Sidebar,
    Query,
    Connections,
    Queries,
}

impl Split {
    pub const ALL: [Self; 4] = [Self::Sidebar, Self::Query, Self::Connections, Self::Queries];

    pub fn size(self, panels: &[Rect; 5]) -> u16 {
        match self {
            Self::Sidebar => panels[0].width,
            Self::Query => panels[3].height,
            Self::Connections => panels[0].height,
            Self::Queries => panels[2].height,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        let index = Self::ALL.iter().position(|&s| s == self).unwrap();
        Self::ALL[index.saturating_add_signed(delta).min(Self::ALL.len() - 1)]
    }

    pub fn key(self, k: KeyEvent) -> Option<Action> {
        Some(match k.code {
            Esc | Enter | F(1) => Dismiss,
            Up | BackTab => Resize(self.step(-1)),
            Down | Tab => Resize(self.step(1)),
            Left => Adjust(self, -1),
            Right => Adjust(self, 1),
            Char('p') if k.modifiers.is_empty() => PinSidebar,
            Char(c @ '1'..='5') if k.modifiers.is_empty() => {
                SetPreset(Preset::ALL[c as usize - '1' as usize])
            }
            Char('r') if k.modifiers.is_empty() => ResetLayout,
            Char('z') if k.modifiers.is_empty() => Maximize,
            _ => return None,
        })
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Splits {
    pub sidebar: Option<u16>,
    pub query: Option<u16>,
    pub connections: Option<u16>,
    pub queries: Option<u16>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    #[default]
    Auto,
    Classic,
    Editor,
    Results,
    Compact,
}

impl Preset {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Classic,
        Self::Editor,
        Self::Results,
        Self::Compact,
    ];
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub preset: Preset,
    pub pinned: bool,
    // Splits in older workspaces are absolute. Only scale user-adjusted axes.
    basis: [u16; 4],
}

impl Preferences {
    fn size(self, split: Split, value: Option<u16>, extent: u16) -> Option<u16> {
        let basis = self.basis[split as usize];
        value.map(|v| {
            if basis == 0 {
                v
            } else {
                ((u32::from(v) * u32::from(extent) + u32::from(basis) / 2) / u32::from(basis))
                    .min(u16::MAX as u32) as u16
            }
        })
    }
}

impl App {
    fn sidebar_visible(&self) -> bool {
        self.focus.in_sidebar()
            || self.sidebar_override.unwrap_or(
                self.layout.pinned
                    || match self.layout.preset {
                        Preset::Classic => true,
                        Preset::Compact => false,
                        _ => self.viewport.width >= 100,
                    },
            )
    }

    fn toggle_sidebar(&mut self) {
        let show = self.maximized && !self.focus.in_sidebar() || !self.sidebar_visible();
        self.maximized = false;
        if !show && self.focus.in_sidebar() {
            self.sidebar_return = Some(self.focus);
            self.focus(Pane::Editor);
        } else if show && let Some(pane) = self.sidebar_return.take() {
            // Restore the browsed query, which may differ from the active tab.
            self.focus = pane;
        }
        self.sidebar_override = None;
        if self.sidebar_visible() != show {
            self.sidebar_override = Some(show);
        }
        self.invalidate_controls();
    }

    // Compute the normal layout even while zoomed, so the layout dialog
    // can show the sizes that will apply on return to the split view.
    pub fn split_panels(&self) -> [Rect; 5] {
        let (w, h) = (self.viewport.width, self.viewport.height);
        let (min_conn, min_objects) = self.side_minimums();
        let compact = u16::from(self.databases.is_some() && h < 23);
        let connections = self
            .layout
            .size(Split::Connections, self.splits.connections, h)
            .unwrap_or(6 - compact)
            .clamp(min_conn, h - min_objects - 4);
        let queries = self
            .layout
            .size(Split::Queries, self.splits.queries, h)
            .unwrap_or((h / 5).clamp(6, 11) - compact)
            .clamp(4, h - min_objects - connections);
        let side = self
            .layout
            .size(Split::Sidebar, self.splits.sidebar, w)
            .unwrap_or(w.saturating_mul(26) / 100)
            .clamp(24, w - 54);
        let top = self
            .layout
            .size(Split::Query, self.splits.query, h)
            .unwrap_or_else(|| {
                let percent = match self.layout.preset {
                    Preset::Editor => 65,
                    Preset::Results => 20,
                    _ => 30,
                };
                (u32::from(h) * percent / 100) as u16
            })
            .clamp(7, h - 9);
        [
            Rect::new(0, 0, side, connections),
            Rect::new(0, connections, side, h - connections - queries),
            Rect::new(0, h - queries, side, queries),
            Rect::new(side, 0, w - side, top),
            Rect::new(side, top, w - side, h - top),
        ]
    }

    fn side_minimums(&self) -> (u16, u16) {
        if self.databases.is_some() {
            (4, 9)
        } else if self.live() {
            (4, 7)
        } else {
            (6, 7)
        }
    }

    pub fn arrange(&mut self, viewport: Rect) {
        self.viewport = viewport;
        if self.maximized {
            self.panels = [Rect::default(); 5];
            self.panels[self.focus.index()] = viewport;
            return;
        }
        // Keep mouse coordinates stable until the drag ends on compact screens.
        let keep_side =
            self.panels[0].width > 0 && matches!(self.drag, Some((Editor | Cell(..), ..)));
        self.panels = self.split_panels();
        if !self.sidebar_visible() && !keep_side {
            self.panels[..3].fill(Rect::default());
            for r in &mut self.panels[3..] {
                r.x = 0;
                r.width = viewport.width;
            }
        }
    }

    pub fn resize_split(&mut self, split: Split, size: u16) {
        let (w, h) = (self.viewport.width, self.viewport.height);
        let panels = self.split_panels();
        let (min_conn, min_objects) = self.side_minimums();
        let (slot, min, max) = match split {
            Split::Sidebar => (&mut self.splits.sidebar, 24, w - 54),
            Split::Query => (&mut self.splits.query, 7, h - 9),
            Split::Connections => (
                &mut self.splits.connections,
                min_conn,
                h - min_objects - panels[2].height,
            ),
            Split::Queries => (
                &mut self.splits.queries,
                4,
                h - min_objects - panels[0].height,
            ),
        };
        let size = size.clamp(min, max);
        if size != split.size(&panels) {
            *slot = Some(size);
            self.layout.basis[split as usize] = if split == Split::Sidebar { w } else { h };
            self.column_offset = 0;
        }
    }

    pub fn layout_action(&mut self, a: Action) {
        match a {
            ToggleSidebar => self.toggle_sidebar(),
            PinSidebar | SetPreset(_) => {
                if let SetPreset(preset) = a {
                    self.layout.preset = preset;
                    self.splits.query = None;
                    self.layout.basis[Split::Query as usize] = 0;
                } else {
                    self.layout.pinned = !self.layout.pinned;
                }
                self.sidebar_override = None;
                self.sidebar_return = None;
                self.invalidate_controls();
            }
            Layout => self.dialog = Some(Dialog::Layout(Split::Sidebar)),
            Resize(split) => self.dialog = Some(Dialog::Layout(split)),
            Adjust(split, delta) => {
                let size = split
                    .size(&self.split_panels())
                    .saturating_add_signed(delta);
                self.resize_split(split, size);
                self.dialog = Some(Dialog::Layout(split));
            }
            Maximize | ResetLayout => {
                self.maximized = a == Maximize && !self.maximized;
                if a == ResetLayout {
                    self.splits = Splits::default();
                    self.layout = Default::default();
                    self.sidebar_override = None;
                    self.sidebar_return = None;
                }
                self.dialog = None;
                self.column_offset = 0;
                self.last_click = None;
                self.drag = None;
                self.hits.clear();
            }
            Dismiss => self.dialog = None,
            _ => {}
        }
    }
}
