use super::*;
use crate::profiles::saved::{MENU, Overlay};
use crate::profiles::{
    AUTH, CLIENT, COLOR, CONNECT, Command as C, DATABASE, ENV, GROUP, HOST, LABELS, PAGE, PASSWORD,
    PIN, PORT, Panel, QUERY, READ_ONLY, STORAGE, TRUST, USER, WELCOME,
};

impl Modal for kind::ChangePassword {
    type State = Box<crate::change_password::Change>;
    type Screen = (crate::change_password::Step, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.step, p.generated);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_password_change);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(radverk::storage::Secret::new(text));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::change_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.change_password(p, app, r);
}

impl Modal for kind::Profiles {
    type State = Box<crate::profiles::Panel>;
    type Screen = (
        Option<std::mem::Discriminant<Overlay>>,
        Option<Vec<usize>>,
        Option<String>,
        Option<bool>,
        bool,
        Option<(String, usize, bool)>,
        bool,
    );
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            p.overlay.as_ref().map(std::mem::discriminant),
            p.form.as_ref().map(|f| f.order()),
            p.search.clone(),
            p.review.as_ref().map(|r| r.expanded),
            p.test.is_some() || p.sign_in.is_some() || p.listing.is_some(),
            p.picker
                .as_ref()
                .map(|list| (list.filter.clone(), list.selected, list.system)),
            p.save_problem.is_some(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |p| {
        p.review
            .as_mut()
            .map_or(Approval::None, |r| Approval::Review(&mut r.body))
    };
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_profiles);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(radverk::storage::Secret::new(text));
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        (p.form.is_some() || !p.profiles.is_empty()).then_some(ProfileCommand(C::Step(d)))
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::profile_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.profiles(p, r, app);
}

impl Canvas<'_, '_> {
    fn picker(&mut self, p: &Panel, r: Rect, app: &App) {
        if let Some(view) = &p.overlay {
            return self.saved_actions(p, view, r);
        }
        let hits = p.matches();
        let count = hits.len();
        let pos = hits.iter().position(|&i| i == p.selected).unwrap_or(0);
        let w = (r.width - 4).min(100);
        let h = p.profiles.len().min(PAGE) as u16 + 12;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f
            .render_widget(Block::bordered().style(ink(FG)).border_style(ink(EDGE)), b);
        let x = b.x + 2;
        let y = b.y + 2;
        let width = w - 4;
        self.put(x, y, width, "Open a saved profile", ink(MINT).bold());
        self.put(
            x + width - 12,
            y,
            12,
            concat!("v", env!("CARGO_PKG_VERSION")),
            ink(DIM),
        );
        self.put(
            x + 27,
            y,
            width - 27,
            &format!("↑ ↓  Select     {} / {count}", (pos + 1).min(count)),
            ink(DIM),
        );

        if let Some(term) = &p.search {
            self.put(
                x,
                y + 1,
                width,
                &input_tail(&format!("Search   {term}▏"), width.into()),
                ink(CYAN),
            );
        } else {
            self.button(x, y + 1, " / Search ", ink(CYAN), ProfileCommand(C::Search));
            self.button(
                x + 12,
                y + 1,
                " l Local Docker ",
                ink(CYAN),
                ProfileCommand(C::LocalServer),
            );
            self.button(
                x + 30,
                y + 1,
                " F1 Help ",
                ink(CYAN),
                ProfileCommand(C::Guide),
            );
        }
        let name = (width - 10) / 3;
        let server = (width - 10 - name) * 3 / 5;
        let columns = [
            (2, 6, "Env"),
            (10, name, "Profile"),
            (10 + name, server, "Server"),
            (10 + name + server, width - 10 - name - server, "Database"),
        ];
        for (offset, size, label) in columns {
            self.put(x + offset, y + 2, size, label, ink(DIM));
        }
        let start = (pos + 1).saturating_sub(PAGE);
        for (row, &i) in hits.iter().skip(start).take(PAGE).enumerate() {
            let profile = &p.profiles[i];
            let line = y + 3 + row as u16;
            let active = i == p.selected;
            let style = if active { selected() } else { ink(FG) };
            self.item(
                b,
                line,
                if active { "›" } else { "" },
                style,
                ProfileCommand(C::Select(i)),
            );
            if app.connections.stars.contains(&profile.id) {
                self.put(x + 1, line, 1, "★", style.fg(GOLD));
            }
            let endpoint = profile.endpoint();
            let values = [
                profile.environment.as_str(),
                &profile.name,
                &endpoint,
                &profile.database,
            ];
            for ((offset, size, _), value) in columns.into_iter().zip(values) {
                self.put(x + offset, line, size, &clip(value, size - 1), style);
            }
            self.f.buffer_mut().set_style(
                Rect::new(x + 2, line, 6, 1),
                style.fg(env_color(profile.environment)),
            );
        }

        let bottom = b.bottom() - 3;
        if p.search.is_some() {
            self.button(x + 16, bottom, " Esc End search ", ink(CYAN), Dismiss);
        }
        if hits.is_empty() {
            self.put(
                x,
                y + 3,
                width,
                "No matches. Ctrl+U clears the search.",
                ink(GOLD),
            );
            return;
        }
        let profile = &p.profiles[p.selected];
        self.button(
            x,
            bottom - 1,
            " F2 Saved tabs ",
            ink(CYAN),
            ProfileCommand(C::Tabs),
        );
        self.button(
            x + 16,
            bottom - 1,
            " F4 Menu ",
            ink(CYAN),
            ProfileCommand(C::Menu(p.selected)),
        );
        if p.search.is_none() {
            self.button(
                x + 27,
                bottom - 1,
                " r Recover ",
                ink(CYAN),
                ProfileCommand(C::Recover),
            );
        }
        if profile.environment == Environment::Prod {
            self.put(
                x + 40,
                bottom - 1,
                width - 40,
                "PRODUCTION · Verify the target",
                ink(RED).bold(),
            );
        }
        let target = format!(
            "{} / {}  ·  {}",
            profile.environment, profile.database, profile.name
        );
        self.put(
            x,
            bottom - 3,
            width,
            &clip(&target, width),
            ink(env_color(profile.environment)),
        );
        self.put(
            x,
            bottom - 2,
            width,
            &clip(
                &format!(
                    "{} · {}",
                    crate::profiles::authentication(profile),
                    profile.endpoint()
                ),
                width,
            ),
            ink(FG),
        );
        if !p.message.is_empty() {
            self.put(x, bottom - 2, width, &" ".repeat(width as usize), ink(FG));
            self.put(
                x,
                bottom - 2,
                width,
                &clip(p.message, width),
                ink(if p.error { RED } else { CYAN }),
            );
        }
        self.button(
            x,
            bottom,
            " Enter Open ",
            selected(),
            ProfileCommand(C::Open),
        );
        if p.search.is_some() {
            self.button(
                x + 36,
                bottom,
                " F3 Favorite ",
                ink(GOLD),
                ProfileCommand(C::Star),
            );
            return;
        }
        self.button(x + 14, bottom, " a Add ", ink(CYAN), ProfileCommand(C::Add));
        self.button(
            x + 23,
            bottom,
            " i Import ",
            ink(CYAN),
            ProfileCommand(C::Import),
        );
        self.button(x + 35, bottom, " d Try the demo ", ink(CYAN), Dismiss);
        self.button(
            x + 52,
            bottom,
            " F3 Favorite ",
            ink(GOLD),
            ProfileCommand(C::Star),
        );
        self.button(x + width - 8, bottom, " q Quit ", ink(FG), Quit);
    }

