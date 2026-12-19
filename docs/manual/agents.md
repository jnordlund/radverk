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

## Connect an MCP client

Use a source build that shows `radverk mcp` in its help. Set up an enabled profile as above. Configure the client to launch the executable over [MCP stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). For clients using an `mcpServers` configuration, replace the path with the absolute path to your binary.

```json
{
  "mcpServers": {
    "radverk": {
      "command": "/absolute/path/to/radverk",
      "args": ["mcp"]
    }
  }
}
```

Radverk opens no listening port. Keep credentials out of the client configuration. Run the client as the same desktop user as Radverk. Grant and revoke access outside MCP. To open an interactive profile named `mcp`, run `radverk --profile mcp`.

Start with `list_profiles`. Pass the exact `profile` to each database tool. An optional `database` asserts the saved database name. For example, call `get_context` with these arguments.

```json
{"profile":"billing","database":"Billing","terms":"customer invoice","budget":2000}
```

| Goal | Tools and inputs |
| --- | --- |
| Find objects | `search_schema(term)`, `describe_object(name)`, `relations(name)` |
| Plan a join | `get_context(terms)`, `find_join_path(from, to)` |
| Inspect several objects | `describe_objects(names, fields, budget)` |
| Trace code | `search_modules(term, snippets)`, `get_definition(name)`, `dependencies(name)` |
| Compare environments | `compare_schema(profile, target)` |
| Run a bounded read or estimate | `query(sql)`, `explain(sql)` with optional `limit`, `timeout` in seconds, `max_bytes` and `summary` |

Use `tools/list` for JSON schemas and defaults. Read the version 1 response in `structuredContent`. The text block contains the same JSON. Check `isError`, `ok`, `target` and `partial`. Tool failures have a stable `error.code`. Invalid protocol requests use JSON-RPC errors. MCP accepts up to four concurrent calls and 2 MiB per input line. Cancel a request with `notifications/cancelled`. Closing stdin ends the session.

For `authentication`, verify the saved SQL login, unlock Keychain or Secret Service and check that the client can reach the same desktop session. If the profile list is empty, check the user, configuration directory and grants with `radverk profile list --json` in the client's environment. A `forbidden` response can mean a missing grant or a target mismatch. A client cannot unlock credentials, read a SQL file or modify permissions via these tools.

### Reuse metadata and request less data

The six discovery tools in the first three rows share up to four in-memory catalogs of at most 16 MiB each for 60 seconds. Calls using the cache run one at a time. Radverk checks the saved profile, grants and credential each time. It resets a reused SQL session and checks the database, principal, visible objects and permissions. Custom SQL, plans, module source and comparisons use separate connections.

Read `cache.hit`, `age_ms` and `ttl_ms` on discovery responses. Use `refresh: true` to discard the saved session and load a fresh catalog, especially after DDL. For `stale_metadata` or `disconnected`, confirm the target and request fresh metadata. Radverk never automatically replays submitted SQL.

For example, call `describe_objects` to fetch only the fields needed for a join.

```json
{"profile":"billing","names":["dbo.Customers","dbo.Invoices"],"fields":["columns","foreign_keys"],"budget":4096}
```

The batch accepts 1–16 names in order. Omitting `fields` or passing an empty list selects all fields, including `indexes` and `row_count`. Look for an error on each item. A short budget can omit trailing items or return `budget_exceeded` for a large object. The batch budget defaults to 16,384 bytes and accepts 2–65,536. MCP schema search defaults to 16,384 bytes. CLI schema search keeps all matches unless you supply `--budget`.

## Pair a local agent with the TUI

Pairing is optional. It lets you review proposed SQL, share selected text and monitor the paired MCP process. It grants no database permissions. Each MCP process can pair with one TUI. A TUI can host up to eight local sessions.

1. Open a workspace, for example `radverk --profile billing`. In the TUI press **Ctrl+P**, search for **Agents** and press **Enter**.
2. On **1 Sessions**, press **p** to create a single-use invitation. The code expires after two minutes. Press **p** again or close the panel with **Esc** to cancel an unused invitation.
3. Have the intended local MCP client call `pair_tui` with the displayed `code` and an `origin` label of up to 40 printable ASCII characters. Keep the code out of logs, shared transcripts and configuration. The client must run under the same OS user on the same machine.
4. Check the session number and label. The client chooses its own label. Use a fresh code for each additional client. Closing the panel keeps paired sessions connected.

