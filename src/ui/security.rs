use super::*;
use crate::profiles::certificate::{Command as C, Inspection};
impl Modal for kind::Certificate {
    type State = Box<Inspection>;
    type Screen = (bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.job.is_some(), p.tree);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.paste(&s);
    const ACTION: Actions<Self::State> = Actions::Workspace(App::certificate_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.certificate(p, r);
}
impl Canvas<'_, '_> {
    pub(super) fn security_frame(&mut self, r: Rect, title: &'static str) -> (u16, u16, u16) {
        let w = (r.width - 2).min(108);
        let b = Rect::new((r.width - w) / 2, (r.height - 23) / 2, w, 23);
        self.f.render_widget(Clear, b);
        self.f
            .render_widget(Block::bordered().border_style(ink(MINT)).title(title), b);
        (b.x + 2, b.y + 1, b.width - 4)
    }
    fn certificate(&mut self, p: &Inspection, r: Rect) {
        let (x, y, w) = self.security_frame(r, " TLS · Inspect and compare ");
        self.put(x, y, w, &display_text(&p.target), ink(FG).bold());
        if let Some(old) = &p.current {
            self.put(x, y + 1, w, "Saved", ink(DIM));
            self.put(x + 9, y + 1, 64, &old.sha256, ink(FG));
        }
        if let Some(info) = &p.candidate {
            self.put(x, y + 2, w, "File", ink(DIM));
            self.put(x, y + 3, w, "Expected", ink(DIM));
            for (i, c) in info.pin.sha256.bytes().enumerate() {
                let pos = x + 9 + i as u16;
                let changed = p
                    .current
                    .as_ref()
                    .is_some_and(|old| old.sha256.as_bytes().get(i) != Some(&c));
                self.put(
                    pos,
                    y + 2,
                    1,
                    &(c as char).to_string(),
                    ink(if changed { GOLD } else { FG }),
                );
                if let Some(&v) = p.expected.as_bytes().get(i) {
                    self.put(
                        pos,
                        y + 3,
                        1,
                        &(v as char).to_string(),
                        ink(if c == v { MINT } else { RED }).bold(),
                    );
                } else {
                    self.put(pos, y + 3, 1, "·", ink(DIM));
                }
            }
            if p.previous.is_some() {
                self.button(
                    x + 48,
                    y + 17,
                    if p.compare {
                        " F3 New fields "
                    } else {
                        " F3 Old fields "
                    },
                    ink(CYAN),
                    Certificate(C::Compare),
                );
            }
            let info = p.previous.as_ref().filter(|_| p.compare).unwrap_or(info);
            let days = info.days;
            let warn = if days <= 30 { " · Expires soon" } else { "" };
            self.put(
                x,
                y + 5,
                w,
                &format!(
                    "{} · {days} days left{warn} · {}",
                    if p.compare { "Old" } else { "File" },
                    info.validity
                ),
                ink(if days <= 30 { GOLD } else { MINT }),
            );
            for (i, (label, value)) in [
                ("Subject", &info.subject),
                ("Issuer", &info.issuer),
                ("DNS", &info.names),
                ("Path", &info.pin.path),
            ]
            .iter()
            .enumerate()
            {
                self.put(
                    x,
                    y + 6 + i as u16,
                    w,
                    &display_text(&format!("{label:8} {value}")),
                    ink(FG),
                );
            }
            if p.tree {
                self.put(
                    x,
                    y + 10,
                    w,
                    "└─ Server leaf only · No issuer certificates supplied",
                    ink(DIM),
                );
            }
            self.button(
                x,
                y + 17,
                " y Copy SHA-256 ",
                ink(CYAN),
                Certificate(C::Copy),
            );
            self.button(
                x + 19,
                y + 17,
                " F2 Chain ",
                ink(CYAN),
                Certificate(C::Tree),
            );
            self.button(
                x + 34,
                y + 19,
                " Enter Use verified pin ",
                selected(),
                Confirm,
            );
        }
        if let Some(label) = p.affected.get(p.index) {
            self.button(x, y + 11, " ← ", ink(CYAN), Certificate(C::Previous));
            self.button(x + 3, y + 11, " → ", ink(CYAN), Certificate(C::Next));
            self.put(
                x + 7,
                y + 11,
                w - 7,
                &format!("Shared pins {}/{} · {label}", p.index + 1, p.affected.len()),
                ink(FG),
            );
        }
        self.put(
            x,
            y + 12,
            w,
            "Only this profile changes. Agent grants do not transfer to a new pin.",
            ink(DIM),
        );
        self.put(x, y + 14, w, p.message, ink(GOLD));
        self.put(
            x,
            y + 15,
            w,
            "Paste independent SHA-256 · Ctrl+U Clear · No connection or save",
            ink(DIM),
        );
        self.button(
            x + 31,
            y + 17,
            " F4 Edit path ",
            ink(CYAN),
            Certificate(C::Edit),
        );
        self.button(x, y + 19, " Esc Back ", ink(CYAN), Dismiss);
    }
}

use crate::identity::{Command as I, Panel};
use radverk::entra;
impl Modal for kind::Identity {
    type State = Box<Panel>;
    type Screen = (Option<I>, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.operation, p.flow.challenge().is_some());
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(App::identity_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.account(p, r);
}
impl Canvas<'_, '_> {
    fn account(&mut self, p: &Panel, r: Rect) {
        let s = &p.profile;
        let (x, y, w) = self.security_frame(
            r,
            if s.kerberos {
                " Kerberos · Account and connection "
            } else {
                " Microsoft Entra ID · Sign in "
            },
        );
        self.put(
            x,
            y,
            w,
            &format!(
                "{} · {} · {} / {}",
                s.environment,
                s.name,
                s.endpoint(),
                s.database
            ),
            ink(FG).bold(),
        );
        let idle = p.job.is_none();
        if let Some(auth) = &s.entra {
            let signed = entra::signed_in(s);
            self.put(
                x,
                y + 2,
                w,
                &format!(
                    "{} · {} · {}",
                    auth.method.label(),
                    entra::cloud_name(s).unwrap_or("Unknown cloud"),
                    if signed {
                        "Signed in"
                    } else {
                        "Sign-in needed"
                    }
                ),
                ink(CYAN),
            );
            self.put(x, y + 3, w, &format!("Expected   {}", s.user), ink(FG));
            self.put(x, y + 4, w, &format!("Tenant     {}", auth.tenant), ink(FG));
            if let Some(seen) = p.flow.observed() {
                self.f.render_widget(
                    Paragraph::new(display_text(&format!("Provider   {seen}")))
                        .wrap(Wrap { trim: true })
                        .style(ink(FG)),
                    Rect::new(x, y + 5, w, 3),
                );
            }
            if let Some(challenge) = p.flow.challenge() {
                let left = challenge
                    .deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .as_secs();
                self.put(x, y + 8, w, challenge.url, ink(CYAN));
                if left > 0 {
                    self.put(
                        x,
                        y + 9,
                        w,
                        &format!(
                            "Enter code   {}   ·   {left} s left",
                            challenge.code.as_str()
                        ),
                        ink(MINT).bold(),
                    );
                    self.button(x, y + 10, " o Open page ", ink(CYAN), Identity(I::Open));
                    self.button(
                        x + 16,
                        y + 10,
                        " y Copy code ",
                        ink(CYAN),
                        Identity(I::Copy),
                    );
                }
                self.button(
                    x + 31,
                    y + 10,
                    " r New code ",
                    ink(CYAN),
                    Identity(I::SignInAgain),
                );
            } else if idle {
                self.button(
                    x,
                    y + 10,
                    " r Sign in again ",
                    selected(),
                    Identity(I::SignInAgain),
                );
                if signed {
                    self.button(
                        x + 20,
                        y + 10,
                        " s Sign out of Radverk ",
                        ink(CYAN),
                        Identity(I::SignOut),
                    );
                }
                self.put(
                    x,
                    y + 8,
                    w,
                    if auth.method == entra::Method::DeviceCode {
                        "Open the displayed Microsoft URL on a trusted device, even over SSH."
                    } else {
                        "Checks the active Azure CLI account. No account or tenant changes."
                    },
                    ink(DIM),
                );
            }
        } else {
            let spn = format!(
                "MSSQLSvc/{}:{}",
                s.host,
                s.port
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "<resolved port>".into())
            );
            self.put(x, y + 1, w, &format!("Expected SPN   {spn}"), ink(FG));
            self.put(
                x,
                y + 2,
                w,
                "A SQL connection requests credential delegation. Trust the server first.",
                ink(GOLD),
            );
            self.put(
                x,
                y + 3,
                w,
                &format!(
                    "At SQL login   {}",
                    if p.previous.is_empty() {
                        "No account observed".into()
                    } else {
                        p.previous.join(", ")
                    }
                ),
                ink(FG),
            );
            if let Some(ticket) = &p.ticket {
                self.put(
                    x,
                    y + 4,
                    w,
                    &format!("Local cache    {}", ticket.principal),
                    ink(FG),
                );
                if p.previous.iter().any(|name| name != &ticket.principal) {
                    self.put(
                        x,
                        y + 5,
                        w,
                        "Account changed. Existing SQL sessions keep their original login.",
                        ink(GOLD),
                    );
                }
                if let Some(end) = ticket.expires {
                    let mins = (end - chrono::Local::now()).num_minutes();
                    self.put(
                        x,
                        y + 6,
                        w,
                        &format!("Ticket · {} minutes left", mins.max(0)),
                        ink(if mins < 15 { GOLD } else { MINT }),
                    );
                } else {
                    self.put(
                        x,
                        y + 6,
                        w,
                        "Ticket expiry unavailable. Check klist.",
                        ink(DIM),
                    );
                }
            }
            self.put(
                x,
                y + 8,
                w,
                if std::env::var_os("SSH_CONNECTION").is_some() {
                    "SSH · Check the ticket cache on this host and your forwarding policy."
                } else if cfg!(target_os = "macos") {
                    "macOS · Check klist and your organization’s sign-in extension."
                } else {
                    "Linux · Check klist, KRB5CCNAME and the GSSAPI client libraries."
                },
                ink(DIM),
            );
            if idle {
                self.button(
                    x,
                    y + 10,
                    " r Check locally ",
                    selected(),
                    Identity(I::Local),
                );
            }
            self.button(
                x + 21,
                y + 10,
                " y Copy klist ",
                ink(CYAN),
                Identity(I::Copy),
            );
        }
        self.f.render_widget(
            Paragraph::new(p.status)
                .style(ink(GOLD))
                .wrap(Wrap { trim: true }),
            Rect::new(x, y + 12, w, 2),
        );
        if p.details {
            if let Some(d) = p.flow.diagnostics.detail() {
                self.put(
                    x,
                    y + 14,
                    w,
                    &format!("{} · {}", d.stage, d.code),
                    ink(CYAN),
                );
                self.f.render_widget(
                    Paragraph::new(d.next)
                        .style(ink(FG))
                        .wrap(Wrap { trim: true }),
                    Rect::new(x, y + 15, w, 2),
                );
            } else {
                self.put(x, y + 14, w, "No additional diagnostics.", ink(DIM));
            }
        }
        self.button(
            x,
            y + 19,
            if idle { " Esc Close " } else { " Esc Cancel " },
            ink(CYAN),
            Dismiss,
        );
        self.button(
            x + 16,
            y + 19,
            " F2 Details ",
            ink(CYAN),
            Identity(I::Details),
        );
        if idle && (s.kerberos || entra::signed_in(s)) {
            self.button(
                x + 32,
                y + 19,
                " t Test connection ",
                ink(CYAN),
                Identity(I::Test),
            );
        }
    }
}
