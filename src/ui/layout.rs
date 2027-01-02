use super::*;
use crate::layout::{Preset, Split};

impl Modal for kind::Layout {
    type State = crate::layout::Split;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(App::layout_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.layout_dialog(app, *p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn split_handles(&mut self, app: &App) {
        let [connections, _, queries, query, _] = app.panels;
        if !connections.is_empty() {
            self.hits.push((
                Rect::new(connections.right() - 1, 0, 2, app.viewport.height),
                Resize(Split::Sidebar),
            ));
            self.hits.push((
                Rect::new(1, connections.bottom() - 1, connections.width - 2, 1),
                Resize(Split::Connections),
            ));
            self.hits.push((
                Rect::new(6, queries.y, queries.width - 7, 1),
                Resize(Split::Queries),
            ));
        }
        // Panel buttons are painted after these handles and take precedence.
        self.hits.push((
            Rect::new(query.x + 1, query.bottom() - 1, query.width - 2, 1),
            Resize(Split::Query),
        ));
    }

    pub(super) fn layout_bar(&mut self, app: &App, r: Rect) {
        let label = match (app.maximized, app.editing) {
            (true, true) => " Restore ",
            (true, false) => " z Restore ",
            (false, true) => " Maximize ",
            (false, false) => " z Maximize ",
        };
        self.button(r.x + 2, r.y, label, ink(CYAN), Maximize);
        self.button(
            r.x + 15,
            r.y,
            match app.assigned_keys()[0] {
                "F1" => " F1 Layout ",
                "Ctrl+O" => "Ctrl+O Layout",
                "Ctrl+E" => "Ctrl+E Layout",
                _ => "Ctrl+B Layout",
            },
            ink(CYAN),
            Layout,
        );
        let menu = !app.maximized && (app.focus != Pane::Editor || app.syntax.current().is_none());
        if menu {
            self.button(
                r.right() - 11,
                r.y,
                if app.editing { " Menu " } else { " M Menu " },
                ink(SHORTCUT),
                ContextMenu,
            );
        }
        if Self::name_in_layout_bar(app) {
            self.query_name(app, r.x + 28, r.y, r.width - 55);
        }
        if menu && !app.editing && !Self::name_in_layout_bar(app) {
            self.button(
                r.x + 28,
                r.y,
                if app.panels[0].is_empty() {
                    " 0 Show sidebar "
                } else {
                    " 0 Hide sidebar "
                },
                ink(CYAN),
                ToggleSidebar,
            );
        }
        if menu && r.width >= 100 && !Self::name_in_layout_bar(app) {
            self.button(
                r.right() - 29,
                r.y,
                &format!(" {} Agents ", app.assigned_keys()[3]),
                ink(SHORTCUT),
                Agents,
            );
        }
        if menu {
            let reserved = if r.width >= 100 && !Self::name_in_layout_bar(app) {
                29
            } else {
                11
            };
            let compact = Self::name_in_layout_bar(app);
            self.job_counters(
                app,
                r.right() - reserved - if compact { 15 } else { 24 },
                r.y,
                compact,
            );
        }
        if app.maximized {
            for pane in Pane::ALL {
                if app.focus == Pane::Editor && pane == Pane::Results {
                    continue;
                }
                let i = pane.index();
                self.button(
                    r.x + 27 + 3 * i as u16,
                    r.y,
                    &format!(" {} ", i + 1),
                    if pane == app.focus {
                        selected()
                    } else {
                        ink(CYAN)
                    },
                    Focus(pane),
                );
            }
            if app.focus != Pane::Editor {
                self.query_header(app, Rect::new(r.x + 29, r.y, r.width - 29, 1));
            } else {
                self.button(
                    r.x + 39,
                    r.y,
                    " 5 Results ",
                    ink(CYAN),
                    Focus(Pane::Results),
                );
                self.put(
                    r.x + 51,
                    r.y,
                    r.width - 68,
                    app.tab().status.label(),
                    ink(DIM),
                );
                self.job_counters(app, r.right() - 16, r.y, true);
            }
        }
    }

    pub(super) fn layout_dialog(&mut self, app: &App, active: Split, r: Rect) {
        let b = Rect::new((r.width - 68) / 2, (r.height - 20) / 2, 68, 20);
        self.dialog_frame(b, " Panel layout ");

        let x = b.x + 3;
        let y = b.y + 6;
        let mut left = x;
        for (i, preset) in Preset::ALL.into_iter().enumerate() {
            let label = format!(" {} {preset:?} ", i + 1);
            let active = preset == app.layout.preset;
            self.button(
                left,
                b.y + 1,
                &label,
                if active { selected() } else { ink(CYAN) },
                SetPreset(preset),
            );
            left += label.width() as u16 + 1;
        }
        self.button(
            x,
            b.y + 3,
            if app.layout.pinned {
                " p [x] Pin sidebar "
            } else {
                " p [ ] Pin sidebar "
            },
            ink(CYAN),
            PinSidebar,
        );
        self.put(
            x + 21,
            b.y + 3,
            41,
            "0  Toggle in navigation mode",
            ink(DIM),
        );
        self.put(
            x,
            y,
            62,
            "↑ ↓ Select    ← → Resize    Drag panel borders",
            ink(DIM),
        );
        let panels = app.split_panels();
        for (i, split) in Split::ALL.into_iter().enumerate() {
            let (title, unit) = match split {
                Split::Sidebar => ("Sidebar width", "columns"),
                Split::Query => ("Query height", "rows"),
                Split::Connections => ("Connections height", "rows"),
                Split::Queries => ("Queries height", "rows"),
            };
            let row = y + 2 + i as u16;
            let style = if active == split { selected() } else { ink(FG) };
            self.item(
                b,
                row,
                &format!(" {title:<26} {:>5} {unit}", split.size(&panels)),
                style,
                Resize(split),
            );
            self.button(x + 48, row, " − ", style.fg(CYAN), Adjust(split, -1));
            self.button(x + 55, row, " + ", style.fg(CYAN), Adjust(split, 1));
        }
        self.put(
            x,
            y + 7,
            62,
            &format!(
                "Objects   {} rows       Results   {} rows",
                panels[1].height, panels[4].height
            ),
            ink(DIM),
        );
        let hint = if app.workspace.is_some() {
            "Saved for this workspace on normal exit."
        } else {
            "Layout changes apply to this session only."
        };
        self.put(
            x,
            y + 8,
            62,
            &format!("Preset · {:?}", app.layout.preset),
            ink(MINT),
        );
        self.put(x, y + 9, 62, hint, ink(DIM));
        self.button(x, y + 11, " Esc Close ", ink(CYAN), Dismiss);
        self.button(x + 17, y + 11, " r Reset layout ", ink(CYAN), ResetLayout);
        self.button(
            x + 40,
            y + 11,
            if app.maximized {
                " z Restore split "
            } else {
                " z Maximize "
            },
            selected(),
            Maximize,
        );
    }
}
