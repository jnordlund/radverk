mod activity;
mod columns;
mod compare;
mod containers;
mod csv_create;
mod designer;
mod drop_database;
mod editor_tools;
mod help;
mod history;
mod insert;
mod layout;
mod library;
mod live;
mod object_search;
mod palette;
mod plan;
mod profiler;
mod profiles;
mod project;
mod schema_compare;
mod store;
use crate::{
    app::{
        Action::{self, *},
        App, Dialog,
    },
    demo,
    grid::{Grid, Value},
    workspace::Node,
};
use radverk::{
    db::{execution::Mode, metadata::Section},
    elapsed::{elapsed, query_time},
    storage::ProfileColor,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Clear, Paragraph, Wrap},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::{
    browse::Command::*, provision::Command::*, relations::Command::*, rows::Command::*,
    syntax::Command::*,
};

const BG: Color = Color::Rgb(16, 20, 29);
const FG: Color = Color::Rgb(229, 234, 244);
const EDGE: Color = Color::Rgb(111, 131, 157);
const DIM: Color = Color::Rgb(151, 168, 191);
const LINE: Color = Color::Rgb(72, 86, 106);
const MINT: Color = Color::Rgb(105, 239, 170);
const CYAN: Color = Color::Rgb(98, 229, 239);
const GOLD: Color = Color::Rgb(243, 216, 113);
const RED: Color = Color::Rgb(255, 123, 128);
const ROW: Color = Color::Rgb(35, 56, 75);
const RANGE: Color = Color::Rgb(37, 76, 88);
const ENV_COLORS: [Color; 4] = [MINT, CYAN, GOLD, RED];

fn env_color(env: &str) -> Color {
    ENV_COLORS[demo::ENV.iter().position(|e| *e == env).unwrap_or(3)]
}
fn ink(c: Color) -> Style {
    Style::new().fg(c).bg(BG)
}
fn selected() -> Style {
    ink(MINT).bg(Color::Rgb(22, 65, 65)).bold()
}
fn display_text(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect()
}
fn input_tail(value: &str, width: usize) -> String {
    let mut used = 0;
    for (i, g) in value.grapheme_indices(true).rev() {
        used += g.width();
        if used > width {
            return format!("…{}", &value[i + g.len()..]);
        }
    }
    value.to_owned()
}
fn clip(s: &str, n: u16) -> String {
    if s.width() <= n as usize {
        return s.into();
    }
    if n == 0 {
        return String::new();
    }
    let mut width = 0;
    let mut out = String::new();
    for g in s.graphemes(true) {
        width += g.width();
        if width >= n as usize {
            break;
        }
        out.push_str(g)
    }
    out.push('…');
    out
}

fn filter_label(f: &radverk::db::browse::Filter) -> String {
    let mut label = format!("{} {}", f.column, f.op.label());
    if f.op.needs_value() {
        label.push(' ');
        label.push_str(if f.value.is_empty() { "''" } else { &f.value });
    }
    label
}

struct Canvas<'a, 'b> {
    f: &'a mut Frame<'b>,
    hits: HitTargets,
}

// Buttons, list items and custom hit areas all accept feature commands.
// Store a single action type for hit testing, dragging and double clicks.
struct HitTargets(Vec<(Rect, Action)>);

