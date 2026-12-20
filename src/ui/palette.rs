use super::*;
use crate::palette::{PAGE, Panel};

impl Modal for kind::Palette {
    type State = crate::palette::Panel;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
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
        let h = PAGE as u16 + 9;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Command palette "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let t = app.tab();
        let context = if app.focus == Pane::Objects && app.databases.is_some() {
            "Databases"
        } else {
            ["Connections", "Objects", "Queries", "SQL editor", "Results"][app.focus.index()]
        };
        let (target, color) = match app.sources.get(t.target) {
            Some(s) => {
                let p = &s.profile;
                let db = t.query.database.as_ref().unwrap_or(&p.database);
                (
                    format!("{} · {} / {db}", p.environment, p.name),
                    env_color(p.environment),
                )
            }
            None => (format!("{} · Simulated", app.environment(t.target)), MINT),
        };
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
                &label,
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
            self.put(x, y + 4, width, "No matching commands", ink(DIM));
        }
        let bottom = b.bottom() - 2;
        self.button(x, bottom, " Esc Close ", ink(CYAN), Dismiss);
        self.put(x + 14, bottom, 24, "↑ ↓ Move   PgUp PgDn", ink(DIM));
        if let Some(&id) = panel.matches.get(panel.selected) {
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
