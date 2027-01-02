use super::*;
use crate::app::Status;

impl Canvas<'_, '_> {
    pub(super) fn results(&mut self, app: &mut App) {
        let r = app.panels[4];
        let mut area = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
        if app.tab().preview && app.tab().cell.object.is_some() && !app.tab().grid.messages {
            self.preview_bar(app.tab(), area);
            area.y += 1;
            area.height -= 1;
        }
        let live = app.live();
        let environment = app.environment(app.tab().target);
        let origin = TargetLine::result(app);
        let source = live.then(|| {
            origin
                .as_ref()
                .map_or_else(|| TargetLine::active(app).text, |line| line.text.clone())
        });
        if let Some(line) = origin {
            let tab = app.tab();
            let grid = &tab.grid;
            let mut status = if tab.query.has_output() && tab.query.sets.is_empty() {
                String::new()
            } else if grid.visible.is_empty() {
                "0 rows".to_owned()
            } else {
                format!("Row {} of {}", grid.row + 1, grid.visible.len())
            };
            if grid.partial {
                status.push_str(" · Partial");
            }
            let size = status.width() as u16;
            self.put(
                area.right() - size - 1,
                area.y,
                size,
                &status,
                ink(if grid.partial { CAUTION } else { FG }).bold(),
            );
            let mut x = area.x + 1;
            let mut text = line.text.as_str();
            if let Some(rest) = text.strip_prefix(TargetLine::CHANGED) {
                self.button(
                    x,
                    area.y,
                    TargetLine::CHANGED,
                    ink(CAUTION).bold(),
                    if grid.messages { Results } else { Messages },
                );
                x += TargetLine::CHANGED.width() as u16;
                text = rest;
            }
            self.button(
                x,
                area.y,
                &clip(text, area.right() - x - size - 3),
                ink(line.color).bold(),
                TargetDetails,
            );
            area.y += 1;
            area.height -= 1;
        }
        app.page = (area.height - 2) as usize;
        let t = &mut app.tabs[app.current];
        let stats = t.query.stats.is_some();
        let editable = t.editable().is_ok();
        let plan = t.has_plan();
        let g = &mut t.grid;
        let can_split = area.width >= 74;
        // The welcome picker can cover several frames and resizes. Decide
        // once the demo is visible, then leave detail under user control.
        if g.detail_needs_layout && !matches!(app.dialog, Some(Dialog::Profiles(_))) {
            g.detail &= can_split;
            g.detail_needs_layout = false;
        }
        if !g.detail_visible() && !app.inspector.busy() {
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
        let status = if t.status == Status::Unsupported {
            "No result".into()
        } else if t.status == Status::Simulated {
            if r.width > 65 {
                format!("{label} · {count} rows · {}", query_time(ms))
            } else {
                format!("{label} · {count}")
            }
        } else if live && t.query.has_output() {
            let status = if t.status == Status::Partial && !g.partial && !g.messages {
                "Other results partial"
            } else {
                t.status.label()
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
        let reserved = if t.query.can_monitor() && t.status != Status::Cancelling {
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
        if t.status == Status::Unsupported && !g.messages {
            self.f.render_widget(
                Paragraph::new(demo::SAMPLE_HINT)
                    .style(ink(GOLD))
                    .wrap(Wrap { trim: true }),
                area,
            );
            return;
        }
        if t.status == Status::WaitingForCredentials {
            let source = &app.sources[t.target];
            let hint = if source.job.is_some() {
                "F6 cancels only this run.\nObjects may still connect."
            } else {
                "Approval continues this run. F6 cancels."
            };
            self.f.render_widget(
                Paragraph::new(format!(
                    "{} · {} / 60 s · {}\nNo SQL sent. {hint}",
                    crate::query::WAITING_FOR_KEYCHAIN,
                    t.query
                        .run
                        .as_ref()
                        .and_then(|run| run.credential_wait())
                        .map_or(0, |time| time.as_secs()),
                    clip(&source.profile.name, 20)
                ))
                .style(ink(GOLD))
                .wrap(Wrap { trim: true }),
                area,
            );
            return;
        }
        if t.query.credential_failed && !app.sources[t.target].retired {
            self.button(
                r.x + 2,
                r.bottom() - 1,
                " D Copy SQL to new tab ",
                ink(GOLD).bold(),
                CopyStoppedSql(t.id),
            );
            if app.sources[t.target].job.is_some() {
                self.put(
                    r.x + 26,
                    r.bottom() - 1,
                    r.width.saturating_sub(28),
                    " Objects pending ",
                    ink(GOLD).bold(),
                );
            }
        }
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
            let mut view = crate::query::messages::Display::default();
            let text = if t.query.has_output() {
                use crate::query::messages::Command as M;
                if t.query.run.is_none() && area.height > 1 {
                    self.button(
                        area.x,
                        area.y,
                        &format!(" f {} ", t.query.review.label()),
                        ink(CYAN),
                        MessageCommand(M::Filter),
                    );
                    if let Some((index, total)) = t.query.review.position() {
                        self.button(
                            area.x + 13,
                            area.y,
                            " , Prev ",
                            ink(CYAN),
                            MessageCommand(M::Step(false)),
                        );
                        self.button(
                            area.x + 21,
                            area.y,
                            " . Next ",
                            ink(CYAN),
                            MessageCommand(M::Step(true)),
                        );
                        self.put(
                            area.x + 30,
                            area.y,
                            area.width.saturating_sub(30),
                            &format!("Error {index}/{total}"),
                            ink(GOLD),
                        );
                    }
                    area.y += 1;
                    area.height -= 1;
                }
                let header = format!(
                    "{} · {} · {} result sets\n",
                    t.status,
                    query_time(ms),
                    t.query.sets.len()
                );
                view = t.query.message_display(header, &t.last_sql);
                std::mem::take(&mut view.text)
            } else if t.status == Status::Unsupported {
                format!("{}\n\n{}", demo::SAMPLE_HINT, t.last_sql)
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
                    environment,
                    t.status,
                    query_time(ms),
                    g.rows.len(),
                    t.last_sql
                )
            };
            // Wrap the whole script once, then draw only the lines on screen.
            let wrapped = &mut t.query.wrapped;
            wrapped.update(&text, area.width);
            let selected_row = view.selected.map(|offset| {
                let header = wrapped.text().find('\n').unwrap() + 1;
                wrapped.row_of(header + offset)
            });
            if std::mem::take(&mut t.query.review.reveal)
                && let Some(row) = selected_row
            {
                t.query.scroll = row.min(u16::MAX as usize) as u16;
            }
            t.query.scroll = t.query.scroll.min(
                wrapped
                    .total()
                    .saturating_sub(area.height as usize)
                    .min(u16::MAX as usize) as u16,
            );
            let (lines, skip) = wrapped.window(t.query.scroll.into(), area.height.into());
            let p = Paragraph::new(lines)
                .style(ink(FG))
                .wrap(Wrap { trim: false })
                .scroll((skip.min(u16::MAX as usize) as u16, 0));
            self.f.render_widget(p, area);
            if !view.links.is_empty() {
                self.error_links(t, r, area, &view.links);
            }
            if let Some(row) = selected_row.and_then(|row| row.checked_sub(t.query.scroll.into()))
                && row < usize::from(area.height)
            {
                self.f.buffer_mut().set_style(
                    Rect::new(area.x, area.y + row as u16, area.width, 1),
                    ink(GOLD).bold(),
                );
            }
            return;
        }
        let mut data = area;
        if g.detail_visible() {
            let width = if g.detail_max || !can_split {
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
            if g.detail_visible() {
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
        let unfiltered = g.filter.is_empty() && g.pending_filter().is_none();
        if live && t.preview && unfiltered {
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
        if live && unfiltered && t.query.has_output() && !t.query.sets.is_empty() {
            self.put(r.x + 2, r.bottom() - 1, 18, " Read-only grid ", ink(DIM));
        }
        if g.pending_filter().is_some() {
            self.button(
                r.x + 2,
                r.bottom() - 1,
                " Filtering… Esc cancel × ",
                ink(GOLD),
                Action::Clear,
            )
        } else if !g.filter.is_empty() {
            let space = r.width.saturating_sub(if live && t.preview {
                52
            } else if t.query.sets.len() > 1 {
                45
            } else {
                20
            });
            let text = if !g.hidden_match {
                format!(" Filter: {} × ", clip(&g.filter, space))
            } else if space < 20 {
                " Hidden match × ".into()
            } else {
                format!(" Filter: {} · hidden match × ", clip(&g.filter, space - 15))
            };
            self.button(r.x + 2, r.bottom() - 1, &text, ink(GOLD), Action::Clear)
        }
    }
}
