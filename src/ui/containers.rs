use super::*;
use crate::containers::{Command as C, IMAGES, Panel};

impl Modal for kind::Docker {
    type State = Box<crate::containers::Panel>;
    type Screen = (bool, Option<bool>, usize);
    const SCREEN: ScreenKey<Self> = |p, _| (p.form.is_some(), p.removal, p.selected);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(radverk::storage::Secret::new(text));
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(DockerCommand(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let DockerCommand(cmd) = action {
            app.docker_action(cmd);
        }
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.docker(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn docker(&mut self, p: &Panel, r: Rect) {
        let w = (r.width - 4).min(98);
        let h = (r.height - 2).min(26);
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
                .title(" Local SQL Server · Docker "),
            b,
        );
        let mut buttons: Vec<(&str, C)> = vec![];
        if let Some(f) = &p.form {
            self.put(
                x,
                y,
                width,
                "New SQL Server Developer  ·  127.0.0.1 only",
                ink(MINT).bold(),
            );
            let fields = [
                ("Name", f.name.as_str()),
                ("Host port", f.port.as_str()),
                (
                    "sa password",
                    if f.password.is_empty() {
                        ""
                    } else {
                        "••••••••"
                    },
                ),
                ("Image", IMAGES[f.image]),
                (
                    "Storage",
                    if f.named {
                        "Named volume · keep on removal by default"
                    } else {
                        "Container only · erased on removal"
                    },
                ),
                (
                    "License",
                    if f.accepted {
                        "[x] I accept the SQL Server Developer EULA"
                    } else {
                        "[ ] I accept the SQL Server Developer EULA"
                    },
                ),
            ];
            for (i, (label, value)) in fields.iter().enumerate() {
                let yy = y + 2 + i as u16;
                let active = i == f.field;
                let style = if active { selected() } else { ink(FG) };
                self.put(x, yy, width, &" ".repeat(width as usize), style);
                self.put(x, yy, 16, label, if active { style } else { ink(DIM) });
                self.hits
                    .push((Rect::new(x, yy, width, 1), DockerCommand(C::Select(i))));
                if matches!(i, 3 | 4) {
                    self.choice(Rect::new(x + 16, yy, width - 16, 1), value, style, |step| {
                        DockerCommand(C::Cycle(i, step))
                    });
                    continue;
                }
                let value = if active && i < 3 {
                    format!("{value}▏")
                } else {
                    value.to_string()
                };
                self.put(
                    x + 16,
                    yy,
                    width - 16,
                    &input_tail(&value, (width - 17) as usize),
                    style,
                );
            }
            self.put(
                x,
                y + 9,
                width,
                "Tab / ↑↓ Move   Space or click to change   ← → Options   Ctrl+U Clear",
                ink(CYAN),
            );
            self.put(
                x,
                y + 11,
                width,
                "Microsoft license   https://go.microsoft.com/fwlink/?linkid=857698",
                ink(DIM),
            );
            self.put(
                x,
                y + 12,
                width,
                "Docker admins can inspect the password in the container environment.",
                ink(GOLD),
            );
            self.put(
                x,
                y + 13,
                width,
                "Use a unique test password. The image may need to download.",
                ink(DIM),
            );
            buttons.extend([(" Ctrl+S Create ", C::Create), (" Esc Back ", C::Back)]);
        } else if let Some(purge) = p.removal
            && let Some(row) = p.current()
        {
            self.put(
                x,
                y,
                width,
                "Remove SQL Server container?",
                ink(GOLD).bold(),
            );
            self.put(x, y + 2, width, &row.name, ink(FG).bold());
            self.put(
                x,
                y + 3,
                width,
                &format!("127.0.0.1:{}   ·   {}", row.port, row.image),
                ink(DIM),
            );
            if let Some(v) = &row.volume {
                self.put(x, y + 5, width, &format!("Volume   {v}"), ink(FG));
                self.button(
                    x,
                    y + 7,
                    if purge {
                        " [x] Permanently delete volume and databases "
                    } else {
                        " [ ] Permanently delete volume and databases "
                    },
                    ink(if purge { RED } else { CYAN }),
                    DockerCommand(C::Toggle),
                );
                self.put(
                    x,
                    y + 9,
                    width,
                    if purge {
                        "All data on this volume will be lost."
                    } else {
                        "The named volume will remain in Docker."
                    },
                    ink(if purge { RED } else { MINT }),
                );
                self.put(x, y + 11, width, "Space  Toggle volume deletion", ink(DIM));
            } else {
                self.put(
                    x,
                    y + 5,
                    width,
                    "Container storage · All databases will be permanently lost.",
                    ink(RED),
                );
            }
            self.put(
                x,
                y + 13,
                width,
                "Saved connection profiles are unchanged.",
                ink(DIM),
            );
            buttons.extend([
                (" Esc Cancel ", C::Back),
                if purge {
                    (" D Remove and erase volume ", C::Purge)
                } else {
                    (" y Remove ", C::Confirm)
                },
            ]);
        } else {
            self.put(x, y, width, "Managed containers", ink(MINT).bold());
            self.put(
                x,
                y + 2,
                width,
                "Name                          Port      Image    SQL Server",
                ink(DIM),
            );
            let page = (end - y - 12) as usize;
            let first = p
                .selected
                .saturating_sub(page / 2)
                .min(p.rows.len().saturating_sub(page));
            for (i, row) in p.rows.iter().enumerate().skip(first).take(page) {
                let yy = y + 3 + (i - first) as u16;
                let style = if i == p.selected { selected() } else { ink(FG) };
                let version = row.image.split(':').next_back().unwrap_or_default();
                let state = if row.password_changed {
                    "Ready · new password"
                } else if row.ready {
                    "Ready"
                } else if row.state == "running" {
                    "Running · no login"
                } else {
                    &row.state
                };
                self.put(x, yy, width, &" ".repeat(width as usize), style);
                self.put(
                    x,
                    yy,
                    width,
                    &format!(
                        "{:<30}{:<10}{:<9}{}",
                        clip(&row.name, 28),
                        row.port,
                        &version[..4],
                        state
                    ),
                    style,
                );
                if !p.busy() {
                    self.hits
                        .push((Rect::new(x, yy, width, 1), DockerCommand(C::Select(i))))
                }
            }
            buttons.push((" r Refresh ", C::Refresh));
            if p.available() {
                buttons.push((" n New ", C::New));
            }
            if let Some(row) = p.current() {
                self.put(x, end - 8, width, &row.name, ink(FG).bold());
                self.put(
                    x,
                    end - 7,
                    width,
                    &format!("127.0.0.1:{}   ·   {}", row.port, row.image),
                    ink(DIM),
                );
                self.put(
                    x,
                    end - 6,
                    width,
                    &format!(
                        "Storage   {}",
                        row.volume
                            .as_deref()
                            .unwrap_or("Container only · erased on removal")
                    ),
                    ink(DIM),
                );
                if row.stopped() {
                    buttons.extend([(" s Start ", C::Start), (" d Remove ", C::Remove)]);
                }
                if row.state == "running" {
                    buttons.push((" t Stop ", C::Stop));
                    if !p.busy() {
                        self.button(x, end - 5, " u Disk ", ink(CYAN), DockerCommand(C::Usage));
                        if row.ready {
                            self.button(
                                x + 9,
                                end - 5,
                                " a AdventureWorks ",
                                ink(CYAN),
                                DockerCommand(C::Sample),
                            );
                        }
                    }
                    if let Some(size) = p.usage.get(&row.id) {
                        self.put(
                            x + 28,
                            end - 5,
                            width - 28,
                            &clip(size, width - 28),
                            ink(FG),
                        );
                    }
                }
                if row.ready {
                    buttons.push((" p LOCAL profile ", C::Profile));
                }
            } else if p.available() {
                self.put(
                    x,
                    y + 4,
                    width,
                    "No managed containers. Choose New to create a local server.",
                    ink(FG),
                );
            }
            buttons.push((" Esc Close ", C::Back));
        }
        self.f.render_widget(
            Paragraph::new(p.status.as_str())
                .style(ink(if p.error {
                    RED
                } else if p.busy() {
                    GOLD
                } else {
                    MINT
                }))
                .wrap(Wrap { trim: false }),
            Rect::new(x, end - 4, width, 3),
        );
        if p.busy() {
            self.hits.clear();
        } else {
            let mut xx = x;
            for (label, cmd) in buttons {
                self.button(
                    xx,
                    end,
                    label,
                    ink(if matches!(cmd, C::Confirm | C::Purge) {
                        RED
                    } else {
                        CYAN
                    }),
                    DockerCommand(cmd),
                );
                xx += label.width() as u16 + 1;
            }
        }
    }
}
