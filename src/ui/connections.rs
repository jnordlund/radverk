use super::*;

impl Canvas<'_, '_> {
    pub(super) fn connections(&mut self, app: &App, a: Rect) {
        if app.live() {
            return self.live_connections(app, a);
        }
        for (i, (label, name)) in demo::TARGETS.into_iter().enumerate() {
            let active = app.target == i;
            let line = format!("{} {label:<6} {name}", if active { "●" } else { "○" });
            self.item(
                a,
                a.y + 1 + i as u16,
                &line,
                if active {
                    selected().fg(env_color(label))
                } else {
                    ink(env_color(label))
                },
                Target(i),
            )
        }
    }

    fn live_connections(&mut self, app: &App, a: Rect) {
        use crate::connections::{self, Row};
        let (rows, selected_row) = app.connection_rows();
        let indent_unit = if a.width < 28 { " " } else { "  " };
        let height = (a.height - 2) as usize;
        let start = (selected_row + 1).saturating_sub(height);
        if rows.is_empty() {
            self.button(a.x + 2, a.y + 1, " p Profiles ", ink(CYAN), Profiles);
        }
        if let Some(Row::Source(i)) = rows.get(selected_row) {
            use crate::workspace::SchemaCheck;
            let source = &app.sources[*i];
            let check = source.schema_check();
            let color = match check {
                SchemaCheck::Disconnected => DIM,
                SchemaCheck::Connecting => CAUTION,
                SchemaCheck::Connected => MINT,
                SchemaCheck::Error => DANGER,
            };
            // Leave all list rows available for navigation and the divider draggable.
            let y = a.bottom() - 1;
            self.put(
                a.x + 2,
                y,
                a.width - 10,
                &format!(" {} ", check.label()),
                ink(color),
            );
            self.button(a.right() - 9, y, " i Info ", ink(SHORTCUT), TargetDetails);
            let p = &source.profile;
            let endpoint = p.endpoint();
            let login = if p.entra.is_some() {
                if radverk::entra::signed_in(p) {
                    "Entra · Signed in"
                } else {
                    "Entra · Sign-in needed"
                }
            } else {
                crate::profiles::authentication(p)
            };
            let details = [endpoint.as_str(), &p.database, login];
            let count = height.saturating_sub(rows.len()).min(details.len());
            for (offset, line) in details[..count].iter().enumerate() {
                let row = y - (count - offset) as u16;
                self.put(
                    a.x + 2,
                    row,
                    a.width - 4,
                    &clip(line, a.width - 4),
                    ink(DIM),
                );
            }
        }
        for (index, row) in rows.iter().enumerate().skip(start).take(height) {
            let y = a.y + 1 + (index - start) as u16;
            let active = index == selected_row;
            let i = match *row {
                Row::Source(i) => i,
                Row::Group(path) => {
                    let depth = connections::paths(path).count() - 1;
                    let indent = indent_unit.repeat(depth.min(5));
                    let arrow = if app.connections.collapsed.contains(path) {
                        "▸"
                    } else {
                        "▾"
                    };
                    let label = if depth == 0 {
                        path
                    } else {
                        path.rsplit('/').next().unwrap()
                    };
                    let fg = connections::color(&app.connections.colors, path)
                        .map_or(CYAN, |ProfileColor(r, g, b)| Color::Rgb(r, g, b));
                    let style = if active {
                        selected().fg(fg)
                    } else {
                        ink(fg).bold()
                    };
                    self.item(
                        a,
                        y,
                        &format!("{indent}{arrow} {label}"),
                        style,
                        ToggleGroup(Some(index)),
                    );
                    continue;
                }
            };
            let s = &app.sources[i];
            let p = &s.profile;
            let indent = indent_unit.repeat(connections::paths(&p.group).count().min(5));
            let marker = app.connections.marker(p);
            let color = env_color(p.environment);
            let mark = if active { "›" } else { " " };
            let badge = if marker.is_some() { "◆ " } else { "" };
            // One profile may have several database targets in the tree.
            let name = if app.sources.iter().any(|other| {
                !other.retired && other.profile.id == p.id && other.profile.database != p.database
            }) {
                format!("{} · {}", p.database, p.name)
            } else {
                p.name.clone()
            };
            let star = if app.connections.stars.contains(&p.id) {
                "★ "
            } else {
                ""
            };
            let state = match s.schema_check() {
                crate::workspace::SchemaCheck::Connected => "✓",
                crate::workspace::SchemaCheck::Connecting => "◌",
                crate::workspace::SchemaCheck::Disconnected => "○",
                crate::workspace::SchemaCheck::Error => "!",
            };
            let style = if active {
                selected().fg(color)
            } else {
                ink(color)
            };
            self.item(
                a,
                y,
                &format!("{indent}{mark} {badge}{:<5} {star}{name}", p.environment),
                style,
                SelectTarget(i),
            );
            self.put(a.right() - 3, y, 1, state, style.bold());
            if app.tab().target == i {
                self.put(a.right() - 2, y, 1, "●", style.bold());
            }
            self.profile_marker(a.x + 4 + indent.len() as u16, y, marker);
        }
    }
}
