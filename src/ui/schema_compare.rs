use super::*;
use crate::schema_compare::{
    Command as C, Panel,
    Stage::{Changes, Databases, Detail, Profiles, Save, Script, Setup},
};

impl Modal for kind::Schema {
    type State = Box<crate::schema_compare::Panel>;
    type Screen = crate::schema_compare::Stage;
    const SCREEN: ScreenKey<Self> = |p, _| p.stage;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> =
        |_, d, _, _| Some(SchemaCommand(crate::schema_compare::Command::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| match action {
        SchemaCommand(cmd) if p.command(cmd) => ModalOutcome::Close,
        _ => ModalOutcome::Keep,
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.schema_compare(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn schema_compare(&mut self, p: &mut Panel, r: Rect) {
        let w = (r.width - 4).min(124);
        let h = (r.height - 2).min(42);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let end = b.bottom() - 2;
        let width = w - 4;
        let title = match p.stage {
            Setup if p.package.is_some() => " DACPAC · Source → Target ",
            Setup => " Live schema compare · Source → Target ",
            Profiles => " Choose saved profile ",
            Databases => " Choose database ",
            Changes => " Schema differences · Source → Target ",
            Detail => " Object definitions ",
            Script => " Review target SQL ",
            Save => " Save target SQL ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        for (i, (side, profile)) in [("Source", Some(&p.source)), ("Target", p.target.as_ref())]
            .into_iter()
            .enumerate()
        {
            let line = y + i as u16 * 2;
            let color = if i == 0 { CYAN } else { MINT };
            self.put(x, line, 8, side, ink(color).bold());
            if i == 0
                && let Some(file) = &p.package
            {
                self.put(
                    x + 8,
                    line,
                    width - 8,
                    "Trusted DACPAC · read only",
                    ink(CYAN),
                );
                self.put(
                    x + 8,
                    line + 1,
                    width - 8,
                    &input_tail(&display_text(&file.to_string_lossy()), (width - 8) as usize),
                    ink(FG),
                );
                continue;
            }
            if let Some(profile) = profile {
                let name = format!(
                    "{} · {} · {}",
                    profile.environment,
                    profile.endpoint(),
                    profile.name
                );
                self.put(
                    x + 8,
                    line,
                    width - 8,
                    &clip(&display_text(&name), width - 8),
                    ink(if profile.environment == Environment::Prod {
                        RED
                    } else {
                        FG
                    })
                    .bold(),
                );
                self.put(
                    x + 8,
                    line + 1,
                    width - 8,
                    &clip(&display_text(&profile.database), width - 8),
                    ink(color).bold(),
                );
            } else {
                self.put(x + 8, line, width - 8, "Choose a target database", ink(DIM));
            }
        }
        if p.busy() {
            self.put(x, y + 6, width, p.progress, ink(MINT).bold());
            if p.stage != Save {
                self.button(x, end, " F6 Cancel ", ink(CYAN), SchemaCommand(C::Back));
            }
            return;
        }
        self.button(
            x,
            end,
            if p.stage == Setup {
                " Esc Close "
            } else {
                " Esc Back "
            },
            ink(CYAN),
            SchemaCommand(C::Back),
        );
        self.put(x, end - 1, width, &clip(p.message, width), ink(GOLD));
        let body = y + 5;
        match p.stage {
            Setup => {
                self.put(
                    x,
                    body,
                    width,
                    "Compare the source schema with the target.",
                    ink(FG).bold(),
                );
                self.put(
                    x,
                    body + 2,
                    width,
                    "Read only · No SQL will be applied.",
                    ink(MINT),
                );
                self.put(
                    x,
                    body + 3,
                    width,
                    "Definitions and generated SQL may contain sensitive text.",
                    ink(GOLD),
                );
                self.put(
                    x,
                    body + 5,
                    width,
                    "Requires the DacFx helper and access to both schemas.",
                    ink(DIM),
                );
                self.diagnostic_toggle(x, body + 7, p.diagnose, SchemaCommand(C::Diagnostics));
                if !p.message.is_empty()
                    && let Some(detail) = p.diagnostics.detail()
                {
                    self.diagnostic(x, body + 9, width, detail);
                }
                if p.package.is_none() {
                    self.button(
                        x + 12,
                        end,
                        " a Source ",
                        ink(CYAN),
                        SchemaCommand(C::Choose(false)),
                    );
                    self.button(
                        x + 24,
                        end,
                        " b Target ",
                        ink(CYAN),
                        SchemaCommand(C::Choose(true)),
                    );
                    if p.target.is_some() {
                        self.button(x + 36, end, " w Swap ", ink(CYAN), SchemaCommand(C::Swap));
                    }
                }
                self.button(
                    b.right() - 20,
                    end,
                    if p.target.is_some() {
                        " Enter Compare "
                    } else {
                        " Enter Target "
                    },
                    selected(),
                    SchemaCommand(C::Accept),
                );
            }
            Profiles | Databases => {
                let heading = if p.stage == Profiles {
                    "Profile".to_string()
                } else {
                    format!("Database on {}", p.profile())
                };
                self.put(
                    x,
                    body,
                    width,
                    &clip(
                        &display_text(&format!("{heading} for {} · Type to filter", p.picking())),
                        width,
                    ),
                    ink(CYAN).bold(),
                );
                self.put(
                    x,
                    body + 1,
                    width,
                    &format!("› {}▏", input_tail(&p.text, width as usize - 4)),
                    ink(FG),
                );
                p.page = (end - body - 5) as usize;
                let start = p
                    .selected
                    .saturating_sub(p.page / 2)
                    .min(p.choices.len().saturating_sub(p.page));
                for i in start..(start + p.page).min(p.choices.len()) {
                    self.item(
                        b,
                        body + 3 + (i - start) as u16,
                        &display_text(&p.choice(i)),
                        if i == p.selected { selected() } else { ink(FG) },
                        SchemaCommand(C::Select(i)),
                    );
                }
                if p.choices.is_empty() {
                    self.put(x, body + 3, width, "No matches", ink(DIM));
                }
                self.button(
                    b.right() - 19,
                    end,
                    " Enter Choose ",
                    selected(),
                    SchemaCommand(C::Accept),
                );
            }
            Changes => {
                if p.changes.is_empty() {
                    self.put(
                        x,
                        body,
                        width,
                        "No schema differences found.",
                        ink(MINT).bold(),
                    );
                    return;
                }
                for (offset, label, on, cmd) in [
                    (0, "/ Filter", p.filtering, C::Filter),
                    (10, "F2 Risk", p.risk_only, C::Risk),
                    (19, "F3 Included", p.included_only, C::Included),
                    (32, "F4 Clear", false, C::Clear),
                ] {
                    self.button(
                        x + offset,
                        body + 1,
                        label,
                        if on { selected() } else { ink(CYAN) },
                        SchemaCommand(cmd),
                    );
                }
                self.put(
                    x + 42,
                    body + 1,
                    width.saturating_sub(42),
                    &format!(
                        "{} · {}{}",
                        p.visible.len(),
                        display_text(&p.needle),
                        if p.filtering { "▏" } else { "" }
                    ),
                    ink(FG),
                );
                let included = p.changes.iter().filter(|d| d.included).count();
                self.put(
                    x,
                    body,
                    width,
                    &format!(
                        "{included}/{} included · ! possible data loss · ~ grouped",
                        p.changes.len()
                    ),
                    ink(GOLD),
                );
                self.put(
                    x,
                    body + 2,
                    width,
                    "Use   Action    Type            Schema / object",
                    ink(CYAN).bold(),
                );
                p.page = (end - body - 6) as usize;
                let start = p
                    .visible
                    .binary_search(&p.selected)
                    .unwrap_or_default()
                    .saturating_sub(p.page / 2)
                    .min(p.visible.len().saturating_sub(p.page));
                for (row, &i) in p.visible.iter().skip(start).take(p.page).enumerate() {
                    let c = &p.changes[i];
                    let risk = c.risk();
                    let line = format!(
                        "[{}]{}{} {:<9} {:<15} {}",
                        if c.included { "x" } else { " " },
                        if risk { "!" } else { " " },
                        if c.selectable { " " } else { "~" },
                        c.action,
                        clip(&c.kind, 14),
                        display_text(&c.name)
                    );
                    let style = if p.selected == i {
                        selected()
                    } else {
                        ink(if !c.included {
                            DIM
                        } else if risk {
                            GOLD
                        } else {
                            FG
                        })
                    };
                    self.item(
                        b,
                        body + 3 + row as u16,
                        &line,
                        style,
                        SchemaCommand(C::Select(i)),
                    );
                }
                self.put(
                    x,
                    end - 2,
                    width,
                    &if p.visible.is_empty() {
                        "No matches".into()
                    } else {
                        clip(&display_text(&p.changes[p.selected].name), width)
                    },
                    ink(DIM),
                );
                self.button(
                    x + 12,
                    end,
                    " Space Toggle ",
                    ink(CYAN),
                    SchemaCommand(C::Toggle),
                );
                self.button(
                    x + 28,
                    end,
                    " Enter Inspect ",
                    ink(CYAN),
                    SchemaCommand(C::Accept),
                );
                self.button(
                    b.right() - 18,
                    end,
                    " g Review SQL ",
                    selected(),
                    SchemaCommand(C::Generate),
                );
            }
            Detail | Script => {
                let heading = if p.stage == Script {
                    if p.destructive {
                        "! Possible data loss · Review target SQL · No changes applied.".into()
                    } else {
                        "Review before use · No changes applied.".into()
                    }
                } else {
                    display_text(&p.changes[p.selected].name)
                };
                self.put(x, body, width, &clip(&heading, width), ink(GOLD).bold());
                p.page = (end - body - 3) as usize;
                p.scroll = p.scroll.min(p.preview.lines.saturating_sub(p.page));
                for (i, (_, line)) in p.preview.page(p.scroll, p.page).enumerate() {
                    self.put(
                        x,
                        body + 1 + i as u16,
                        width,
                        line,
                        ink(if matches!(line, "SOURCE" | "TARGET") {
                            CYAN
                        } else {
                            FG
                        }),
                    );
                }
                self.put(
                    x + 13,
                    end,
                    32,
                    &format!("↑ ↓ Scroll · {} / {}", p.scroll + 1, p.preview.lines),
                    ink(DIM),
                );
                if p.stage == Script {
                    self.button(
                        b.right() - 17,
                        end,
                        " s Save SQL ",
                        selected(),
                        SchemaCommand(C::Save),
                    );
                }
            }
            Save => {
                self.put(
                    x,
                    body,
                    width,
                    "New .sql file · Existing files are never replaced.",
                    ink(FG),
                );
                self.put(
                    x,
                    body + 2,
                    width,
                    &format!("› {}▏", input_tail(&p.text, width as usize - 4)),
                    ink(CYAN),
                );
                self.put(
                    x,
                    body + 4,
                    width,
                    "Review destructive operations before running SQL elsewhere.",
                    ink(GOLD),
                );
                self.button(
                    b.right() - 19,
                    end,
                    " Enter Save ",
                    selected(),
                    SchemaCommand(C::Accept),
                );
            }
        }
    }
}
