use crate::agent_cli::Database;
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub(crate) const VERSION: &str = match option_env!("RADVERK_LINUX_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
#[cfg(not(target_os = "linux"))]
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(name = "radverk", version = VERSION, disable_help_subcommand = true,
    about = "Choose a SQL Server profile, connect or try the demo",
    args_conflicts_with_subcommands = true,
    after_help = "Examples:\n  radverk lab -d Sample\n  radverk --file report.sql\n  radverk profile add lab DEV --host sql.example.test --port 1433 --database Sample --user reader --group Team\n  radverk query --help\n\nUse radverk <command> --help for command options. Never pass passwords on the command line.")]
pub(super) struct Cli {
    #[command(subcommand)]
    pub command: Option<Action>,
    #[command(flatten)]
    pub launch: LaunchArgs,
}

#[derive(Args)]
pub(super) struct LaunchArgs {
    /// Profile name or a .sql or .sqlproj file to open without execution
    #[arg(value_name = "NAME_OR_FILE", num_args = 0..=2)]
    pub positional: Vec<String>,
    /// Open a saved profile, even if its name looks like a file or command
    #[arg(long, value_name = "NAME")]
    pub profile: Option<String>,
    /// Open local workspace recovery for a saved profile without connecting
    #[arg(long, conflicts_with_all = ["file", "database"])]
    #[cfg_attr(target_os = "linux", arg(conflicts_with = "session_only"))]
    pub recover: bool,
    /// Open a SQL file or project without running or building it
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Override the launch profile's database
    #[arg(short = 'd')]
    pub database: Option<String>,
    /// Save submitted SQL in plain text for this launch profile or demo
    #[arg(long)]
    pub local_history: bool,
    #[cfg(target_os = "linux")]
    /// Prompt for the password for this session only
    #[arg(long)]
    pub session_only: bool,
}

#[derive(Subcommand)]
pub(super) enum Action {
    /// Check local tools without connecting or reading credentials
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Manage saved connections and agent access
    #[command(subcommand)]
    Profile(ProfileCommand),
    /// Install or manage the bundled agent skill offline
    #[command(subcommand)]
    Skill(super::skill::Command),
    /// Run the MCP server over standard input and output
    Mcp,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[command(hide = true)]
    RexBridge { id: String },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    RexMcp(crate::mcp::rex::Target),
    #[command(flatten)]
    Database(Database),
}

