//! Only operate on local, labelled SQL Server containers by immutable ID.
use super::{Form, IMAGES};
use radverk::storage::{Result, Secret};
use std::{
    io::Read,
    net::TcpListener,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const LABEL: &str = "io.radverk.sql-server";
const DAEMON: &str = "Cannot reach local Docker. Start the daemon and check socket permissions.";
const PLATFORM: &str = "SQL Server requires Linux x86-64. On ARM, check Docker's amd64 emulation.";
const PORT: &str = "Cannot bind this loopback port. Choose another unused port.";
const CHANGED: &str = "Container or storage changed. Refresh the list before continuing.";
const INSPECT: &str = concat!(
    r#"{{.Id}}|{{index .Config.Labels "io.radverk.sql-server"}}|{{.Name}}|{{.Config.Image}}|{{.State.Status}}|"#,
    r#"{{range index .HostConfig.PortBindings "1433/tcp"}}{{.HostIp}}:{{.HostPort}}{{end}}|"#,
    r#"{{range .Mounts}}{{if eq .Destination "/var/opt/mssql"}}{{.Type}}:{{.Name}}{{end}}{{end}}"#
);

fn failure(stderr: &str, fallback: &'static str) -> &'static str {
    let lower = stderr.to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|s| lower.contains(s));
    if has(&[
        "port is already allocated",
        "address already in use",
        "ports are not available",
    ]) {
        PORT
    } else if has(&[
        "exec format error",
        "no matching manifest",
        "unsupported platform",
    ]) {
        PLATFORM
    } else if has(&[
        "cannot connect",
        "failed to connect to the docker",
        "permission denied while trying",
    ]) {
        DAEMON
    } else if has(&["container name", "already in use by container"]) {
        "Name already in use. Choose a different container name."
    } else {
        fallback
    }
}

// Drain both pipes while waiting. Never pass through Docker's diagnostics or log arguments.
fn drain(mut pipe: impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = pipe.by_ref().take(1024 * 1024).read_to_end(&mut bytes);
    let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    bytes
}
fn run(mut command: Command, seconds: u64, error: &'static str) -> Result<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Docker CLI missing. Install Docker and put docker on PATH."
            } else {
                DAEMON
            }
        })?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let stdout = thread::spawn(move || drain(out));
    let stderr = thread::spawn(move || drain(err));
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = stdout.join().map_err(|_| error)?;
                let err = stderr.join().map_err(|_| error)?;
                if !status.success() {
                    return Err(failure(&String::from_utf8_lossy(&err), error).into());
                }
                return Ok(String::from_utf8(out).map_err(|_| error)?.trim().to_owned());
            }
            Ok(None) if start.elapsed() < Duration::from_secs(seconds) => {
                thread::sleep(Duration::from_millis(40))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "Docker timed out. Refresh to check the container before retrying.".into(),
                );
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Server {
    pub id: String,
    owner: Uuid,
    pub name: String,
    pub image: String,
    pub state: String,
    pub port: u16,
    pub volume: Option<String>,
    /// SQL Server accepts logins.
    pub ready: bool,
    /// `sa` no longer signs in with the password from container creation.
    pub password_changed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Probe {
    Waiting,
    Ready,
    // The server answers but rejects the creation password, for example
    // after ALTER LOGIN sa. A startup rejection names its reason instead.
    Rejected,
}

const SQLCMD: &str = "/opt/mssql-tools18/bin/sqlcmd";

// Print only a fixed word. sqlcmd output stays inside the container.
fn login_script(sqlcmd: &str) -> String {
    format!(
        concat!(
            r#"export SQLCMDPASSWORD="$MSSQL_SA_PASSWORD"; "#,
            r#"out=$("{}" -l 2 -t 3 -S localhost -U sa -C -b -Q "SELECT 1" 2>&1) && echo ready && exit; "#,
            r#"case "$out" in *"script upgrade mode"*) ;; *"Login failed for user"*) echo rejected ;; esac"#
        ),
        sqlcmd
    )
}
fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn valid_name(s: &str) -> bool {
    (2..=40).contains(&s.len())
        && s != "profile"
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
impl Server {
    fn parse(line: &str) -> Option<Self> {
        let fields: Vec<_> = line.split('|').collect();
        let [id, owner, name, image, state, bind, mount] = fields[..] else {
            return None;
        };
        let owner = Uuid::parse_str(owner).ok()?;
        let name = name.strip_prefix('/')?;
        let port = bind.strip_prefix("127.0.0.1:")?.parse().ok()?;
        if !valid_id(id)
            || !valid_name(name)
            || !IMAGES.contains(&image)
            || port == 0
            || !state.bytes().all(|b| b.is_ascii_lowercase())
        {
            return None;
        }
        let volume = if mount.is_empty() {
            None
        } else {
            let v = mount.strip_prefix("volume:")?;
            if v != format!("radverk-{owner}") {
                return None;
            }
            Some(v.into())
        };
        Some(Self {
            id: id.into(),
            owner,
            name: name.into(),
            image: image.into(),
            state: state.into(),
            port,
            volume,
            ready: false,
            password_changed: false,
        })
    }
    pub fn stopped(&self) -> bool {
        matches!(self.state.as_str(), "exited" | "created")
    }
}

#[derive(Clone)]
pub struct Docker(String);
impl Docker {
    pub fn local() -> Result<Self> {
        let host = if let Some(host) = std::env::var("DOCKER_HOST")
            .ok()
            .filter(|s| !s.is_empty() && std::env::var_os("DOCKER_CONTEXT").is_none())
        {
            host
        } else {
            let mut context = Command::new("docker");
            context.args([
                "context",
                "inspect",
                "--format",
                "{{.Endpoints.docker.Host}}",
            ]);
            run(context, 10, DAEMON)?
        };
        if !host.starts_with("unix:///") {
            return Err(
                "Choose a local Docker context with a Unix socket. Remote hosts are disabled."
                    .into(),
            );
        }
        let docker = Self(host);
        let platform = docker.call(
            &["info", "--format", "{{.OSType}}/{{.Architecture}}"],
            DAEMON,
        )?;
        if !matches!(
            platform.as_str(),
            "linux/x86_64" | "linux/amd64" | "linux/aarch64" | "linux/arm64"
        ) {
            return Err(PLATFORM.into());
        }
        Ok(docker)
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("docker");
        cmd.env_remove("DOCKER_CONTEXT")
            .env_remove("DOCKER_HOST")
            .args(["--host", &self.0])
            .args(args);
        cmd
    }
    fn call(&self, args: &[&str], error: &'static str) -> Result<String> {
        run(self.command(args), 35, error)
    }
    fn inspect(&self, id: &str) -> Result<Option<Server>> {
        let s = self.call(&["container", "inspect", "--format", INSPECT, id], CHANGED)?;
        Ok(Server::parse(&s).filter(|v| v.id == id))
    }
    pub(super) fn usage(&self, server: &Server) -> Result<String> {
        self.verify(server)?;
        const ERROR: &str = "Cannot measure SQL storage. Check that the instance is running.";
        let text = run(
            self.command(&["exec", &server.id, "du", "-sk", "/var/opt/mssql"]),
            10,
            ERROR,
        )?;
        let kib = text
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or(ERROR)?;
        Ok(format!(
            "SQL directory · {:.1} MiB in /var/opt/mssql",
            kib as f64 / 1024.
        ))
    }
    pub(super) fn verify(&self, server: &Server) -> Result<()> {
        let mut current = self.inspect(&server.id)?.ok_or(CHANGED)?;
        current.ready = server.ready;
        current.password_changed = server.password_changed;
        if &current != server {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    fn probe(&self, id: &str) -> Probe {
        let script = login_script(SQLCMD);
        match self
            .call(
                &["exec", id, "/bin/sh", "-c", &script],
                "SQL Server is not ready.",
            )
            .as_deref()
        {
            Ok("ready") => Probe::Ready,
            Ok("rejected") => Probe::Rejected,
            _ => Probe::Waiting,
        }
    }
    pub fn list(&self) -> Result<Vec<Server>> {
        let ids = self.call(
            &[
                "ps",
                "-aq",
                "--no-trunc",
                "--filter",
                &format!("label={LABEL}"),
            ],
            DAEMON,
        )?;
        let mut rows = Vec::new();
        for id in ids.lines().filter(|s| valid_id(s)) {
            if let Some(mut server) = self.inspect(id)? {
                let probe = if server.state == "running" {
                    self.probe(id)
                } else {
                    Probe::Waiting
                };
                server.ready = probe != Probe::Waiting;
                server.password_changed = probe == Probe::Rejected;
                rows.push(server);
            }
        }
        Ok(rows)
    }
    fn available(port: u16) -> Result<()> {
        TcpListener::bind(("127.0.0.1", port))
            .map(|_| ())
            .map_err(|_| PORT.into())
    }
    pub fn create(&self, form: Form) -> Result<(Server, Secret)> {
        let port = form.validate()?;
        Self::available(port)?;
        let owner = Uuid::new_v4();
        let label = format!("{LABEL}={owner}");
        let volume = format!("radverk-{owner}");
        let cmd = self.create_command(&form, port, &label, &volume);
        if form.named {
            self.call(
                &["volume", "create", "--label", &label, &volume],
                "Could not create a Docker volume.",
            )?;
            self.check_volume(&volume, owner)?;
        }
        let id = match run(
            cmd,
            300,
            "Cannot create SQL Server. Check registry access, disk space and amd64 support.",
        ) {
            Ok(id) if valid_id(&id) => id,
            result => {
                if form.named {
                    let _ = self.delete_volume(&volume, owner);
                }
                return Err(result.err().unwrap_or(CHANGED.into()));
            }
        };
        let row = self
            .inspect(&id)?
            .filter(|s| s.owner == owner)
            .ok_or(CHANGED)?;
        Ok((row, form.password))
    }
    fn create_command(&self, form: &Form, port: u16, label: &str, volume: &str) -> Command {
        let mut cmd = self.command(&[
            "create",
            "--platform",
            "linux/amd64",
            "--name",
            &form.name,
            "--label",
            label,
            "--publish",
            &format!("127.0.0.1:{port}:1433/tcp"),
            "--env",
            "ACCEPT_EULA=Y",
            "--env",
            "MSSQL_PID=Developer",
            "--env",
            "MSSQL_SA_PASSWORD",
        ]);
        if form.named {
            cmd.args([
                "--mount",
                &format!("type=volume,source={volume},target=/var/opt/mssql"),
            ]);
        }
        cmd.arg(IMAGES[form.image])
            .env("MSSQL_SA_PASSWORD", form.password.as_str());
        cmd
    }
    pub fn start(&self, row: &Server) -> Result<()> {
        self.verify(row)?;
        if !row.stopped() {
            return Err(CHANGED.into());
        }
        Self::available(row.port)?;
        self.call(
            &["start", &row.id],
            "Start failed. Check Docker memory, storage and amd64 emulation.",
        )?;
        Ok(())
    }
    pub fn wait(&self, id: &str) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(90) {
            if self.inspect(id)?.is_none_or(|s| s.state != "running") {
                return Err(
                    "SQL Server exited. Check password policy, Docker memory and amd64 support."
                        .into(),
                );
            }
            if self.probe(id) != Probe::Waiting {
                return Ok(());
            }
            thread::sleep(Duration::from_secs(1));
        }
        Err("No SQL login after 90s. Check Docker resources and refresh to retry.".into())
    }
    pub fn stop(&self, row: &Server) -> Result<()> {
        self.verify(row)?;
        self.call(
            &["stop", &row.id],
            "Could not stop SQL Server. Refresh and retry.",
        )?;
        Ok(())
    }
    fn check_volume(&self, name: &str, owner: Uuid) -> Result<()> {
        let label = self.call(
            &[
                "volume",
                "inspect",
                "--format",
                r#"{{index .Labels "io.radverk.sql-server"}}"#,
                name,
            ],
            CHANGED,
        )?;
        if label != owner.to_string() {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    fn delete_volume(&self, name: &str, owner: Uuid) -> Result<()> {
        self.check_volume(name, owner)?;
        self.call(
            &["volume", "rm", name],
            "Volume retained. Check whether another container is using it.",
        )?;
        Ok(())
    }
    pub fn remove(&self, row: &Server, purge: bool) -> Result<()> {
        self.verify(row)?;
        if !row.stopped() {
            return Err(CHANGED.into());
        }
        if purge && let Some(v) = &row.volume {
            self.check_volume(v, row.owner)?;
        }
        self.call(
            &["rm", &row.id],
            "Could not remove container. Stop it and refresh.",
        )?;
        if purge && let Some(v) = &row.volume {
            self.delete_volume(v, row.owner)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_requires_the_selected_loopback_server_and_a_known_backup_family() {
        use crate::containers::Installation;
        let line = format!(
            "{}|{}|/dev-db|{}|running|127.0.0.1:1433|",
            "f".repeat(64),
            Uuid::new_v4(),
            IMAGES[0]
        );
        let mut server = Server::parse(&line).unwrap();
        server.ready = true;
        let sample = Installation {
            docker: Docker("unix:///test.sock".into()),
            server,
        };
        let mut app = crate::tests::query_fixture("LOCAL");
        assert!(sample.matches(&app.sources[0]));
        app.sources[0].profile.port = Some(1450);
        assert!(!sample.matches(&app.sources[0]));
        app.sources[0].profile.port = Some(1433);
        app.sources[0].profile.host = "remote.example".into();
        assert!(!sample.matches(&app.sources[0]));
        assert!(!sample.matches(&crate::tests::query_fixture("PROD").sources[0]));
        for name in [
            "AdventureWorks",
            "AdventureWorks2025",
            "AdventureWorksDW2019",
            "AdventureWorksLT2022",
        ] {
            assert!(Installation::check_backup(name).is_ok())
        }
        for name in [
            "Test",
            "MyAdventureWorks2025",
            "AdventureWorks2025_copy",
            "AdventureWorks123",
        ] {
            assert!(Installation::check_backup(name).is_err())
        }
    }

    #[test]
    fn only_accept_expected_container_metadata() {
        let id = "f".repeat(64);
        let owner = Uuid::new_v4();
        let image = IMAGES[0];
        let base = format!("{id}|{owner}|/dev-db|{image}|exited|127.0.0.1:1433|");
        assert!(Server::parse(&base).unwrap().stopped());
        assert!(Server::parse(&format!("{base}volume:radverk-{owner}")).is_some());
        for invalid in [
            base.replace(&id, "dev-db"),
            base.replace(&owner.to_string(), ""),
            base.replace(image, "other"),
            base.replace("127.0.0.1", "0.0.0.0"),
            format!("{base}bind:"),
            format!("{base}volume:radverk-{}", Uuid::new_v4()),
        ] {
            assert!(Server::parse(&invalid).is_none());
        }
    }

    #[test]
    fn list_form_and_removal_replace_each_others_click_targets() {
        use crate::{
            app::{Action::DockerCommand, App, Dialog},
            containers::{Command as C, Panel},
            tests::paint,
        };

        let mut app = App::new();
        let server = format!(
            "{}|{}|/dev-db|{}|exited|127.0.0.1:1433|",
            "f".repeat(64),
            Uuid::new_v4(),
            IMAGES[0]
        );
        app.dialog = Some(Dialog::Docker(Box::new(Panel {
            docker: Some(Docker("unix:///test.sock".into())),
            rows: vec![Server::parse(&server).unwrap()],
            ..Default::default()
        })));
        for (command, label) in [(C::New, "New SQL Server"), (C::Remove, "Remove SQL Server")] {
            paint(&mut app, 80, 24);
            assert!(app.hits.iter().any(|(_, a)| *a == DockerCommand(command)));
            app.act(DockerCommand(command));
            assert!(app.hits.is_empty());
            assert!(paint(&mut app, 80, 24).contains(label));
            assert!(!app.hits.is_empty());
            app.act(DockerCommand(C::Back));
            assert!(app.hits.is_empty() && !app.busy());
        }
    }

    #[test]
    fn a_changed_sa_password_still_counts_as_ready() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let sqlcmd = dir.path().join("sqlcmd");
        for (output, code, expected) in [
            ("", 0, "ready"),
            (
                "Sqlcmd: Error: Microsoft ODBC Driver 18 for SQL Server : Login failed for user 'sa'..",
                1,
                "rejected",
            ),
            (
                "Login failed for user 'sa'. Reason: Server is in script upgrade mode. Only administrator can connect at this time..",
                1,
                "",
            ),
            (
                "Sqlcmd: Error: Microsoft ODBC Driver 18 for SQL Server : Login timeout expired.",
                1,
                "",
            ),
        ] {
            std::fs::write(
                &sqlcmd,
                format!("#!/bin/sh\necho \"{output}\"\nexit {code}\n"),
            )
            .unwrap();
            std::fs::set_permissions(&sqlcmd, std::fs::Permissions::from_mode(0o700)).unwrap();
            let out = Command::new("/bin/sh")
                .args(["-c", &login_script(sqlcmd.to_str().unwrap())])
                .env("MSSQL_SA_PASSWORD", "synthetic-value")
                .output()
                .unwrap();
            assert!(out.status.success());
            assert_eq!(
                String::from_utf8(out.stdout).unwrap().trim(),
                expected,
                "{output}"
            );
        }
    }

    #[test]
    fn a_changed_password_still_offers_a_local_profile() {
        use crate::{
            app::{Action::DockerCommand, App, Dialog},
            containers::{Command as C, Panel},
            tests::paint,
        };
        let mut app = App::new();
        let line = format!(
            "{}|{}|/dev-db|{}|running|127.0.0.1:1433|",
            "f".repeat(64),
            Uuid::new_v4(),
            IMAGES[0]
        );
        let mut server = Server::parse(&line).unwrap();
        server.ready = true;
        server.password_changed = true;
        app.dialog = Some(Dialog::Docker(Box::new(Panel {
            docker: Some(Docker("unix:///test.sock".into())),
            rows: vec![server],
            ..Default::default()
        })));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Ready · new password"), "{screen}");
        assert!(
            app.hits
                .iter()
                .any(|(_, a)| *a == DockerCommand(C::Profile))
        );
        app.act(DockerCommand(C::Profile));
        assert!(matches!(app.dialog, Some(Dialog::Profiles(_))));
    }

    #[test]
    fn password_is_never_an_argument_or_diagnostic() {
        let d = Docker("unix:///test.sock".into());
        let form = Form {
            name: "dev-db".into(),
            password: Secret::new("synthetic-value".into()),
            ..Default::default()
        };
        let cmd = d.create_command(&form, 1455, "test", "test");
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert!(args.contains(&"127.0.0.1:1455:1433/tcp"));
        assert!(args.contains(&"MSSQL_SA_PASSWORD"));
        assert!(!args.join(" ").contains(form.password.as_str()));
        assert_eq!(failure(&form.password, CHANGED), CHANGED);
        assert_eq!(failure("ports are not available", CHANGED), PORT);
        assert_eq!(failure("exec format error", CHANGED), PLATFORM);
        assert_eq!(
            failure("Cannot connect to the Docker daemon", CHANGED),
            DAEMON
        );
    }
}

#[test]
fn occupied_port_fails_before_creation_or_start() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    assert!(Docker::available(listener.local_addr().unwrap().port()).is_err());
}
