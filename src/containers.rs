//! Docker lifecycle jobs and the local SQL Server dialog.
mod docker;
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use docker::{Docker, Server};
use radverk::storage::{Result, Secret};
use zeroize::Zeroize;

pub const IMAGES: [&str; 2] = [
    "mcr.microsoft.com/mssql/server:2022-latest",
    "mcr.microsoft.com/mssql/server:2025-latest",
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Back,
    Refresh,
    New,
    Step(isize),
    Select(usize),
    Cycle(usize, isize),
    Toggle,
    Create,
    Start,
    Stop,
    Profile,
    Sample,
    Usage,
    Remove,
    Confirm,
    Purge,
}

#[derive(Clone, Default)]
pub struct Form {
    pub field: usize,
    pub name: String,
    pub port: String,
    pub password: Secret,
    pub image: usize,
    pub named: bool,
    pub accepted: bool,
}
impl Form {
    fn validate(&self) -> Result<u16> {
        if !self.accepted {
            return Err(
                "Accept the Microsoft SQL Server Developer license to create a server.".into(),
            );
        }
        if !docker::valid_name(&self.name) {
            return Err(
                "Use 2–40 letters, digits, dots, _ or - and begin with a letter or digit.".into(),
            );
        }
        if !self.port.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Use digits for the host port.".into());
        }
        let port = self
            .port
            .parse::<u16>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or("Enter a port from 1 to 65535.")?;
        let p = &self.password;
        let classes = [
            p.chars().any(|c| c.is_ascii_lowercase()),
            p.chars().any(|c| c.is_ascii_uppercase()),
            p.chars().any(|c| c.is_ascii_digit()),
            p.chars().any(|c| c.is_ascii_punctuation()),
        ];
        if !(8..=128).contains(&p.encode_utf16().count())
            || p.chars().any(char::is_control)
            || classes.into_iter().filter(|v| *v).count() < 3
        {
            return Err(
                "Use 8–128 characters with at least three of a–z, A–Z, 0–9 and symbols.".into(),
            );
        }
        Ok(port)
    }
    fn input(&mut self) -> Option<&mut String> {
        match self.field {
            0 => Some(&mut self.name),
            1 => Some(&mut self.port),
            2 => Some(&mut self.password),
            _ => None,
        }
    }
    fn cycle(&mut self, step: isize) {
        match self.field {
            3 => {
                self.image = (self.image as isize + step).rem_euclid(IMAGES.len() as isize) as usize
            }
            4 => self.named = !self.named,
            5 => self.accepted = !self.accepted,
            _ => {}
        }
    }
}

#[derive(Clone)]
pub(crate) struct Installation {
    docker: Docker,
    server: Server,
}

impl Installation {
    pub fn name(&self) -> &str {
        &self.server.name
    }
    pub fn verify(&self) -> Result<()> {
        self.docker.verify(&self.server)
    }
    fn matches(&self, source: &crate::workspace::Source) -> bool {
        use radverk::storage::Environment;
        let p = &source.profile;
        self.server.ready
            && self.server.state == "running"
            && !source.retired
            && matches!(p.environment, Environment::Local | Environment::Dev)
            && p.host == "127.0.0.1"
            && p.port.unwrap_or(1433) == self.server.port
            && p.instance.is_none()
    }
    pub fn check_backup(name: &str) -> Result<()> {
        if ["AdventureWorks", "AdventureWorksLT", "AdventureWorksDW"]
            .iter()
            .any(|prefix| {
                name.strip_prefix(prefix).is_some_and(|v| {
                    v.is_empty() || v.len() == 4 && v.bytes().all(|c| c.is_ascii_digit())
                })
            })
        {
            Ok(())
        } else {
            Err("Expected an AdventureWorks, LT or DW database backup.".into())
        }
    }
}

