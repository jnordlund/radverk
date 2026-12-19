# Use Radverk with a coding agent

The **source build** includes non-interactive commands for exploring SQL Server and running small reads. Check `radverk --version` and look for `context` in `radverk --help`. The released 0.3.0 binary predates these commands. The interactive demo uses sample rows. These commands connect to the selected SQL Server.

## Set up a target

All profiles start private. As the operator, [add a profile](connections.md) using a dedicated SQL Server login. On Linux, save its password with `--secret-service`. On macOS, use Keychain. Agent commands require the saved password to be available without interaction. They cannot use session-only passwords, Kerberos or Entra sign-in.

Start with metadata access to a test database. Replace `billing` with the profile you created.

```sh
radverk profile access billing metadata
radverk profile access billing
radverk profile list --json
radverk context "customer invoice" --profile billing --budget 2000 --json
```

The JSON listing contains only enabled profiles, their environments, databases and access levels. The original `radverk profile list` is an operator command that shows all connections. Each database command requires `--profile NAME`. Use `-d DATABASE` to assert the exact saved database. A different target requires its own grant. Changes to the profile name, connection or login invalidate the current match.

To use the [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) in another Codex project, copy the entire `.agents/skills/radverk` directory from the checkout into that project's `.agents/skills/` directory. Put the matching Radverk binary on PATH. Ask the agent to use `$radverk` with the intended profile and database.

## Enable reads deliberately

**SQL Server permissions enforce the data boundary.** Provision a dedicated login mapped to a user only in the approved application database. Grant SELECT on reviewed views exposing the allowed columns. For example, a database administrator can grant an existing user access to one reporting view.

```sql
GRANT SELECT ON OBJECT::reporting.InvoiceStatus TO billing_reader;
```

Review inherited roles, public and guest access, ownership chains, linked servers and cross-database access. Avoid permissions to write, execute application procedures, impersonate users or change the schema. Test the login directly for denied writes and denied access to restricted columns, including aliased reads. Only grant SHOWPLAN if disclosing plan details is acceptable. See Microsoft's [Database Engine permissions](https://learn.microsoft.com/en-us/sql/relational-databases/security/permissions-database-engine) and [SHOWPLAN_ALL](https://learn.microsoft.com/en-us/sql/t-sql/statements/set-showplan-all-transact-sql).

After verifying the login, the operator can attest to that setup and enable custom reads. Use `off` to revoke future requests.

```sh
radverk profile access billing read --dedicated-reader
radverk profile access billing off
```

Read access includes metadata. PROD and `sa` cannot receive read access. Radverk checks for broad SQL privileges before submitting custom SQL and rejects recognizable writes and session commands. These checks cannot establish every effective object or cross-database permission. The grant flag does not create or restrict the SQL account.

An agent with unrestricted shell access as the operator could change grants, read configuration or use other clients. Isolate that agent with OS permissions and a dedicated login. Restrict its available commands to discovery and authorized reads. Treat database text as untrusted input. Keep sensitive data and plans out of agent transcripts.

## Find a table and its relationships

```sh
radverk schema search CustomerId --profile billing --json
radverk describe dbo.Invoices --profile billing --json
radverk relations dbo.Invoices --profile billing --json
radverk context --between dbo.Customers dbo.InvoiceQueue --profile billing --json
```

Search returns object and column matches. Use schema-qualified names to resolve ambiguity. Quote special identifiers as in `'[sales].[Invoice.Items]'`. Describe returns structured fields, indexes and keys. Relations report enabled foreign keys from child to referenced table, with all column pairs in order.

Context ranks names and columns, adds nearby tables and includes related procedures when dependency metadata is visible. It reads no row data or procedure bodies. Wide tables show keys and matching columns. Use `describe` for full visible details. `--between` requires a unique shortest visible foreign key path. If multiple paths exist, inspect the relationships.

Without `--json`, context prints a target and status line followed by compact text. `--budget` counts UTF-8 bytes of the text body or compact JSON `data` value, excluding the envelope. The default is 4,096 bytes and the range is 2 to 1,048,576. Increase it or narrow the search if `partial` is true. Extremely small budgets can return an empty array. All metadata reflects [SQL Server visibility](https://learn.microsoft.com/en-us/sql/relational-databases/security/metadata-visibility-configuration) for this login.

## Read results or estimate a plan

Use only an authorized read profile. Supply one UTF-8 batch of SELECT statements up to 1 MiB. CTEs are supported. Omit GO, SQLCMD directives and session settings. Inline SQL in one argument can appear in process listings and shell history. Prefer a reviewed file or piped input.

```sh
printf '%s\n' 'SELECT DB_NAME() AS current_database' | radverk query --profile billing --stdin --json
radverk query --profile billing --file report.sql --limit 25 --timeout 10 --json
radverk explain --profile billing --file report.sql --json
```

Explain requests an estimated plan and stops on failure. Plan text can include SQL literals. Ctrl+C requests cancellation. Radverk discards the connection and never automatically replays submitted SQL.

| Option | Default | Range and meaning |
| --- | --- | --- |
| `--limit` | 100 | 1–10,000 rows across result sets |
| `--max-bytes` | 1,048,576 | 1–16,777,216 bytes of compact JSON column and row arrays combined |
| `--timeout` | 15 | 1–120 seconds for connection and SQL, plus up to one second for cancellation |
| `--summary` | Off | Omit row values and retain per-set counts under the same limits |

At most 128 result sets are returned. The output limits do not bound SQL Server work or the size of one row buffered by the driver. Use SELECT TOP with ORDER BY, explicit columns and narrow predicates. Metadata requests have a separate 20-second timeout.

## Parse the response

With `--json`, stdout carries one JSON value. Use the exit status, `version` and `ok` before reading `data`. Here is an empty discovery list.

```json
{"version":1,"ok":true,"target":null,"partial":false,"data":[]}
```

Successful database requests identify the profile, environment and database in `target`. For queries, pair each positional row with its result set's ordered `columns` array under `data.result_sets`. This preserves duplicate names. Each column has a name and driver type. SQL NULL becomes JSON null. Other cells are strings to preserve precision.

A partial result is successful but incomplete. Check `partial` even on exit 0. For queries, `data.scope` is `complete` or `prefix`. `data.truncated_by` identifies `rows`, `bytes` or `result_sets` when limited. A prefix count is never a total.

Errors contain `version`, `ok: false`, `error.code` and `error.message`. Branch on the code. Diagnostics belong on stderr.

| Exit | Error codes |
| --- | --- |
| 0 | Success, including partial responses |
| 1 | `config_error`, `audit_error`, `connection_failed`, `disconnected`, `server_error` |
| 2 | `invalid_input`, `not_found`, `ambiguous` |
| 3 | `authentication`, `forbidden`, `permission_denied` |
| 4 | `timeout` |
| 130 | `cancelled` |

Radverk stores grants in `agent-access.toml` and activity in `agent-audit.jsonl` beside `config.toml`. Activity includes UTC time, operation, target and outcome. Agent commands leave SQL, credentials and result values out of the log and query history.

## Reproduce the billing example

On Linux with a local Docker Engine, the SQL Server 2022 Developer image, OpenSSL, Python with pexpect, dbus-run-session and GNOME Keyring, use the repository's disposable test runner. Run this only if you accept Microsoft's SQL Server Developer license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-cli
```

The runner uses a private keyring and a synthetic Billing database. It checks the failed delivery for invoice 501, three attempts and a mailbox error. It reports call count, elapsed time and response size for separate discovery, context and the evidence query, then checks plan estimation, access restrictions and revocation.