    fn welcome(&mut self, p: &Panel, r: Rect) {
        let b = Rect::new((r.width - 68) / 2, (r.height - 17) / 2, 68, 17);
        self.f
            .render_widget(Block::bordered().style(ink(FG)).border_style(ink(EDGE)), b);
        let x = b.x + 4;
        let y = b.y + 2;
        self.put(
            x,
            y,
            60,
            concat!("Welcome to Radverk  ", env!("CARGO_PKG_VERSION")),
            ink(MINT).bold(),
        );
        if !p.loaded {
            self.put(x, y + 2, 60, p.message, ink(GOLD));
        } else {
            self.put(x + 32, y, 28, "↑ ↓  Select     Enter  Open", ink(DIM));
            for (i, (title, detail, action)) in WELCOME.into_iter().enumerate() {
                let line = y + 2 + i as u16 * 3;
                let (marker, style) = if i == p.selected {
                    ("›", selected())
                } else {
                    (" ", ink(CYAN).bg(ROW).bold())
                };
                self.button(x, line, &format!(" {marker} {title:<57}"), style, action);
                self.put(x + 9, line + 1, 51, detail, ink(DIM));
            }
        }
        if !p.busy() {
            self.button(
                x + 14,
                y + 12,
                " l Local Docker ",
                ink(CYAN),
                ProfileCommand(C::LocalServer),
            );
            self.button(
                x + 32,
                y + 12,
                " F1 Help ",
                ink(CYAN),
                ProfileCommand(C::Guide),
            );
            self.put(
                x,
                y + 11,
                60,
                "Getting started · radverk.dev/docs/getting-started/",
                ink(DIM),
            );
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if crate::collab::rex_available() {
                self.put(
                    x,
                    y + 10,
                    60,
                    "Rex · open Agents after setup. Sharing is optional.",
                    ink(DIM),
                );
            }
            self.button(x, y + 12, " Esc  Demo ", ink(FG), Dismiss);
            self.button(x + 50, y + 12, " q  Quit ", ink(FG), Quit);
        }
    }

