use super::*;

impl Canvas<'_, '_> {
    pub(super) fn connections(&mut self, app: &App, a: Rect) {
        if app.live() {
            return self.live_connections(app, a);
        }
        for (i, label) in demo::ENV.iter().enumerate() {
            let active = app.target == i;
            let name = ["localhost", "dev-sql", "stage-sql", "prod-sql"][i];
            let line = format!("{} {label:<6} {name}", if active { "●" } else { "○" });
            self.item(
                a,
                a.y + 1 + i as u16,
                &line,
                if active {
                    selected().fg(ENV_COLORS[i])
                } else {
                    ink(ENV_COLORS[i])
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
        // The narrow query header can clip the server after the database.
        if app.viewport.width < 100
            && rows.len() < height
            && let Some(Row::Source(i)) = rows.get(selected_row)
        {
            let endpoint = app.sources[*i].profile.endpoint();
            self.put(
                a.x + 2,
                a.bottom() - 2,
                a.width - 4,
                &clip(&endpoint, a.width - 4),
                ink(DIM),
            );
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
            let color = env_color(&p.environment);
            let mark = if s.job.is_some() {
                "◌"
            } else if app.target == i {
                "●"
            } else {
                "○"
            };
            let badge = if marker.is_some() { "◆ " } else { "" };
            let mut line = format!(
                "{indent}{mark} {badge}{:<5} {} / {}",
                p.environment, p.name, p.database
            );
            if line.width() > (a.width - 4) as usize
                && app
                    .sources
                    .iter()
                    .any(|other| other.profile.id == p.id && other.profile.database != p.database)
            {
                line = format!(
                    "{indent}{mark} {badge}{} {} · {}",
                    p.environment, p.database, p.name
                );
            }
            self.item(
                a,
                y,
                &line,
                if active {
                    selected().fg(color)
                } else {
                    ink(color)
                },
                Target(i),
            );
            self.profile_marker(a.x + 4 + indent.len() as u16, y, marker);
        }
    }
}
