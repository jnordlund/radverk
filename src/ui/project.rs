use super::*;
use crate::project::Command as C;

impl Modal for kind::Project {
    type State = ();
    type Screen = (bool, bool, bool, Option<C>);
    const SCREEN: ScreenKey<Self> = |_, app| {
        (
            app.project.files.is_some(),
            app.project.diagnostics,
            app.project.busy(),
            app.project.review,
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, _| crate::project::Project::key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ProjectCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let ProjectCommand(cmd) = action {
            app.project_action(cmd);
        }
    });
    const DRAW: Draw<Self> = |_, ui, app, r| ui.project(app, r);
}

impl Canvas<'_, '_> {
    pub(super) fn project(&mut self, app: &App, r: Rect) {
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
        let page = (end - y - 14) as usize;
        let first = p
            .selected
            .saturating_sub(page / 2)
            .min(p.count().saturating_sub(page));
        let mut detail = String::new();
        for i in first..(first + page).min(p.count()) {
            let text = if p.diagnostics {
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
                if p.diagnostics {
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
                    "Select a LOCAL or DEV database in DBs, then return with Ctrl+B.".into()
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