#[derive(Subcommand)]
pub(super) enum ProfileCommand {
    /// List saved profiles
    List {
        /// List only agent-enabled profiles as JSON
        #[arg(long)]
        json: bool,
    },
    /// Show or change a profile's agent grant (JSON)
    Access {
        name: String,
        /// Grant metadata or read access by typing the profile name in a terminal. Use off to revoke without confirmation.
        #[arg(value_parser = ["off","metadata","read"])]
        mode: Option<String>,
        // Retain compatibility with the old read syntax.
        #[arg(long, hide = true)]
        dedicated_reader: bool,
        #[arg(long)]
        json: bool,
    },
    /// Add a profile. SQL passwords are prompted without echo
    #[command(after_help = CONNECTION_HELP)]
    Add {
        name: String,
        /// LOCAL, DEV, STAGE or PROD
        env: String,
        #[command(flatten)]
        connection: Connection,
    },
    /// Replace a profile's connection settings and start a new workspace
    #[command(after_help = CONNECTION_HELP)]
    Edit {
        name: String,
        /// LOCAL, DEV, STAGE or PROD
        #[cfg_attr(not(target_os = "linux"), arg(required = true))]
        env: Option<String>,
        #[command(flatten)]
        connection: Connection,
    },
    /// Import an ADO.NET connection string at a hidden prompt
    Import {
        name: String,
        /// LOCAL, DEV, STAGE or PROD
        env: String,
        group: Option<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Replace a pinned certificate after verifying its SHA-256 fingerprint
    Repin {
        name: String,
        path: String,
        sha256: String,
    },
    /// Set a profile color or restore its default
    Color {
        name: String,
        #[arg(value_name = "RRGGBB|default")]
        color: String,
    },
    /// Test a saved connection
    Test {
        name: String,
        /// Show redacted diagnostics for this test in an interactive terminal
        #[arg(long)]
        diagnostics: bool,
        #[cfg(target_os = "linux")]
        /// Temporarily prompt instead of using Secret Service
        #[arg(long)]
        session_only: bool,
    },
    /// Remove a saved profile
    Remove { name: String },
}

const CONNECTION_HELP: &str = "Supply --host and --database, plus --user unless using --kerberos.\nExample: lab DEV --host sql.example.test --port 1433 --database Sample --user reader --group Team\nThe positional HOST[,PORT] DATABASE USER [GROUP] form is deprecated for one release.";

#[derive(Args)]
pub(super) struct Connection {
    /// Server name, address or HOST\INSTANCE
    #[arg(long)]
    pub host: Option<String>,
    /// TCP port (default 1433). Omit for a named instance
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    pub port: Option<u16>,
    /// Initial database
    #[arg(long)]
    pub database: Option<String>,
    /// SQL login or Entra account
    #[arg(long, conflicts_with = "kerberos")]
    pub user: Option<String>,
    /// Profile group
    #[arg(long)]
    pub group: Option<String>,
    #[arg(hide = true, num_args = 0..=4, conflicts_with_all = ["host","port","database","user","group"])]
    pub legacy: Vec<String>,
    /// Use the current Kerberos ticket and a fully qualified server name
    #[arg(long, conflicts_with_all = ["entra_mfa","azure_cli","trust_server_certificate"])]
    pub kerberos: bool,
    /// Use Microsoft Entra device sign-in
    #[arg(long, value_name = "TENANT_ID", conflicts_with_all = ["azure_cli","trust_server_certificate"])]
    pub entra_mfa: Option<String>,
    /// Use an existing Azure CLI session
    #[arg(
        long,
        value_name = "TENANT_ID",
        conflicts_with = "trust_server_certificate"
    )]
    pub azure_cli: Option<String>,
    /// Public client ID for Entra device sign-in
    #[arg(long, value_name = "GUID", requires = "entra_mfa", conflicts_with_all = ["azure_cli", "kerberos", "trust_server_certificate"], value_parser = radverk::entra::Entra::parse_client_id)]
    pub client_id: Option<uuid::Uuid>,
    /// Skip TLS certificate verification in DEV or on LOCAL loopback only
    #[arg(long, conflicts_with = "server_certificate")]
    pub trust_server_certificate: bool,
    #[command(flatten)]
    pub options: Options,
}

#[derive(Args)]
pub(super) struct Options {
    /// Pin a verified PEM or DER server certificate by absolute path
    #[arg(long, value_name = "PATH")]
    pub server_certificate: Option<String>,
    #[cfg(target_os = "linux")]
    /// Save the SQL password in the desktop keyring
    #[arg(long, conflicts_with = "session_only")]
    pub secret_service: bool,
    #[cfg(target_os = "linux")]
    /// Prompt when connecting and keep the password in memory
    #[arg(long)]
    pub session_only: bool,
}

impl Options {
    #[cfg(target_os = "linux")]
    pub fn storage(&self) -> Option<bool> {
        (self.secret_service || self.session_only).then_some(self.secret_service)
    }

    pub fn certificate(
        &self,
    ) -> radverk::storage::Result<Option<radverk::storage::ServerCertificate>> {
        self.server_certificate
            .as_deref()
            .map(radverk::storage::ServerCertificate::from_file)
            .transpose()
    }
}

/// Parse examples without dispatching commands, touching profiles or executing SQL.
#[test]
#[ignore = "scripts/manual/check.py supplies arguments from the English manual"]
fn manual_cli_examples() {
    let path = std::env::var_os("RADVERK_MANUAL_COMMANDS").unwrap();
    let examples: Vec<Vec<String>> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(!examples.is_empty());
    for argv in &examples {
        if let Err(e) = Cli::try_parse_from(argv) {
            assert!(
                matches!(
                    e.kind(),
                    clap::error::ErrorKind::DisplayVersion | clap::error::ErrorKind::DisplayHelp
                ),
                "{argv:?}: {e}"
            );
        }
    }
}
