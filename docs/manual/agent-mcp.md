# Connect an MCP client

Your client starts `radverk mcp` as a local process and talks to it over [standard input and output](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). Radverk opens no listening port. You can leave the terminal UI closed while you explore a database.

## Before you connect

For the [offline TUI demo](rex.md#try-the-two-pane-prototype-in-rex), skip database setup. For database discovery, follow the [quick start](agents.md) to enable metadata access on a test profile. Run these checks as the desktop user who will run the client.

```sh
command -v radverk
radverk profile list --json
```

Check that the first command prints an absolute path and that the list contains the expected profile, database and environment. Use the same binary in your client. If the list is empty, check [profile permissions](agent-permissions.md) first.

Keep passwords, connection strings and pairing codes out of client settings. The operator grants and revokes access outside MCP. To open a profile named `mcp` interactively, run `radverk --profile mcp`.

## Configure a local server

In your agent harness or MCP client, add a local server with the following settings. The names of the fields vary by client.

| Setting | Value |
| --- | --- |
| Server name | `radverk` |
| Transport | `stdio` |
| Command | The absolute path printed by `command -v radverk` |
| Arguments | A single argument, `mcp` |

If the client takes a single command line, use `radverk mcp` when Radverk is on its PATH. Save the settings and start the server from the client. See the [client-specific examples](#client-specific-examples) for exact commands and configuration files.

## Verify the connection

Try this prompt in your client.

> Call Radverk's `list_profiles` and show the enabled targets. Stop there.

Compare the result with `radverk profile list --json`. A successful call with an empty list means the client reached Radverk but sees no enabled profiles. For a database check, replace the example names with an approved target.

> Use Radverk's `get_context` on profile `billing`, database `Billing`, with terms `customer invoice` and a budget of 2,000 bytes. Show the visible joins and flag any partial result. Use metadata only.

The client sends these arguments to `get_context`.

```json
{"profile":"billing","database":"Billing","terms":"customer invoice","budget":2000}
```

For `authentication`, [check whether the failure was local or at SQL Server](agent-troubleshooting.md#the-list-is-empty-or-a-request-is-denied). A successful interactive profile test does not guarantee that the MCP server can read the password without a prompt. For `forbidden`, check the grant and exact database name. See [troubleshooting](agent-troubleshooting.md) for missing tools and profiles.

To give your agent a repeatable investigation workflow, [install the Radverk skill](agent-skill.md).

## Tool reference

Pass the exact `profile` to each database tool. The optional `database` argument checks that the saved database matches your request. The MCP tools cannot unlock credentials, read a local SQL file or modify permissions.

| Goal | Tools and inputs |
| --- | --- |
| Check enabled targets | `list_profiles()` |
| Review a database | [`overview(budget)`](#review-a-database) |
| Find objects | `search_schema(term)`, `describe_object(name)`, `relations(name)` |
| Plan a join | `get_context(terms)`, `find_join_path(from, to)` |
| Inspect several objects | `describe_objects(names, fields, budget)` |
| Trace code | `search_modules(term, snippets)`, `get_definition(name)`, `dependencies(name)` |
| Compare environments | `compare_schema(profile, target)` |
| Run a bounded read or estimate | `query(sql)`, `explain(sql)` with optional `limit`, `timeout` in seconds, `max_bytes` and `summary` |
| [Pair and read shared context](agent-tui.md) | `pair_tui(code, origin)`, `get_shared_context()`, `get_live_selection()` |
| [Edit selected SQL once](agent-tui.md#edit-the-current-selection-once) | `get_live_selection()`, then `replace_selection(edit_id, sql)` with explicit edit permission |
| [Send a draft to the TUI](agent-tui.md#receive-a-query-draft) | `send_query_draft(sql)` |
| [Propose SQL for review](agent-review.md) | `propose_change(profile, id, explanation, sql)`, `proposal_status(id)` |

For `dependencies`, check each link’s `resolution`. A `possible` link is a [name match](objects.md#follow-dependencies), even when there is only one visible target.

For MCP client developers, `tools/list` supplies JSON schemas and defaults. Read the version 1 response in `structuredContent`. The text block contains the same JSON. Check `isError`, `ok`, `target` and `partial`. Tool failures have a stable `error.code`. Invalid protocol requests use JSON-RPC errors. Radverk accepts up to four concurrent calls and 2 MiB per input line. Cancel a request with `notifications/cancelled`. Closing stdin ends the session.

When `query` or `explain` returns `server_error`, check the optional integer fields `error.sql_number` and `error.batch_line`. The line counts from 1 in the submitted SQL and is omitted for procedure errors. Use the [SQL number guide](agent-cli.md#check-a-failed-query-or-estimate) to check the query. For example, on 207, use `describe_object` to verify the column names on the same target. Both fields can be absent. Radverk withholds the original server message and any rows read before the error.

## Review a database

With metadata access, call `overview` without a search term. For example, send these `tools/call` parameters.

```json
{"name":"overview","arguments":{"profile":"billing","database":"Billing","budget":16384}}
```

Check `target`, `partial`, `data.visibility` and the [counting and index matching rules](agent-cli.md#review-a-database-without-a-search-term). The byte budget covers compact JSON `data` and accepts 2–1,048,576 bytes. Each list shows up to five items. Follow up on a candidate by passing its qualified name to `describe_objects`.

```json
{"name":"describe_objects","arguments":{"profile":"billing","database":"Billing","names":["[dbo].[Invoices]"],"fields":["indexes","foreign_keys"],"budget":2000}}
```

## Reuse metadata and request less data

The discovery tools, including `overview`, share up to four in-memory catalogs of at most 16 MiB each for 60 seconds. Calls using the cache run one at a time. Radverk checks the saved profile, grants and credential each time. It resets a reused SQL session and checks the database, principal, visible objects and permissions. Custom SQL, plans, module source and comparisons use separate connections.

Read `cache.hit`, `cache.age_ms` and `cache.ttl_ms` on discovery responses. Use `refresh: true` to discard the saved session and load a fresh catalog, especially after schema changes. For `stale_metadata`, confirm the target and request fresh metadata. On `disconnected`, stop and report the lost connection without retrying. Radverk never automatically replays submitted SQL.

For example, call `describe_objects` to fetch only the fields needed for a join.

```json
{"profile":"billing","database":"Billing","names":["dbo.Customers","dbo.Invoices"],"fields":["columns","foreign_keys"],"budget":4096}
```

The batch accepts 1–16 names in order. Omitting `fields` or passing an empty list selects all fields, including `indexes` and `row_count`. Check each item for errors before [following up on missing metadata](agent-skill.md#recover-missing-schema-metadata). A short budget can omit trailing items or return `budget_exceeded` for a large object. The batch budget defaults to 16,384 bytes and accepts 2–65,536. MCP schema search defaults to 16,384 bytes. [CLI schema search](agent-cli.md) keeps all matches unless you supply `--budget`.

## Client-specific examples

Use the example for your client if listed. For other clients, use the [local server settings](#configure-a-local-server) above.

### Codex

Register the server for your user account and check the saved entry.

```sh
codex mcp add radverk -- "$(command -v radverk)" mcp
codex mcp list
```

Look for **enabled**. The **Auth** column may say **Unsupported** for this local server. Radverk handles SQL sign-in through the desktop credential store. Open a new Codex session and enter `/mcp` to see active servers. The [Codex MCP guide](https://developers.openai.com/codex/mcp/) also describes project settings and tool approval options.

### Claude Code

Run these commands from the project directory. [Local scope](https://code.claude.com/docs/en/mcp#local-scope) keeps the registration private to you in this project.

```sh
claude mcp add --transport stdio --scope local radverk -- "$(command -v radverk)" mcp
claude mcp get radverk
```

Look for **Connected**. You can also use `/mcp` in Claude Code to [check server status](https://code.claude.com/docs/en/mcp#server-status).

### Cursor

Use `.cursor/mcp.json` in the project or `~/.cursor/mcp.json` for all your projects. Replace the example path with the output of `command -v radverk`. If you already have an `mcpServers` object, add just the `radverk` entry. See the [Cursor MCP configuration guide](https://cursor.com/docs/context/mcp).

```json
{
  "mcpServers": {
    "radverk": {
      "type": "stdio",
      "command": "/absolute/path/to/radverk",
      "args": ["mcp"]
    }
  }
}
```

Save the file and check that Radverk is enabled in the client's MCP settings. Keep machine-specific paths out of shared project files.
