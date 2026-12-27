use super::*;
use crate::project::Command as C;

impl Modal for kind::Project {
    type State = Option<crate::project::navigation::Prompt>;
    type Screen = (bool, bool, bool, Option<C>, Option<Option<usize>>, bool);
    const SCREEN: ScreenKey<Self> = |prompt, app| {
        (
            app.project.files.is_some(),
            app.project.diagnostics,
            app.project.busy(),
            app.project.review,
            prompt.as_ref().map(|p| p.template),
            app.project.matches.is_some(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |prompt, k, scroll| {
        if let Some(p) = prompt {
            if k.code == crossterm::event::KeyCode::Tab {
                return Some(ProjectCommand(C::Cycle));
            }
            return match input::text_key(k, scroll, || Some(&mut p.text))? {
                Confirm => Some(ProjectCommand(C::Open)),
                Dismiss => Some(ProjectCommand(C::Back)),
                _ => None,
            };
        }
        crate::project::Project::key(k)
    };
    const PASTE: Paste<Self> = |prompt, text| {
        if let Some(p) = prompt {
            input::paste_text(&mut p.text, &text)
        }
    };
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ProjectCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let ProjectCommand(cmd) = action {
            app.project_action(cmd);
        }
    });
    const DRAW: Draw<Self> = |prompt, ui, app, r| ui.project(app, r, prompt.as_ref());
}

impl Canvas<'_, '_> {
    pub(super) fn project(
        &mut self,
        app: &App,
        r: Rect,
        prompt: Option<&crate::project::navigation::Prompt>,
    ) {
        let p = &app.project;
        let w = (r.width - 4).min(118);
        let h = (r.height - 2).min(38);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        let end = b.bottom() - 2;
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" SQL project "),
            b,
        );
        if let Some(form) = prompt {
            if let Some(i) = form.template {
                self.button(
                    x,
                    y,
                    &format!(" Tab · {} ", crate::project::navigation::TYPES[i]),
                    selected(),
                    ProjectCommand(C::Cycle),
                );
                self.put(
                    x,
                    y + 2,
                    width,
                    "Object name · schema.name · default schema dbo",
                    ink(FG),
                );
                self.put(
                    x,
                    y + 6,
                    width,
                    "Opens an unsaved draft. No file, build or SQL execution.",
                    ink(GOLD),
                );
            } else {
                self.put(
                    x,
                    y,
                    width,
                    "Find paths and SQL references · name or schema.name",
                    ink(MINT),
                );
                self.put(
                    x,
                    y + 2,
                    width,
                    "Saved scripts only · excludes comments and strings",
                    ink(FG),
                );
            }
            self.put(
                x,
                y + 4,
                width,
                &input_tail(&display_text(&form.text), width as usize - 1),
                selected(),
            );
            self.put(x, y + 8, width, form.error, ink(GOLD));
            self.button(x, end, " Esc Cancel ", ink(CYAN), ProjectCommand(C::Back));
            self.button(
                x + 16,
                end,
                if form.template.is_some() {
                    " Enter Draft "
                } else {
                    " Enter Find "
                },
                selected(),
                ProjectCommand(C::Open),
            );
            return;
        }
        if let Some(action) = p.review {
            let Some(files) = &p.files else { return };
            let path = display_text(&files.project.to_string_lossy());
            self.put(
                x,
                y,
                width,
                if action == C::Analyze {
                    "Trust this project for one analysis?"
                } else {
                    "Trust this project for one build?"
                },
                ink(GOLD).bold(),
            );
            self.put(
                x,
                y + 2,
                width,
                "MSBuild can run project code and download dependencies.",
                ink(FG),
            );
            self.put(
                x,
                y + 3,
                width,
                "Only proceed if you trust this project and its dependencies.",
                ink(FG),
            );
            self.f.render_widget(
                Paragraph::new(path.as_str()).wrap(Wrap { trim: false }),
                Rect::new(x, y + 5, width, end - y - 6),
            );
            self.button(x, end, " Esc Cancel ", ink(CYAN), ProjectCommand(C::Back));
            self.button(
                x + 16,
                end,
                " y Trust once ",
                ink(GOLD),
                ProjectCommand(C::Trust),
            );
            return;
        }
        if p.busy() {
            self.button(x, end, " F6 Cancel ", ink(GOLD), ProjectCommand(C::Cancel));
        } else {
            self.button(x, end, " Esc Close ", ink(CYAN), ProjectCommand(C::Back));
            self.button(
                x + 12,
                end,
                " o Open ",
                ink(CYAN),
                ProjectCommand(C::Browse),
            );
        }
        let Some(files) = &p.files else {
            self.f.render_widget(
                Paragraph::new(p.status)
                    .style(ink(if p.busy() { CYAN } else { RED }))
                    .wrap(Wrap { trim: false }),
                Rect::new(x, y + 2, width, 4),
            );
            return;
        };
        let dir = files.project.parent().unwrap();
        self.put(
            x,
            y,
            width,
            &clip(
                &display_text(&files.project.file_name().unwrap().to_string_lossy()),
                width,
            ),
            ink(MINT).bold(),
        );
        self.put(
            x,
            y + 1,
            width,
            &input_tail(
                &display_text(&dir.display().to_string()),
                width as usize - 1,
            ),
            ink(DIM),
        );
        if let Some(items) = &p.matches {
            self.put(
                x,
                y + 3,
                width,
                &format!("Matches ({}) · Saved scripts · Esc returns", items.len()),
                ink(MINT),
            );
        } else {
            let labels = [
                format!(" Scripts ({}) ", files.scripts.len()),
                format!(" Diagnostics ({}) ", p.issues.len()),
            ];
            for (i, s) in labels.iter().enumerate() {
                let xx = x + i as u16 * 21;
                if p.diagnostics == (i == 1) {
                    self.put(xx, y + 3, 21, s, selected());
                } else if !p.busy() {
                    self.button(xx, y + 3, s, ink(CYAN), ProjectCommand(C::Toggle));
                }
            }
            self.put(x + 46, y + 3, width - 46, "Tab / ← →  Switch", ink(DIM));
        }
        let page = (end - y - 14) as usize;
        let first = p
            .selected
            .saturating_sub(page / 2)
            .min(p.count().saturating_sub(page));
        let mut detail = String::new();
        for i in first..(first + page).min(p.count()) {
            let text = if let Some(items) = &p.matches {
                display_text(&items[i].text)
            } else if p.diagnostics {
                p.issues[i].text.clone()
            } else {
                display_text(
                    &files.scripts[i]
                        .strip_prefix(dir)
                        .unwrap()
                        .display()
                        .to_string(),
                )
            };
            let yy = y + 5 + (i - first) as u16;
            let style = if i == p.selected {
                detail = text.clone();
                selected()
            } else {
                ink(FG)
            };
            self.put(x, yy, width, &" ".repeat(width as usize), style);
            self.put(x, yy, width, &clip(&text, width), style);
            if !p.busy() {
                self.hits
                    .push((Rect::new(x, yy, width, 1), ProjectCommand(C::Select(i))));
            }
        }
        if p.count() == 0 {
            self.put(
                x,
                y + 5,
                width,
                if p.matches.is_some() {
                    "No matches."
                } else if p.diagnostics {
                    "No diagnostics."
                } else {
                    "No .sql scripts found."
                },
                ink(DIM),
            );
        }
        if p.busy() {
            let elapsed = p.started.map_or(0, |t| t.elapsed().as_secs());
            self.put(
                x,
                end - 6,
                width,
                &format!("{}  {elapsed}s", p.status),
                ink(CYAN).bold(),
            );
            self.f.render_widget(
                Paragraph::new(p.progress.as_str())
                    .style(ink(FG))
                    .wrap(Wrap { trim: false }),
                Rect::new(x, end - 4, width, 3),
            );
            return;
        }
        self.f.render_widget(
            Paragraph::new(detail)
                .style(ink(FG))
                .wrap(Wrap { trim: false }),
            Rect::new(x, end - 8, width, 3),
        );
        self.f.render_widget(
            Paragraph::new(p.status)
                .wrap(Wrap { trim: false })
                .style(ink(if p.package.is_some() { MINT } else { GOLD }).bold()),
            Rect::new(x, end - 5, width, 2),
        );
        self.button(
            x,
            end - 1,
            " / Find references ",
            ink(CYAN),
            ProjectCommand(C::Find),
        );
        self.button(
            x + 21,
            end - 1,
            " n New object ",
            ink(CYAN),
            ProjectCommand(C::New),
        );
        if let Some(package) = &p.package {
            self.put(
                x,
                end - 3,
                width,
                &clip(
                    &format!(
                        "Package  {}",
                        package.path.file_name().unwrap().to_string_lossy()
                    ),
                    width,
                ),
                ink(MINT),
            );
            let target = app
                .databases
                .as_ref()
                .and_then(|dbs| dbs.entries.get(app.table))
                .map(|db| {
                    let profile = &app.sources[app.target].profile;
                    format!(
                        "Review update  ·  {} / {} / {}",
                        profile.environment, profile.name, db.name
                    )
                })
                .unwrap_or_else(|| {
                    "Select a LOCAL or DEV database in DBs, then reopen Project.".into()
                });
            self.put(
                x,
                end - 2,
                width,
                &clip(&display_text(&target), width),
                ink(FG),
            );
            self.button(
                x + 54,
                end,
                " p Review deploy ",
                ink(GOLD).bold(),
                ProjectCommand(C::Publish),
            );
        } else {
            self.put(
                x,
                end - 2,
                width,
                "Build runs MSBuild code. Only build projects you trust.",
                ink(GOLD),
            );
        }
        self.button(
            x + 21,
            end,
            " Enter Edit ",
            ink(CYAN),
            ProjectCommand(C::Open),
        );
        self.button(
            x + 33,
            end,
            " b Build ",
            ink(MINT).bold(),
            ProjectCommand(C::Build),
        );
        self.button(
            x + 42,
            end,
            " a Analyze ",
            ink(CYAN),
            ProjectCommand(C::Analyze),
        );
    }
}
