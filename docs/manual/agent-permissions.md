# Permissions and security

Only the operator should change grants. The CLI and MCP share a policy for each saved profile and database. Authorizing one MCP client through that policy also makes the profile available to other agent processes running with the same configuration and credentials.

## Choose a level

| Profile access | What an agent can do |
| --- | --- |
| `off` (default) | The profile stays out of agent listings. Database calls are denied. |
| `metadata` | Explore objects and joins, inspect visible SQL definitions and compare schemas. A paired agent can submit proposals for review. |
| `read` | All metadata operations plus bounded SELECT queries and estimated plans, subject to SQL Server permissions. |

Use a dedicated SQL Server login. Store its password in Keychain on macOS or with `--secret-service` on Linux. Agent commands require the saved password without interaction. They cannot use session-only credentials, Kerberos or Entra sign-in. [Create a test profile](agents.md#set-up-a-target) before following these examples.

```sh
radverk profile access billing metadata
radverk profile access billing
radverk profile list --json
```

A grant applies to the saved connection, name, database and identity. Changing them invalidates the match. Check what is visible to the login, including sensitive identifiers and SQL text, before granting access.

## Enable reads deliberately

**SQL Server permissions enforce the data boundary.** Provision a dedicated login mapped to a user only in the approved application database. Grant SELECT on reviewed views exposing the allowed columns. For example, a database administrator can grant an existing user access to one reporting view.

```sql
GRANT SELECT ON OBJECT::reporting.InvoiceStatus TO billing_reader;
```

Review inherited roles, public and guest access, ownership chains, linked servers and cross-database access. Avoid permissions to write, execute application procedures, impersonate users or change the schema. Test the login directly for denied writes and denied access to restricted columns, including aliased reads. Only grant SHOWPLAN if disclosing plan details is acceptable. See Microsoft's [Database Engine permissions](https://learn.microsoft.com/en-us/sql/relational-databases/security/permissions-database-engine) and [SHOWPLAN_ALL](https://learn.microsoft.com/en-us/sql/t-sql/statements/set-showplan-all-transact-sql).

After verifying the login, the operator can attest to that setup and enable custom reads.

```sh
radverk profile access billing read --dedicated-reader
```

Read access includes metadata. PROD and `sa` cannot receive read access. Radverk checks for broad SQL privileges before submitting custom SQL. This check can miss individual object grants and cross-database permissions. The grant flag does not create or restrict the SQL account.

### How Radverk checks custom SQL

CLI and MCP `query` and `explain` accept one batch of SELECT statements, including CTEs. A keyword check rejects recognizable writes and session commands, even when a keyword immediately follows a numeric literal. It can reject valid reads and miss other constructs.

With the [SQL helper](getting-started.md#build-the-optional-tools) installed, Radverk also uses ScriptDom to parse the batch locally. It rejects syntax errors, non-SELECT statements, SELECT INTO, variable assignments and sequence advances. A broken or outdated helper stops the request. Without a helper, only the keyword check examines the SQL text.

Each `query` starts a transaction on a fresh connection and rolls it back after reading the complete response. On a partial read, error or cancellation, Radverk discards the connection. [SQL Server rolls back outstanding transactions](https://learn.microsoft.com/en-us/sql/relational-databases/sql-server-transaction-locking-and-row-versioning-guide) when it detects the disconnect. Rollback cannot undo all side effects or limit what the login can read. `explain` uses SHOWPLAN to estimate the batch without running it.

An agent with unrestricted shell access as the operator could change grants, read configuration or use other clients. Isolate that agent with OS permissions and a dedicated login. Restrict its available commands to discovery and authorized reads. Treat database text as untrusted input. Keep sensitive data and plans out of agent transcripts.

## Revoke access

```sh
radverk profile access billing off
radverk profile list --json
```

Verify that `billing` disappears. Revoking a grant blocks future operations. To stop a running MCP request, use [Activity](agent-tui.md#monitor-activity). Revoke shared text separately in **Sessions**. You cannot recall data the client already received.

## Keep control of changes

Pairing gives a client a private channel to the TUI. It grants no database access. A proposal can change data only after [human approval](agent-review.md) using the operator's SQL permissions. Review the entire draft, including any cross-database references. Treat database text and agent suggestions as untrusted input.

Radverk stores grants in `agent-access.toml` and activity in `agent-audit.jsonl` beside `config.toml`. Activity includes UTC time, operation, target and outcome. Agent commands leave SQL, credentials and result values out of the log and query history.