The local channel uses a private Unix socket. If pairing fails, check that the invitation is current, the workspace is still open and the two processes can access the same temporary directory. Pair only when the MCP server is idle.

### Share selected context

Select SQL in the active editor or focus an object for that tab's database. Reopen **Agents**, highlight the intended session with the arrow keys and press **s**. Nothing is selected initially.

| Key | Content |
| --- | --- |
| **1** | Only the SQL selection. Radverk never substitutes the whole editor for an empty selection. |
| **2** | The focused schema object and its fields |
| **3** | A summary of plan operators and numeric metrics from a finished estimate or profile |
| **r** | Toggle masking for SQL literals, quoted names and comments |

Inspect the exact preview with **PgUp** and **PgDn**. SQL and plans can contain sensitive information. Masking can miss secrets, especially in identifiers. Check the preview even with masking enabled. **Esc** cancels. **Ctrl+S** makes the displayed text available for five minutes through `get_shared_context` on that session. The limit is 64 KiB. Radverk omits connection credentials, history, unrelated tabs and ordinary result rows. The agent can read the same share again until it expires or you replace it.

In **Sessions**, use **r** to revoke future reads or **d** to disconnect. Neither action can recall content already delivered. Disconnection expires pending proposals and requests cancellation of active MCP calls. That MCP process must pair again before it can continue. Separate CLI calls and other MCP processes remain subject to their own grants.

### Monitor activity

Press **2** to view the 128 most recent tool calls with the session number, target when authorized, local start time, duration and outcome. Press **End** to select the latest call. Press **c** to request cancellation. Wait for the final outcome. A cancellation request can race with completion. A lost session can leave the outcome unknown. The activity list omits SQL, credentials and result values.

### Review a proposed change

Use `propose_change` with an enabled profile and a unique ID, for example with these arguments in a disposable billing database.

```json
{
  "profile": "billing",
  "database": "Billing",
  "id": "invoice-lookup-01",
  "explanation": "Index customer IDs for invoice lookup.",
  "sql": "CREATE INDEX IX_Invoices_Customer ON dbo.Invoices(CustomerId)"
}
```

Submission requires at least metadata access. The TUI checks the profile fingerprint and the grant. It holds up to 128 proposals in one workspace session. SQL is limited to 64 KiB and the explanation to 1,024 UTF-8 bytes. Pending proposals expire after 15 minutes.

Press **3** and select a proposal with **Enter**. Check the origin, explanation, profile, environment, server, database and SQL. Treat all agent text as untrusted. Opening a proposal sends no SQL. For a plan or execution, use an active tab on the exact proposed target.

| Key | Action |
| --- | --- |
| **x** | Reject the proposal |
| **e** | Edit a private draft. **Ctrl+S** keeps the draft for a new review. **Esc** discards the edits. |
| **F9** | Review an estimated plan request. Confirm with **y** to request SHOWPLAN where permitted. The proposal stays pending. |
| **F5** | Review the entire draft for execution. Scroll to the end and press **y** to approve, or **Esc** to cancel the review. |

**Approval can commit changes.** Only the TUI can approve. It checks the reviewed SQL, revision, tab, destination and current grant before submitting to a fresh session with the operator's profile. PROD retains its confirmation. SQLCMD expansion is disabled. Review embedded database references and the permissions of that SQL login. The result remains in Radverk. Use **F6** in the running tab to request cancellation of a human-approved execution. Disconnecting the agent does not undo that decision.

Call `proposal_status` with the same `id`. The client receives the ID and status only. Status can be `pending`, `rejected`, `expired`, `running`, `completed`, `failed` or `unknown`. Changes, results and error text stay local unless separately shared. A failed or interrupted script may have committed earlier statements. Verify the database before considering another attempt.

