use super::*;
use crate::palette::{PAGE, Panel};

impl Modal for kind::Palette {
    type State = Box<Panel>;
    type Screen = (u64, usize);
    const SCREEN: ScreenKey<Self> = |p, _| p.screen();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.searching(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        p.step(d);
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::palette_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.palette(app, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn palette(&mut self, app: &App, panel: &Panel, r: Rect) {
        let w = (r.width - 4).min(92);
        let h = PAGE as u16 + 10;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.dialog_frame(
            b,
            if panel.context && app.focus == Pane::Objects && app.databases.is_some() {
                " Database tools · type to search "
            } else if panel.context {
                " Context menu "
            } else {
                " Command palette "
            },
        );

        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let context = if app.focus == Pane::Objects && app.databases.is_some() {
            "Databases"
        } else {
            ["Connections", "Objects", "Queries", "SQL editor", "Results"][app.focus.index()]
        };
        let line = TargetLine::active(app);
        let (target, color) = (line.text, line.color);
        self.put(
            x,
            y,
            width,
            &clip(
                &format!("{context}    Active tab   {}", display_text(&target)),
                width,
            ),
            ink(color).bold(),
        );
        if let Some(&i) = panel.matches.get(panel.selected)
            && matches!(panel.entries[i].action, QuickQuery(_))
        {
            let label = app
                .sources
                .get(app.target)
                .filter(|s| !s.retired && app.databases.is_none())
                .map_or_else(
                    || "Select a live database in Objects.".into(),
                    |s| {
                        let p = &s.profile;
                        format!("Run on   {} · {} / {}", p.environment, p.name, p.database)
                    },
                );
            self.put(
                x,
                y + 1,
                width,
                &clip(&display_text(&label), width),
                ink(GOLD).bold(),
            );
        } else if matches!(app.focus, Pane::Connections | Pane::Objects)
            && let Some(source) = app.sources.get(app.target)
        {
            let p = &source.profile;
            let name = match (app.focus, &app.databases) {
                (Pane::Objects, Some(dbs)) => dbs.entries.get(app.table).map(|db| db.name.clone()),
                (Pane::Objects, None) => source
                    .object(app.table)
                    .map(|obj| format!("{} / {}", p.database, obj.label())),
                _ => None,
            }
            .unwrap_or_else(|| p.database.clone());
            let line = format!("Selected   {} · {} / {name}", p.environment, p.name);
            self.put(
                x,
                y + 1,
                width,
                &clip(&display_text(&line), width),
                ink(env_color(p.environment)),
            );
        }
        if app.focus == Pane::Queries && app.tab_cursor != app.current {
            self.put(
                x,
                y + 1,
                width,
                &clip(
                    &format!(
                        "Selected   {} · {}",
                        app.tab_label(app.tab_cursor),
                        app.tab_target(app.tab_cursor)
                    ),
                    width,
                ),
                ink(SHORTCUT),
            );
        }
        let field = format!(
            "Search   {}▏",
            input_tail(&panel.query, (width - 26) as usize)
        );
        self.put(x, y + 2, width - 15, &field, ink(FG).bold());
        self.button(
            b.right() - 17,
            y + 2,
            " Ctrl+U Clear ",
            ink(CYAN),
            Action::Clear,
        );

        let hint = if panel.truncated() {
            "More matches available · Refine the search"
        } else if panel.context {
            "Actions for this panel · Type to filter"
        } else {
            "> Commands  @ Objects  # Columns  : Tabs  ! Sources  ~ Saved"
        };
        self.put(x, y + 3, width, hint, ink(DIM));
        let first = panel.selected.saturating_sub(PAGE - 1);
        for (i, &id) in panel.matches.iter().enumerate().skip(first).take(PAGE) {
            let entry = &panel.entries[id];
            let active = i == panel.selected;
            let row = y + 4 + (i - first) as u16;
            let label = format!(
                "{} {:<13} {}",
                if active { "›" } else { " " },
                entry.category.label(),
                entry.label
            );
            self.item(
                b,
                row,
                &clip(&display_text(&label), w - 17),
                if active { selected() } else { ink(FG) },
                PickCommand(id),
            );
            self.put(
                b.right() - 14,
                row,
                11,
                entry.key,
                if active { selected() } else { ink(CYAN) },
            );
        }
        if panel.matches.is_empty() {
            self.put(
                x,
                y + 4,
                width,
                if panel.searching() {
                    "Searching workspace…"
                } else if matches!(panel.query.trim_start_matches('>'), "F5" | "f5" | "run") {
                    if app.tab().query.lost {
                        "Session closed · Open a new tab."
                    } else if !app.tab().editor.has_sql_input() {
                        "No SQL to run · Enter SQL in Query."
                    } else {
                        "Run unavailable · Check the active tab and pending work."
                    }
                } else {
                    "No matching commands"
                },
                ink(DIM),
            );
        }
        let bottom = b.bottom() - 2;
        self.button(x, bottom, " Esc Close ", ink(CYAN), Dismiss);
        self.put(x + 14, bottom, 24, "↑ ↓ Move   PgUp PgDn", ink(DIM));
        if let Some(&id) = panel.matches.get(panel.selected) {
            let entry = &panel.entries[id];
            let (effect, risk) = entry.consequence(app.live());
            let description = if effect.is_empty() {
                format!("{} · {}", entry.category.label(), entry.label)
            } else {
                effect.to_owned()
            };
            self.put(
                x,
                bottom - 2,
                width,
                &clip(&display_text(&description), width),
                ink(if risk { CAUTION } else { DIM }),
            );
            self.put(
                b.right() - 30,
                bottom,
                12,
                &format!("{} of {}", panel.selected + 1, panel.matches.len()),
                ink(DIM),
            );
            self.button(
                b.right() - 17,
                bottom,
                " Enter Choose ",
                selected(),
                PickCommand(id),
            );
        }
    }
}
