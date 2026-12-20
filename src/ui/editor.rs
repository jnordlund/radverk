use super::*;

fn tab_caption(app: &App, index: usize, width: u16, show_env: bool) -> String {
    let tab = &app.tabs[index];
    let dirty = if tab.editor.dirty() { " *" } else { "" };
    let env = if show_env && app.environment(tab.target) == Environment::Prod {
        " PROD"
    } else {
        ""
    };
    let available = width.saturating_sub((dirty.len() + env.len()) as u16);
    let mut name = app.tab_label(index);
    // Number ambiguous labels without hiding the dirty or PROD indicators.
    let repeated = tab.file.as_ref().is_some_and(|doc| {
        app.tabs
            .iter()
            .enumerate()
            .any(|(i, other)| i != index && other.file.as_ref().is_some_and(|f| f.path == doc.path))
    });
    if repeated || (name.width() > usize::from(available) && name.contains('/')) {
        name = format!("#{} {name}", index + 1);
    }
    format!("{}{dirty}{env}", clip(&name, available))
}

impl Canvas<'_, '_> {
    pub(super) fn queries(&mut self, app: &App, c: Rect) {
        if app.tabs.len() > (c.height - 2) as usize {
            self.button(c.right() - 14, c.y, " ↑ ", ink(CYAN), ScrollTabs(-1));
            self.button(c.right() - 11, c.y, " ↓ ", ink(CYAN), ScrollTabs(1));
        }
        self.button(c.right() - 8, c.y, " + ", ink(MINT).bold(), New);
        self.button(c.right() - 5, c.y, " × ", ink(DIM), Close);
        let height = (c.height - 2) as usize;
        let start = (app.tab_cursor + 1).saturating_sub(height);
        for (j, tab) in app.tabs.iter().enumerate().skip(start).take(height) {
            let marker = if tab.job.is_some()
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
            };
            let width = c.width.saturating_sub(5 + marker.width() as u16);
            let label = format!("{marker} {}", tab_caption(app, j, width, true));
            let style = if app.focus == Pane::Queries && j == app.tab_cursor {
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

    // With the Queries list hidden, the endpoint can crowd the active file
    // out of the header. The layout bar has room unless it shows a syntax error.
    pub(super) fn name_in_layout_bar(app: &App) -> bool {
        app.live()
            && !app.maximized
            && app.panels[Pane::Queries.index()].is_empty()
            && !(app.focus == Pane::Editor && app.syntax.current().is_some())
    }

    pub(super) fn query_name(&mut self, app: &App, x: u16, y: u16, width: u16) {
        let name = tab_caption(app, app.current, width.saturating_sub(2), false);
        self.put(x, y, width, &format!(" {name} "), ink(DIM));
    }

    pub(super) fn query_header(&mut self, app: &App, r: Rect) -> Action {
        let (target, color, marker) = if let Some(source) = app.sources.get(app.tab().target) {
            let p = &source.profile;
            let marker = app.connections.marker(p);
            (
                format!(
                    " {}{} / {} · {} · {} ",
                    if marker.is_some() { "◆ " } else { "" },
                    p.environment,
                    app.tab().query.database.as_ref().unwrap_or(&p.database),
                    p.endpoint(),
                    p.name
                ),
                env_color(p.environment),
                marker,
            )
        } else {
            let env = app.environment(app.tab().target);
            (format!(" {env} / Demo "), env_color(env), None)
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
        if x > name_x + 5 && !Self::name_in_layout_bar(app) {
            self.query_name(app, name_x, r.y, x - name_x - 1);
        }
        action
    }

    pub(super) fn editor(&mut self, app: &mut App) {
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

    pub(super) fn completions(&mut self, app: &App, r: Rect) {
        let e = &app.tab().editor;
        if !app.editing || e.choices.is_empty() {
            return;
        }
        let Some(p) = e.cursor() else { return };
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
}
