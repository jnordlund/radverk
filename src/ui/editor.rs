use super::*;

fn tab_caption(app: &App, index: usize, width: u16, show_env: bool) -> String {
    let tab = &app.tabs[index];
    let dirty = if tab.editor.dirty() { " *" } else { "" };
    let env = if show_env && app.environment(tab.target) == Environment::Prod {
        " PROD"
    } else {
        ""
    };
    let errors = app.syntax.count(tab);
    let badge = if errors > 0 {
        format!(" !{errors}")
    } else {
        String::new()
    };
    let available = width.saturating_sub((dirty.len() + env.len() + badge.len()) as u16);
    let mut name = app.tab_label(index);
    // Number ambiguous labels without hiding the dirty or PROD indicators.
    let repeated = tab.file.as_ref().is_some_and(|doc| {
        app.tabs
            .iter()
            .enumerate()
            .any(|(i, other)| i != index && other.file.as_ref().is_some_and(|f| f.path == doc.path))
    });
    let clipped = name.width() > usize::from(available);
    if repeated || (clipped && name.contains('/')) {
        name = format!("#{} {name}", index + 1);
    } else if clipped && available > 0 && tab.document_path().is_some() && tab.alias.is_none() {
        // Keep at least the last nine cells (e.g. "north.sql") when possible.
        let head_width = (available / 2).min(available.saturating_sub(10));
        let head = clip(&name, head_width + 1);
        let prefix = head.strip_suffix('…').unwrap_or(&head);
        let tail = input_tail(&name, usize::from(available) - prefix.width());
        let suffix = tail.strip_prefix('…').unwrap_or(&tail);
        // The only difference may lie in the omitted middle.
        if app.tabs.iter().enumerate().any(|(i, other)| {
            i != index
                && other.alias.is_none()
                && other.name.starts_with(prefix)
                && other.name.ends_with(suffix)
        }) {
            name = format!("#{} {name}", index + 1);
        } else {
            name = format!("{prefix}{tail}");
        }
    }
    format!("{}{badge}{dirty}{env}", clip(&name, available))
}