enum Update {
    Usage(String, Result<String>),
    List(Docker, Vec<Server>, String),
    Created(Server, Secret),
    Started(String),
    Reload(String),
}
#[derive(Default)]
pub struct Panel {
    docker: Option<Docker>,
    job: Option<Job<Update>>,
    credential: Option<(String, Secret)>,
    pub rows: Vec<Server>,
    pub usage: std::collections::HashMap<String, String>,
    pub selected: usize,
    pub form: Option<Form>,
    pub removal: Option<bool>,
    pub status: String,
    pub error: bool,
}
impl Panel {
    pub fn open() -> Self {
        let mut p = Self::default();
        p.refresh();
        p
    }
    pub fn available(&self) -> bool {
        self.docker.is_some()
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn launch(&mut self, status: &str, job: impl FnOnce() -> Result<Update> + Send + 'static) {
        self.job = Some(start(job));
        self.status = status.into();
        self.error = false;
    }
    fn refresh(&mut self) {
        self.launch("Checking local Docker and SQL logins…", || {
            let docker = Docker::local()?;
            let rows = docker.list()?;
            Ok(Update::List(docker, rows, String::new()))
        });
    }
    fn reload(&mut self, message: String) {
        let Some(d) = self.docker.clone() else { return };
        self.launch("Refreshing local servers…", move || {
            let rows = d.list()?;
            Ok(Update::List(d, rows, message))
        });
    }
    fn start_server(&mut self, d: Docker, row: Server) {
        self.launch("Starting SQL Server…", move || {
            d.start(&row)?;
            Ok(Update::Started(row.id))
        });
    }
    pub fn tick(&mut self) {
        let Some(result) = poll(&mut self.job) else {
            return;
        };
        match result {
            Err(e) => {
                self.status = e.into();
                self.error = true;
                if self.form.is_none() {
                    self.docker = None;
                    self.rows.clear();
                    self.status.push_str("  Press r to refresh.");
                }
            }
            Ok(Update::Usage(id, result)) => match result {
                Ok(size) => {
                    self.usage.insert(id, size);
                    self.status = "Disk usage refreshed.".into();
                }
                Err(e) => {
                    self.usage.remove(&id);
                    self.error = true;
                    self.status = e.into();
                }
            },
            Ok(Update::List(d, rows, message)) => {
                self.usage.clear();
                self.status = message;
                if self
                    .credential
                    .as_ref()
                    .is_some_and(|(id, _)| !rows.iter().any(|r| r.id == *id))
                {
                    self.credential = None;
                }
                let id = self.current().map(|r| &r.id);
                self.selected = rows.iter().position(|v| Some(&v.id) == id).unwrap_or(0);
                self.rows = rows;
                self.docker = Some(d);
            }
            Ok(Update::Created(row, password)) => {
                self.form = None;
                self.credential = Some((row.id.clone(), password));
                self.selected = self.rows.len();
                self.rows.push(row.clone());
                self.start_server(self.docker.clone().unwrap(), row);
            }
            Ok(Update::Started(id)) => {
                let d = self.docker.clone().unwrap();
                if let Some(row) = self.rows.get_mut(self.selected) {
                    row.state = "starting".into();
                }
                self.launch(
                    "Running · Waiting for SQL Server to accept logins…",
                    move || {
                        d.wait(&id)?;
                        Ok(Update::Reload(
                            "SQL Server is ready. Press p to review a LOCAL profile.".into(),
                        ))
                    },
                );
            }
            Ok(Update::Reload(message)) => self.reload(message),
        }
    }
    pub fn current(&self) -> Option<&Server> {
        self.rows.get(self.selected)
    }
    pub fn paste(&mut self, s: Secret) {
        if !self.busy()
            && let Some(input) = self.form.as_mut().and_then(Form::input)
        {
            if s.chars().any(char::is_control) || input.len() + s.len() > 512 {
                self.status = "Paste one short line without control characters.".into();
                self.error = true;
            } else {
                input.push_str(&s);
                self.status.clear();
            }
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        if self.busy() || k.modifiers.intersects(Mods::ALT) {
            return None;
        }
        let cmd = if k.code == Esc {
            C::Back
        } else if self.removal.is_some() {
            match k.code {
                _ if self.removal == Some(false) && crate::dialog::input::confirms(k) => C::Confirm,
                Char('D')
                    if self.removal == Some(true)
                        && k.kind == KeyEventKind::Press
                        && (k.modifiers - Mods::SHIFT).is_empty() =>
                {
                    C::Purge
                }
                Char(' ') if k.kind == KeyEventKind::Press => C::Toggle,
                Enter => C::Back,
                _ => return None,
            }
        } else if let Some(f) = &mut self.form {
            match k.code {
                Char('s') if k.modifiers == Mods::CONTROL && k.kind == KeyEventKind::Press => {
                    C::Create
                }
                Tab | Down | Enter => C::Step(1),
                Up | BackTab => C::Step(-1),
                Left | Right if k.modifiers.is_empty() && matches!(f.field, 3 | 4) => {
                    C::Cycle(f.field, if k.code == Left { -1 } else { 1 })
                }
                Char(' ') if f.field >= 3 && k.kind == KeyEventKind::Press => C::Toggle,
                _ => {
                    let input = f.input()?;
                    match k.code {
                        Backspace => {
                            input.pop();
                        }
                        Char('u') if k.modifiers == Mods::CONTROL => input.zeroize(),
                        Char(c)
                            if !c.is_control()
                                && (k.modifiers - Mods::SHIFT).is_empty()
                                && input.len() < 512 =>
                        {
                            input.push(c)
                        }
                        _ => return None,
                    }
                    self.status.clear();
                    return None;
                }
            }
        } else {
            match k.code {
                Up => C::Step(-1),
                Down => C::Step(1),
                _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => return None,
                Char('a') => C::Sample,
                Char('u') => C::Usage,
                Char('n') => C::New,
                Char('r') => C::Refresh,
                Char('s') => C::Start,
                Char('t') => C::Stop,
                Char('p') => C::Profile,
                Char('d') => C::Remove,
                _ => return None,
            }
        };
        Some(Action::DockerCommand(cmd))
    }
    fn action(&mut self, cmd: Command) {
        use Command::*;
        self.status.clear();
        self.error = false;
        if cmd == Back {
            self.form = None;
            self.removal = None;
            return;
        }
        if let Some(purge) = self.removal {
            let Some(row) = self.current().cloned() else {
                return;
            };
            match cmd {
                Toggle if row.volume.is_some() => self.removal = Some(!purge),
                Confirm | Purge if (cmd == Purge) == purge => {
                    self.removal = None;
                    let d = self.docker.clone().unwrap();
                    self.launch("Removing container…", move || {
                        d.remove(&row, purge)?;
                        let message = match row.volume {
                            Some(v) if !purge => format!("Removed container. Kept volume {v}"),
                            _ => "Removed container and its data.".into(),
                        };
                        Ok(Update::Reload(message))
                    });
                }
                _ => {}
            }
            return;
        }
        if let Some(f) = &mut self.form {
            match cmd {
                Step(n) => f.field = (f.field as isize + n).rem_euclid(6) as usize,
                Select(i) if i < 6 => {
                    f.field = i;
                    f.cycle(1);
                }
                Cycle(i @ (3 | 4), step) => {
                    f.field = i;
                    f.cycle(step);
                }
                Toggle => f.cycle(1),
                Create => {
                    if let Err(e) = f.validate() {
                        self.status = e.into();
                        self.error = true;
                        return;
                    }
                    let form = f.clone();
                    let d = self.docker.clone().unwrap();
                    self.launch("Preparing image and creating container…", move || {
                        let (row, password) = d.create(form)?;
                        Ok(Update::Created(row, password))
                    });
                }
                _ => {}
            }
            return;
        }
        if cmd == Refresh {
            self.refresh();
            return;
        }
        let Some(d) = self.docker.clone() else { return };
        match cmd {
            New => {
                self.form = Some(Form {
                    named: true,
                    port: (1433..=65535u16)
                        .find(|port| !self.rows.iter().any(|r| r.port == *port))
                        .unwrap_or(1433)
                        .to_string(),
                    ..Form::default()
                })
            }
            Step(n) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(n)
                    .min(self.rows.len().saturating_sub(1))
            }
            Select(i) if i < self.rows.len() => self.selected = i,
            _ => {
                if let Some(row) = self.current().cloned() {
                    match cmd {
                        Usage if row.state == "running" => {
                            self.launch("Measuring SQL storage…", move || {
                                let result = d.usage(&row);
                                Ok(Update::Usage(row.id, result))
                            })
                        }
                        Start if row.stopped() => self.start_server(d, row),
                        Stop if row.state == "running" => {
                            self.launch("Stopping SQL Server…", move || {
                                d.stop(&row)?;
                                Ok(Update::Reload("SQL Server stopped.".into()))
                            })
                        }
                        Remove if row.stopped() => self.removal = Some(false),
                        Remove => {
                            self.error = true;
                            self.status = "Stop the server before removal.".into();
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
impl App {
    pub fn docker_action(&mut self, cmd: Command) {
        let Some(Dialog::Docker(p)) = &mut self.dialog else {
            return;
        };
        if p.busy() {
            return;
        }
        if p.form.is_none() && p.removal.is_none() {
            if cmd == Command::Back {
                self.dialog = None;
                return;
            }
            if cmd == Command::Sample {
                let Some(server) = p.current().filter(|r| r.ready).cloned() else {
                    return;
                };
                let Some(docker) = p.docker.clone() else {
                    return;
                };
                let sample = Installation { docker, server };
                if self.bacpac.is_some() {
                    p.error = true;
                    p.status = "Finish the current database operation first.".into();
                } else if self
                    .sources
                    .get(self.target)
                    .is_some_and(|s| sample.matches(s))
                {
                    self.begin_sample(sample);
                } else {
                    p.error = true;
                    p.status = format!(
                        "Select a LOCAL or DEV profile at 127.0.0.1:{} first. Press p to create one.",
                        sample.server.port
                    );
                }
                return;
            }
            if cmd == Command::Profile
                && let Some(row) = p.current().filter(|r| r.ready).cloned()
            {
                let password = p
                    .credential
                    .take()
                    .filter(|(id, _)| id == &row.id)
                    .map(|(_, s)| s)
                    .unwrap_or_default();
                self.dialog = Some(Dialog::Profiles(Box::new(crate::profiles::Panel::local(
                    row.name, row.port, password,
                ))));
                return;
            }
        }
        p.action(cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_clicks_focus_and_cycle_docker_options_without_accepting_the_license() {
        use crate::tests::{click_choice, key, paint};
        let mut app = App::new();
        app.dialog = Some(Dialog::Docker(Box::new(Panel {
            form: Some(Form::default()),
            ..Default::default()
        })));
        click_choice(&mut app, 80, 24, "Image", '◀');
        assert!(paint(&mut app, 80, 24).contains(IMAGES[1]));
        click_choice(&mut app, 120, 34, "Image", '▶');
        assert!(paint(&mut app, 120, 34).contains(IMAGES[0]));
        click_choice(&mut app, 80, 24, "Storage", '◀');
        assert!(paint(&mut app, 80, 24).contains("Named volume"));
        key(&mut app, Right);
        assert!(paint(&mut app, 80, 24).contains("Container only"));
        click_choice(&mut app, 120, 34, "Storage", '▶');
        let screen = paint(&mut app, 120, 34);
        assert!(screen.contains("Named volume") && screen.contains("[ ] I accept"));
    }

    #[test]
    fn arrows_change_docker_choices_but_never_accept_the_license() {
        let mut panel = Panel {
            form: Some(Form {
                field: 3,
                ..Default::default()
            }),
            ..Default::default()
        };
        for (code, image, named) in [
            (Right, 1, false),
            (Left, 0, false),
            (Tab, 0, false),
            (Left, 0, true),
            (Char(' '), 0, false),
            (Down, 0, false),
        ] {
            if matches!(code, Left | Right) {
                for modifier in [Mods::CONTROL, Mods::ALT, Mods::SHIFT] {
                    assert_eq!(panel.key(KeyEvent::new(code, modifier)), None);
                }
            }
            let Some(Action::DockerCommand(cmd)) = panel.key(KeyEvent::new(code, Mods::empty()))
            else {
                panic!("Expected Docker command for {code:?}");
            };
            panel.action(cmd);
            let f = panel.form.as_ref().unwrap();
            assert_eq!((f.image, f.named), (image, named));
        }
        assert_eq!(panel.form.as_ref().unwrap().field, 5);
        for code in [Left, Right] {
            assert_eq!(panel.key(KeyEvent::new(code, Mods::empty())), None);
        }
        assert!(!panel.form.unwrap().accepted);
    }
    #[test]
    fn create_requires_explicit_consent_and_valid_inputs() {
        let mut form = Form {
            name: "test-server".into(),
            port: "1433".into(),
            password: Secret::new("Example!142".into()),
            ..Default::default()
        };
        assert!(form.validate().is_err());
        form.accepted = true;
        assert_eq!(form.validate(), Ok(1433));
        form.port = "65536".into();
        assert!(form.validate().is_err());
        form.port = "1433".into();
        form.name = "--other".into();
        assert!(form.validate().is_err());
        form.name = "local".into();
        form.password = Secret::new("weak".into());
        assert!(form.validate().is_err());
    }
    #[test]
    fn review_ignores_paste_and_repeated_confirmation() {
        let mut panel = Panel {
            removal: Some(false),
            ..Panel::default()
        };
        panel.paste(Secret::new(" y".into()));
        for code in [Left, Right] {
            assert_eq!(panel.key(KeyEvent::new(code, Mods::empty())), None);
        }
        let mut key = KeyEvent::new(Char('y'), Mods::empty());
        key.kind = KeyEventKind::Repeat;
        assert_eq!(panel.key(key), None);
        assert_eq!(panel.removal, Some(false));
        assert_eq!(
            panel.key(KeyEvent::new(Enter, Mods::empty())),
            Some(Action::DockerCommand(Command::Back))
        );
        panel.action(Command::Back);
        assert_eq!(panel.removal, None);
        assert!(!panel.busy());
    }
}
