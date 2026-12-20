use super::*;
use crate::profiles::{
    AUTH, CLIENT, COLOR, Command as C, DATABASE, ENV, GROUP, HOST, LABELS, PAGE, PASSWORD, PIN,
    PORT, Panel, STORAGE, TRUST, USER,
};

impl Modal for kind::ChangePassword {
    type State = Box<crate::change_password::Change>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_password_change);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(radverk::storage::Secret::new(text));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::change_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.change_password(p, r);
}

impl Modal for kind::Profiles {
    type State = Box<crate::profiles::Panel>;
    type Screen = (
        Option<&'static [usize]>,
        bool,
        bool,
        Option<(String, usize)>,
        bool,
    );
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            p.form.as_ref().map(|f| f.order()),
            p.review.is_some(),
            p.sign_in.is_some() || p.listing.is_some(),
            p.picker
                .as_ref()
                .map(|list| (list.filter.clone(), list.selected)),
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
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ProfileCommand(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::profile_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.profiles(p, r, !app.sources.is_empty());
}

impl Canvas<'_, '_> {
    fn picker(&mut self, p: &Panel, r: Rect) {
        let count = p.profiles.len();
        let w = (r.width - 4).min(100);
        let h = count.min(PAGE) as u16 + 12;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f
            .render_widget(Block::bordered().style(ink(FG)).border_style(ink(EDGE)), b);
        let x = b.x + 2;
        let y = b.y + 2;
        let width = w - 4;
        self.put(x, y, width, "Open a saved profile", ink(MINT).bold());
        self.put(
            x + 27,
            y,
            width - 27,
            &format!("↑ ↓  Select     {} / {count}", p.selected + 1),
            ink(DIM),
        );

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
        let start = (p.selected + 1).saturating_sub(PAGE);
        for (i, profile) in p.profiles.iter().enumerate().skip(start).take(PAGE) {
            let line = y + 3 + (i - start) as u16;
            let active = i == p.selected;
            let style = if active { selected() } else { ink(FG) };
            self.item(
                b,
                line,
                if active { "›" } else { "" },
                style,
                ProfileCommand(C::Select(i)),
            );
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
        let profile = &p.profiles[p.selected];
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
            &clip(&profile.endpoint(), width),
            ink(FG),
        );
        self.button(
            x,
            bottom,
            " Enter Open ",
            selected(),
            ProfileCommand(C::Open),
        );
        self.button(x + 14, bottom, " a Add ", ink(CYAN), ProfileCommand(C::Add));
        self.button(
            x + 23,
            bottom,
            " i Import ",
            ink(CYAN),
            ProfileCommand(C::Import),
        );
        self.button(x + 35, bottom, " d Try the demo ", ink(CYAN), Dismiss);
        self.button(x + width - 8, bottom, " q Quit ", ink(FG), Quit);
    }