    fn database_picker(&mut self, list: &crate::profiles::DatabasePicker, host: &str, r: Rect) {
        let w = (r.width - 4).min(88);
        let h = PAGE as u16 + 10;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Choose database "),
            b,
        );
        let (x, y, width) = (b.x + 3, b.y + 2, w - 6);
        self.put(x, y, width - 18, &clip(host, width - 18), ink(MINT));
        let count = list.hits.len();
        self.put(
            x + width - 18,
            y,
            18,
            &format!("{} / {count}", (list.selected + 1).min(count)),
            ink(DIM),
        );
        self.put(x, y + 1, 9, "Filter", ink(CYAN));
        self.put(
            x + 9,
            y + 1,
            width - 9,
            &input_tail(&format!("{}▏", list.filter), (width - 9).into()),
            ink(FG),
        );
        let start = (list.selected + 1).saturating_sub(PAGE);
        for (row, &i) in list.hits.iter().enumerate().skip(start).take(PAGE) {
            let active = row == list.selected;
            self.item(
                b,
                y + 3 + (row - start) as u16,
                &format!("{} {}", if active { "›" } else { " " }, list.names[i]),
                if active { selected() } else { ink(FG) },
                ProfileCommand(C::ChooseDatabase(i)),
            );
        }
        let bottom = b.bottom() - 3;
        self.button(
            x,
            bottom - 1,
            if list.system {
                " F4 Hide system "
            } else {
                " F4 Show system "
            },
            ink(CYAN),
            ProfileCommand(C::SystemDatabases),
        );
        self.button(
            x + 19,
            bottom - 1,
            " F5 Refresh ",
            ink(CYAN),
            ProfileCommand(C::Databases),
        );
        self.put(
            x + 34,
            bottom - 1,
            width - 34,
            "Search includes system databases",
            ink(DIM),
        );
        self.button(x, bottom, " Esc Type manually ", ink(CYAN), Dismiss);
        self.put(x + 21, bottom, 30, "↑ ↓ Select    Ctrl+U Clear", ink(DIM));
        if let Some(&i) = list.hits.get(list.selected) {
            self.button(
                x + width - 14,
                bottom,
                " Enter Choose ",
                selected(),
                ProfileCommand(C::ChooseDatabase(i)),
            );
        } else {
            self.put(
                x,
                y + 3,
                width,
                "No matches. Clear the filter or go back to type a name.",
                ink(GOLD),
            );
        }
    }

    fn save_problem(&mut self, problem: &crate::profiles::SaveProblem, r: Rect) {
        let w = (r.width - 4).min(88);
        let b = Rect::new((r.width - w) / 2, (r.height - 16) / 2, w, 16);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(RED).bold())
                .title(format!(" {} ", problem.title)),
            b,
        );
        let (x, y, width) = (b.x + 3, b.y + 2, w - 6);
        for (row, text, style) in [
            (0, problem.summary, ink(FG).bold()),
            (3, problem.reason, ink(GOLD)),
            (6, problem.help, ink(FG)),
        ] {
            self.f.render_widget(
                Paragraph::new(text).style(style).wrap(Wrap { trim: false }),
                Rect::new(x, y + row, width, 3),
            );
        }
        let bottom = b.bottom() - 3;
        self.button(x, bottom, " Esc Back ", ink(CYAN), Dismiss);
        if problem.session {
            self.button(
                x + 16,
                bottom,
                " S Session only ",
                ink(CYAN).bold(),
                ProfileCommand(C::SessionOnly),
            );
        }
        if problem.retry {
            self.button(
                x + width - 13,
                bottom,
                " Enter Retry ",
                selected(),
                ProfileCommand(C::RetrySave),
            );
        }
    }

    pub(super) fn profiles(&mut self, p: &mut Panel, r: Rect, app: &App) {
        let live = app.live();
        if p.setup {
            self.f.render_widget(Clear, r);
            self.f.buffer_mut().set_style(r, ink(FG));
        }
        if let Some(problem) = &p.save_problem {
            return self.save_problem(problem, r);
        }
        if p.setup && p.form.is_none() {
            if p.loaded && !p.profiles.is_empty() {
                return self.picker(p, r, app);
            }
            return self.welcome(p, r);
        }
        if let (Some(list), Some(f)) = (&p.picker, &p.form) {
            let port = if f.fields[PORT].is_empty() {
                if f.fields[HOST].contains('\\') {
                    "SQL Browser"
                } else {
                    "1433"
                }
            } else {
                &f.fields[PORT]
            };
            return self.database_picker(
                list,
                &format!("{} · {} · {}", f.environment, f.fields[HOST], port),
                r,
            );
        }
        if let Some(review) = &mut p.review {
            let creating = p.setup && review.old.is_none();
            let (title, submit) = if creating {
                (" Login and database verified ", " y  Save and open ")
            } else if review.group.is_some() {
                (" Save connection group ", " y  Save ")
            } else if review.next.is_some() {
                (" Save connection profile ", " y  Save ")
            } else {
                (" Remove connection profile ", " y  Remove ")
            };
            self.review_with_color(
                &mut review.body,
                r,
                title,
                if creating {
                    "Review the target · Esc returns to the form"
                } else {
                    "Review settings · Enter or Esc cancels"
                },
                submit,
                match &review.next {
                    Some(profile) if creating && profile.environment != Environment::Prod => {
                        if profile.trust_server_certificate {
                            GOLD
                        } else {
                            MINT
                        }
                    }
                    _ => RED,
                },
            );
            if review.group.is_none() {
                let lines =
                    review.body.target.lines + review.body.sql.as_ref().map_or(1, |s| s.lines);
                let height = (lines + 7).min(usize::from(r.height - 2)) as u16;
                self.button(
                    (r.width + crate::query::REVIEW_WIDTH) / 2 - 18,
                    (r.height - height) / 2 + 1,
                    if review.expanded {
                        " F2 Summary "
                    } else {
                        " F2 All settings "
                    },
                    ink(CYAN),
                    ProfileCommand(C::ReviewSettings),
                );
            }
            return;
        }
        let w = (r.width - 4).min(96);
        let can_diagnose = p.form.is_none()
            && p.profiles
                .get(p.selected)
                .is_some_and(|p| p.kerberos || p.entra.is_some());
        let h = if let Some(f) = &p.form
            && f.connection()
        {
            (f.order().len() as u16 + 11 + u16::from(f.kerberos())).max(18)
        } else if can_diagnose {
            24
        } else {
            22
        };
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + 2;
        let width = w - 6;
        let bottom = b.bottom() - 3;
        let title = match &p.form {
            Some(f) if f.group_path.is_some() => " Edit connection group ",
            Some(f) if f.import => " Import ADO.NET connection ",
            Some(f) if f.original.is_some() => " Edit connection profile ",
            Some(_) if p.setup => " Connect to SQL Server ",
            Some(_) => " New connection profile ",
            None => " Connection profiles ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        if let Some(f) = &p.form {
            self.put(
                x,
                y,
                width,
                if f.connection() {
                    "* Required   Tab Field   Space Change   Ctrl+U Clear"
                } else if p.setup {
                    "* Required    Tab / ↑ ↓  Field    Space / ← →  Change    Ctrl+U  Clear"
                } else if f.group_path.is_some() {
                    "Tab / ↑ ↓  Field    Ctrl+U  Clear"
                } else {
                    "Tab / ↑ ↓  Field    Space / ← →  Change option    Ctrl+U  Clear"
                },
                ink(DIM),
            );
            if f.connection() {
                if !p.busy() {
                    self.button(
                        x,
                        y + 1,
                        " F3 Databases ",
                        ink(CYAN),
                        ProfileCommand(C::Databases),
                    );
                    self.button(
                        x + 16,
                        y + 1,
                        if f.advanced {
                            " F4 Basic "
                        } else {
                            " F4 Advanced "
                        },
                        ink(CYAN),
                        ProfileCommand(C::Advanced),
                    );
                }
                if !p.busy() {
                    self.button(
                        x + width - 10,
                        y,
                        " F1 Help ",
                        ink(CYAN),
                        ProfileCommand(C::Hint),
                    );
                }
                if f.advanced && !f.limits && !p.busy() {
                    let tls = if f.fields[TRUST] == "true" {
                        "! Unchecked"
                    } else if !f.fields[PIN].is_empty() {
                        "* Pinned"
                    } else {
                        "Verify"
                    };
                    let group = if f.fields[GROUP].is_empty() {
                        "Root"
                    } else {
                        &f.fields[GROUP]
                    };
                    let changed = !f.fields[GROUP].is_empty() || !f.fields[COLOR].is_empty();
                    self.button(
                        x + 31,
                        y + 1,
                        &format!("F6 {}{tls}", if f.hide_tls { "▸" } else { "▾" }),
                        ink(if f.fields[TRUST] == "true" {
                            GOLD
                        } else {
                            CYAN
                        }),
                        ProfileCommand(C::ToggleTls),
                    );
                    self.button(
                        x + 49,
                        y + 1,
                        &clip(
                            &format!(
                                "F7 {}{}{group}",
                                if f.hide_group { "▸" } else { "▾" },
                                if changed { "*" } else { "" }
                            ),
                            width - 49,
                        ),
                        ink(CYAN),
                        ProfileCommand(C::ToggleGroup),
                    );
                } else {
                    let (tls, color) = if f.fields[TRUST] == "true" {
                        ("TLS · Server identity unchecked", GOLD)
                    } else if !f.fields[PIN].is_empty() {
                        ("TLS · Pinned certificate", CYAN)
                    } else {
                        ("TLS · Verify server certificate", DIM)
                    };
                    self.put(x + 32, y + 1, width - 32, tls, ink(color));
                }
            }
            for (row, &i) in f.order().iter().enumerate() {
                let active = i == f.field;
                let label = if i == PASSWORD && f.import {
                    "ADO.NET string"
                } else if i == USER && f.entra() {
                    "Entra account"
                } else {
                    LABELS[i]
                };
                let required = if p.setup && f.required(i) { " *" } else { "" };
                let line = y + 2 + row as u16;
                let style = if active {
                    selected()
                } else if f.connection() {
                    ink(match i {
                        HOST | PORT | DATABASE => CYAN,
                        AUTH | USER | PASSWORD | STORAGE | CLIENT | crate::profiles::TENANT => MINT,
                        GROUP | COLOR | TRUST | PIN | CONNECT | QUERY | READ_ONLY => GOLD,
                        _ => FG,
                    })
                } else {
                    ink(FG)
                };
                self.item(
                    b,
                    line,
                    &format!("{} {label}{required}", if active { "›" } else { " " }),
                    style,
                    ProfileCommand(C::Field(i)),
                );
                let mask;
                let value = match i {
                    CONNECT if f.fields[i].is_empty() && !active => "20 seconds (default)",
                    QUERY if f.fields[i].is_empty() && !active => "60 seconds (default)",
                    READ_ONLY if f.fields[i] == "true" => "[x] SELECT only · requires SQL helper",
                    READ_ONLY => "[ ] Read-only off · writes allowed",
                    HOST if f.fields[i].is_empty() && !active && !f.entra() => {
                        r"HOST or HOST\INSTANCE"
                    }
                    PORT if f.fields[i].is_empty() && !active && f.fields[HOST].contains('\\') => {
                        "SQL Browser"
                    }
                    PORT if f.fields[i].is_empty() && !active => "1433 (default)",
                    DATABASE if f.fields[i].is_empty() && !active => {
                        "Type a name or use F3 with login details"
                    }
                    PASSWORD if f.import && !f.secret.is_empty() => "••••••••",
                    PASSWORD if !f.secret.is_empty() => {
                        mask = "•".repeat(f.secret.chars().take((width - 21).into()).count());
                        &mask
                    }
                    PASSWORD if f.import => "Paste here · hidden",
                    PASSWORD if f.original.is_some() && cfg!(target_os = "linux") => {
                        "Blank keeps login if settings are unchanged"
                    }
                    PASSWORD if f.original.is_some() => {
                        "Blank keeps password for unchanged connection"
                    }
                    PASSWORD => "Required · hidden",
                    CLIENT if f.fields[i].is_empty() && !active => {
                        "GUID or use RADVERK_ENTRA_CLIENT_ID"
                    }
                    GROUP if f.fields[i].is_empty() && !active => "Optional · Team/Operations",
                    COLOR if f.fields[i].is_empty() => "Optional · RRGGBB",
                    PIN if f.fields[i].is_empty() && !active => {
                        "Optional · /path/to/server.pem or .der"
                    }
                    TRUST if f.fields[i] == "true" => match f.environment {
                        Environment::Dev => "[x] Skip verification · Server identity unchecked",
                        Environment::Local => "[x] Skip verification · Loopback only",
                        Environment::Stage | Environment::Prod => {
                            "[x] Skip verification · Not allowed here"
                        }
                    },
                    TRUST => "[ ] Verify server certificate",
                    ENV => f.environment.as_str(),
                    _ => &f.fields[i],
                };
                let color = match i {
                    ENV => env_color(f.environment),
                    TRUST if f.fields[TRUST] == "true" => GOLD,
                    _ if f.fields[i].is_empty() && !active => DIM,
                    _ => FG,
                };
                if matches!(i, AUTH | ENV | STORAGE) {
                    self.choice(
                        Rect::new(x + 21, line, width - 21, 1),
                        value,
                        style.fg(color),
                        |step| ProfileCommand(C::Cycle(i, step)),
                    );
                    continue;
                }
                let value = if active && !matches!(i, TRUST | PASSWORD | READ_ONLY) {
                    format!("{value}▏")
                } else {
                    value.to_owned()
                };
                self.put(
                    x + 21,
                    line,
                    width - 21,
                    &input_tail(&value, (width - 21).into()),
                    style.fg(color),
                );
            }
            let hint = if f.field == PIN {
                "Ctrl+K · Inspect the file and verify its SHA-256 before testing."
            } else if let Some(path) = &f.group_path {
                self.put(
                    x,
                    y + 5,
                    width,
                    &clip(&format!("Editing   {path}"), width),
                    ink(CYAN),
                );
                self.put(
                    x,
                    y + 7,
                    width,
                    "Use / for subgroups. Renaming moves all descendants.",
                    ink(FG),
                );
                self.put(
                    x,
                    y + 8,
                    width,
                    "Clear Color to inherit. A profile color takes priority.",
                    ink(FG),
                );
                "Review the new path and affected profile count before saving."
            } else if f.import {
                "Parse first. Check the server and TLS settings before testing."
            } else if f.kerberos() {
                self.put(
                    x,
                    bottom - 5,
                    width,
                    "Current ticket · Server FQDN and TLS verification required",
                    ink(CYAN),
                );
                "Use trusted servers only. The driver requests ticket delegation."
            } else if f.entra() {
                "name@domain · Tenant GUID · Ctrl+T to sign in and test"
            } else if f.persistent() && cfg!(target_os = "linux") {
                "TLS required · Save password in your desktop keyring."
            } else if !f.persistent() {
                "TLS required · Passwords stay in memory until exit."
            } else {
                "TLS required · Passwords are stored in macOS Keychain."
            };
            if f.connection() && !p.busy() {
                if f.advanced {
                    self.button(
                        x + width - 30,
                        bottom - 4,
                        if f.limits {
                            " F5 Groups "
                        } else if f.limits_changed() {
                            " F5 Limits* "
                        } else {
                            " F5 Limits "
                        },
                        ink(CYAN),
                        ProfileCommand(C::Limits),
                    );
                    if f.limits {
                        self.button(
                            x,
                            bottom - 4,
                            " F9 Reset limits ",
                            ink(CYAN),
                            ProfileCommand(C::ResetLimits),
                        );
                    } else {
                        self.button(
                            x,
                            bottom - 4,
                            " F9 Reset TLS ",
                            ink(CYAN),
                            ProfileCommand(C::ResetTls),
                        );
                        self.button(
                            x + 16,
                            bottom - 4,
                            " F10 Reset group ",
                            ink(CYAN),
                            ProfileCommand(C::ResetGroup),
                        );
                    }
                } else {
                    self.put(x, bottom - 4, width - 15, hint, ink(DIM));
                }
                let (title, action) = if f.original.is_none() {
                    (" F8 Import ", C::Import)
                } else {
                    (" F8 Duplicate ", C::Duplicate)
                };
                self.button(
                    x + width - 14,
                    bottom - 4,
                    title,
                    ink(CYAN),
                    ProfileCommand(action),
                );
            } else {
                self.put(x, bottom - 4, width, hint, ink(DIM));
            }
            if !p.busy() {
                self.button(x, bottom, " Esc Back ", ink(CYAN), Dismiss);
                if f.connection()
                    && (f.field == PIN || !f.fields[PIN].is_empty())
                    && (!p.certificate_failure() || p.show_details)
                {
                    self.button(
                        x + 29,
                        bottom,
                        " Ctrl+K TLS ",
                        ink(CYAN),
                        ProfileCommand(C::InspectPin),
                    );
                }
                if p.creating() && !f.import {
                    self.button(
                        x + width - 25,
                        bottom,
                        if p.failure.is_some() {
                            " Ctrl+T Retry connection "
                        } else {
                            " Ctrl+T Test connection "
                        },
                        selected(),
                        ProfileCommand(C::Test),
                    );
                } else {
                    if !f.import && f.group_path.is_none() {
                        self.button(
                            x + 15,
                            bottom,
                            " Ctrl+T Test ",
                            ink(CYAN),
                            ProfileCommand(C::Test),
                        );
                    }
                    self.button(
                        x + width - 19,
                        bottom,
                        if f.import {
                            " Ctrl+S Parse "
                        } else {
                            " Ctrl+S Review "
                        },
                        selected(),
                        ProfileCommand(C::Save),
                    );
                }
            }
        } else {
            let count = p.profiles.len();
            let index = if count == 0 { 0 } else { p.selected + 1 };
            self.put(
                x,
                y,
                width,
                &format!("{index} / {count}      Environment   Name · Database · Group"),
                ink(DIM),
            );
            let start = index.saturating_sub(PAGE);
            if !live {
                self.put(
                    x,
                    y + 1,
                    width,
                    "Real profiles · Test connects to SQL Server. Editor stays simulated.",
                    ink(GOLD),
                );
            }
            if count == 0 && p.loaded {
                self.put(
                    x,
                    y + 3,
                    width,
                    "No saved profiles. Choose Add or Import.",
                    ink(FG),
                );
            }
            for (row, (i, profile)) in p
                .profiles
                .iter()
                .enumerate()
                .skip(start)
                .take(PAGE)
                .enumerate()
            {
                let active = i == p.selected;
                let marker = profile
                    .color
                    .or_else(|| crate::connections::color(&p.colors, &profile.group));
                let badge = if marker.is_some() { "◆" } else { " " };
                let line = y + 2 + row as u16;
                let group = if profile.group.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", profile.group)
                };
                let label = format!(
                    "{} {badge}  {:<7} {} · {}{group}",
                    if active { "›" } else { " " },
                    profile.environment,
                    profile.name,
                    profile.database
                );
                let style = if active { selected() } else { ink(FG) };
                self.item(
                    b,
                    line,
                    &label,
                    style.fg(env_color(profile.environment)),
                    ProfileCommand(C::Select(i)),
                );
                self.profile_marker(x + 1, line, marker);
            }
            if !p.busy()
                && p.error
                && let Some(d) = p.diagnostics.detail()
            {
                self.diagnostic(x, y + 11, width, d);
            } else if let Some(profile) = p.profiles.get(p.selected) {
                let text = format!(
                    "{}{} / {} · {}",
                    if profile.session_password() {
                        "Session only · "
                    } else if profile.uses_secret_service() {
                        "Secret Service · "
                    } else {
                        ""
                    },
                    profile.endpoint(),
                    profile.database,
                    profile.login_label()
                );
                self.put(x, y + 11, width, &clip(&text, width), ink(FG));
                if let Some(a) = &profile.entra {
                    self.put(
                        x,
                        y + 12,
                        width,
                        &format!("{} · tenant {}", a.method.label(), a.tenant),
                        ink(CYAN),
                    );
                }
                if let Some(pin) = &profile.server_certificate {
                    self.put(
                        x,
                        if profile.entra.is_some() {
                            y + 13
                        } else {
                            y + 12
                        },
                        width,
                        &clip(&format!("TLS pin · {}", pin.path), width),
                        ink(CYAN),
                    );
                } else if profile.trust_server_certificate {
                    self.put(
                        x,
                        y + 12,
                        width,
                        "TLS encrypted · Server certificate NOT verified",
                        ink(GOLD),
                    );
                }
                if !live && !(profile.entra.is_some() && profile.server_certificate.is_some()) {
                    let text = format!("Start with radverk --profile {}", profile.name);
                    self.put(x, y + 13, width, &clip(&text, width), ink(DIM));
                }
            }
            if !p.busy() && p.loaded {
                if can_diagnose {
                    self.button(
                        x,
                        bottom - 1,
                        " d Test with diagnostics ",
                        ink(CYAN).bold(),
                        ProfileCommand(C::Diagnose),
                    );
                    self.put(
                        x + 27,
                        bottom - 1,
                        width - 27,
                        "Redacted · One test only",
                        ink(DIM),
                    );
                }
                for (offset, label, command) in [
                    (0, " a Add ", C::Add),
                    (9, " i Import ", C::Import),
                    (21, " e Edit ", C::Edit),
                    (31, " t Test ", C::Test),
                    (41, " Del Remove ", C::Remove),
                ] {
                    if count > 0 || matches!(command, C::Add | C::Import) {
                        self.button(
                            x + offset,
                            bottom,
                            label,
                            ink(if command == C::Remove { RED } else { CYAN }),
                            ProfileCommand(command),
                        );
                    }
                }
            }
            if !p.busy() {
                self.button(b.right() - 14, bottom, " Esc Close ", selected(), Dismiss);
            }
        }
        if let Some(failure) = &p.failure {
            // The form hints, advanced controls and retry action occupy
            // separate rows. Reserve one line for the failed test and F2.
            let line = bottom - 1;
            self.button(
                x + width - 12,
                line,
                if p.show_details {
                    " F2 Hide "
                } else {
                    " F2 Details "
                },
                ink(CYAN),
                ProfileCommand(C::Details),
            );
            if p.show_details {
                self.put(
                    x,
                    line,
                    width - 13,
                    &format!("Stage  {}    Code  {}", failure.stage, failure.code),
                    ink(CYAN),
                );
            } else {
                self.put(
                    x,
                    line,
                    width - 13,
                    &format!("Test failed · Stage  {}", failure.stage),
                    ink(GOLD),
                );
            }
            if p.certificate_failure() && !p.show_details {
                self.button(
                    x + width - 41,
                    line,
                    " Ctrl+K Manage certificate ",
                    ink(CYAN),
                    ProfileCommand(C::InspectPin),
                );
            }
        }
        if let Some(stage) = p
            .test
            .as_ref()
            .and_then(|test| test.expanded_stage(std::time::Instant::now()))
        {
            self.put(
                x,
                bottom - 1,
                width,
                &format!("Connection test · {stage}"),
                ink(CYAN),
            );
        }
        if (p.test.is_some() || p.listing.as_ref().is_some_and(|p| !p.cancelled()))
            && p.sign_in.is_none()
        {
            self.button(x, bottom, " Esc Cancel ", ink(GOLD), Dismiss);
        }
        if let Some(flow) = &p.sign_in
            && !flow.stop.is_cancelled()
        {
            self.button(x, bottom, " Esc Cancel ", ink(GOLD), Dismiss);
            if let Some(challenge) = flow.challenge() {
                use crate::identity::Command as I;
                self.button(
                    x + 16,
                    bottom,
                    " o Open page ",
                    ink(CYAN),
                    Identity(I::Open),
                );
                self.button(
                    x + 32,
                    bottom,
                    " y Copy code ",
                    ink(CYAN),
                    Identity(I::Copy),
                );
                self.put(
                    x,
                    bottom - 3,
                    width,
                    &format!("Visit {}", challenge.url),
                    ink(CYAN),
                );
                self.put(
                    x,
                    bottom - 2,
                    width,
                    &format!(
                        "Enter code   {}   ·   {} s left",
                        challenge.code.as_str(),
                        challenge
                            .deadline
                            .saturating_duration_since(std::time::Instant::now())
                            .as_secs()
                    ),
                    ink(MINT).bold(),
                );
                return;
            }
        }
        self.f.render_widget(
            Paragraph::new(
                p.test
                    .as_ref()
                    .or_else(|| p.listing.as_ref().filter(|p| !p.cancelled()))
                    .map_or_else(|| p.message.to_owned(), |test| test.label(p.message)),
            )
            .style(ink(if p.error { GOLD } else { MINT }))
            .wrap(Wrap { trim: false }),
            Rect::new(x, bottom - 3, width, 2),
        );
    }

    fn change_password(&mut self, change: &crate::change_password::Change, app: &App, r: Rect) {
        use crate::change_password::{Command::*, Step};
        let (x, y, w) = self.security_frame(r, " Change SQL password ");
        let p = &change.profile;
        self.put(x, y, w, change.reason, ink(GOLD).bold());
        self.put(
            x,
            y + 1,
            w,
            &format!(
                "{} · {} · {} / {}",
                p.environment,
                p.name,
                p.endpoint(),
                p.database
            ),
            ink(FG),
        );
        self.put(x, y + 2, w, &format!("Login   {}", p.user), ink(FG));
        let store = if change.draft().is_some() {
            "Profile draft"
        } else if !p.needs_keyring() {
            "Session only"
        } else if cfg!(target_os = "macos") {
            "macOS Keychain"
        } else {
            "Linux Secret Service"
        };
        let tls = if p.trust_server_certificate {
            "TLS · Server certificate NOT verified"
        } else {
            "TLS · Verification required"
        };
        self.put(
            x,
            y + 3,
            w,
            &format!("{store}   ·   {tls}"),
            ink(if p.trust_server_certificate {
                GOLD
            } else {
                DIM
            }),
        );
        let mut related = app
            .sources
            .iter()
            .map(|s| &s.profile)
            .filter(|q| {
                q.id != p.id
                    && q.uses_password()
                    && q.same_server(p)
                    && q.user.eq_ignore_ascii_case(&p.user)
            })
            .map(|q| q.name.as_str())
            .collect::<Vec<_>>();
        related.sort();
        related.dedup();
        if !related.is_empty() {
            self.put(
                x,
                y + 4,
                w,
                &format!("Update separately · {}", related.join(", ")),
                ink(GOLD),
            );
        }
        let status = match change.step {
            Step::Change => "Server · Changing password…     Login · Pending     Storage · Pending",
            Step::Uncertain => {
                "Server · Unconfirmed     Login · Check needed     Storage · Unchanged"
            }
            Step::Verify => "Server · Unconfirmed     Login · Checking…     Storage · Unchanged",
            Step::Store | Step::RetryStore => {
                "Server · Changed     Login · Verified     Storage · Saving…"
            }
            Step::Unsaved => "Server · Changed     Login · Verified     Storage · Failed",
            Step::Edit => "No changes yet · A successful change signs you in without running SQL.",
        };
        self.put(x, y + 6, w, status, ink(CYAN));
        if change.busy() {
            return;
        }
        self.put(x, y + 15, w, change.error, ink(RED));
        if change.step != Step::Edit {
            self.button(x, y + 19, " Esc Close ", ink(CYAN), Dismiss);
            if change.step == Step::Uncertain {
                self.put(
                    x,
                    y + 9,
                    w,
                    "Check the new password before attempting another change.",
                    ink(FG),
                );
                self.button(
                    x,
                    y + 12,
                    " F5 Verify new login ",
                    selected(),
                    PasswordStep(Verify),
                );
            } else {
                self.put(
                    x,
                    y + 9,
                    w,
                    "Retry only local storage, or keep the new password in memory.",
                    ink(FG),
                );
                self.button(
                    x,
                    y + 12,
                    " F5 Retry storage ",
                    selected(),
                    PasswordStep(Retry),
                );
                self.button(
                    x + 23,
                    y + 12,
                    " F6 Session only ",
                    ink(CYAN),
                    PasswordStep(Session),
                );
            }
            return;
        }
        for (i, label) in ["New password", "Confirm password"].iter().enumerate() {
            let row = Rect::new(x, y + 8 + 2 * i as u16, w, 1);
            let active = change.field == i;
            let style = if active { selected() } else { ink(FG).bg(ROW) };
            self.f.buffer_mut().set_style(row, style);
            self.put(x, row.y, 20, label, style);
            let mask = change.mask(i);
            let field = if active { format!("{mask}▏") } else { mask };
            self.put(
                x + 20,
                row.y,
                w - 20,
                &input_tail(&field, (w - 20) as usize),
                style,
            );
            self.hits.push((row, PasswordField(i)));
        }
        if change.matches() {
            self.put(x, y + 11, w, "Passwords match", ink(MINT));
        } else if !change.mask(1).is_empty() {
            self.put(x, y + 11, w, "Passwords do not match", ink(GOLD));
        }
        self.button(
            x,
            y + 13,
            " F4 Generate ",
            ink(CYAN),
            PasswordStep(Generate),
        );
        if change.generated {
            self.button(
                x + 16,
                y + 13,
                " F2 Copy generated password ",
                ink(GOLD),
                PasswordStep(CopyGenerated),
            );
            self.put(
                x,
                y + 14,
                w,
                "Keep a secure copy before submitting. Clipboard history may retain it.",
                ink(GOLD),
            );
        }
        self.put(
            x,
            y + 17,
            w,
            "Tab  Switch field    Ctrl+U  Clear field    Enter  Next / submit",
            ink(DIM),
        );
        self.button(x, y + 19, " Esc  Cancel ", ink(FG), Dismiss);
        self.button(
            x + w - 29,
            y + 19,
            " Change password and sign in ",
            selected(),
            Confirm,
        );
    }
}

