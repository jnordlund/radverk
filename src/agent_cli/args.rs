//! Command-line arguments only. MCP constructs the same operations directly.
use super::{Command, Input, Operation, Request, Result, USAGE, modules, query};
use clap::{Args, Subcommand};
use radverk::agent::metadata;
use std::time::Duration;

#[derive(Subcommand)]
pub(crate) enum Database {
    /// Review visible database structure, table rankings and index candidates
    Overview(Overview),
    /// Search the schema for matching tables and columns
    #[command(override_usage = "radverk schema search [OPTIONS] --profile <NAME> <TERM>")]
    Schema(SearchArgs),
    /// Search SQL module definitions
    #[command(override_usage = "radverk modules search [OPTIONS] --profile <NAME> <TERM>")]
    Modules {
        #[command(flatten)]
        search: SearchArgs,
        /// Include snippets from matching definitions
        #[arg(long)]
        snippets: bool,
    },
    /// Describe one object or a batch of up to 16 objects
    ///
    /// One name alone returns a single object. Multiple names, --fields or
    /// --budget return an ordered array of results with per-object errors.
    #[command(
        after_help = "Example: radverk describe dbo.Customers dbo.Invoices --fields indexes,foreign_keys --budget 16384 --profile billing --database Billing --json"
    )]
    Describe(Describe),
    /// Show an object's relationships
    Relations(Object),
    /// Find relevant schema context or a path between two objects
    Context(Context),
    /// Read a module definition
    Definition(Inspect),
    /// Show dependencies for a module
    Dependencies(Inspect),
    /// Compare two schemas without generating or applying a script
    CompareSchema(Compare),
    /// Run a bounded read-only query
    Query(Sql),
    /// Estimate a query plan without running the query
    Explain(Sql),
}

#[derive(Args)]
struct Target {
    /// Agent-enabled profile name
    #[arg(long, value_name = "NAME", value_parser = nonempty)]
    profile: String,
    /// Require the saved database to match this name
    #[arg(short = 'd', long, value_parser = nonempty)]
    database: Option<String>,
    /// Request the versioned JSON response
    #[arg(long)]
    json: bool,
}

fn nonempty(value: &str) -> std::result::Result<String, &'static str> {
    if value.trim().is_empty() || value.starts_with('-') {
        Err("expected a nonempty value")
    } else {
        Ok(value.to_owned())
    }
}

// Treat the required search verb as a literal positional so options can
// come before or after it, and duplicates are rejected across both sides.
#[derive(Args)]
pub(crate) struct SearchArgs {
    #[arg(value_parser = ["search"], hide = true)]
    verb: String,
    #[command(flatten)]
    target: Target,
    #[arg(value_parser = nonempty)]
    term: String,
    #[command(flatten)]
    budget: Budget,
}

#[derive(Args)]
struct Budget {
    /// Limit output to 2–1048576 bytes
    #[arg(long, value_name = "BYTES", value_parser = clap::value_parser!(u32).range(2..=1048576))]
    budget: Option<u32>,
}

impl Budget {
    fn bytes(&self) -> Option<usize> {
        self.budget.map(|n| n as usize)
    }
}

#[derive(Args)]
pub(crate) struct Overview {
    #[command(flatten)]
    target: Target,
    /// Limit compact JSON data to 2–1048576 bytes
    #[arg(long, default_value_t = metadata::DEFAULT_OVERVIEW_BUDGET, value_name = "BYTES", value_parser = clap::value_parser!(u32).range(2..=1048576))]
    budget: u32,
}

#[derive(Args)]
pub(crate) struct Describe {
    #[command(flatten)]
    target: Target,
    /// Object names in request order. Qualify ambiguous names with the schema.
    #[arg(required = true, value_name = "OBJECT", value_parser = nonempty)]
    names: Vec<String>,
    /// Comma-separated fields (default all): columns, indexes, foreign_keys, row_count
    #[arg(long, value_delimiter = ',', action = clap::ArgAction::Set)]
    fields: Vec<String>,
    /// Limit the compact JSON data array to 2–65536 bytes (batch default 16384)
    #[arg(long, value_name = "BYTES")]
    budget: Option<usize>,
}

impl Describe {
    fn request(&self) -> Result<Request<'_>> {
        if let [name] = self.names.as_slice()
            && self.fields.is_empty()
            && self.budget.is_none()
        {
            return Ok(Request::Describe(name));
        }
        let budget = self.budget.unwrap_or(metadata::DEFAULT_BATCH_BUDGET);
        metadata::validate_batch(&self.names, &self.fields, budget)?;
        Ok(Request::Batch {
            names: &self.names,
            fields: &self.fields,
            budget,
        })
    }
}

#[derive(Args)]
pub(crate) struct Object {
    #[command(flatten)]
    target: Target,
    #[arg(value_parser = nonempty)]
    object: String,
}

#[derive(Args)]
pub(crate) struct Inspect {
    #[command(flatten)]
    object: Object,
    #[command(flatten)]
    budget: Budget,
}