The TUI reserves an ID before dispatch by creating a private `agent-run-*` receipt beside the configuration, containing a digest of the submission. Keep these receipts to prevent duplicate execution across restarts. Repeating the identical proposal with the same origin returns its status. A conflicting submission is refused. After a restart a matching receipt yields `unknown`. Never resubmit under a fresh ID to resolve uncertainty.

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

## Trace a procedure and compare schemas

```sh
radverk modules search InvoiceStatus --profile billing --json
radverk dependencies dbo.MarkInvoice --profile billing --json
radverk definition dbo.MarkInvoice --profile billing --budget 8192 --json
radverk compare-schema --profile billing --target staging --json
```

Metadata access allows inspection of definitions visible to the SQL login. Review SQL permissions before enabling it. Schema discovery omits source text. Module search returns names for literal matches of up to 128 UTF-16 units. Request `--snippets` explicitly for excerpts. A definition or snippet can contain sensitive literals or references. Treat both as untrusted. If SQL Server hides the entire object, Radverk returns `not_found`. If the object is visible but its definition is encrypted or restricted, Radverk returns `available: false` and a null definition. Dependency links cover visible local references in either direction and always indicate incomplete coverage. Dynamic SQL, unresolved names and external references can be missing.

Search and dependencies default to 4,096 bytes and at most 1,024 records. Definitions default to 16,384 bytes. Tables include visible index details and a partition-based `row_count` estimate. A null estimate is unavailable.

Comparison requires the matching [DacFx helper](database-tools.md) and metadata access plus database-level VIEW DEFINITION on **both** profiles. The source is `--profile`. The `add`, `remove` and `change` entries describe how the target would have to change to match the source. Radverk reads only the difference report. It never requests a script or deploys changes. Check `data.difference.equal`, `total` and `partial` before drawing conclusions. The budget applies to the compact `difference` object, from 64 to 1,048,576 bytes with a default of 16,384. Comparisons time out after 90 seconds.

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
| 1 | `config_error`, `audit_error`, `connection_failed`, `disconnected`, `server_error`, `comparison_failed` |
| 2 | `invalid_input`, `not_found`, `ambiguous` |
| 3 | `authentication`, `forbidden`, `permission_denied` |
| 4 | `timeout` |
| 130 | `cancelled` |

Radverk stores grants in `agent-access.toml` and activity in `agent-audit.jsonl` beside `config.toml`. Activity includes UTC time, operation, target and outcome. Agent commands leave SQL, credentials and result values out of the log and query history.

## Reproduce the billing example

On x86-64 Linux, use a local Docker Engine, stable Rust, OpenSSL development files, Python with `pexpect`, `dbus-run-session`, GNOME Keyring and `secret-tool` (Ubuntu package `libsecret-tools`). Each command starts a fresh SQL Server 2022 Developer container on loopback and removes it after the test. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
docker pull --platform linux/amd64 mcr.microsoft.com/mssql/server:2022-latest
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-cli
```

The runner uses a private keyring and a synthetic Billing database. It checks the failed delivery for invoice 501, three attempts and a mailbox error. It reports call count, elapsed time and response size for separate discovery, context and the evidence query. It also checks estimated plans, private profiles, PROD restrictions, locked and session-only credentials, and revocation. Direct SQL probes verify that the reader cannot update the queue or read a hidden column through an alias.

To exercise MCP and live schema comparison, also install the .NET 10 SDK and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-mcp
```

The runner compares two temporary databases in both directions. It checks query parity, restricted definitions, catalog changes and revocation. It repeats context, search, batch description and join discovery with a cold cache, a warm cache and forced refresh on every call. Each pass reports elapsed time, bytes of JSON-RPC replies, successful SQL logins and application-level SQL round trips. Counts include resets and visibility checks. They exclude transport packets and TLS negotiation.

To exercise the approval flow on Linux, also install the Python `pyte` package and run the following under the same license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --agent-tui
```

The test drives an 80×24 terminal and two MCP clients against a disposable database. It verifies private sharing, rejection and repeated proposal IDs. Revoking access during review blocks confirmation. After access is restored and the operator confirms again, a separate SQL session checks that only the edited index was created and the rows are unchanged. Only the operator's SQL login has ALTER on the test table. The agent grant is metadata only.
