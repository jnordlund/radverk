use super::*;
use crate::workspace::Node;

impl Canvas<'_, '_> {
    pub(super) fn objects(&mut self, app: &App, b: Rect) {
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
                for (j, col) in cols.iter().enumerate().skip(app.column_offset).take(space) {
                    if space > 1 && j + 1 == space + app.column_offset && cols.len() > j + 1 {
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

    fn live_objects(&mut self, app: &App, b: Rect) {
        let source = &app.sources[app.target];
        let height = (b.height - 2) as usize;
        if app.databases.is_some() {
            self.button(b.right() - 6, b.y, " Back", ink(CYAN), ListDatabases);
        } else {
            self.button(b.right() - 8, b.y, " d DBs ", ink(CYAN), ListDatabases);
        }
        if let Some(dbs) = &app.databases
            && !dbs.entries.is_empty()
        {
            if app.focus == Pane::Objects && b.width >= 24 {
                let tools = if b.width >= 30 { "M Tools" } else { "M" };
                self.button(
                    b.right() - 6 - tools.len() as u16,
                    b.y,
                    tools,
                    ink(CYAN),
                    ContextMenu,
                );
            }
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
        if app.databases.is_none()
            && !source.retired
            && source.status.to_ascii_lowercase().contains("certificate")
        {
            self.button(
                b.x + 1,
                b.bottom() - 1,
                if b.width >= 24 {
                    " Manage certificate "
                } else {
                    " Manage TLS "
                },
                ink(GOLD).bold(),
                Sidebar(crate::sidebar::Command::Certificate),
            );
        } else if app.databases.is_none() && source.retry_credentials() {
            self.button(
                b.x + 2,
                b.bottom() - 1,
                " R Reload schema ",
                ink(GOLD).bold(),
                RetrySchema(app.target),
            );
        } else if app.databases.is_none() {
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
            let waiting = match &app.databases {
                Some(list) => list.credential_wait(),
                None => source.credential_wait(),
            };
            let status = if let Some(time) = waiting {
                format!(
                    "{}\n{} / 60 s · {}\nYou can keep editing.",
                    crate::query::WAITING_FOR_KEYCHAIN,
                    time.as_secs(),
                    source.profile.name
                )
            } else {
                app.databases
                    .as_ref()
                    .map_or(source.status, |d| d.status)
                    .to_owned()
            };
            self.f.render_widget(
                Paragraph::new(status).wrap(Wrap { trim: true }).style(ink(
                    if waiting.is_some() || source.retry_credentials() {
                        GOLD
                    } else {
                        DIM
                    },
                )),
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
                    Kind::Table => "T ",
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
}
