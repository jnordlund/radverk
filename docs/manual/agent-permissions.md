# Permissions and security

Only the operator should change grants. The CLI, MCP and [Rex database methods](rex.md#approve-database-access-in-rex) share a policy for each saved profile and database. In Rex, review the session and target in **Agent access**. **Allow all** enables available reads, drafts and [editing for the session](agent-tui.md#edit-sql-for-a-rex-session). It keeps SQL masking on. Clear **E** before confirming to prevent repeated edits. Edits never save or execute SQL. Revoking a Rex approval only affects that session. Authorizing one MCP client through that policy also makes the profile available to other agent processes running with the same configuration and credentials.

## Choose a level

| Profile access | What an agent can do |
| --- | --- |
| `off` (default) | The profile stays out of agent listings. Database calls are denied. |
| `metadata` | Explore objects and joins, inspect visible SQL definitions and compare schemas. A paired agent can submit proposals for review. |
| `read` | All metadata operations plus bounded SELECT queries and estimated plans, subject to SQL Server permissions. |

Use a dedicated SQL Server login. Store its password in Keychain on macOS or with `--secret-service` on Linux. Agent commands require the saved password without interaction. They cannot use session-only credentials, Kerberos or Entra sign-in. [Create a test profile](agents.md#set-up-a-target) before following these examples.

Run the grant command yourself with stdin, stdout and stderr connected to a terminal. Review the environment, server, database and login. Type the exact profile name (`billing` here) and press Enter. Press Enter without a name to cancel. You can check or revoke access without a terminal.

```sh
radverk profile access billing metadata
radverk profile access billing
radverk profile list --json
```

A grant applies to the saved connection, name, database and identity. Changing them invalidates the match. Check what is visible to the login, including sensitive identifiers and SQL text, before granting access.

## Upgrade a saved password

An interactive `radverk profile test billing` can succeed even when an agent cannot read the password without a prompt. A `metadata` grant in `radverk profile list --json` confirms permission only. First check that Keychain or Secret Service is unlocked and accessible from the agent's session. Retry the request before editing the profile.

Older entries can still work for interactive connections. Agents require a password saved for the profile's environment. This prevents a copied profile relabeled from `PROD` to `DEV` from using the original password, even with a new grant. An access error alone cannot tell you whether the entry is old, missing or locked.

If SQL Server [requires a password change](passwords.md#change-an-expired-sql-password), completing it with the saved login in Keychain or Secret Service upgrades the entry for the current environment. The profile keeps its identity and existing grants. Simply signing in or granting access leaves older entries unchanged.

To upgrade an older entry manually, **save open SQL first**. Entering the password again in the profile editor creates a new workspace and profile identity. Only the operator should do this.

1. Verify the environment, server, database and login independently.
2. Press **1** then **p** to open **Profiles**. Edit the profile, enter the SQL password again and keep persistent storage enabled. Press **Ctrl+S** to review and **y** to save.
3. [Grant access again](#choose-a-level) for the new identity. For example, run `radverk profile access billing metadata` and confirm the target. Retry the original agent request.

## Enable reads deliberately

**SQL Server permissions enforce the data boundary.** Provision a dedicated login mapped to a user only in the approved application database. Grant SELECT on reviewed views exposing the allowed columns. For example, a database administrator can grant an existing user access to one reporting view.

```sql
GRANT SELECT ON OBJECT::reporting.InvoiceStatus TO billing_reader;
```

Review inherited roles, public and guest access, ownership chains, linked servers and cross-database access. Avoid permissions to write, execute application procedures, impersonate users or change the schema. Test the login directly for denied writes and denied access to restricted columns, including aliased reads. Only grant SHOWPLAN if disclosing plan details is acceptable. See Microsoft's [Database Engine permissions](https://learn.microsoft.com/en-us/sql/relational-databases/security/permissions-database-engine) and [SHOWPLAN_ALL](https://learn.microsoft.com/en-us/sql/t-sql/statements/set-showplan-all-transact-sql).

After verifying the login, the operator can attest to that setup and enable custom reads.

```sh
radverk profile access billing read
```

Type `billing` to confirm that the login is dedicated and restricted. The older `--dedicated-reader` flag is still accepted and requires the same confirmation. Read access includes metadata.

Radverk refuses custom reads for `sa` and profiles labeled `PROD` in `config.toml`. **PROD is a local label.** It helps prevent mistakes. Radverk cannot determine whether a server is production or prevent someone with your shell access from changing local controls. See [Isolate the agent](#isolate-the-agent).

Radverk checks for broad SQL privileges before submitting custom SQL. This check can miss individual object grants and cross-database permissions. Confirming a grant does not change SQL Server permissions.

### How Radverk checks custom SQL

CLI and MCP `query` and `explain` accept one batch of SELECT statements, including CTEs. A keyword check rejects recognizable writes and session commands, even when a keyword immediately follows a numeric literal. It can reject valid reads and miss other constructs.

With the [SQL helper](advanced-installation.md#build-the-optional-tools) installed, Radverk also uses ScriptDom to parse the batch locally. It rejects syntax errors, non-SELECT statements, SELECT INTO, variable assignments and sequence advances. SQL Server 2025 reads can use `REGEXP_LIKE`, `JSON_OBJECTAGG` and `JSON_ARRAYAGG`. Radverk rejects `AI_GENERATE_EMBEDDINGS` in agent queries and plans because a model can send input to an external service. A broken or outdated helper stops the request. Without a helper, only the keyword check examines the SQL text.

Each `query` starts a transaction on a fresh connection and rolls it back after reading the complete response. On a partial read, error or cancellation, Radverk discards the connection. [SQL Server rolls back outstanding transactions](https://learn.microsoft.com/en-us/sql/relational-databases/sql-server-transaction-locking-and-row-versioning-guide) when it detects the disconnect. Rollback cannot undo all side effects or limit what the login can read. `explain` uses SHOWPLAN to estimate the batch without running it.

### Isolate the agent

An agent with unrestricted shell access as the operator can simulate a terminal, change grants, redirect or edit local logs, or use other clients. Isolate that agent with OS permissions and a dedicated login. Restrict its available commands to discovery and authorized reads. Treat database text as untrusted input. Keep sensitive data and plans out of agent transcripts.

## Revoke access

```sh
radverk profile access billing off
radverk profile list --json
```

Verify that `billing` disappears. Revoking a grant blocks future operations. To stop a running MCP request, use [Activity](agent-tui.md#monitor-activity). Revoke shared text separately in **Sessions**. You cannot recall data the client already received.

## Keep control of changes

Pairing gives a client a private channel to the TUI. It grants no database access. A proposal can change data only after [human approval](agent-review.md) using the operator's SQL permissions. Review the entire draft, including any cross-database references. Treat database text and agent suggestions as untrusted input.

Radverk stores grants in `agent-access.toml` and activity in `agent-audit.jsonl` beside `config.toml`. Activity includes UTC time, operation, target and outcome. Agent commands leave SQL, credentials and result values out of the log and query history.

When `RADVERK_CONFIG_DIR` selects another directory, Radverk also writes each event to the [default settings directory](manage-connections.md#choose-a-settings-directory). Both logs include the active `config_path`. Keep both locations writable. If either log is unavailable, new grants and database requests fail. Revocation still takes effect even when the command reports an audit error. The default path depends on `HOME` and, on Linux, `XDG_CONFIG_HOME`.
