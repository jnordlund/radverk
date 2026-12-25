use super::*;
use crate::csv_create::{Command as C, DELIMITERS, Panel, Stage};

impl Modal for kind::NewCsv {
    type State = Box<crate::csv_create::Panel>;
    type Screen = Stage;
    const SCREEN: ScreenKey<Self> = |p, _| p.stage;
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Page {
        approval: &mut p.approval,
        can_approve: &mut p.can_approve,
        top: Some(p.scroll),
    };
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_csv);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(CsvCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let CsvCommand(cmd) = action {
            app.csv_action(cmd);
        }
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.new_csv(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn new_csv(&mut self, p: &mut Panel, r: Rect) {
        let w = (r.width - 4).min(106);
        let h = (r.height - 2).min(38);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        let end = b.bottom() - 2;
        let title = match p.stage {
            Stage::File => " File and destination ",
            Stage::Columns => " Preview ",
            Stage::Edit => " Edit column ",
            Stage::Review => " Review ",
            Stage::Done => " Complete ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(format!(" New table from CSV ·{title}")),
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
            let status = match p.stage {
                Stage::File => "Reading CSV…",
                Stage::Review => "Creating table and inserting rows…",
                _ => "Validating every row…",
            };
            self.put(x, y + 3, width, status, ink(CYAN));
            if p.stage != Stage::Review {
                self.button(x, end, " Esc Cancel ", ink(CYAN), CsvCommand(C::Back));
            }
            return;
        }
        let back = if matches!(p.stage, Stage::File | Stage::Done) {
            " Esc Close "
        } else {
            " Esc Back "
        };
        self.button(x, end, back, ink(CYAN), CsvCommand(C::Back));
        self.f.render_widget(
            Paragraph::new(p.error.as_str())
                .style(ink(RED).bold())
                .wrap(Wrap { trim: false }),
            Rect::new(x, end - 2, width, 2),
        );
        if p.stage != Stage::File {
            self.put(
                x,
                y + 1,
                width,
                &clip(
                    &format!("{} rows  →  {}", p.count(), p.table.qualified()),
                    width,
                ),
                ink(FG).bold(),
            );
        }
        match p.stage {
            Stage::File | Stage::Edit => {
                let file = p.stage == Stage::File;
                let yes = |v| if v { "[x]" } else { "[ ]" };
                let fields = if file {
                    vec![
                        ("CSV path", p.fields[0].as_str()),
                        ("Schema", &p.fields[1]),
                        ("New table", &p.fields[2]),
                        ("Delimiter", DELIMITERS[p.delimiter].1),
                        ("Header row", yes(p.header)),
                    ]
                } else {
                    vec![
                        ("Name", p.column.name.as_str()),
                        ("SQL type", &p.column.datatype),
                        ("Allow NULL", yes(p.column.nullable)),
                    ]
                };
                for (i, (label, value)) in fields.iter().enumerate() {
                    let yy = y + 3 + i as u16 * 2;
                    let active = i == p.field;
                    let style = if active { selected() } else { ink(FG) };
                    self.put(
                        x,
                        yy,
                        14,
                        label,
                        if active { ink(MINT).bold() } else { ink(DIM) },
                    );
                    self.hits
                        .push((Rect::new(x, yy, width, 1), CsvCommand(C::Field(i))));
                    if file && i == 3 {
                        self.choice(Rect::new(x + 14, yy, width - 14, 1), value, style, |step| {
                            CsvCommand(C::CycleDelimiter(step))
                        });
                        continue;
                    }
                    let mut value = input_tail(value, (width - 17) as usize);
                    if active && matches!((p.stage, i), (Stage::File, 0..=2) | (Stage::Edit, 0..=1))
                    {
                        value.push('▏');
                    }
                    self.put(x + 14, yy, width - 14, &value, style);
                }
                let hint = if file {
                    "Empty → NULL   \"\" → empty text   UTF-8 · up to 8 MiB"
                } else {
                    radverk::db::edit::create::TYPES
                };
                if file {
                    self.button(
                        x,
                        y + 12,
                        if p.swedish {
                            " F6 Swedish · 12,34 · DD/MM/YYYY "
                        } else {
                            " F6 Standard · 12.34 · YYYY-MM-DD "
                        },
                        ink(CYAN),
                        CsvCommand(C::Field(5)),
                    );
                }
                self.put(x, y + 13, width, hint, ink(FG));
                self.put(
                    x,
                    y + 14,
                    width,
                    if file {
                        "Tab / ↑↓ Move   Ctrl+U Clear   Space or click to change   ← → Delimiter"
                    } else {
                        "Tab / ↑↓ Move    Ctrl+U Clear    Space or click to toggle Allow NULL"
                    },
                    ink(DIM),
                );
                self.button(
                    x + width - 20,
                    end,
                    if file {
                        " Enter Preview "
                    } else {
                        " Enter Save column "
                    },
                    selected(),
                    CsvCommand(C::Accept),
                );
            }
            Stage::Columns => {
                let snapshot = p.snapshot.as_ref().unwrap();
                let n = p.table.columns.len();
                let first = p.selected;
                let shown = n.min((width as usize - 6) / 15);
                let col_width = (width - 6) / shown as u16;
                let left = first / shown * shown;
                self.put(
                    x,
                    y + 3,
                    width,
                    &format!(
                        "Sample · {} rows   Empty → NULL",
                        snapshot.count().min(radverk::db::edit::create::SAMPLE)
                    ),
                    ink(CYAN).bold(),
                );
                self.button(
                    x + 32,
                    y + 3,
                    " F3 Save template ",
                    ink(CYAN),
                    CsvCommand(C::Template(true)),
                );
                self.button(
                    x + 51,
                    y + 3,
                    " F4 Load template ",
                    ink(CYAN),
                    CsvCommand(C::Template(false)),
                );
                for (i, c) in p.table.columns.iter().enumerate().skip(left).take(shown) {
                    let xx = x + 6 + (i - left) as u16 * col_width;
                    self.put(
                        xx,
                        y + 4,
                        col_width,
                        &clip(&c.name, col_width - 1),
                        if i == first {
                            ink(MINT).bold()
                        } else {
                            ink(DIM).bold()
                        },
                    );
                    self.hits
                        .push((Rect::new(xx, y + 4, col_width, 6), CsvCommand(C::Select(i))));
                }
                for (j, (index, row)) in snapshot.sample(p.cell.map(|(r, _)| r)).enumerate() {
                    let yy = y + 5 + j as u16;
                    self.put(x, yy, 5, &format!("{:>5}", index + 1), ink(DIM));
                    for (i, value) in row.iter().enumerate().skip(left).take(shown) {
                        let xx = x + 6 + (i - left) as u16 * col_width;
                        let text = match value {
                            None => "NULL".into(),
                            Some(s) => format!(
                                "{:?}",
                                s.chars().take(col_width as usize).collect::<String>()
                            ),
                        };
                        let style = if p.cell == Some((index, i)) {
                            ink(RED).bold()
                        } else if value.is_none() {
                            ink(GOLD)
                        } else {
                            ink(FG)
                        };
                        self.put(xx, yy, col_width, &clip(&text, col_width - 1), style);
                    }
                }
                self.put(
                    x,
                    y + 10,
                    width,
                    &format!(
                        "     Column                     SQL type             NULL   {}/{}",
                        first + 1,
                        n
                    ),
                    ink(CYAN).bold(),
                );
                let page = (end - y - 13) as usize;
                let start = first.saturating_sub(page / 2).min(n.saturating_sub(page));
                for (i, c) in p.table.columns.iter().enumerate().skip(start).take(page) {
                    let yy = y + 11 + (i - start) as u16;
                    let style = if i == first { selected() } else { ink(FG) };
                    self.put(x, yy, width, &" ".repeat(width as usize), style);
                    self.put(
                        x,
                        yy,
                        5,
                        &if c.dropped {
                            "Skip".to_string()
                        } else {
                            format!("{:>4}", i + 1)
                        },
                        style,
                    );
                    self.put(x + 5, yy, 25, &clip(&c.name, 25), style);
                    self.put(x + 32, yy, 20, &c.datatype, style);
                    self.put(x + 53, yy, 5, if c.nullable { "Yes" } else { "No" }, style);
                    self.hits
                        .push((Rect::new(x, yy, width, 1), CsvCommand(C::Select(i))));
                }
                self.button(
                    x + 12,
                    end,
                    " Enter Edit ",
                    ink(CYAN),
                    CsvCommand(C::Accept),
                );
                self.button(
                    x + 25,
                    end,
                    if p.table.columns[first].dropped {
                        "x Include"
                    } else {
                        "x Skip"
                    },
                    ink(CYAN),
                    CsvCommand(C::Toggle),
                );
                if !p.report.is_empty() {
                    self.button(
                        x + 36,
                        end,
                        "y Errors",
                        ink(GOLD),
                        CsvCommand(C::CopyErrors),
                    );
                }
                self.button(
                    x + width - 24,
                    end,
                    " r Validate & review ",
                    selected(),
                    CsvCommand(C::Review),
                );
            }
            Stage::Review => {
                self.put(
                    x,
                    y + 3,
                    width,
                    "All rows validated · Create and insert in one transaction",
                    ink(MINT),
                );
                let area = Rect::new(x, y + 5, width, end - y - 7);
                let body = Paragraph::new(p.review.as_str())
                    .wrap(Wrap { trim: false })
                    .style(ink(FG));
                let max = body.line_count(width).saturating_sub(area.height as usize) as u16;
                p.scroll = p.scroll.min(max);
                self.f.render_widget(body.scroll((p.scroll, 0)), area);
                p.can_approve = true;
                if max > 0 {
                    self.put(
                        x,
                        end - 1,
                        width,
                        "↑ ↓ Scroll to inspect the full definition",
                        ink(DIM),
                    );
                }
                self.button(
                    // Keep confirmation outside the previous Review button.
                    x + 17,
                    end,
                    " y Create table ",
                    ink(GOLD).bold(),
                    CsvCommand(C::Create),
                );
            }
            Stage::Done => self.put(
                x,
                y + 4,
                width,
                "Table created and all rows imported.",
                ink(MINT).bold(),
            ),
        }
    }
}