impl Canvas<'_, '_> {
    fn saved_actions(&mut self, p: &Panel, view: &Overlay, r: Rect) {
        let w = (r.width - 4).min(100);
        let h = PAGE as u16 + 10;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let profile = &p.profiles[p.selected];
        let title = match view {
            Overlay::Menu(_) => " Profile actions ",
            Overlay::Tabs { .. } => " Saved query tabs ",
        };
        self.f
            .render_widget(Block::bordered().border_style(ink(EDGE)).title(title), b);
        let x = b.x + 2;
        let y = b.y + 2;
        let width = w - 4;
        self.put(
            x,
            y,
            width,
            &clip(
                &format!(
                    "{} · {} · {} / {}",
                    profile.environment,
                    profile.name,
                    profile.endpoint(),
                    profile.database
                ),
                width,
            ),
            ink(env_color(profile.environment)).bold(),
        );
        self.button(x, b.bottom() - 3, " Esc Back ", ink(CYAN), Dismiss);
        match view {
            Overlay::Menu(index) => {
                if profile.environment == Environment::Prod {
                    self.put(
                        x,
                        y + 1,
                        width,
                        "PRODUCTION · Verify the target",
                        ink(RED).bold(),
                    );
                }
                for (i, &(command, label)) in MENU.iter().enumerate() {
                    self.item(
                        b,
                        y + 3 + i as u16,
                        label,
                        if i == *index { selected() } else { ink(FG) },
                        ProfileCommand(command),
                    );
                }
            }
            Overlay::Tabs {
                rows,
                cursor,
                prod,
                different,
            } => {
                if *prod {
                    self.put(
                        x,
                        y + 1,
                        width,
                        "PRODUCTION · Verify the target",
                        ink(RED).bold(),
                    );
                }
                if *different {
                    self.put(
                        x,
                        y + 2,
                        width,
                        "! Different database or profile · Check each target",
                        ink(GOLD),
                    );
                }
                if rows.is_empty() {
                    let msg = if p.busy() {
                        "Reading workspace…"
                    } else if p.error {
                        p.message
                    } else {
                        "No saved tabs. Open starts a blank query."
                    };
                    self.put(x, y + 4, width, msg, ink(if p.error { RED } else { FG }));
                    return;
                }
                let start = (cursor + 1).saturating_sub(PAGE);
                let col = (width - 12) / 3;
                for (line, i) in (start..rows.len()).take(PAGE).enumerate() {
                    let row = &rows[i];
                    let target = row.profile.map(|j| &p.profiles[j]);
                    let style = if *cursor == i { selected() } else { ink(FG) };
                    let pos = y + 4 + line as u16;
                    self.put(x, pos, 1, if row.active { "●" } else { " " }, style);
                    self.put(
                        x + 2,
                        pos,
                        col,
                        &clip(&display_text(&row.name), col - 1),
                        style,
                    );
                    let env = target.map_or("SKIP", |p| p.environment.as_str());
                    self.put(
                        x + 2 + col,
                        pos,
                        6,
                        env,
                        style.fg(target.map_or(GOLD, |p| env_color(p.environment))),
                    );
                    self.put(
                        x + 8 + col,
                        pos,
                        col,
                        &clip(target.map_or("Unavailable", |p| p.name.as_str()), col - 1),
                        style,
                    );
                    let differs =
                        row.profile != Some(p.selected) || row.database != profile.database;
                    let mark = if differs { "! " } else { "  " };
                    self.put(
                        x + 8 + 2 * col,
                        pos,
                        width - 8 - 2 * col,
                        &clip(
                            &format!("{mark}{}", display_text(&row.database)),
                            width - 8 - 2 * col,
                        ),
                        if differs { style.fg(GOLD) } else { style },
                    );
                }
                self.put(
                    x + 12,
                    b.bottom() - 3,
                    width - 12,
                    &format!(
                        "↑ ↓  {} / {}   ● Saved active tab   No login or SQL",
                        cursor + 1,
                        rows.len()
                    ),
                    ink(DIM),
                );
            }
        }
    }
}