impl Canvas<'_, '_> {
    pub(super) fn queries(&mut self, app: &App, c: Rect) {
        if app.tabs.len() > (c.height - 2) as usize {
            self.button(c.right() - 14, c.y, " ↑ ", ink(CYAN), ScrollTabs(-1));
            self.button(c.right() - 11, c.y, " ↓ ", ink(CYAN), ScrollTabs(1));
        }
        self.button(
            c.right() - 8,
            c.y,
            " + ",
            ink(MINT).bold(),
            if app.focus == Pane::Queries {
                Sidebar(crate::sidebar::Command::NewHere)
            } else {
                New
            },
        );
        self.button(c.right() - 5, c.y, " × ", ink(DIM), Close);
        let height = (c.height - 2) as usize;
        let start = (app.tab_cursor + 1).saturating_sub(height);
        for (j, tab) in app.tabs.iter().enumerate().skip(start).take(height) {
            let active = if app.current == j { "●" } else { " " };
            let pending = if tab.busy() { "◌" } else { "" };
            let transaction = if tab.query.transaction { "TX" } else { "" };
            let pin = if tab.pinned { "◆" } else { "" };
            let error = if !tab.query.errors.is_empty()
                || matches!(
                    tab.query.outcome,
                    Some(
                        radverk::db::execution::Outcome::Failed
                            | radverk::db::execution::Outcome::TimedOut
                            | radverk::db::execution::Outcome::Disconnected
                    )
                ) {
                "!"
            } else {
                ""
            };
            let agent = if tab.agent_edits_locked {
                "AI×"
            } else if tab.agent_revision == Some(tab.editor.revision) {
                "AI"
            } else {
                ""
            };
            let marker = format!("{pin}{active}{pending}{transaction}{error}{agent}");
            let width = c.width.saturating_sub(5 + marker.width() as u16);
            let mut label = format!("{marker} {}", tab_caption(app, j, width, true));
            let spare = usize::from(c.width - 4).saturating_sub(label.width());
            if spare >= 7 {
                label.push_str(" · ");
                label.push_str(&clip(&display_text(&app.tab_target(j)), (spare - 3) as u16));
            }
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
        let line = TargetLine::active(app);
        let marker = app
            .sources
            .get(app.tab().target)
            .and_then(|s| app.connections.marker(&s.profile));
        let target = format!(
            " {}{} ",
            if marker.is_some() { "◆ " } else { "" },
            line.text
        );
        let color = line.color;
        let t = app.tab();
        let (button, action) = if t.query_running() {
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
        // Keep the environment beside Run even when the endpoint needs a second line.
        let mut target = target;
        let mut details = None;
        if r.height > 1
            && target.width() > usize::from(end - name_x - 1)
            && let Some(s) = app.sources.get(t.target)
        {
            let p = &s.profile;
            let db = t.query.database.as_ref().unwrap_or(&p.database);
            target = display_text(&format!(
                " {}{} / {} ",
                if marker.is_some() { "◆ " } else { "" },
                p.environment,
                db
            ));
            details = Some(if target.width() > usize::from(end - name_x - 1) {
                line.text
            } else {
                display_text(&format!("{} · {}", p.endpoint(), p.name))
            });
        }
        let target = clip(&target, end - name_x - 1);
        let x = end - target.width() as u16 - 1;
        self.button(x, r.y, &target, ink(color).bold(), TargetDetails);
        self.profile_marker(x + 1, r.y, marker);
        if x > name_x + 5 && !Self::name_in_layout_bar(app) {
            self.query_name(app, name_x, r.y, x - name_x - 1);
        }
        if r.height > 1 {
            self.execution_bar(app, r, details.as_deref(), color);
        }
        action
    }

    // Keep SQL at the same coordinates during a drag, execution or target reflow.
    fn execution_bar(&mut self, app: &App, r: Rect, details: Option<&str>, color: Color) {
        let t = app.tab();
        let e = &t.editor;
        let (scope, style) = if t.query_running() {
            let changed = if t.editor_changed_since_run() {
                " · Changed"
            } else {
                ""
            };
            let status =
                if let Some(time) = t.query.run.as_ref().and_then(|run| run.credential_wait()) {
                    format!(
                        "{} · {} / 60 s{changed}",
                        crate::query::WAITING_FOR_KEYCHAIN,
                        time.as_secs()
                    )
                } else if let Some(run) = t.query.run.as_ref() {
                    let phase = if run.connecting() {
                        "Connecting / login".to_string()
                    } else if run.batch() == 0 {
                        "Preparing".to_string()
                    } else {
                        format!(
                            "Batch {}/{} · {}",
                            run.batch(),
                            run.total_batches(),
                            if t.query.sets.is_empty() {
                                "Waiting".into()
                            } else {
                                format!(
                                    "Set {} · {} rows",
                                    t.query.sets.len(),
                                    t.grid.rows.len()
                                        + t.query.sets.iter().map(|g| g.rows.len()).sum::<usize>()
                                )
                            }
                        )
                    };
                    format!(
                        "{} · {}{changed} · {} · {phase}",
                        t.status,
                        query_time(t.ms),
                        t.query.submitted_scope
                    )
                } else {
                    format!(
                        "{} · {} · {}{changed}",
                        t.status,
                        t.query.submitted_scope,
                        query_time(t.ms)
                    )
                };
            (status, ink(CAUTION).bold())
        } else if let Some((a, b)) = e.selection_bounds() {
            (
                format!(
                    "Selection {}:{}–{}:{}",
                    a.row + 1,
                    a.col + 1,
                    b.row + 1,
                    b.col + 1
                ),
                ink(CYAN).bold(),
            )
        } else {
            let pos = e.caret();
            (
                format!("Script · Ln {}, Col {}", pos.row + 1, pos.col + 1),
                ink(FG),
            )
        };
        let y = r.y + 1;
        let width = r.width - 4;
        self.put(r.x + 2, y, width, &clip(&scope, width), style);
        let room = width.saturating_sub(scope.width() as u16 + 2);
        if room == 0 {
            return;
        }
        if let Some(detail) = details {
            let label = clip(detail, room);
            self.button(
                r.right() - 2 - label.width() as u16,
                y,
                &label,
                ink(color),
                TargetDetails,
            );
        } else if !t.query_running()
            && t.agent_revision == Some(e.revision)
            && let Some(name) = app.agents.edit_label(t)
        {
            let text = clip(&format!("Review · {name}"), room);
            self.button(
                r.right() - 2 - text.width() as u16,
                y,
                &text,
                ink(GOLD),
                ReviewAgentChange,
            );
        } else if !t.query_running() && !t.preview && !t.query.submitted_scope.is_empty() {
            let last = format!("{} · {}", t.status, query_time(t.ms));
            let size = last.width() as u16;
            if size <= room {
                self.put(r.right() - 2 - size, y, size, &last, ink(DIM));
            }
        }
    }

    pub(super) fn editor(&mut self, app: &mut App) {
        let r = app.panels[3];
        let edit = app.editing;
        let live = app.live();
        let action = self.query_header(app, r);
        let t = &mut app.tabs[app.current];
        let hits = match &app.dialog {
            Some(Dialog::Tools(p)) => p.search.highlights(t),
            _ => &[],
        };
        let area = Rect::new(r.x + 7, r.y + 2, r.width - 9, r.height - 3);
        t.editor.show_agent_change =
            t.agent_revision == Some(t.editor.revision) && app.agents.edit_label(t).is_some();
        let highlights = app.syntax.highlights(t);
        t.editor.draw(
            self.f,
            area,
            edit,
            ink(FG),
            MINT,
            crate::editor::Overlays { hits, highlights },
        );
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
        if !app.editing {
            return;
        }
        let Some(p) = e.cursor() else { return };
        if e.choices.is_empty() {
            if let Some(hint) = &e.hint {
                let width = (hint.width() as u16 + 2).min(r.width);
                let x = p.x.min(r.right() - width);
                self.put(
                    x,
                    (p.y + 1).min(r.bottom() - 1),
                    width,
                    &format!(" {hint} "),
                    ink(CYAN).bg(ROW),
                );
            }
            return;
        }
        if let Some(text) = e.inline_text() {
            let room = app.panels[3].right().saturating_sub(p.x + 2);
            self.put(p.x + 1, p.y, room, &clip(text, room), ink(DIM).italic());
        }
        let width = (r.width.saturating_mul(2) / 3).clamp(48, 72);
        let x = p.x.min(r.right() - width);
        let height = e.choices.len().min(6) as u16;
        let extra = if e.details { 5 } else { 1 };
        let y = if p.y + height + extra < r.bottom() {
            p.y + 1
        } else {
            p.y.saturating_sub(height + extra)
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
        let area = Rect::new(x, y + height, width, extra);
        self.f.render_widget(Clear, area);
        self.hits.push((area, CompletionPage(0)));
        self.f.buffer_mut().set_style(area, ink(FG).bg(ROW));
        self.button(
            x,
            area.y,
            if e.details {
                " F2 Hide "
            } else {
                " F2 Details "
            },
            ink(CYAN).bg(ROW),
            CompletionDetails,
        );
        self.button(
            x + 13,
            area.y,
            if e.inline_preview {
                " F3 ✓Inline "
            } else {
                " F3 Inline "
            },
            ink(CYAN).bg(ROW),
            CompletionInline,
        );
        self.put(x + 26, area.y, width - 36, "Tab Insert", ink(DIM).bg(ROW));
        if e.details {
            let item = &e.choices[e.choice];
            self.button(x + width - 10, area.y, " ↑ ", ink(CYAN), CompletionPage(-1));
            self.button(x + width - 6, area.y, " ↓ ", ink(CYAN), CompletionPage(1));
            let preview = if item.label.starts_with("JOIN ") {
                item.text.clone()
            } else {
                format!("{} · {}", item.detail, item.text)
            };
            let preview = display_text(&preview.replace('\n', " ↵ "));
            let text = Paragraph::new(preview)
                .style(ink(MINT).bg(ROW))
                .wrap(Wrap { trim: false });
            let w = width - 2;
            let max = text.line_count(w).saturating_sub(4).min(u16::MAX as usize) as u16;
            self.f.render_widget(
                text.scroll((e.details_scroll.min(max), 0)),
                Rect::new(x + 1, area.y + 1, w, 4),
            );
        }
    }
}