impl HitTargets {
    fn push(&mut self, (area, action): (Rect, impl Into<Action>)) {
        self.0.push((area, action.into()));
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

impl Canvas<'_, '_> {
    fn put(&mut self, x: u16, y: u16, w: u16, text: &str, style: Style) {
        if w > 0 {
            self.f
                .buffer_mut()
                .set_stringn(x, y, text, w as usize, style);
        }
    }
    fn button(&mut self, x: u16, y: u16, label: &str, style: Style, a: impl Into<Action>) {
        let w = label.width() as u16;
        self.put(x, y, w, label, style);
        self.hits.push((Rect::new(x, y, w, 1), a))
    }
    fn panel(&mut self, r: Rect, n: usize, focus: usize, title: &str) {
        let color = if n == focus { MINT } else { EDGE };
        self.f
            .render_widget(Block::bordered().style(ink(FG)).border_style(ink(color)), r);
        self.hits.push((r, Focus(n)));
        self.put(
            r.x + 2,
            r.y,
            r.width - 4,
            &format!(" [{}] {} ", n + 1, title),
            ink(if n == focus { MINT } else { FG }).bold(),
        )
    }
    fn item(&mut self, r: Rect, y: u16, s: &str, style: Style, a: impl Into<Action>) {
        let line = Rect::new(r.x + 1, y, r.width - 2, 1);
        self.f.buffer_mut().set_style(line, style);
        self.put(r.x + 2, y, r.width - 4, &clip(s, r.width - 4), style);
        self.hits.push((line, a));
    }
    // Only the diamond uses the custom color. The environment retains its
    // warning color, and the selected row keeps its background.
    fn profile_marker(&mut self, x: u16, y: u16, color: Option<ProfileColor>) {
        if let Some(ProfileColor(r, g, b)) = color {
            self.f.buffer_mut()[(x, y)].set_fg(Color::Rgb(r, g, b));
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
    fn live_objects(&mut self, app: &App, b: Rect) {
        let source = &app.sources[app.target];
        let height = (b.height - 2) as usize;
        self.button(
            b.right() - 8,
            b.y,
            if app.databases.is_some() {
                " Back "
            } else {
                " d DBs "
            },
            ink(CYAN),
            ListDatabases,
        );
        if let Some(dbs) = &app.databases
            && !dbs.entries.is_empty()
        {
            let enabled = dbs
                .entries
                .get(app.table)
                .is_some_and(|db| db.change_key.is_some() && db.accessible);
            self.button(
                b.x + 2,
                b.bottom() - 1,
                "F2 Rename",
                ink(if enabled { CYAN } else { DIM }),
                RenameDatabase(app.table),
            );
            self.button(
                b.right() - 12,
                b.bottom() - 1,
                "Del Delete",
                ink(if enabled { RED } else { DIM }),
                DeleteDatabase(app.table),
            );
            self.button(
                b.x + 2,
                b.bottom() - 2,
                "b Backup",
                ink(if enabled { CYAN } else { DIM }),
                BackupDatabase(app.table),
            );
            self.button(
                b.right() - 11,
                b.bottom() - 2,
                "o Restore",
                ink(CYAN),
                RestoreDatabase,
            );
            self.button(
                b.x + 2,
                b.bottom() - 3,
                "s DACPAC",
                ink(CYAN),
                ExtractDacpac(app.table),
            );
            self.button(
                b.right() - 11,
                b.bottom() - 3,
                "m Compare",
                ink(CYAN),
                CompareSchema(app.table),
            );
            self.button(
                b.x + 2,
                b.bottom() - 4,
                "p Profiler",
                ink(GOLD),
                LiveProfiler,
            );
            self.button(
                b.right() - 11,
                b.bottom() - 4,
                "a Publish",
                ink(GOLD),
                PublishDacpac,
            );
            self.button(
                b.x + 2,
                b.bottom() - 5,
                "u Query Store",
                ink(CYAN),
                QueryStore,
            );
            self.button(
                b.right() - 8,
                b.bottom() - 5,
                "l Diff",
                ink(CYAN),
                CompareDatabases,
            );
            let height = height - 4;
            let start = (app.table + 1).saturating_sub(height);
            for (i, db) in dbs.entries.iter().enumerate().skip(start).take(height) {
                let mark = if !db.accessible {
                    "×"
                } else if db.name == source.profile.database {
                    "●"
                } else {
                    "○"
                };
                let label = format!("{mark} {}", db.name);
                let style = if i == app.table {
                    selected()
                } else if db.accessible {
                    ink(FG)
                } else {
                    ink(DIM)
                };
                let y = b.y + 1 + (i - start) as u16;
                let row = Rect {
                    width: b.width - u16::from(db.accessible),
                    ..b
                };
                self.item(row, y, &label, style, Table(i));
                if db.accessible {
                    self.button(b.right() - 3, y, " ↑", style.fg(CYAN), ExportBacpac(i));
                }
            }
            return;
        }
        if app.databases.is_none() {
            self.button(
                b.x + 2,
                b.bottom() - 1,
                " F3 Favorites ",
                ink(CYAN),
                LibraryCommand(crate::library::Command::Section(
                    crate::library::Section::Favorites,
                )),
            );
        }
        if source.nodes.is_empty() || app.databases.is_some() {
            self.f.render_widget(
                Paragraph::new(app.databases.as_ref().map_or(source.status, |d| d.status))
                    .wrap(Wrap { trim: true })
                    .style(ink(DIM)),
                Rect::new(b.x + 2, b.y + 1, b.width - 4, b.height - 2),
            );
            return;
        }
        let expanded = app.expanded.unwrap_or(usize::MAX);
        let page = app.column_page(expanded);
        let extra = source.object(expanded).map_or(0, |obj| {
            let branches = usize::from(Section::Indexes.supports(obj.kind));
            branches + obj.columns.len().clamp(1, page + 1)
        });
        let cursor = app.table + if app.table > expanded { extra } else { 0 };
        let start = if app.table == expanded {
            cursor.min((source.nodes.len() + extra).saturating_sub(height))
        } else {
            (cursor + 1).saturating_sub(height)
        };
        for line in start..(start + height).min(source.nodes.len() + extra) {
            let offset = line.saturating_sub(expanded);
            let i = line - offset.min(extra);
            let y = b.y + 1 + (line - start) as u16;
            let index = match source.nodes[i] {
                Node::Schema(first) => {
                    let arrow = if source.schema == Some(first) {
                        "▾"
                    } else {
                        "▸"
                    };
                    let label = format!("{arrow} {}", source.catalog.objects[first].schema);
                    self.item(
                        b,
                        y,
                        &label,
                        if i == app.table {
                            selected()
                        } else {
                            ink(CYAN).bold()
                        },
                        Table(i),
                    );
                    continue;
                }
                Node::Object(index) => index,
            };
            let obj = &source.catalog.objects[index];
            if offset > 0 && offset <= extra {
                let branches = Section::Indexes.supports(obj.kind);
                if branches && offset == 1 {
                    self.button(
                        b.x + 2,
                        y,
                        "i Indexes",
                        ink(CYAN),
                        Inspect(Section::Indexes, i),
                    );
                    self.button(
                        b.x + 12,
                        y,
                        "t Triggers",
                        ink(CYAN),
                        Inspect(Section::Triggers, i),
                    );
                    continue;
                }
                let j = app.column_offset + offset - 1 - usize::from(branches);
                if offset == height - 1 && obj.columns.len() > page + 1 {
                    let text = if j < obj.columns.len() {
                        "  More columns ↓"
                    } else {
                        "  First columns ↑"
                    };
                    self.item(b, y, text, ink(CYAN), MoreColumns);
                    continue;
                }
                let found = source.found_column == Some((index, j));
                let label = match obj.columns.get(j) {
                    Some((name, ty)) if found => format!("  › {name}  {ty}"),
                    Some((name, ty)) => format!("    {name}  {ty}"),
                    None if obj.columns.is_empty() => "    No visible fields".into(),
                    None => continue,
                };
                self.put(
                    b.x + 2,
                    y,
                    b.width - 4,
                    &clip(&label, b.width - 4),
                    if found { ink(MINT).bold() } else { ink(DIM) },
                );
            } else {
                use radverk::db::Kind;
                let arrow = if app.expanded == Some(i) {
                    "▾"
                } else {
                    "▸"
                };
                let kind = match obj.kind {
                    Kind::Table => "",
                    Kind::View => "V ",
                    Kind::Procedure => "P ",
                    Kind::Function => "F ",
                };
                let label = format!(" {arrow} {kind}{}", obj.label());
                self.item(
                    b,
                    y,
                    &label,
                    if i == app.table { selected() } else { ink(FG) },
                    Table(i),
                )
            }
        }
    }
    fn connections(&mut self, app: &App, a: Rect) {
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
    fn objects(&mut self, app: &App, b: Rect) {
        if app.live() {
            return self.live_objects(app, b);
        }
        let mut y = b.y + 1;
        let space = (b.height - 2) as usize - demo::TABLES.len();
        for (i, t) in demo::TABLES.iter().enumerate() {
            let open = app.expanded == Some(i);
            self.item(
                b,
                y,
                &format!("{} dbo.{t}", if open { "▾" } else { "▸" }),
                if app.table == i { selected() } else { ink(FG) },
                Table(i),
            );
            y += 1;
            if open {
                let cols = demo::schema(i);
                for (j, col) in cols.iter().take(space).enumerate() {
                    if j + 1 == space && cols.len() > space {
                        self.put(
                            b.x + 4,
                            y,
                            b.width - 6,
                            &format!("+ {} columns", cols.len() - j),
                            ink(DIM),
                        )
                    } else {
                        let ty = if j == 0 { "int PK" } else { &col.kind };
                        let x = b.right() - 2 - ty.len() as u16;
                        self.put(b.x + 4, y, x - b.x - 5, &col.name, ink(FG));
                        self.put(x, y, ty.len() as u16, ty, ink(DIM));
                    }
                    y += 1;
                }
            }
        }
    }
    fn queries(&mut self, app: &App, c: Rect) {
        if app.tabs.len() > (c.height - 2) as usize {
            self.button(c.right() - 14, c.y, " ↑ ", ink(CYAN), ScrollTabs(-1));
            self.button(c.right() - 11, c.y, " ↓ ", ink(CYAN), ScrollTabs(1));
        }
        self.button(c.right() - 8, c.y, " + ", ink(MINT).bold(), New);
        self.button(c.right() - 5, c.y, " × ", ink(DIM), Close);
        let height = (c.height - 2) as usize;
        let start = (app.tab_cursor + 1).saturating_sub(height);
        for (j, tab) in app.tabs.iter().enumerate().skip(start).take(height) {
            let label = format!(
                "{} {}{}{}",
                if tab.job.is_some()
                    || tab.query.run.is_some()
                    || tab.read.is_some()
                    || tab.cell.pending.is_some()
                    || tab.saving.is_some()
                {
                    "◌"
                } else if tab.query.transaction {
                    "TX"
                } else if app.current == j {
                    "●"
                } else {
                    " "
                },
                tab.name,
                if tab.editor.dirty() { " *" } else { "" },
                if app
                    .sources
                    .get(tab.target)
                    .map_or(tab.target == 3, |s| s.profile.environment == "PROD")
                {
                    " PROD"
                } else {
                    ""
                }
            );
            let style = if app.focus == 2 && j == app.tab_cursor {
                selected()
            } else if j == app.current {
                ink(MINT).bold()
            } else {
                ink(FG)
            };
            self.item(c, c.y + 1 + (j - start) as u16, &label, style, Switch(j))
        }
    }
    // A selection frees the Run current slot below the editor. Use it for the
    // inactive toggle on narrow panels so the database stays visible above.
    fn sqlcmd_below(app: &App, r: Rect) -> bool {
        app.live()
            && !app.tab().sqlcmd
            && app.tab().editor.has_selection()
            && r.width < 65
            && r.height > 1
    }
    fn query_header(&mut self, app: &App, r: Rect) -> Action {
        let (target, color, marker) = if let Some(source) = app.sources.get(app.tab().target) {
            let p = &source.profile;
            let marker = app.connections.marker(p);
            (
                format!(
                    " {}{} / {} · {} ",
                    if marker.is_some() { "◆ " } else { "" },
                    p.environment,
                    app.tab().query.database.as_ref().unwrap_or(&p.database),
                    p.name
                ),
                env_color(&p.environment),
                marker,
            )
        } else {
            (
                format!(" {} / Demo ", demo::ENV[app.tab().target]),
                ENV_COLORS[app.tab().target],
                None,
            )
        };
        let t = app.tab();
        let (button, action) = if t.job.is_some() || t.query.run.is_some() {
            (" Cancel F6 ", Cancel)
        } else if t.editor.has_selection() && t.sqlcmd && r.width < 65 {
            (" Sel F5 ", Run)
        } else if t.editor.has_selection() {
            (" Run selection F5 ", Run)
        } else {
            (" Run F5 ", Run)
        };
        let end = r.right() - button.len() as u16 - 2;
        self.button(
            end,
            r.y,
            button,
            ink(if action == Cancel { RED } else { MINT }).bold(),
            action,
        );
        let mut name_x = r.x + 14;
        // The compact footer also hosts panel shortcuts. Keep room for the target.
        if app.live() && (r.height > 1 || t.sqlcmd) && !Self::sqlcmd_below(app, r) {
            let (label, color) = if t.sqlcmd {
                (" SQLCMD ON ", GOLD)
            } else {
                (" SQLCMD ", DIM)
            };
            self.button(name_x, r.y, label, ink(color).bold(), ToggleSqlcmd);
            name_x += label.len() as u16;
        }
        let target = clip(&target, end - name_x - 1);
        let x = end - target.width() as u16 - 1;
        self.put(x, r.y, target.width() as u16, &target, ink(color).bold());
        self.profile_marker(x + 1, r.y, marker);
        if x > name_x + 5 {
            let name = format!(" {}{} ", t.name, if t.editor.dirty() { " *" } else { "" });
            self.put(
                name_x,
                r.y,
                x - name_x - 1,
                &clip(&name, x - name_x - 1),
                ink(DIM),
            );
        }
        action
    }
    fn editor(&mut self, app: &mut App) {
        let r = app.panels[3];
        let edit = app.editing;
        let live = app.live();
        let action = self.query_header(app, r);
        let t = app.active();
        let area = Rect::new(r.x + 7, r.y + 1, r.width - 9, r.height - 2);
        t.editor.draw(self.f, area, edit, ink(FG), MINT);
        self.hits.push((area, Editor));
        let t = app.tab();
        for (i, error) in app.syntax.errors.iter().enumerate().rev() {
            if let Some(row) = t.editor.mark_syntax(self.f, area, error, RED) {
                self.button(area.x - 1, row, "!", ink(RED).bold(), SyntaxJump(i));
            }
        }
        let tools = r.x
            + if edit && self.f.area().width < 110 {
                23
            } else {
                2
            };
        let y = r.bottom() - 1;
        if !t.sqlcmd {
            self.button(tools, y, " F7 Format ", ink(CYAN), FormatSql);
        }
        let sqlcmd_below = Self::sqlcmd_below(app, r);
        if sqlcmd_below {
            self.button(tools + 11, y, " SQLCMD ", ink(DIM).bold(), ToggleSqlcmd);
        } else if !t.sqlcmd && !t.editor.has_selection() && action != Cancel {
            let label = if r.right() - tools >= 39 {
                " F8 Run current "
            } else {
                " F8 Run 1 "
            };
            self.button(tools + 11, y, label, ink(CYAN), RunStatement);
        }
        if live && action != Cancel {
            let end = r.right() - if edit { 10 } else { 1 };
            let left = tools
                + if t.sqlcmd {
                    0
                } else if sqlcmd_below {
                    19
                } else if t.editor.has_selection() {
                    11
                } else if r.right() - tools >= 39 {
                    27
                } else {
                    21
                };
            let (plan, profile) = if end.saturating_sub(left) >= 22 {
                (" F9 Plan ", " F10 Profile ")
            } else {
                (" F9 ", " F10 ")
            };
            if end.saturating_sub(left) >= (plan.len() + profile.len()) as u16 {
                self.button(left, y, plan, ink(CYAN), Estimate);
                self.button(
                    left + plan.len() as u16,
                    y,
                    profile,
                    ink(GOLD),
                    ProfileQuery,
                );
                let x = left + (plan.len() + profile.len()) as u16;
                let space = end.saturating_sub(x);
                if space >= 5 {
                    self.button(
                        x,
                        y,
                        if space >= 15 {
                            " F11 Run large "
                        } else {
                            " F11 "
                        },
                        ink(GOLD),
                        RunLarge,
                    );
                }
            }
        }
        if edit {
            if self.f.area().width < 110 {
                self.button(r.x + 2, r.bottom() - 1, " Undo ", ink(CYAN), Undo);
                self.button(r.x + 9, r.bottom() - 1, " Redo ", ink(CYAN), Redo);
                self.button(r.x + 16, r.bottom() - 1, " Copy ", ink(CYAN), Copy);
            }
            self.put(
                r.right() - 10,
                r.bottom() - 1,
                8,
                " INSERT ",
                ink(MINT).bold(),
            )
        }
    }
    fn preview_bar(&mut self, t: &crate::app::Tab, area: Rect) {
        let page = &t.cell.page;
        let x = area.x + 1;
        let y = area.y;
        let active = t.status == "Table preview";
        if page.pageable() {
            self.button(
                x,
                y,
                "[ Prev",
                ink(if active && page.offset > 0 { CYAN } else { DIM }),
                Page(false),
            );
            self.put(
                x + 7,
                y,
                12,
                &format!("Page {}", page.number()),
                ink(FG).bold(),
            );
            self.button(
                x + 19,
                y,
                "Next ]",
                ink(if active && !t.cell.end { CYAN } else { DIM }),
                Page(true),
            );
        } else {
            self.put(
                x,
                y,
                25,
                if active {
                    "Top 100 · no unique key"
                } else {
                    t.status
                },
                ink(DIM),
            );
        }
        let compact = area.width < 66;
        let row_actions = area.right() - if compact { 11 } else { 21 };
        let width = row_actions - x - 28;
        if t.origin.is_some() {
            self.button(
                row_actions,
                y,
                "l Related",
                ink(if t.grid.visible.is_empty() { DIM } else { CYAN }),
                Relations,
            );
        } else {
            let table = t.write_table().ok();
            let insert = table.is_some_and(|t| t.can_insert());
            let delete = table.is_some_and(|t| t.can_delete())
                && !t.grid.visible.is_empty()
                && t.grid.anchor.is_none();
            self.button(
                row_actions,
                y,
                if compact { "i +" } else { "i Insert" },
                ink(if insert { CYAN } else { DIM }),
                InsertRow,
            );
            self.button(
                row_actions + if compact { 5 } else { 10 },
                y,
                if compact { "Del −" } else { "Del Delete" },
                ink(if delete { RED } else { DIM }),
                DeleteRow,
            );
        }
        let sorts = page.sorts.len();
        let filters = page.filters.len();
        let order = match page.sorts.as_slice() {
            [] if width < 18 => "o".into(),
            [] => "o Sort".into(),
            _ if width < 23 => format!("o:{sorts}"),
            [s] => {
                let arrow = if s.descending { "↓" } else { "↑" };
                let full = format!("o Sort {arrow} {}", s.column);
                if full.width() + 17 <= width as usize {
                    full
                } else {
                    format!("o Sort {arrow}")
                }
            }
            _ => format!("o Sort · {sorts}"),
        };
        let space = width.saturating_sub(order.width() as u16 + 2);
        let label = match page.filters.as_slice() {
            [] if space < 8 => "f".into(),
            [] if space < 15 => "f Server".into(),
            [] => "f Server filter".into(),
            _ if space < 11 => format!("f:{filters}"),
            [f] => {
                let condition = filter_label(f);
                if condition.width() + 11 <= space as usize {
                    format!("f Server · {condition}")
                } else {
                    format!("f {condition}")
                }
            }
            _ => format!("f {filters} filters"),
        };
        self.button(
            x + 27,
            y,
            &clip(&label, space),
            ink(if filters > 0 { GOLD } else { CYAN }).bold(),
            ServerFilter,
        );
        self.button(
            x + 27 + space + 2,
            y,
            &order,
            ink(if sorts > 0 { GOLD } else { CYAN }).bold(),
            ServerSort,
        );
    }
    fn relations(&mut self, app: &App, panel: &crate::relations::Panel, r: Rect) {
        let t = app.tab();
        let p = &app.sources[t.target].profile;
        let w = (r.width - 6).min(106);
        let count = panel.len();
        let n = count.min(6);
        let h = n as u16 + 10;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(" Related rows · Read only "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let target = format!(
            "{} · {} / {} · {} · Row {}",
            p.environment,
            p.name,
            p.database,
            t.name,
            t.grid.row + 1
        );
        self.put(
            x,
            y,
            w - 6,
            &clip(&target, w - 6),
            ink(env_color(&p.environment)).bold(),
        );
        self.put(
            x,
            y + 2,
            w - 6,
            "Direction   Table  ·  Current column → Related column",
            ink(DIM),
        );
        let first = panel.selected.saturating_sub(n - 1);
        for (line, i) in (first..first + n).enumerate() {
            self.item(
                b,
                y + 3 + line as u16,
                &format!(" {}", panel.label(i)),
                if panel.selected == i {
                    selected()
                } else {
                    ink(CYAN)
                },
                FollowRelation(i),
            );
        }
        let bottom = b.bottom();
        if panel.error.is_empty() {
            let hint = format!(
                "{} / {count}   ↑ ↓ Select · Click or press Enter to open in a new tab.",
                panel.selected + 1
            );
            self.put(x, bottom - 5, w - 6, &clip(&hint, w - 6), ink(DIM));
        } else {
            self.put(x, bottom - 5, w - 6, &clip(panel.error, w - 6), ink(RED));
        }
        self.button(x, bottom - 3, " Esc  Cancel ", ink(CYAN), Dismiss);
        self.button(x + 18, bottom - 3, " ↑ ", ink(CYAN), SelectRelation(-1));
        self.button(x + 22, bottom - 3, " ↓ ", ink(CYAN), SelectRelation(1));
        self.button(
            b.right() - 22,
            bottom - 3,
            " Enter  Open rows ",
            selected(),
            Confirm,
        );
    }
    fn server_rules(&mut self, app: &App, d: &crate::browse::Draft, r: Rect) {
        use crate::browse::Rule;
        let t = app.tab();
        let page = &t.cell.page;
        let p = &app.sources[t.target].profile;
        let sorting = d.sorting();
        let b = Rect::new((r.width - 74) / 2, (r.height - 21) / 2, 74, 21);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(if sorting {
                    " Server sort · Preview "
                } else {
                    " Server filter · Preview "
                }),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let target = format!(
            "{} · {} / {} · {}",
            p.environment, p.name, p.database, t.name
        );
        self.put(
            x,
            y,
            68,
            &clip(&target, 68),
            ink(env_color(&p.environment)).bold(),
        );
        let column = match &d.rule {
            Rule::Filter(f) => &f.column,
            Rule::Sort(s) => &s.column,
        };
        self.put(
            x,
            y + 2,
            68,
            &clip(&format!("Column   {column}"), 68),
            ink(FG).bold(),
        );
        let mut left = x;
        let mut choice = |label: &str, active, action| {
            let label = format!(" {label} ");
            self.button(
                left,
                y + 4,
                &label,
                if active { selected() } else { ink(CYAN) },
                action,
            );
            left += label.width() as u16 + 1;
        };
        match &d.rule {
            Rule::Filter(f) => {
                for op in radverk::db::browse::Operator::ALL {
                    choice(op.label(), f.op == op, FilterOperator(op));
                }
                if f.op.needs_value() {
                    self.put(
                        x,
                        y + 6,
                        68,
                        &format!("Value    {}▏", input_tail(&f.value, 57)),
                        ink(FG),
                    );
                } else {
                    self.put(x, y + 6, 68, "No value needed", ink(DIM));
                }
                self.put(
                    x,
                    y + 7,
                    68,
                    "Tab changes comparison. Ctrl+U clears the value.",
                    ink(DIM),
                );
            }
            Rule::Sort(s) => {
                choice("Ascending", !s.descending, SortDirection(false));
                choice("Descending", s.descending, SortDirection(true));
                self.put(
                    x,
                    y + 6,
                    68,
                    "Tab changes direction. The first column has highest priority.",
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 7,
                    68,
                    if page.pageable() {
                        "The unique key breaks ties."
                    } else {
                        "No unique key. Only the first 100 rows are available."
                    },
                    ink(DIM),
                );
            }
        }
        let count = d.count(page);
        let title = if sorting {
            "Sort priority"
        } else {
            "Filters · AND"
        };
        self.put(x, y + 9, 32, &format!("{title} ({count})"), ink(FG).bold());
        if count > 0 {
            self.button(x + 32, y + 9, " ↑ ", ink(CYAN), StepRule(false));
            self.button(x + 36, y + 9, " ↓ ", ink(CYAN), StepRule(true));
            self.button(x + 48, y + 9, " Ctrl+X  Clear all ", ink(GOLD), ClearRules);
        }
        let first = d.index.unwrap_or(0).saturating_sub(3);
        for i in first..count.min(first + 4) {
            let label = if sorting {
                let s = &page.sorts[i];
                format!("{} {}", s.column, if s.descending { "↓" } else { "↑" })
            } else {
                filter_label(&page.filters[i])
            };
            self.item(
                b,
                y + 10 + (i - first) as u16,
                &format!(" {}. {label}", i + 1),
                if d.index == Some(i) {
                    selected()
                } else {
                    ink(CYAN)
                },
                PickRule(i),
            );
        }
        if count == 0 {
            self.put(x, y + 10, 68, "None applied", ink(DIM));
        }
        if !sorting && count > 0 {
            self.button(
                x,
                y + 14,
                " Ctrl+N  Add filter on grid column ",
                ink(CYAN),
                AddFilter,
            );
        }
        if !d.error.is_empty() {
            self.put(x, y + 16, 68, d.error, ink(RED));
        } else {
            let hint = match d.index {
                Some(i) => format!("Apply updates rule {} and returns to page 1.", i + 1),
                None => format!("Apply adds rule {} and returns to page 1.", count + 1),
            };
            self.put(x, y + 16, 68, &hint, ink(DIM));
        }
        self.button(x, y + 18, " Esc  Cancel ", ink(CYAN), Dismiss);
        if d.index.is_some() {
            self.button(
                x + 17,
                y + 18,
                if sorting {
                    " Ctrl+R  Remove sort "
                } else {
                    " Ctrl+R  Remove filter "
                },
                ink(GOLD),
                RemoveRule,
            );
        }
        self.button(x + 52, y + 18, " Enter  Apply ", selected(), Confirm);
    }
    fn results(&mut self, app: &mut App) {
        let r = app.panels[4];
        let mut area = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
        if app.tab().preview && app.tab().cell.object.is_some() && !app.tab().grid.messages {
            self.preview_bar(app.tab(), area);
            area.y += 1;
            area.height -= 1;
        }
        app.page = (area.height - 2) as usize;
        let live = app.live();
        let source = app.sources.get(app.tab().target).map(|s| {
            let p = &s.profile;
            format!(
                "{} · {}:{} / {}",
                p.environment,
                p.host,
                p.port,
                app.tab().query.database.as_ref().unwrap_or(&p.database)
            )
        });
        let t = &mut app.tabs[app.current];
        let stats = t.query.stats.is_some();
        let editable = t.editable().is_ok();
        let plan = t.has_plan();
        let g = &mut t.grid;
        if (!g.detail || g.visible.is_empty() || g.messages) && !app.inspector.busy() {
            app.inspector = Default::default();
        }
        self.button(
            r.x + 7,
            r.y,
            "Results ",
            ink(if g.messages || stats { DIM } else { CYAN }).bold(),
            Results,
        );
        self.button(
            r.x + 15,
            r.y,
            "│ Messages ",
            ink(if g.messages && !stats { CYAN } else { DIM }),
            Messages,
        );
        let count = if g.filter.is_empty() {
            format!("{}", g.rows.len())
        } else {
            format!("{}/{}", g.visible.len(), g.rows.len())
        };
        let label = if t.preview {
            "Table preview"
        } else {
            "Read-only grid"
        };
        let ms = if t.read.is_some() || t.cell.pending.is_some() {
            t.start.elapsed().as_millis()
        } else {
            t.ms
        };
        let status = if t.status == "Simulated" {
            if r.width > 65 {
                format!("{label} · {count} rows · {}", query_time(ms))
            } else {
                format!("{label} · {count}")
            }
        } else if live && t.query.has_output() {
            let status = if t.status == "Partial" && !g.partial && !g.messages {
                "Other results partial"
            } else {
                t.status
            };
            let partial = if g.partial && status != "Partial" {
                " · Partial"
            } else {
                ""
            };
            let unit = if count == "1" { "row" } else { "rows" };
            format!("{status}{partial} · {count} {unit} · {}", query_time(ms))
        } else if live && ms >= 1000 {
            format!("{} · {count} · {}", t.status, query_time(ms))
        } else {
            format!("{} · {count}", t.status)
        };
        let reserved = if t.query.can_monitor() && t.status != "Cancelling" {
            self.button(
                r.x + 26,
                r.y,
                "│ u Live stats ",
                ink(if stats { MINT } else { CYAN }).bold(),
                LiveStats,
            );
            if let Some(monitor) = &t.query.stats {
                app.page = (area.height - 3) as usize;
                self.live_stats(area, monitor, &mut t.query.stats_top, ms);
                return;
            }
            46
        } else if plan {
            self.button(r.x + 26, r.y, " t Tree ", ink(MINT).bold(), PlanTree);
            39
        } else if t.origin.is_some() {
            self.button(r.x + 27, r.y, " b Back ", ink(CYAN).bold(), BackToSource);
            40
        } else {
            31
        };
        let status = if t.query.can_monitor() && r.width < 66 {
            query_time(ms)
        } else {
            clip(&status, r.width - reserved)
        };
        let sx = r.right() - 4 - status.width() as u16;
        self.put(sx, r.y, r.width - 28, &format!(" {status} "), ink(GOLD));
        if t.query.sets.len() > 1 {
            let x = r.right() - 29;
            let y = r.bottom() - 1;
            self.button(x, y, " [ ", ink(CYAN), ChangeResult(-1));
            self.put(
                x + 3,
                y,
                9,
                &format!(
                    "{:^9}",
                    format!("{}/{}", t.query.current + 1, t.query.sets.len())
                ),
                ink(FG).bold(),
            );
            self.button(x + 12, y, " ] ", ink(CYAN), ChangeResult(1));
        }
        if g.messages {
            if t.cell.object.is_some() && t.read.is_none() && t.cell.pending.is_none() {
                self.button(
                    r.x + 2,
                    r.bottom() - 1,
                    " r  Reload preview ",
                    ink(CYAN),
                    Reload,
                );
            }
            let text = if t.query.has_output() {
                format!(
                    "{} · {} · {} result sets\n{}\n{}",
                    t.status,
                    query_time(ms),
                    t.query.sets.len(),
                    t.query.messages,
                    t.last_sql
                )
            } else if let Some(name) = source {
                format!(
                    "{name} · {} · {}\n{} {} · {}\n{}\n{}",
                    t.status,
                    query_time(ms),
                    g.rows.len(),
                    if g.rows.len() == 1 { "row" } else { "rows" },
                    t.cell.message(),
                    t.cell.read_error.unwrap_or(""),
                    t.last_sql
                )
            } else {
                format!(
                    "Simulation only · {} / Demo · {} · {}\nFixture data · {} rows\n\n{}",
                    demo::ENV[t.target],
                    t.status,
                    query_time(ms),
                    g.rows.len(),
                    t.last_sql
                )
            };
            let p = Paragraph::new(text.as_str())
                .style(ink(FG))
                .wrap(Wrap { trim: false });
            t.query.scroll = t.query.scroll.min(
                p.line_count(area.width)
                    .saturating_sub(area.height as usize)
                    .min(u16::MAX as usize) as u16,
            );
            self.f.render_widget(p.scroll((t.query.scroll, 0)), area);
            if t.query.has_output() && !t.query.errors.is_empty() {
                self.error_links(t, r, area, &text);
            }
            return;
        }
        let mut data = area;
        if g.detail && !g.visible.is_empty() {
            let width = if area.width < 74 {
                area.width
            } else {
                (area.width / 4).clamp(30, 40)
            };
            data.width -= width;
            self.detail(
                Rect::new(data.right(), data.y, width, data.height),
                g,
                &mut app.inspector,
            );
        }
        if data.width > 0 {
            // The narrower split must not permanently shift the full-width viewport.
            let left = g.left;
            self.grid(data, g, live, !t.cell.page.filters.is_empty());
            if g.detail {
                g.left = left;
            }
            if g.cols.len() > 4 {
                self.button(
                    r.right() - 10,
                    r.bottom() - 1,
                    " ← ",
                    ink(CYAN),
                    Move(-1, 0),
                );
                self.button(r.right() - 6, r.bottom() - 1, " → ", ink(CYAN), Move(1, 0));
            }
        }
        if live && t.preview && t.origin.is_none() {
            self.button(
                r.right() - 37,
                r.bottom() - 1,
                " l Related ",
                ink(if g.visible.is_empty() { DIM } else { CYAN }),
                Relations,
            );
            self.button(
                r.right() - 26,
                r.bottom() - 1,
                " c Import CSV ",
                ink(
                    if t.cell
                        .table
                        .as_ref()
                        .is_some_and(|t| t.as_ref().is_ok_and(|t| t.can_insert()))
                    {
                        CYAN
                    } else {
                        DIM
                    },
                ),
                ImportCsv,
            );
        }
        if live && t.preview && g.filter.is_empty() {
            self.button(
                r.x + 2,
                r.bottom() - 1,
                if editable {
                    " e  Edit cell "
                } else {
                    " e  Read only "
                },
                ink(if editable { MINT } else { DIM }),
                Edit,
            );
        }
        if live && g.filter.is_empty() && t.query.has_output() && !t.query.sets.is_empty() {
            self.put(r.x + 2, r.bottom() - 1, 18, " Read-only grid ", ink(DIM));
        }
        if !g.filter.is_empty() {
            let text = format!(
                " Filter: {} × ",
                clip(
                    &g.filter,
                    r.width
                        - if live && t.preview {
                            52
                        } else if t.query.sets.len() > 1 {
                            45
                        } else {
                            20
                        }
                )
            );
            self.button(r.x + 2, r.bottom() - 1, &text, ink(GOLD), Action::Clear)
        }
    }
    fn grid(&mut self, r: Rect, g: &mut Grid, live: bool, server_filter: bool) {
        let h = (r.height - 2) as usize;
        g.top = g
            .top
            .min(g.row)
            .max((g.row + 1).saturating_sub(h))
            .min(g.visible.len().saturating_sub(h));
        let (cols, hidden) = g.layout(r.width - 6);
        let (rows, selection) = g.selection();
        self.put(
            r.x,
            r.y + 1,
            r.width,
            &"─".repeat(r.width as usize),
            ink(LINE),
        );
        self.put(r.x, r.y, 6, "    # ", ink(DIM));
        for i in g.top..g.visible.len().min(g.top + h) {
            let y = r.y + 2 + (i - g.top) as u16;
            let bg = if i == g.row { ROW } else { BG };
            self.f
                .buffer_mut()
                .set_style(Rect::new(r.x, y, r.width, 1), ink(FG).bg(bg));
            self.put(r.x, y, 6, &format!("{:>5}", i + 1), ink(DIM).bg(bg));
        }
        let mut x = r.x + 6;
        for (c, w) in cols {
            let col = &g.cols[c];
            let dir = match g.sort {
                Some((i, down)) if i == c => {
                    if down {
                        " ↓"
                    } else {
                        " ↑"
                    }
                }
                _ => "",
            };
            let prefix = if col.pinned { "◆" } else { " " };
            let label = format!(
                "{prefix}{}{dir}",
                clip(
                    &display_text(&col.name),
                    w.saturating_sub(1 + dir.width() as u16)
                )
            );
            self.put(x, r.y, w, &label, ink(CYAN).bold());
            self.hits.push((Rect::new(x, r.y, w, 1), Sort(c)));
            for (i, &id) in g.visible.iter().enumerate().skip(g.top).take(h) {
                let y = r.y + 2 + (i - g.top) as u16;
                let v = &g.rows[id][c];
                let mut style = match v {
                    v if v.is_numeric() => ink(GOLD),
                    Value::Null => ink(DIM).italic(),
                    _ => ink(FG),
                };
                if i == g.row && c == g.col {
                    style = style.fg(BG).bg(MINT).bold()
                } else if rows.contains(&i) && selection.contains(&c) {
                    style = style.bg(RANGE)
                } else if i == g.row {
                    style = style.bg(ROW)
                }
                let cell = Rect::new(x, y, w, 1);
                self.f.buffer_mut().set_style(cell, style);
                // The inspector and clipboard retain the full value. Keep frame cost
                // independent of a multi-megabyte text or binary cell.
                let short = match v {
                    Value::Text(s) if s.len() > 512 => {
                        let mut prefix = s[..s.floor_char_boundary(512)].to_owned();
                        prefix.push('…');
                        prefix
                    }
                    _ => v.label(),
                };
                let label = clip(&display_text(&short), w.saturating_sub(2));
                let at = if v.is_numeric() {
                    x + w - 1 - label.width() as u16
                } else {
                    x + 1
                };
                self.put(at, y, w, &label, style);
                self.hits.push((cell, Cell(i, c)));
            }
            x += w;
            if x + 1 == r.right() && g.cols[c].width > w {
                break;
            }
            for y in r.y..r.bottom() {
                self.put(x, y, 1, if y == r.y + 1 { "┼" } else { "│" }, ink(LINE))
            }
            self.hits.push((Rect::new(x, r.y, 1, r.height), Divider(c)));
            x += 1;
        }
        if hidden > 0 {
            self.put(
                r.x + 1,
                r.bottom(),
                24,
                &format!(" {hidden} pins hidden "),
                ink(GOLD),
            )
        }
        if g.visible.is_empty() {
            if g.rows.is_empty() && server_filter {
                self.button(
                    r.x + 2,
                    r.y + 3,
                    "No matching rows · f Server filter",
                    ink(GOLD),
                    ServerFilter,
                )
            } else if g.filter.is_empty() {
                self.put(
                    r.x + 2,
                    r.y + 3,
                    r.width - 3,
                    if live {
                        "No rows"
                    } else {
                        "No rows · F5 to simulate"
                    },
                    ink(DIM),
                )
            } else {
                self.button(
                    r.x + 2,
                    r.y + 3,
                    "No matching rows · Clear filter",
                    ink(GOLD),
                    Action::Clear,
                )
            }
        }
    }
    fn detail(&mut self, r: Rect, g: &mut Grid, inspector: &mut crate::inspector::Inspector) {
        self.hits.push((r, Inspector));
        for y in r.y..r.bottom() {
            self.put(r.x, y, 1, "│", ink(EDGE))
        }
        self.put(r.x + 2, r.y, r.width - 6, "Row detail", ink(CYAN).bold());
        self.button(r.right() - 4, r.y, " × ", ink(MINT), Detail);
        self.put(
            r.x + 1,
            r.y + 1,
            r.width - 1,
            &"─".repeat(r.width as usize),
            ink(LINE),
        );
        let body = Rect::new(r.x + 2, r.y + 2, r.width - 3, r.height - 2);
        let height = body.height as usize;
        let Some(doc) = inspector.prepare(g, body.width) else {
            self.put(body.x, body.y, body.width, "Preparing row…", ink(DIM));
            return;
        };
        let order = g.order();
        let active = order.iter().position(|&c| c == g.col).unwrap();
        let last = doc.lines.saturating_sub(height);
        let top = g
            .scroll
            .unwrap_or_else(|| doc.initial(active, height))
            .min(last);
        g.scroll = Some(top);
        if let Some(thumb) = (top * (height - 1)).checked_div(last) {
            self.button(
                r.right() - 15,
                r.y,
                " Top ",
                ink(CYAN),
                ScrollDetail(isize::MIN),
            );
            self.button(
                r.right() - 10,
                r.y,
                " End ",
                ink(CYAN),
                ScrollDetail(isize::MAX),
            );
            self.put(r.right() - 1, body.y + thumb as u16, 1, "┃", ink(MINT));
        }
        for (i, (header, line)) in doc.page(top, height).enumerate() {
            let y = body.y + i as u16;
            let style = match header {
                Some(c) if c == active => ink(MINT).bold(),
                Some(_) => ink(CYAN).bold(),
                None => ink(FG),
            };
            self.put(body.x, y, body.width, line, style);
            if let Some(c) = header {
                let kind = &g.cols[order[c]].kind;
                if let Some(name) = line.strip_suffix(kind) {
                    let offset = name.width() as u16;
                    self.put(body.x + offset, y, body.width - offset, kind, ink(DIM));
                }
            }
        }
    }
}

impl Canvas<'_, '_> {
    fn footer(&mut self, app: &App, r: Rect) {
        self.f.render_widget(Block::bordered().style(ink(EDGE)), r);
        self.layout_bar(app, r);
        let y = r.y + 1;
        let mut x = r.x + 2;
        self.button(
            r.right() - 20,
            r.bottom() - 1,
            " Ctrl+P Commands ",
            ink(CYAN).bold(),
            Palette,
        );
        if app.live() {
            use crate::query::TransactionState::*;
            let (label, color) = match app.tab().transaction_state() {
                Ready => (" F12 TX · None ", CYAN),
                Open => (" F12 TX · Open ", GOLD),
                Busy => (" F12 TX · Busy ", DIM),
                Unavailable => (" F12 TX · N/A ", DIM),
                Closed => (" F12 TX · Closed ", GOLD),
                Unknown => (" F12 TX · Unknown ", RED),
            };
            self.button(
                r.right() - 40,
                r.bottom() - 1,
                label,
                ink(color).bold(),
                Transactions,
            );
        }
        if app.focus == 3 {
            self.syntax_bar(app, r);
        }
        if app.focus == 4 && !app.tab().grid.messages && app.tab().query.stats.is_none() {
            let g = &app.tab().grid;
            let hidden = g.cols.iter().filter(|c| c.hidden).count();
            let label = if hidden > 0 && app.live() && r.width < 90 {
                format!(" v · {hidden} hidden ")
            } else if hidden > 0 {
                format!(" v Columns · {hidden} hidden ")
            } else {
                " v Columns ".into()
            };
            self.button(
                r.x + 2,
                r.bottom() - 1,
                &label,
                ink(if app.tab().can_arrange() { CYAN } else { DIM }),
                Columns,
            );
            self.button(
                r.x + 4 + label.width() as u16,
                r.bottom() - 1,
                " = Sum ",
                ink(if g.visible.is_empty() { DIM } else { CYAN }),
                Sum,
            );
            let x = r.x + 11 + label.width() as u16;
            self.button(
                x,
                r.bottom() - 1,
                " d Compare ",
                ink(if app.tab().comparable() { CYAN } else { DIM }),
                CompareData,
            );
        }
        // Keep Find and CSV clickable alongside Design at 80 columns.
        let compact = app.live() && app.focus == 1 && app.databases.is_none() && r.width < 94;
        let end = r.right() - if compact { 19 } else { 30 };
        self.button(end, y, " ? Help ", ink(CYAN).bold(), Help);
        self.put(
            end + 9,
            y,
            20,
            if app.tab().query.transaction {
                if compact {
                    "TX OPEN"
                } else {
                    "OPEN TRANSACTION"
                }
            } else if compact {
                "LIVE SQL"
            } else if app.live() {
                "radverk · LIVE SQL"
            } else {
                "radverk · SIMULATED"
            },
            ink(if app.tab().query.transaction {
                GOLD
            } else {
                MINT
            })
            .bold(),
        );
        if r.width < 100 && !app.maximized {
            self.button(
                x,
                y,
                "Panels ",
                ink(MINT),
                Focus(if app.focus < 3 { 4 } else { 0 }),
            );
            x += 8
        }
        if !app.notice.is_empty() {
            self.put(x, y, end - x, &clip(&app.notice, end - x), ink(GOLD));
            return;
        }
        let detail = if app.tab().grid.detail {
            "Close"
        } else {
            "Details"
        };
        let pin = if app.tab().grid.cols[app.tab().grid.col].pinned {
            "Unpin"
        } else {
            "Pin"
        };
        let object_kind = app
            .sources
            .get(app.target)
            .and_then(|s| s.object(app.table))
            .map(|o| o.kind);
        use radverk::db::Kind;
        let actions: &[_] = match app.focus {
            0 if app.sources.get(app.target).is_some_and(|s| s.retired) => {
                &[("p", "Profiles", Profiles)]
            }
            0 if app.connections.group.is_some() => &[
                ("Enter", "Toggle", ToggleGroup(None)),
                ("g", "Edit group", EditGroup),
                ("p", "Profiles", Profiles),
            ],
            #[cfg(target_os = "linux")]
            0 if app.live() && !app.sources[app.target].profile.uses_password() => &[
                ("Enter", "Connect", Target(app.target)),
                ("p", "Profiles", Profiles),
                ("r", "Refresh", Refresh),
                ("n", "New", New),
            ],
            0 if app.live() => &[
                ("Enter", "Connect", Target(app.target)),
                #[cfg(target_os = "linux")]
                ("u", "Password", SessionPassword),
                ("p", "Profiles", Profiles),
                ("r", "Refresh", Refresh),
                ("n", "New", New),
            ],
            0 => &[
                ("p", "Profiles", Profiles),
                ("n", "New query", New),
                ("2", "Objects", Focus(1)),
            ],
            1 if app.databases.is_some() => &[
                ("c", "Create", CreateDatabase),
                ("i", "Import BACPAC", ImportBacpac),
                (
                    "x",
                    if r.width < 100 {
                        "Export"
                    } else {
                        "Export BACPAC"
                    },
                    ExportBacpac(app.table),
                ),
                ("Enter", "Open", Table(app.table)),
                ("/", "Find", FindObject),
                ("d", "Back", ListDatabases),
                ("r", "Refresh", Refresh),
            ],
            1 if app.live() && object_kind.is_none() => &[
                ("Enter", "Expand", Table(app.table)),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
            ],
            1 if matches!(object_kind, Some(Kind::Procedure | Kind::Function)) => &[
                ("s", "Script as", Scripts),
                ("Enter", "Expand", Table(app.table)),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
            ],
            1 if object_kind == Some(Kind::Table) => &[
                ("v", "Preview", Preview(app.table)),
                ("s", "Script as", Scripts),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("k", "Keys", Inspect(Section::Keys, app.table)),
                ("r", "Refresh", Refresh),
            ],
            1 if app.live() => &[
                ("v", "Preview", Preview(app.table)),
                ("s", "Script as", Scripts),
                ("g", "Design", Designer),
                ("c", "CSV", NewCsv),
                ("/", "Find", FindObject),
                ("r", "Refresh", Refresh),
                ("Enter", "Expand", Table(app.table)),
            ],
            1 => &[
                ("v", "Preview", Preview(app.table)),
                ("Enter", "Expand", Table(app.table)),
                ("n", "New", New),
            ],
            2 => &[
                ("Enter", "Open", Switch(app.tab_cursor)),
                ("F3", "Library", Library),
                ("n", "New", New),
                ("h", "History", History),
                ("Ctrl+W", "Close", Close),
            ],
            3 if app.editing => &[
                ("Esc", "Done", Focus(3)),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("Ctrl+Space", "Suggest", Suggest),
                ("F3", "Library", Library),
                ("Ctrl+Z", "Undo", Undo),
                ("Ctrl+Y", "Redo", Redo),
                ("Ctrl+C", "Copy", Copy),
            ],
            3 if app.live() => &[
                ("Enter", "Edit", Editor),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("F3", "Library", Library),
                ("Ctrl+O", "Open", Open),
                ("Ctrl+S", "Save", Save),
            ],
            3 => &[
                ("Enter", "Edit", Editor),
                (
                    "F2",
                    "Tools",
                    EditorCommand(crate::editor::commands::Command::Menu),
                ),
                ("F5", "Run", Run),
                ("n", "New", New),
            ],
            _ if app.tab().query.stats.is_some() => {
                &[("Esc", "Results", Results), ("F6", "Cancel query", Cancel)]
            }
            _ if app.tab().grid.messages && app.tab().cell.object.is_some() => {
                &[("r", "Reload", Reload), ("m", "Results", Results)]
            }
            _ if app.tab().grid.messages => &[("m", "Results", Results)],
            _ if app.tab().origin.is_some() && app.tab().preview => &[
                ("b", "Back", BackToSource),
                ("l", "Related", Relations),
                ("r", "Reload", Reload),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("Enter", detail, Detail),
            ],
            _ if app.live() && app.tab().preview => &[
                ("e", "Edit cell", Edit),
                ("r", "Reload", Reload),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("Enter", detail, Detail),
                ("p", pin, Pin),
                ("/", "Filter", Filter),
                ("s", "Sort", Sort(app.tab().grid.col)),
                ("a", "Fit", Fit(app.tab().grid.col)),
            ],
            _ => &[
                ("Enter", detail, Detail),
                ("y", "Copy", Copy),
                ("x", "Export", Export),
                ("p", pin, Pin),
                ("/", "Filter", Filter),
                ("s", "Sort", Sort(app.tab().grid.col)),
                ("a", "Fit", Fit(app.tab().grid.col)),
                ("e", "Edit cell", Edit),
            ],
        };
        for &(key, name, action) in actions {
            let len = (key.width() + name.width() + 1) as u16;
            if x + len > end {
                break;
            }
            self.put(x, y, len, key, ink(CYAN).bold());
            self.put(
                x + key.width() as u16 + 1,
                y,
                len,
                name,
                ink(if action == Edit && app.tab().editable().is_err() {
                    DIM
                } else {
                    FG
                }),
            );
            self.hits.push((Rect::new(x, y, len, 1), action));
            x += len + 2;
        }
    }
    fn metadata(&mut self, panel: &mut crate::metadata::Panel, r: Rect) {
        use crate::metadata::WIDTH;
        let title = match panel.section {
            Section::Keys => " Table keys ",
            Section::Indexes => " Indexes ",
            Section::Triggers => " Triggers ",
        };
        let status = panel.status();
        let count = panel.matches().count();
        let total = panel.target.lines
            + 1
            + if status.is_some() {
                1
            } else {
                panel
                    .matches()
                    .map(|d| d.lines + 1)
                    .sum::<usize>()
                    .saturating_sub(1)
            };
        let w = WIDTH + 6;
        let h = (total + 7).min(usize::from(r.height - 2)) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(title),
            b,
        );
        let x = b.x + 3;
        let filter = if panel.filter.is_empty() {
            "Filter  Type to filter…".into()
        } else {
            format!("Filter  {}▏", panel.filter)
        };
        self.put(x, b.y + 1, 50, &clip(&filter, 50), ink(CYAN));
        if status.is_none() {
            self.put(
                x + 51,
                b.y + 1,
                17,
                &format!("{count} / {}", panel.entries.len()),
                ink(DIM),
            );
        }
        panel.page = (h - 7) as usize;
        panel.top = panel.top.min(total.saturating_sub(panel.page));
        let y = b.y + 3;
        let mut line = 0;
        for doc in std::iter::once(&panel.target).chain(panel.matches()) {
            if line >= panel.top + panel.page {
                break;
            }
            if line + doc.lines > panel.top {
                let skip = panel.top.saturating_sub(line);
                let row = line.saturating_sub(panel.top);
                for (n, (_, text)) in doc.page(skip, panel.page - row).enumerate() {
                    let style = if line == 0 {
                        ink(GOLD)
                    } else if n + skip == 0 {
                        ink(CYAN).bold()
                    } else {
                        ink(FG)
                    };
                    self.put(x, y + (row + n) as u16, WIDTH, text, style);
                }
            }
            line += doc.lines + 1;
        }
        if let Some(message) = status
            && total - 1 < panel.top + panel.page
        {
            self.put(
                x,
                y + (total - 1 - panel.top) as u16,
                WIDTH,
                message,
                ink(DIM),
            );
        }
        let bottom = b.bottom() - 2;
        if total > panel.page {
            self.button(
                x,
                bottom,
                " PgUp ",
                ink(CYAN),
                ScrollMetadata(-(panel.page as isize)),
            );
            self.button(
                x + 7,
                bottom,
                " PgDn ",
                ink(CYAN),
                ScrollMetadata(panel.page as isize),
            );
            self.put(
                x + 15,
                bottom,
                22,
                &format!("{}–{} / {total}", panel.top + 1, panel.top + panel.page),
                ink(DIM),
            );
        }
        if !panel.filter.is_empty() {
            self.button(x + 38, bottom, " Ctrl+U Clear ", ink(CYAN), Action::Clear);
        }
        self.button(x + 54, bottom, " Enter  Close ", selected(), Dismiss);
    }

    fn review_sql(
        &mut self,
        review: &mut crate::query::ReviewBody,
        r: Rect,
        title: &str,
        scope: &str,
        submit: &str,
    ) {
        let width = crate::query::REVIEW_WIDTH;
        let w = width + 6;
        let lines = review.sql.as_ref().map_or(1, |sql| sql.lines);
        let total = review.target.lines + lines;
        let h = (total + 7).min(usize::from(r.height - 2)) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(RED))
                .title(title),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 2;
        self.put(x, y - 1, width, scope, ink(CYAN).bold());
        let height = usize::from(h - 7);
        // Keep the destination visible. Exceptionally long profile names
        // scroll off first, keeping the last eight target lines pinned.
        let pinned = review.target.lines.min(8);
        review.top = review.top.min(total.saturating_sub(height));
        let target_top = review.top.min(review.target.lines - pinned);
        let target_height = (review.target.lines - target_top).min(height);
        for (i, (_, line)) in review.target.page(target_top, target_height).enumerate() {
            self.put(x, y + i as u16, width, line, ink(RED).bold());
        }
        let footer = b.bottom() - 3;
        self.button(x, footer, " Esc  Cancel ", selected(), Dismiss);
        let sql_y = y + target_height as u16 + 1;
        let Some(sql) = &review.sql else {
            let status = if review.pending.is_some() {
                "Preparing SQL…"
            } else {
                "Cannot display SQL. Cancel and try again."
            };
            self.put(x, sql_y, width, status, ink(GOLD));
            return;
        };
        review.page = height - pinned;
        let sql_top = review.top - target_top;
        for (i, (_, line)) in sql.page(sql_top, height - target_height).enumerate() {
            self.put(x, sql_y + i as u16, width, line, ink(FG));
        }
        if total > height {
            let range = format!(
                "{}–{} / {}",
                review.top + 1,
                review.top + review.page,
                total - pinned
            );
            self.put(x, footer - 1, width, &range, ink(DIM));
            self.button(x + 16, footer, " Top ", ink(CYAN), ScrollReview(isize::MIN));
            self.button(
                x + 22,
                footer,
                " ↑ PgUp ",
                ink(CYAN),
                ScrollReview(-(review.page as isize)),
            );
            self.button(
                x + 31,
                footer,
                " ↓ PgDn ",
                ink(CYAN),
                ScrollReview(review.page as isize),
            );
            self.button(x + 40, footer, " End ", ink(CYAN), ScrollReview(isize::MAX));
        }
        review.can_approve =
            height > target_height && sql_top + height - target_height > review.sql_start;
        if !review.can_approve {
            self.put(x + 46, footer, 22, "Scroll to review SQL", ink(GOLD));
            return;
        }
        // Stay left of the grid's Delete button even at 80 columns. Changing
        // the panel height can put both buttons on the same terminal row.
        self.button(x + 48, footer, submit, ink(RED).bold(), Confirm);
    }

    fn database(&mut self, r: Rect, form: &mut crate::provision::Form, scroll: &mut u16) {
        use crate::provision::{Operation, Plan, State};
        let p = &form.profile;
        let operation = form.operation;
        let title = match (&form.state, operation) {
            (State::Review { .. }, Operation::Backup) => " Confirm database backup ",
            (State::Review { .. }, Operation::Restore) => " Confirm database restore ",
            (State::Review { .. }, Operation::Extract) => " Confirm DACPAC export ",
            (State::Review { .. }, Operation::Compare) => " Confirm schema comparison ",
            (State::Review { .. }, Operation::Publish) => " Review DACPAC deployment ",
            (_, Operation::Publish) if form.selected.is_some() => {
                " Publish DACPAC · Update existing database "
            }
            (_, Operation::Publish) => " Publish DACPAC · Create new database ",
            (_, Operation::Extract) => " Export DACPAC ",
            (_, Operation::Compare) => " Schema Compare ",
            (_, Operation::Backup) => " Back up database ",
            (_, Operation::Restore) => " Restore database ",
            (State::Review { .. }, Operation::Rename) => " Confirm database rename ",
            (State::Review { .. }, Operation::Delete) => " Drop Database · SQL preview ",
            (_, Operation::Rename) => " Rename database ",
            (_, Operation::Delete) => " Drop Database ",
            (State::Review { .. }, Operation::Export) => " Confirm BACPAC export ",
            (State::Review { .. }, Operation::Import) => " Confirm BACPAC import ",
            (State::Review { .. }, Operation::Create) => " Confirm new database ",
            (_, Operation::Export) => " Export BACPAC ",
            (_, Operation::Import) => " Import BACPAC ",
            (_, Operation::Create) => " New database ",
        };
        let w = (r.width - 6).min(if form.editing_delete() { 96 } else { 82 });
        let h = (r.height - 2).min(if form.activity.is_some() {
            30
        } else if matches!(operation, Operation::Delete | Operation::Publish) {
            24
        } else {
            19
        });
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + if form.editing_delete() { 1 } else { 2 };
        let width = w - 6;
        let bottom = b.bottom() - 3;
        let color = env_color(&p.environment);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(if form.editing_delete() { RED } else { color }))
                .title(title),
            b,
        );
        let target = format!(
            "{} · {} · {}:{} · {}",
            p.environment,
            p.name,
            p.host,
            p.port,
            p.login_label()
        );
        self.put(x, y, width, &clip(&target, width), ink(color).bold());
        if p.trust_server_certificate {
            self.put(
                x,
                y + 1,
                width,
                "Local TLS certificate unchecked",
                ink(GOLD),
            );
        }
        let cancel = " Esc  Cancel ";
        form.can_approve = false;
        if form.editing_delete() {
            self.drop_database(
                form,
                Rect::new(x, y + 2, width, bottom - y),
                &target,
                scroll,
            );
            return;
        }
        if let Some(log) = &mut form.activity {
            let time = elapsed(log.seconds());
            self.put(
                x + width - time.width() as u16,
                y + 3,
                width,
                &time,
                ink(GOLD).bold(),
            );
            if form.show_activity {
                self.put(
                    x,
                    y + 3,
                    width - 20,
                    &clip(&form.name, width - 20),
                    ink(FG).bold(),
                );
                self.activity(log, Rect::new(x, y + 9, width, bottom - y - 8));
            }
        }
        match &form.state {
            State::Inspecting(_, start) => {
                self.put(
                    x,
                    y + 4,
                    width,
                    &format!(
                        "Reading backup header from SQL Server…   {}",
                        elapsed(start.elapsed().as_secs())
                    ),
                    ink(MINT),
                );
                self.button(x, bottom, cancel, selected(), Dismiss);
            }
            State::Edit => {
                let mut field = |row, label, value: &str, file| {
                    let active = file == form.editing_file;
                    let style = if active { selected() } else { ink(FG).bg(ROW) };
                    self.put(x, row, 11, label, ink(if active { MINT } else { DIM }));
                    let text = input_tail(value, (width - 15) as usize);
                    let cursor = if active { "▏" } else { "" };
                    let area = Rect::new(x + 11, row, width - 11, 1);
                    self.f.buffer_mut().set_style(area, style);
                    self.put(area.x, row, area.width, &format!(" {text}{cursor}"), style);
                    self.hits
                        .push((Rect::new(x, row, width, 1), DatabaseField(file)));
                };
                let hint = match operation {
                    Operation::Publish => {
                        field(y + 3, "DACPAC", &form.file, true);
                        let update = form.selected.is_some();
                        if update {
                            self.put(
                                x,
                                y + 5,
                                width,
                                &clip(&format!("Update     {}", form.name), width),
                                ink(GOLD).bold(),
                            );
                        } else {
                            field(y + 5, "New DB", &form.name, false);
                        }
                        self.button(
                            x,
                            y + 7,
                            if update {
                                " F3  Create new "
                            } else {
                                " F3  Update selected "
                            },
                            ink(CYAN),
                            TogglePublishMode,
                        );
                        if !update {
                            self.put(x + 24, y + 7, width - 24, "Tab  Switch field", ink(DIM));
                        }
                        "Trusted schema packages only. Review does not apply changes."
                    }
                    Operation::Delete => unreachable!(),
                    Operation::Rename => {
                        field(y + 8, "New name", &form.name, false);
                        let db = &form.selected.as_ref().unwrap().name;
                        self.f.render_widget(
                            Paragraph::new(format!("Database   {db}"))
                                .wrap(Wrap { trim: false })
                                .style(ink(FG).bold()),
                            Rect::new(x, y + 3, width, 5),
                        );
                        "Use a new name. Existing connections will not be forced closed."
                    }
                    Operation::Extract
                    | Operation::Compare
                    | Operation::Backup
                    | Operation::Export => {
                        let backup = operation == Operation::Backup;
                        field(
                            y + 5,
                            if backup {
                                "Server file"
                            } else if operation == Operation::Compare {
                                "DACPAC"
                            } else {
                                "Save to"
                            },
                            &form.file,
                            true,
                        );
                        if operation == Operation::Compare {
                            field(y + 7, "Save SQL", &form.script, false);
                        }
                        self.put(
                            x,
                            y + 3,
                            11,
                            if operation == Operation::Compare {
                                "Target"
                            } else {
                                "Source"
                            },
                            ink(DIM),
                        );
                        self.put(
                            x + 12,
                            y + 3,
                            width - 12,
                            &clip(&form.name, width - 12),
                            ink(FG).bold(),
                        );
                        if operation != Operation::Compare {
                            self.put(
                            x,
                            y + 7,
                            width,
                            if backup {
                                "Absolute path on SQL Server, inside the container if using Docker."
                            } else {
                                "Ctrl+U  Clear     ~/  Home directory"
                            },
                            ink(DIM),
                        );
                        }
                        if backup {
                            "Choose a new .bak file. The server must be able to write there."
                        } else {
                            match operation {
                                Operation::Compare => {
                                    "Trusted .dacpac only. Tab to save an optional .sql script."
                                }
                                Operation::Extract => {
                                    "Choose a new .dacpac file. Schema only, without table data."
                                }
                                _ => {
                                    "Choose a new .bacpac file. Existing files are never replaced."
                                }
                            }
                        }
                    }
                    Operation::Import | Operation::Restore => {
                        let restore = operation == Operation::Restore;
                        field(
                            y + 3,
                            if restore { "Server file" } else { "File" },
                            &form.file,
                            true,
                        );
                        field(y + 5, "Database", &form.name, false);
                        self.put(
                            x,
                            y + 7,
                            width,
                            if restore {
                                "Tab  Switch field     Ctrl+U  Clear     Enter  Read backup header"
                            } else {
                                "Tab  Switch field     Ctrl+U  Clear     ~/  Home directory"
                            },
                            ink(DIM),
                        );
                        if restore {
                            "Trusted .bak on SQL Server's local disk. Use a new database name."
                        } else {
                            "Use a new database name. Existing databases are never replaced."
                        }
                    }
                    Operation::Create => {
                        field(y + 3, "Database", &form.name, false);
                        "Use a new database name. Existing databases are never replaced."
                    }
                };
                self.put(x, y + 9, width, hint, ink(FG));
                self.put(x, y + 10, width, form.error, ink(GOLD));
                self.button(x, bottom, cancel, selected(), Dismiss);
                self.button(
                    b.right() - 19,
                    bottom,
                    if operation == Operation::Restore {
                        " Enter  Inspect "
                    } else {
                        " Enter  Review "
                    },
                    ink(CYAN).bold(),
                    Confirm,
                );
            }
            State::Review { plan } => {
                let (mut body, approve) = match plan {
                    Plan::PreparePublish(_) => unreachable!(),
                    Plan::Publish(plan) => {
                        let mode = if form.selected.is_some() { "UPDATE" } else { "CREATE" };
                        let destination = format!("{mode}  {}", form.name);
                        self.put(x, y + 2, width, &clip(&destination, width), ink(GOLD).bold());
                        let mut report = format!(
                            "Package  {}\n{}",
                            display_text(&plan.path().to_string_lossy()), plan.summary()
                        );
                        if destination.width() > width as usize {
                            report = format!("{destination}\n{report}");
                        }
                        (report, " y  Publish DACPAC ")
                    }
                    Plan::Backup(plan) => (
                        format!(
                            "{}\n\nFull copy-only backup on SQL Server. Verify after writing.\nKeep this file private. It contains database contents.",
                            plan.statement()
                        ),
                        " y  Backup ",
                    ),
                    Plan::Restore(plan) => (
                        format!(
                            "Backup   {}\nFile     {}\nNew DB   {}\n\nVerify, then restore to new files in the server default folders.\nUse trusted backups only. A failure can leave a partial database.",
                            plan.description(),
                            form.file,
                            form.name
                        ),
                        " y  Restore ",
                    ),
                    Plan::Extract(file) => (
                        format!(
                            "Source   {}\nSave to  {}\n\nExport schema only. No table data. Keep the file private.",
                            form.name,
                            file.display()
                        ),
                        " y  Export ",
                    ),
                    Plan::Compare(file, script) => (
                        format!(
                            "Source   {}\nTarget   {}\n\nCompare a trusted DACPAC. No changes will be applied.{}",
                            file.display(),
                            form.name,
                            script.as_ref().map_or(String::new(),|p|format!("\nSave SQL  {}\nReview before use. The script may drop objects or data.",p.display()))
                        ),
                        " y  Compare ",
                    ),
                    Plan::Export(file) => (
                        format!(
                            "Source   {}\nSave to  {}\n\nExport schema and data from the entire database.\nFor consistent data, pause writes or use a consistent copy.\nThe file may contain sensitive data. Keep it private.",
                            form.name,
                            file.display()
                        ),
                        " y  Export ",
                    ),
                    Plan::Import(sql, file) => (
                        format!(
                            "{sql}\n\nFile     {}\n\nImport schema and data from a trusted file only.\nFailure or cancellation may leave a partial database.",
                            file.display()
                        ),
                        " y  Import ",
                    ),
                    Plan::Change(change) if operation == Operation::Delete => {
                        let mut body = String::from("Permanent deletion. All data in this database will be lost.\n");
                        if form.delete.disconnect {
                            body.push_str("Disconnect all users and roll back open transactions.\n");
                        } else {
                            body.push_str("Active connections will block deletion.\n");
                        }
                        if change.history_statement().is_some() {
                            body.push_str("Delete all history for this database name. Keep backup files.\n");
                        } else {
                            body.push_str("Keep backup and restore history.\n");
                        }
                        body.push('\n');
                        body.push_str(change.statement());
                        if let Some(history) = change.history_statement() {
                            body.push_str("\n\nAfter successful deletion only\n");
                            body.push_str(history);
                        }
                        body.push_str("\nSaved profiles are unchanged.");
                        (body, " Esc  Back ")
                    }
                    Plan::Change(change) => (
                        format!("Check the old and new names. Open tabs keep their targets.\n\n{}\nSaved profiles are unchanged.",change.statement()),
                        " y  Rename ",
                    ),
                    Plan::Create(sql) => (sql.clone(), " y  Create "),
                };
                // Keep the full destination scrollable when it does not fit in the header.
                if target.width() > width as usize {
                    body = format!("{target}\n\n{body}");
                }
                let para = Paragraph::new(body)
                    .wrap(Wrap { trim: false })
                    .style(ink(FG));
                let top = if operation == Operation::Publish {
                    y + 4
                } else {
                    y + 3
                };
                let area = Rect::new(x, top, width, bottom - top - 2);
                let max = para.line_count(width).saturating_sub(area.height as usize) as u16;
                *scroll = (*scroll).min(max);
                self.f.render_widget(para.scroll((*scroll, 0)), area);
                if let Plan::Publish(plan) = plan {
                    if max > 0 {
                        self.put(
                            x,
                            bottom - 1,
                            width,
                            &format!("↑ ↓  Scroll report · {} / {}", *scroll + 1, max + 1),
                            ink(DIM),
                        );
                    }
                    self.button(x, bottom, cancel, selected(), Dismiss);
                    if plan.blocked() {
                        self.put(
                            x,
                            bottom - 2,
                            width,
                            "! Publish blocked · Potential data loss or deployment alert",
                            ink(RED).bold(),
                        );
                        return;
                    }
                    self.put(
                        x,
                        bottom - 2,
                        width,
                        "Data loss protection on · Enter or Esc cancels",
                        ink(GOLD),
                    );
                    if *scroll < max {
                        self.put(
                            x + 22,
                            bottom,
                            width - 22,
                            "Scroll to the end to confirm",
                            ink(GOLD),
                        );
                    } else {
                        form.can_approve = true;
                        self.button(x + 22, bottom, approve, ink(RED).bold(), Confirm);
                    }
                    return;
                }
                if operation == Operation::Delete {
                    if max > 0 {
                        self.put(x, bottom - 2, width, "↑ ↓  Scroll SQL preview", ink(GOLD));
                    }
                    self.button(x, bottom, approve, selected(), Dismiss);
                    return;
                }
                self.put(
                    x,
                    bottom - 2,
                    width,
                    if max > 0 {
                        "↑ ↓  Scroll review     Enter or Esc cancels."
                    } else {
                        "Enter or Esc cancels."
                    },
                    ink(GOLD),
                );
                self.button(x, bottom, cancel, selected(), Dismiss);
                if matches!(
                    plan,
                    Plan::Extract(_)
                        | Plan::Compare(..)
                        | Plan::Change(_)
                        | Plan::Restore(_)
                        | Plan::Backup(_)
                ) && *scroll < max
                {
                    self.put(
                        x + 22,
                        bottom,
                        width - 22,
                        "Scroll to the end to confirm",
                        ink(GOLD),
                    );
                    return;
                }
                form.can_approve = true;
                // Separate the submit target from Review to avoid double-click approval.
                self.button(x + 22, bottom, approve, ink(RED).bold(), Confirm);
            }
            State::Running { stop, .. } => {
                let label = if stop.is_cancelled() {
                    "Cancelling…"
                } else {
                    &form.activity.as_ref().unwrap().phase
                };
                self.put(x, y + 5, width, label, ink(MINT).bold());
                let (hint, button) = match operation {
                    Operation::Publish if form.preparing => {
                        ("Read only. No changes applied.", " F6  Cancel review ")
                    }
                    Operation::Publish => (
                        "Cancellation may leave partial changes. Check the target.",
                        " F6  Cancel publish ",
                    ),
                    Operation::Create | Operation::Rename | Operation::Delete => return,
                    Operation::Backup => (
                        "Cancellation may leave a partial backup on the server.",
                        " F6  Cancel backup ",
                    ),
                    Operation::Restore => (
                        "Cancellation may leave a partial database.",
                        " F6  Cancel restore ",
                    ),
                    Operation::Import => (
                        "Cancellation can leave a partial database.",
                        " F6  Cancel import ",
                    ),
                    Operation::Compare => {
                        ("Read only. No changes applied.", " F6  Cancel comparison ")
                    }
                    Operation::Extract | Operation::Export => (
                        "The file is saved after the package has been checked.",
                        " F6  Cancel export ",
                    ),
                };
                self.put(x, y + 7, width, hint, ink(GOLD));
                if !stop.is_cancelled() {
                    self.button(x, bottom, button, ink(CYAN), Cancel);
                }
            }
            State::Report(_) if form.show_activity => {
                self.put(
                    x,
                    y + 5,
                    width,
                    "Comparison complete · No changes applied",
                    ink(MINT),
                );
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
                self.button(x, y + 7, " Tab  Report ", ink(CYAN).bold(), ToggleActivity);
            }
            State::Report(report) => {
                self.button(
                    x + width - 16,
                    bottom,
                    " Tab  Activity ",
                    ink(CYAN).bold(),
                    ToggleActivity,
                );
                self.put(
                    x,
                    y + 2,
                    width,
                    &clip(&format!("Target   {}", form.name), width),
                    ink(FG).bold(),
                );
                self.put(
                    x,
                    y + 3,
                    width,
                    &clip(&format!("Source   {}", form.file), width - 20),
                    ink(DIM),
                );
                let height = usize::from(bottom - y - 6);
                let top = usize::from(*scroll).min(report.lines.saturating_sub(height));
                *scroll = top as u16;
                for (i, (_, line)) in report.page(top, height).enumerate() {
                    self.put(x, y + 5 + i as u16, width, line, ink(FG));
                }
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
                self.put(
                    x + 16,
                    bottom,
                    width - 16,
                    &format!(
                        "↑ ↓  {}/{}   No changes applied",
                        (top + height).min(report.lines),
                        report.lines
                    ),
                    ink(MINT),
                );
            }
            State::Done(result) => {
                let (label, color) = match result {
                    Ok(()) if operation == Operation::Backup => {
                        ("Backup written and verified", MINT)
                    }
                    Ok(()) if operation == Operation::Restore => ("Database restored", MINT),
                    Ok(()) if operation == Operation::Rename => ("Database renamed", MINT),
                    Ok(()) if operation == Operation::Delete && form.delete.history => (
                        "Database deleted. Backup and restore history cleared.",
                        MINT,
                    ),
                    Ok(()) if operation == Operation::Delete => ("Database deleted", MINT),
                    Err(crate::provision::HISTORY_WARNING) => {
                        (crate::provision::HISTORY_WARNING, GOLD)
                    }
                    Ok(()) if operation == Operation::Publish => ("DACPAC published", MINT),
                    Ok(()) if operation == Operation::Extract => ("DACPAC exported", MINT),
                    Ok(()) if operation == Operation::Export => ("BACPAC exported", MINT),
                    Ok(()) if operation == Operation::Import => ("BACPAC imported", MINT),
                    Ok(()) => ("Database created", MINT),
                    Err(e) => (*e, RED),
                };
                if form.activity.is_none() {
                    self.put(x, y + 3, width, &clip(&form.name, width), ink(FG));
                }
                self.f.render_widget(
                    Paragraph::new(label)
                        .wrap(Wrap { trim: false })
                        .style(ink(color).bold()),
                    Rect::new(x, y + 5, width, 3),
                );
                if matches!(
                    operation,
                    Operation::Extract | Operation::Export | Operation::Backup | Operation::Restore
                ) && result.is_ok()
                {
                    self.put(x, y + 7, width, &clip(&form.file, width), ink(FG));
                }
                if form.can_retry_delete() {
                    self.button(
                        x,
                        y + 7,
                        " r  Review delete options ",
                        ink(CYAN).bold(),
                        DeleteOptions,
                    );
                }
                self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
            }
        }
    }

    fn popup(&mut self, app: &mut App, r: Rect) {
        let Some(dialog) = &app.dialog else {
            let e = &app.tab().editor;
            if app.editing
                && !e.choices.is_empty()
                && let Some(p) = e.cursor()
            {
                let width = (r.width.saturating_mul(2) / 3).clamp(48, 72);
                let x = p.x.min(r.right() - width);
                let height = e.choices.len().min(6) as u16;
                let y = if p.y + height < r.bottom() - 2 {
                    p.y + 1
                } else {
                    p.y.saturating_sub(height)
                };
                let start = (e.choice + 1).saturating_sub(6);
                let label = (width * 2 / 5).min(28);
                for (i, s) in e.choices.iter().enumerate().skip(start).take(6) {
                    let row = Rect::new(x, y + (i - start) as u16, width, 1);
                    self.f.render_widget(Clear, row);
                    let style = if i == e.choice {
                        selected()
                    } else {
                        ink(FG).bg(ROW)
                    };
                    self.f.buffer_mut().set_style(row, style);
                    if i == e.choice {
                        self.put(x, row.y, 1, "›", style);
                    }
                    if i == start && start > 0 {
                        self.put(row.right() - 1, row.y, 1, "↑", style);
                    } else if i == start + 5 && i + 1 < e.choices.len() {
                        self.put(row.right() - 1, row.y, 1, "↓", style);
                    }
                    self.put(x + 1, row.y, label, &clip(&s.label, label), style);
                    let space = width - label - 4;
                    self.put(
                        x + label + 3,
                        row.y,
                        space,
                        &clip(&s.detail, space),
                        style.fg(if i == e.choice { MINT } else { DIM }),
                    );
                    self.hits.push((row, Complete(i)));
                }
            }
            return;
        };
        self.hits.clear();
        let (title, body, action, color) = match dialog {
            Dialog::Agents => {
                app.agents.draw(self.f, r);
                return;
            }
            Dialog::ChangePassword(change) => {
                self.change_password(change, r);
                return;
            }
            #[cfg(target_os = "linux")]
            Dialog::Password(p) => (
                " SQL password · This session only ",
                p.body(&app.sources[p.target].profile),
                " Enter  Sign in ",
                CYAN,
            ),
            Dialog::Profiles(_) => {
                if let Some(Dialog::Profiles(p)) = &mut app.dialog {
                    self.profiles(p, r, !app.sources.is_empty());
                }
                return;
            }
            Dialog::Transactions => {
                use crate::query::TransactionState::*;
                let t = app.tab();
                let (status, color) = match t.transaction_state() {
                    Ready => (
                        "No open transaction. Begin applies to SQL run in this tab.",
                        CYAN,
                    ),
                    Open => (
                        "Open transaction. Commit requires one committable level.\nRollback discards all levels in this session.",
                        GOLD,
                    ),
                    Busy => ("Request in progress. Check again when it finishes.", DIM),
                    Unavailable => (
                        "Previews and diagnostics use separate sessions. Open a query tab.",
                        DIM,
                    ),
                    Closed => ("Session closed. Open a new query tab.", GOLD),
                    Unknown => (
                        "Session unavailable. Outcome unknown. Verify changes separately.",
                        RED,
                    ),
                };
                let body = format!(
                    "{}\nTab {} · {}\n\n{status}",
                    display_text(&app.query_target()),
                    app.current + 1,
                    display_text(&t.name)
                );
                (" Transaction status ", body, " Esc Close ", color)
            }
            Dialog::Compare(panel) => return self.compare(panel, r),
            Dialog::Columns(panel) => return self.columns(&app.tab().grid, panel, r),
            Dialog::Summary(_, text) => {
                (" Selection summary ", text.clone(), " Enter Close ", MINT)
            }
            Dialog::Palette(panel) => return self.palette(app, panel, r),
            Dialog::Docker(p) => return self.docker(p, r),
            Dialog::Project => return self.project(app, r),
            Dialog::NewCsv(_) => {
                if let Some(Dialog::NewCsv(p)) = &mut app.dialog {
                    self.new_csv(p, r);
                }
                return;
            }
            Dialog::Designer(_) => {
                if let Some(Dialog::Designer(p)) = &mut app.dialog {
                    self.designer(p, r);
                }
                return;
            }
            Dialog::Schema(_) => {
                if let Some(Dialog::Schema(p)) = &mut app.dialog {
                    self.schema_compare(p, r);
                }
                return;
            }
            Dialog::Store(_) => {
                if let Some(Dialog::Store(panel)) = &mut app.dialog {
                    self.store(panel, r);
                }
                return;
            }
            Dialog::Plan(_) => {
                if let Some(Dialog::Plan(panel)) = &mut app.dialog {
                    self.plan_tree(panel, app.tabs[app.current].query.mode, r);
                }
                return;
            }
            Dialog::QuickMenu(menu) => return self.quick_menu(app, menu, r),
            Dialog::Library(panel) => return self.library(app, panel, r),
            Dialog::Layout(split) => return self.layout_dialog(app, *split, r),
            Dialog::Tools(panel) => {
                let results = if app.maximized {
                    Rect::new(0, r.height - 13, r.width, 10)
                } else {
                    app.panels[4]
                };
                return self.editor_tools(panel, results);
            }
            Dialog::Database(_) => {
                if let Some(Dialog::Database(form)) = &mut app.dialog {
                    self.database(r, form, &mut app.dialog_scroll);
                }
                return;
            }
            Dialog::Csv(form) if form.job.is_some() => (
                " Import CSV ",
                "Validating file… No SQL sent.".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::Csv(form) => (
                " Import CSV ",
                format!(
                    "{}\n\nPath   {}▏\n\nUTF-8 · comma or semicolon · exact column names in the header.\nUse NULL for SQL NULL. Empty fields are empty text.\nOmit generated columns. Missing optional fields use defaults.\n\n{}",
                    form.target.label(),
                    input_tail(&form.path, 58),
                    if form.error.is_empty() {
                        "Append rows after review. Ctrl+U clears the path."
                    } else {
                        &form.error
                    }
                ),
                " Enter  Review ",
                if form.error.is_empty() { CYAN } else { GOLD },
            ),
            Dialog::Insert(form) => return self.insert_form(form, r),
            Dialog::PreparingDelete(_) => (
                " Delete row ",
                "Preparing row review…".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::RowWrite(_) => {
                if let Some(Dialog::RowWrite(review)) = &mut app.dialog {
                    use crate::rows::Change;
                    let description;
                    let (title, scope, button) = match &review.change {
                        Change::Delete(..) => (
                            " Confirm row deletion ",
                            "Permanently delete one row. Enter or Esc cancels.",
                            " y  Delete ",
                        ),
                        Change::Insert(_) => (
                            " Confirm row insertion ",
                            "Insert one row. Enter or Esc cancels.",
                            " y  Insert ",
                        ),
                        Change::Import(plan) => {
                            let unit = if plan.count == 1 { "row" } else { "rows" };
                            description = format!(
                                "Append {} {unit} in one transaction. Enter or Esc cancels.",
                                plan.count
                            );
                            (" Confirm CSV import ", description.as_str(), " y  Import ")
                        }
                    };
                    self.review_sql(&mut review.body, r, title, scope, button);
                }
                return;
            }
            Dialog::Cell(d) => (
                " Edit cell ",
                format!(
                    "{}\n{}\n\nOld   {}\nNew   {}\n\n{}",
                    d.destination(),
                    d.label,
                    d.old(),
                    if d.null {
                        "NULL".into()
                    } else {
                        format!("{}▏", d.text)
                    },
                    if d.error.is_empty() {
                        "Ctrl+U clears the value. Ctrl+N toggles SQL NULL."
                    } else {
                        d.error
                    }
                ),
                " Enter  Review ",
                if d.error.is_empty() { CYAN } else { GOLD },
            ),
            Dialog::Write(change) => (
                " Confirm cell update ",
                format!(
                    "{}\n{}\n\nEnter or Esc cancels. Scroll with ↑ ↓.",
                    change.draft.destination(),
                    change.plan.review
                ),
                " y  Update ",
                RED,
            ),
            Dialog::History(panel) => return self.history(app, r, panel),
            Dialog::Export(path) => (
                " Export result ",
                format!(
                    "{}\n\nPath    {path}▏\n\nUse .csv, .json or .xlsx. ~/ starts in your home folder.",
                    app.export_scope()
                ),
                " Enter  Export ",
                if app.tab().grid.partial { GOLD } else { CYAN },
            ),
            Dialog::Scripts(menu) => {
                let p = &app.sources[menu.target].profile;
                let hint = if menu.job.is_some() {
                    "Reading metadata…"
                } else {
                    menu.error
                        .unwrap_or("Open in a new query tab without running SQL.")
                };
                let body = format!(
                    "{} · {} · {}:{} / {}\n{}\n\n{hint}",
                    p.environment,
                    p.name,
                    p.host,
                    p.port,
                    p.database,
                    menu.object.label()
                );
                (
                    " Script as ",
                    body,
                    " Esc  Close ",
                    env_color(&p.environment),
                )
            }
            Dialog::Metadata(_) => {
                if let Some(Dialog::Metadata(panel)) = &mut app.dialog {
                    self.metadata(panel, r);
                }
                return;
            }
            Dialog::Syntax(text) => (
                " ScriptDom · Local syntax ",
                text.clone(),
                " Enter Close ",
                GOLD,
            ),
            Dialog::Quick(p) => (
                " Quick Query ",
                display_text(&format!(
                    "{} · {} / {}\nReading {}…",
                    p.profile.environment, p.profile.name, p.profile.database, p.file
                )),
                " Enter Cancel ",
                CYAN,
            ),
            Dialog::Sqlcmd(_) => (
                " SQLCMD ",
                "Reading scripts… No SQL sent.".into(),
                " Enter Cancel ",
                CYAN,
            ),
            Dialog::SqlcmdError(error) => (
                " SQLCMD · No SQL sent ",
                display_text(error),
                " Enter Close ",
                RED,
            ),
            Dialog::Sql(pending) => (
                " SQL Server · Local analysis ",
                if pending.format {
                    "Formatting SQL…"
                } else {
                    "Finding the current statement…"
                }
                .into(),
                " Enter  Cancel ",
                CYAN,
            ),
            Dialog::Checking(_) => (
                " Export result ",
                "Checking destination…".into(),
                " Cancel ",
                CYAN,
            ),
            Dialog::Overwrite(dest) => (
                " Replace existing file? ",
                format!(
                    "{}\n\n{}\n\nThis will replace the file. Enter or Esc cancels.",
                    app.export_scope(),
                    dest.path.display()
                ),
                " y  Replace ",
                RED,
            ),
            Dialog::Profiler(_) => {
                if let Some(Dialog::Profiler(panel)) = &mut app.dialog {
                    self.profiler(r, panel);
                }
                return;
            }
            Dialog::Approve(_) => {
                if let Some(Dialog::Approve(review)) = &mut app.dialog {
                    if review.snapshot.proposal.is_some() {
                        // An agent may append more statements below the fold. Enable
                        // approval only on a page that shows the end of the draft.
                        if let Some(sql) = &review.body.sql {
                            review.body.sql_start = sql.lines.saturating_sub(1);
                        }
                        let estimate = review.snapshot.mode == Mode::Estimate;
                        let (title, scope, submit) = if estimate {
                            (
                                " Agent proposal · Estimated plan ",
                                "Separate session · No execution",
                                " y  Estimate ",
                            )
                        } else if app.sources[app.tabs[app.current].target]
                            .profile
                            .environment
                            == "PROD"
                        {
                            (
                                " Confirm SQL · PROD · Agent proposal ",
                                "New session · Writes can commit!",
                                " y  Run SQL ",
                            )
                        } else {
                            (
                                " Confirm SQL · Agent proposal ",
                                "New session · Writes can commit!",
                                " y  Run SQL ",
                            )
                        };
                        self.review_sql(&mut review.body, r, title, scope, submit);
                        return;
                    }
                    if let Some(control) = review.snapshot.control {
                        use radverk::db::execution::Transaction::*;
                        let (title, scope, submit) = match control {
                            Begin => (
                                " Begin transaction ",
                                "Start a transaction for editor SQL in this tab.",
                                " y  Begin ",
                            ),
                            Commit => (
                                " Commit transaction ",
                                "Save pending changes in this tab's SQL session.",
                                " y  Commit ",
                            ),
                            Rollback => (
                                " Rollback transaction ",
                                "Discard ALL pending changes, including nested transactions.",
                                " y  Rollback ",
                            ),
                        };
                        self.review_sql(&mut review.body, r, title, scope, submit);
                        return;
                    }
                    let scope = review.snapshot.selection.map_or_else(
                        || "Entire script".into(),
                        |(line, col)| format!("Selection from line {line}, column {col}"),
                    );
                    let (title, description, submit) = match review.snapshot.mode {
                        Mode::Run
                            if review.snapshot.limit == radverk::db::execution::RowLimit::Large =>
                        {
                            (
                                " Run large result · Writes can commit! ",
                                format!("{scope} · 100,000 rows/set · 64 MiB total"),
                                " y  Run SQL ",
                            )
                        }
                        Mode::Run => (" Confirm SQL · PROD ", scope, " y  Run SQL "),
                        Mode::Estimate => (
                            " Estimated plan · PROD ",
                            format!("{scope} · Separate session · No execution"),
                            " y  Estimate ",
                        ),
                        Mode::Profile => (
                            " Query Profiler · Run SQL ",
                            format!("Writes can commit! · New session · {scope}"),
                            " y  Profile ",
                        ),
                    };
                    let title = if review.script.is_some() {
                        match review.snapshot.mode {
                            Mode::Run
                                if review.snapshot.limit
                                    == radverk::db::execution::RowLimit::Large =>
                            {
                                " SQLCMD · Run large result · Writes can commit! "
                            }
                            Mode::Run => " SQLCMD · Review execution ",
                            Mode::Estimate => " SQLCMD · Estimated plan ",
                            Mode::Profile => " SQLCMD · Query Profiler ",
                        }
                    } else {
                        title
                    };
                    self.review_sql(&mut review.body, r, title, &description, submit);
                }
                return;
            }
            Dialog::Prod(sql) => (
                " Confirm simulated run · PROD ",
                format!("prod-sql / Demo · PROD\n\n{sql}"),
                " Y  Run simulation ",
                RED,
            ),
            Dialog::Path(save, s) => (
                if *save {
                    " Save SQL as "
                } else {
                    " Open UTF-8 SQL or .sqlproj "
                },
                format!("Path    {s}▏\n\nCtrl+U clears the path."),
                if *save {
                    " Enter  Save "
                } else {
                    " Enter  Open "
                },
                CYAN,
            ),
            Dialog::Objects(panel) => return self.object_search(panel, r),
            Dialog::FindDatabase(s) => (
                " Find database ",
                format!("Name    {s}▏\n\nSearch visible databases."),
                " Enter  Find ",
                CYAN,
            ),
            Dialog::Relations(panel) => return self.relations(app, panel, r),
            Dialog::Server(d) => return self.server_rules(app, d, r),
            Dialog::Filter(s) => (
                " Filter loaded rows ",
                format!("Contains    {s}▏\n\nCtrl+U clears the filter."),
                " Enter  Apply ",
                CYAN,
            ),
            Dialog::Discard(quit)
                if app.tab().query.transaction
                    || *quit && app.tabs.iter().any(|t| t.query.transaction) =>
            {
                (
                    " Open transaction ",
                    format!(
                        "{} will disconnect sessions with open transactions and discard unsaved changes. Review COMMIT or ROLLBACK first.",
                        if *quit {
                            "Quitting"
                        } else {
                            "Closing this tab"
                        }
                    ),
                    " y  Disconnect ",
                    RED,
                )
            }
            Dialog::Discard(quit) => (
                " Discard unsaved SQL? ",
                if *quit {
                    "Quit and lose all edits?"
                } else {
                    "Close this tab and lose its edits?"
                }
                .into(),
                " Y  Discard ",
                GOLD,
            ),
            Dialog::Help(_) => {
                if let Some(Dialog::Help(panel)) = &mut app.dialog {
                    self.help(panel, r);
                }
                return;
            }
        };
        let w = (r.width - 6).min(76);
        let p = Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let lines = p.line_count(w - 6);
        let h = (lines + 6).min((r.height - 2) as usize) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(color))
                .title(title),
            b,
        );
        app.dialog_scroll = app
            .dialog_scroll
            .min(lines.saturating_sub((h - 6) as usize) as u16);
        self.f.render_widget(
            p.scroll((app.dialog_scroll, 0)),
            Rect::new(b.x + 3, b.y + 2, w - 6, h - 6),
        );
        let y = b.bottom() - 3;
        self.button(
            if matches!(dialog, Dialog::Write(_) | Dialog::Csv(_)) {
                b.x + 26
            } else {
                b.right() - 3 - action.width() as u16
            },
            y,
            action,
            ink(color).bold(),
            Confirm,
        );
        if matches!(dialog, Dialog::Transactions) {
            use radverk::db::execution::Transaction::*;
            let mut x = b.x + 3;
            for &action in app.tab().transaction_state().actions() {
                let label = match action {
                    Begin => " b Begin ",
                    Commit => " c Commit ",
                    Rollback => " r Rollback ",
                };
                self.button(x, y, label, ink(CYAN).bold(), ReviewTransaction(action));
                x += label.len() as u16 + 2;
            }
        } else if let Dialog::Scripts(menu) = dialog {
            let mut x = b.x + 3;
            for &action in menu.choices() {
                let label = format!(
                    " {}  {} ",
                    crate::scripting::Menu::shortcut(action),
                    action.label()
                );
                let color = if action == radverk::db::script::Script::Drop {
                    RED
                } else {
                    CYAN
                };
                self.button(x, y, &label, ink(color).bold(), Generate(action));
                x += label.len() as u16 + 2;
            }
        } else {
            self.button(
                b.x + 3,
                y,
                if matches!(dialog, Dialog::Summary(..) | Dialog::Syntax(_)) {
                    " Esc Close "
                } else {
                    " Esc  Cancel "
                },
                selected(),
                Dismiss,
            );
            if let Dialog::Cell(d) = dialog {
                self.button(b.x + 20, y, " Clear ", ink(CYAN), ClearValue);
                self.button(
                    b.x + 29,
                    y,
                    if d.null { " Use value " } else { " Set NULL " },
                    ink(CYAN),
                    ToggleNull,
                );
            }
        }
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let (w, h) = (area.width, area.height);
    f.buffer_mut().set_style(area, ink(FG));
    app.hits.clear();
    app.too_small = w < 80 || h < 24;
    if app.too_small {
        if let Some(Dialog::Database(form)) = &mut app.dialog {
            form.can_approve = false;
        }
        if let Some(review) = app.dialog.as_mut().and_then(Dialog::review) {
            review.can_approve = false;
        }
        f.render_widget(
            Paragraph::new("radverk\nResize to 80 × 24 or larger").style(ink(GOLD)),
            area,
        );
        return;
    }
    let mut canvas = Canvas {
        f,
        hits: HitTargets(std::mem::take(&mut app.hits)),
    };
    let main = h - 3;
    app.arrange(Rect::new(0, 0, w, main));
    for (i, title) in ["Connections", "Objects", "Queries", "Query", "Results"]
        .iter()
        .enumerate()
    {
        if !app.panels[i].is_empty() {
            canvas.panel(
                app.panels[i],
                i,
                app.focus,
                if i == 1 && app.databases.is_some() {
                    "Databases"
                } else {
                    title
                },
            )
        }
    }
    let [connections, objects, queries, editor, results] = app.panels;
    if !app.maximized {
        canvas.split_handles(app);
    }
    if !connections.is_empty() {
        canvas.connections(app, connections);
    }
    if !objects.is_empty() {
        canvas.objects(app, objects);
    }
    if !queries.is_empty() {
        canvas.queries(app, queries);
    }
    if !editor.is_empty() {
        canvas.editor(app);
    }
    if !results.is_empty() {
        canvas.results(app);
    }
    canvas.footer(app, Rect::new(0, main, w, 3));
    canvas.popup(app, area);
    app.hits = canvas.hits.0;
}