    fn welcome(&mut self, p: &Panel, r: Rect) {
        let b = Rect::new((r.width - 68) / 2, (r.height - 17) / 2, 68, 17);
        self.f
            .render_widget(Block::bordered().style(ink(FG)).border_style(ink(EDGE)), b);
        let x = b.x + 4;
        let y = b.y + 2;
        self.put(x, y, 60, "Welcome to Radverk", ink(MINT).bold());
        if !p.loaded {
            self.put(x, y + 2, 60, p.message, ink(GOLD));
        } else {
            for (offset, title, detail, action, style) in [
                (
                    2,
                    " Enter   Connect to SQL Server",
                    "Enter a server, database and sign-in details.",
                    ProfileCommand(C::Add),
                    selected(),
                ),
                (
                    5,
                    " i       Import a connection string",
                    "Paste an ADO.NET string into a hidden field.",
                    ProfileCommand(C::Import),
                    ink(CYAN).bg(ROW).bold(),
                ),
                (
                    8,
                    " d       Try the demo",
                    "Explore sample rows offline. SQL is simulated.",
                    Dismiss,
                    ink(CYAN).bg(ROW).bold(),
                ),
            ] {
                self.button(x, y + offset, &format!("{title:<60}"), style, action);
                self.put(x + 9, y + offset + 1, 52, detail, ink(DIM));
            }
        }
        if !p.busy() {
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
        self.button(x, bottom, " Esc Back ", ink(CYAN), Dismiss);
        self.put(x + 14, bottom, 33, "↑ ↓ Select    Ctrl+U Clear", ink(DIM));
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

    pub(super) fn profiles(&mut self, p: &mut Panel, r: Rect, live: bool) {
        if p.setup {
            self.f.render_widget(Clear, r);
            self.f.buffer_mut().set_style(r, ink(FG));
        }
        if let Some(problem) = &p.save_problem {
            return self.save_problem(problem, r);
        }
        if p.setup && p.form.is_none() {
            if p.loaded && !p.profiles.is_empty() {
                return self.picker(p, r);
            }
            return self.welcome(p, r);
        }
        if let (Some(list), Some(f)) = (&p.picker, &p.form) {
            return self.database_picker(list, &f.fields[HOST], r);
        }
        if let Some(review) = &mut p.review {
            let (title, submit) = if p.setup {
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
                if p.setup {
                    "Review the target · Esc returns to the form"
                } else {
                    "Review settings · Enter or Esc cancels"
                },
                submit,
                match &review.next {
                    Some(profile) if p.setup && profile.environment != Environment::Prod => {
                        if profile.trust_server_certificate {
                            GOLD
                        } else {
                            MINT
                        }
                    }
                    _ => RED,
                },
            );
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
                if p.setup {
                    "* Required    Tab  Next    Space  Change option    Ctrl+U  Clear"
                } else if f.group_path.is_some() {
                    "Tab / ↑ ↓  Field    Ctrl+U  Clear"
                } else {
                    "Tab / ↑ ↓  Field    Ctrl+U  Clear    Space  Change option"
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
                if !f.advanced {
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
                let style = if active { selected() } else { ink(FG) };
                self.item(
                    b,
                    line,
                    &format!("{} {label}{required}", if active { "›" } else { " " }),
                    style,
                    ProfileCommand(C::Field(i)),
                );
                let value = match i {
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
                    PASSWORD if !f.secret.is_empty() => "••••••••",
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
                let value = if matches!(i, AUTH | ENV | STORAGE) {
                    format!("◀  {value}  ▶")
                } else if active && i != TRUST && i != PASSWORD {
                    format!("{value}▏")
                } else {
                    value.to_owned()
                };
                let color = match i {
                    ENV => env_color(f.environment),
                    TRUST if f.fields[TRUST] == "true" => GOLD,
                    _ if f.fields[i].is_empty() && !active => DIM,
                    _ => FG,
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
                "Verify the file first · Ctrl+U then re-enter the path to renew a pin."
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
            } else if f.persistent() {
                "TLS required · Save password in your desktop keyring."
            } else if cfg!(target_os = "linux") {
                "TLS required · Passwords stay in memory until exit."
            } else {
                "TLS required · Passwords are stored in macOS Keychain."
            };
            self.put(x, bottom - 4, width, hint, ink(DIM));
            if !p.busy() {
                self.button(x, bottom, " Esc Back ", ink(CYAN), Dismiss);
                if p.setup && !f.import {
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
                    if profile.uses_secret_service() {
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
            let line = if p.form.is_some() { bottom } else { bottom - 1 };
            let offset = if p.setup { 14 } else { 31 };
            self.button(
                x + offset,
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
                self.put(x, bottom - 4, width, &" ".repeat(width as usize), ink(FG));
                self.put(
                    x,
                    bottom - 4,
                    width,
                    &format!("Stage  {}    Code  {}", failure.stage, failure.code),
                    ink(CYAN),
                );
            }
        }
        if p.listing.as_ref().is_some_and(|stop| !stop.is_cancelled()) && p.sign_in.is_none() {
            self.button(x, bottom, " Esc Cancel ", ink(GOLD), Dismiss);
        }
        if let Some(flow) = &p.sign_in
            && !flow.stop.is_cancelled()
        {
            self.button(x, bottom, " Esc Cancel ", ink(GOLD), Dismiss);
            if let Some(challenge) = flow.challenge() {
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
                    &format!("Enter code   {}", challenge.code.as_str()),
                    ink(MINT).bold(),
                );
                return;
            }
        }
        self.f.render_widget(
            Paragraph::new(p.message)
                .style(ink(if p.error { GOLD } else { MINT }))
                .wrap(Wrap { trim: false }),
            Rect::new(x, bottom - 3, width, 2),
        );
    }

    pub(super) fn change_password(&mut self, change: &crate::change_password::Change, r: Rect) {
        let w = (r.width - 4).min(88);
        let b = Rect::new((r.width - w) / 2, (r.height - 17) / 2, w, 17);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Change SQL password "),
            b,
        );
        let (x, y, width) = (b.x + 3, b.y + 2, w - 6);
        let p = &change.profile;
        self.put(x, y, width, change.reason, ink(GOLD).bold());
        self.put(
            x,
            y + 2,
            width,
            &clip(
                &format!("{} · {} · {}", p.environment, p.name, p.endpoint()),
                width,
            ),
            ink(FG),
        );
        self.put(
            x,
            y + 3,
            width,
            &clip(&format!("Login               {}", p.user), width),
            ink(FG),
        );
        if p.trust_server_certificate {
            self.put(
                x,
                y + 4,
                width,
                "TLS · Server certificate NOT verified",
                ink(GOLD),
            );
        }
        for (i, label) in ["New password", "Confirm password"].iter().enumerate() {
            let row = Rect::new(x, y + 6 + 2 * i as u16, width, 1);
            let active = change.field == i && !change.busy();
            let style = if active { selected() } else { ink(FG).bg(ROW) };
            self.f.buffer_mut().set_style(row, style);
            self.put(x, row.y, 20, label, style);
            self.put(x + 20, row.y, width - 20, change.mask(i), style);
            if active {
                self.put(x + 20 + change.mask(i).width() as u16, row.y, 1, "▏", style);
            }
            self.hits.push((row, PasswordField(i)));
        }
        if change.busy() {
            self.put(x, y + 12, width, "Changing password…", ink(CYAN));
            return;
        }
        self.put(x, y + 10, width, change.error, ink(RED));
        self.put(
            x,
            y + 11,
            width,
            "Tab  Switch field    Ctrl+U  Clear field    Enter  Next / submit",
            ink(DIM),
        );
        self.button(x, y + 13, " Esc  Cancel ", ink(FG), Dismiss);
        let ok = " Change password and sign in ";
        self.button(
            x + width - ok.width() as u16,
            y + 13,
            ok,
            selected(),
            Confirm,
        );
    }
}