#[derive(Args)]
pub(crate) struct Context {
    #[command(flatten)]
    target: Target,
    #[arg(required_unless_present = "between", value_parser = nonempty)]
    term: Option<String>,
    /// Trace a relationship path
    #[arg(long, value_names = ["FROM", "TO"], num_args = 2, action = clap::ArgAction::Set, value_parser = nonempty)]
    between: Vec<String>,
    #[command(flatten)]
    budget: Budget,
}

#[derive(Args)]
pub(crate) struct Compare {
    #[command(flatten)]
    source: Target,
    /// Profile to compare against the source profile
    #[arg(long, value_name = "NAME", value_parser = nonempty)]
    target: String,
    /// Limit the difference report to 64–1048576 bytes
    #[arg(long, default_value_t = 16384, value_name = "BYTES", value_parser = clap::value_parser!(u32).range(64..=1048576))]
    budget: u32,
}

#[derive(Args)]
pub(crate) struct Sql {
    #[command(flatten)]
    target: Target,
    #[command(flatten)]
    input: SqlInput,
    /// Row limit (1–10000)
    #[arg(long, default_value_t = 100, value_name = "ROWS", value_parser = clap::value_parser!(u32).range(1..=10000))]
    limit: u32,
    /// Byte limit (1–16777216)
    #[arg(long, default_value_t = 1048576, value_name = "BYTES", value_parser = clap::value_parser!(u32).range(1..=16777216))]
    max_bytes: u32,
    /// Time limit (1–120 seconds)
    #[arg(long, default_value_t = 15, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..=120))]
    timeout: u64,
    /// Return a summary instead of row values
    #[arg(long)]
    summary: bool,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct SqlInput {
    /// Read SQL from standard input
    #[arg(long)]
    stdin: bool,
    /// Read a UTF-8 SQL file
    #[arg(long, value_parser = nonempty)]
    file: Option<String>,
    /// Inline SQL in a single argument
    #[arg(value_parser = nonempty)]
    sql: Option<String>,
}

impl Database {
    pub(super) fn command(&self) -> Result<Command<'_>> {
        let (name, target, op) = match self {
            Self::Overview(o) => (
                "overview",
                &o.target,
                Operation::Discover(Request::Overview {
                    budget: o.budget as usize,
                }),
            ),
            Self::Schema(s) => (
                "schema",
                &s.target,
                Operation::Discover(Request::Search {
                    term: &s.term,
                    budget: s.budget.bytes(),
                }),
            ),
            Self::Modules {
                search: s,
                snippets,
            } => (
                "modules",
                &s.target,
                Operation::Inspect(modules::Request::Search {
                    term: &s.term,
                    snippets: *snippets,
                    budget: s.budget.bytes().unwrap_or(4096),
                }),
            ),
            Self::Describe(o) => ("describe", &o.target, Operation::Discover(o.request()?)),
            Self::Relations(o) => (
                "relations",
                &o.target,
                Operation::Discover(Request::Relations(&o.object)),
            ),
            Self::Definition(i) => (
                "definition",
                &i.object.target,
                Operation::Inspect(modules::Request::Definition {
                    name: &i.object.object,
                    budget: i.budget.bytes().unwrap_or(16384),
                }),
            ),
            Self::Dependencies(i) => (
                "dependencies",
                &i.object.target,
                Operation::Inspect(modules::Request::Dependencies {
                    name: &i.object.object,
                    budget: i.budget.bytes().unwrap_or(4096),
                }),
            ),
            Self::CompareSchema(c) => (
                "compare-schema",
                &c.source,
                Operation::Compare {
                    target: &c.target,
                    budget: c.budget as usize,
                },
            ),
            Self::Context(c) => (
                "context",
                &c.target,
                Operation::Discover(Request::Context {
                    terms: c.term.as_deref().unwrap_or_default(),
                    between: match c.between.as_slice() {
                        [] => None,
                        [from, to] => Some((from, to)),
                        _ => return Err(USAGE),
                    },
                    budget: c.budget.bytes().unwrap_or(4096),
                    text: !c.target.json,
                }),
            ),
            Self::Query(s) | Self::Explain(s) => {
                let estimate = matches!(self, Self::Explain(_));
                let source = match (&s.input.sql, &s.input.file, s.input.stdin) {
                    (Some(sql), None, false) => Input::Inline(sql),
                    (None, Some(path), false) => Input::File(path),
                    (None, None, true) => Input::Stdin,
                    _ => return Err(USAGE),
                };
                (
                    if estimate { "explain" } else { "query" },
                    &s.target,
                    Operation::Sql {
                        source,
                        estimate,
                        limits: query::Limits {
                            rows: s.limit as usize,
                            bytes: s.max_bytes as usize,
                            timeout: Duration::from_secs(s.timeout),
                            summary: s.summary,
                        },
                    },
                )
            }
        };
        Ok(Command {
            name,
            profile: Some(&target.profile),
            database: target.database.as_deref(),
            op,
        })
    }
}
