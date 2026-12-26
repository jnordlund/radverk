use super::*;
use crate::designer::{Command as C, Panel, Stage};

impl Modal for kind::Designer {
    type State = Box<crate::designer::Panel>;
    type Screen = (Stage, bool, bool, bool);
    const SCREEN: ScreenKey<Self> =
        |p, _| (p.stage, p.table.existing(), p.preview.is_some(), p.copying);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(DesignCommand(crate::designer::Command::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let DesignCommand(cmd) = action {
            app.design_action(cmd);
        }
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.designer(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn designer(&mut self, p: &mut Panel, r: Rect) {
        let w = (r.width - 4).min(106);
        let h = (r.height - 2).min(if p.stage == Stage::List { 38 } else { 22 });
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        let end = b.bottom() - 2;
        let title = match p.stage {
            Stage::Choose => " Table designer ",
            Stage::Name if p.copying => " Table designer · Copy structure ",
            Stage::Name => " Table designer · Table name ",
            Stage::Column if p.edit == p.table.columns.len() => " Table designer · Add column ",
            Stage::Column => " Table designer · Edit column ",
            Stage::List => " Table designer · Columns ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        let profile = &p.profile;
        self.put(
            x,
            y,
            width,
            &clip(
                &display_text(&format!(
                    "{} · {} · {}",
                    profile.environment, profile.name, profile.database
                )),
                width,
            ),
            ink(env_color(profile.environment)).bold(),
        );
        if p.busy() {
            self.put(
                x,
                y + 3,
                width,
                "Loading column and constraint metadata…",
                ink(FG),
            );
            self.button(x, end, " F6 Cancel ", ink(CYAN), DesignCommand(C::Back));
            return;
        }
        let name = if p.stage == Stage::Choose {
            p.object
                .as_ref()
                .map(|o| format!("Selected   {}", o.label()))
                .unwrap_or_else(|| "Select a table in Objects to edit it.".into())
        } else if p.stage == Stage::Name && p.copying {
            format!("From {} · New table without data", p.table.qualified())
        } else if p.stage == Stage::Name {
            "Enter names without SQL quoting.".into()
        } else {
            format!(
                "{}  {}",
                if p.table.existing() {
                    "ALTER"
                } else {
                    "CREATE"
                },
                p.table.qualified()
            )
        };
        self.put(
            x,
            y + 1,
            width,
            &clip(&display_text(&name), width),
            ink(FG).bold(),
        );
        self.button(
            x,
            end,
            if matches!(p.stage, Stage::Choose | Stage::List) {
                " Esc Close "
            } else {
                " Esc Back "
            },
            ink(CYAN),
            DesignCommand(C::Back),
        );
        self.put(x, end - 1, width, &clip(p.error, width), ink(RED).bold());
        match p.stage {
            Stage::Choose => {
                self.put(
                    x,
                    y + 4,
                    width,
                    "Design a table and open the SQL in a new query tab.",
                    ink(FG),
                );
                self.put(x, y + 6, width, "No changes are applied here.", ink(MINT));
                self.button(
                    x,
                    y + 9,
                    " n  New table ",
                    selected(),
                    DesignCommand(C::New),
                );
                if p.object.is_some() {
                    self.button(
                        x + 20,
                        y + 9,
                        " e  Edit selected ",
                        ink(CYAN).bold(),
                        DesignCommand(C::Load),
                    );
                }
            }
            Stage::List => {
                let cols = &p.table.columns;
                let pk = p.table.primary_key();
                let key = if pk.is_empty() {
                    "No primary key".into()
                } else {
                    format!("Primary key  {pk}")
                };
                self.put(x, y + 2, width - 14, &clip(&key, width - 14), ink(DIM));
                self.put(
                    x,
                    y + 4,
                    width,
                    "    Column               Type               Null  ID  PK   Default",
                    ink(CYAN).bold(),
                );
                let tools = y + 3;
                self.button(
                    x,
                    tools,
                    "F4 SQL",
                    ink(CYAN),
                    DesignCommand(C::TogglePreview),
                );
                if !cols.is_empty() {
                    self.button(
                        x + 8,
                        tools,
                        "F9 Copy",
                        ink(CYAN),
                        DesignCommand(C::CopyTable),
                    );
                }
                self.button(x + 17, tools, "Undo", ink(CYAN), DesignCommand(C::Undo));
                self.button(x + 23, tools, "Redo", ink(CYAN), DesignCommand(C::Redo));
                if !p.table.existing()
                    && let Some(c) = cols.get(p.selected)
                {
                    use radverk::db::designer::IndexRole::*;
                    let index = match c.index {
                        Off => "Off",
                        Asc => "ASC",
                        Desc => "DESC",
                        Include => "INCLUDE",
                    };
                    self.button(
                        x + 29,
                        tools,
                        if c.unique { "F7 UQ ✓" } else { "F7 UQ –" },
                        ink(CYAN),
                        DesignCommand(C::Unique),
                    );
                    self.button(
                        x + 39,
                        tools,
                        &format!("F8 Index {index}"),
                        ink(CYAN),
                        DesignCommand(C::Index),
                    );
                    self.button(
                        x + 57,
                        tools,
                        "↑ Up",
                        ink(CYAN),
                        DesignCommand(C::Reorder(-1)),
                    );
                    self.button(
                        x + 63,
                        tools,
                        "↓ Down",
                        ink(CYAN),
                        DesignCommand(C::Reorder(1)),
                    );
                }
                let space = end - y - 9;
                p.page = space as usize;
                if let Some(doc) = &p.preview {
                    let lines = space / 2;
                    p.page -= (lines + 1) as usize;
                    p.offset = p.offset.min(doc.lines.saturating_sub(lines as usize));
                    let row = end - 4 - lines;
                    self.put(
                        x,
                        row - 1,
                        width,
                        &format!("SQL draft · {}/{} · PgUp / PgDn", p.offset + 1, doc.lines),
                        ink(MINT),
                    );
                    self.button(
                        x + 37,
                        row - 1,
                        "↑ SQL",
                        ink(CYAN),
                        DesignCommand(C::ScrollSql(-4)),
                    );
                    self.button(
                        x + 45,
                        row - 1,
                        "↓ SQL",
                        ink(CYAN),
                        DesignCommand(C::ScrollSql(4)),
                    );
                    for (i, (_, line)) in doc.page(p.offset, lines as usize).enumerate() {
                        self.put(x, row + i as u16, width, line, ink(FG));
                    }
                }
                let start = p
                    .selected
                    .saturating_sub(p.page / 2)
                    .min(cols.len().saturating_sub(p.page));
                for (i, c) in cols.iter().enumerate().skip(start).take(p.page) {
                    let flag = if c.dropped {
                        "DEL"
                    } else if p.table.risk(i) {
                        " ! "
                    } else if !p.table.loaded(i) {
                        " + "
                    } else {
                        "   "
                    };
                    let mut line = String::new();
                    for (s, n) in [
                        (flag, 4),
                        (&*c.name, 21),
                        (&*c.datatype, 19),
                        (if c.nullable { "Yes" } else { "No" }, 6),
                        (if c.identity { "Y" } else { "·" }, 4),
                        (if c.primary { "Y" } else { "·" }, 5),
                    ] {
                        let cell = clip(s, n - 1);
                        line.push_str(&cell);
                        line.push_str(&" ".repeat(n as usize - cell.width()));
                    }
                    line.push_str(&c.default);
                    self.item(
                        b,
                        y + 5 + (i - start) as u16,
                        &line,
                        if i == p.selected {
                            selected()
                        } else if c.dropped {
                            ink(RED)
                        } else if !p.table.loaded(i) {
                            ink(MINT)
                        } else if p.table.original_column(i) != Some(c) {
                            ink(GOLD)
                        } else {
                            ink(FG)
                        },
                        DesignCommand(C::Select(i)),
                    );
                }
                if cols.is_empty() {
                    self.put(
                        x,
                        y + 6,
                        width,
                        "Press a to add the first column.",
                        ink(DIM),
                    );
                }
                if let Some(c) = cols.get(p.selected) {
                    self.put(
                        x,
                        end - 4,
                        width,
                        &clip(
                            &format!("{} / {}  {}", p.selected + 1, cols.len(), c.name),
                            width,
                        ),
                        ink(DIM),
                    );
                }
                if let Some(c) = cols.get(p.selected) {
                    if !c.dropped {
                        self.button(
                            x + width - 14,
                            y + 2,
                            " d Duplicate ",
                            ink(CYAN),
                            DesignCommand(C::Duplicate),
                        );
                    }
                    if let Some(old) = p.table.original_column(p.selected).filter(|old| *old != c) {
                        let summary = |c: &radverk::db::designer::Column| {
                            format!(
                                "{} {} {}",
                                c.name,
                                c.datatype,
                                if c.nullable { "NULL" } else { "NOT NULL" }
                            )
                        };
                        self.put(
                            x,
                            end - 3,
                            width,
                            &clip(
                                &format!(
                                    "{} → {}",
                                    summary(old),
                                    if c.dropped {
                                        "DROP".to_string()
                                    } else {
                                        summary(c)
                                    }
                                ),
                                width,
                            ),
                            ink(GOLD),
                        );
                    }
                }
                let risky = (0..cols.len()).any(|i| p.table.risk(i));
                let hint = if risky {
                    "! Possible data loss or constraint changes. Review SQL carefully."
                } else if p.table.additive_only {
                    "Dependencies detected · Only new columns can be edited."
                } else if p.table.existing() {
                    "Existing keys and identities are protected."
                } else if p.table.copied() {
                    "Structure only · No data, foreign keys, checks or source indexes."
                } else {
                    "New query only · Nothing runs automatically."
                };
                self.put(x, end - 2, width, hint, ink(if risky { GOLD } else { DIM }));
                if !p.table.existing() {
                    self.button(
                        b.right() - 13,
                        y + 1,
                        " t Rename ",
                        ink(CYAN),
                        DesignCommand(C::Name),
                    );
                }
                self.button(x + 12, end, " a Add ", ink(CYAN), DesignCommand(C::Add));
                if let Some(c) = cols.get(p.selected) {
                    self.button(
                        x + 20,
                        end,
                        " Enter Edit ",
                        ink(CYAN),
                        DesignCommand(C::Edit),
                    );
                    self.button(
                        x + 33,
                        end,
                        if c.dropped {
                            " Del Restore "
                        } else {
                            " Del Remove "
                        },
                        ink(GOLD),
                        DesignCommand(C::Remove),
                    );
                }
                self.button(
                    b.right() - 18,
                    end,
                    " g Review SQL ",
                    selected(),
                    DesignCommand(C::Generate),
                );
            }
            Stage::Name | Stage::Column => {
                let c = &p.draft;
                let yes = |v: bool| if v { "[x]" } else { "[ ]" };
                let fields: &[(&str, &str)] = if p.stage == Stage::Name {
                    &[("Schema", &p.names[0]), ("Table", &p.names[1])]
                } else {
                    &[
                        ("Name", &c.name),
                        ("Type", &c.datatype),
                        ("Nullable", yes(c.nullable)),
                        ("Identity", yes(c.identity)),
                        ("Default", &c.default),
                        ("Primary key", yes(c.primary)),
                    ]
                };
                for (i, (label, value)) in fields.iter().enumerate() {
                    let row = y + 3 + i as u16 * 2;
                    let locked = p.locked(i);
                    let active = i == p.field;
                    let input = !locked && (p.stage == Stage::Name || matches!(i, 0 | 1 | 4));
                    let style = if active {
                        selected()
                    } else if locked {
                        ink(DIM)
                    } else {
                        ink(FG).bg(ROW)
                    };
                    self.put(x, row, 13, label, ink(if active { MINT } else { FG }));
                    let area = Rect::new(x + 13, row, width - 13, 1);
                    self.f.buffer_mut().set_style(area, style);
                    let cursor = if active && input {
                        "▏"
                    } else if locked {
                        "  · locked"
                    } else {
                        ""
                    };
                    let text = input_tail(value, (area.width - 3) as usize);
                    self.put(area.x, row, area.width, &format!(" {text}{cursor}"), style);
                    if !locked {
                        self.hits
                            .push((Rect::new(x, row, width, 1), DesignCommand(C::Field(i))));
                    }
                }
                if p.copying {
                    self.put(
                        x,
                        y + 8,
                        width,
                        "Copies columns, simple defaults and primary key. No data.",
                        ink(GOLD),
                    );
                    self.put(
                        x,
                        y + 9,
                        width,
                        "Identity restarts at 1. Review keys and dependencies.",
                        ink(GOLD),
                    );
                    self.put(
                        x,
                        y + 10,
                        width,
                        "Source indexes, checks, relationships and triggers are omitted.",
                        ink(GOLD),
                    );
                }
                if p.stage == Stage::Column && !p.locked(1) {
                    self.button(
                        x,
                        y + 14,
                        "F2 Cycle type",
                        ink(CYAN),
                        DesignCommand(C::Type),
                    );
                }
                let hint = match (p.stage, p.field) {
                    (Stage::Column, 1) => {
                        "Examples   int   nvarchar(80)   decimal(12,2)   datetime2(3)"
                    }
                    (Stage::Column, 4) => "Examples   0   N'Pending'   GETDATE()   NEWID()",
                    (Stage::Column, 3) => "New identity columns start at 1 and increment by 1.",
                    (Stage::Column, 5) => {
                        "Select multiple columns for a composite key in column order."
                    }
                    _ => "Tab / Shift+Tab  Move     Ctrl+U  Clear",
                };
                self.put(x, end - 3, width, hint, ink(DIM));
                if p.stage == Stage::Column {
                    self.put(
                        x,
                        end - 2,
                        width,
                        "Space  Toggle checkbox     Tab  Next field",
                        ink(CYAN),
                    );
                }
                self.button(
                    b.right() - 24,
                    end,
                    if p.stage == Stage::Name {
                        " Enter Continue "
                    } else {
                        " Enter Save column "
                    },
                    selected(),
                    DesignCommand(C::Accept),
                );
            }
        }
    }
}
