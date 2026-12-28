# Rex block reference

For a first session, [connect a local agent](rex.md#connect-an-agent). Check [the profile grant](agent-permissions.md) and [session permissions](rex.md#approve-database-access-in-rex) before making a database call.

## Call the block

**Dedicated Linux Codex pane.** Call `guide` first through `radverk_rex`. The tools use the block method names and JSON arguments below. For example, `selection` takes `{}` and returns the selection in `text`. Throughout this guide follow the **Rex** instructions for this pane. The **MCP** pairing instructions apply to the ordinary server. Skip shell examples and stop on a failed call.

**Direct Rex connections.** Run these calls from the connected agent. Choose a method that the operator has enabled. Check the label and full block ID in **Sessions**. If `radverk` is taken, Radverk chooses a different label. **n** sets `RADVERK_BLOCK` to the new block ID. Replace `radverk` in these examples with the exact ID when several workspaces are open. Stop if the destination is ambiguous. The plugin defines no default keys for its methods.

```sh
rex block inspect radverk --json
rex block call -b radverk guide
rex block call -b radverk current_sql
rex block call -b radverk results
rex block call -b radverk selection
rex block call -b radverk context
rex do -s "$REX_BLOCK" -e 'local db=assert(rex.block("radverk")); return assert(db:selection{})'
```

| Block method | What it returns or changes |
| --- | --- |
| `guide` | The running Radverk version and its [Rex instructions](agent-skill.md#how-the-agent-chooses-a-connection). Requires a connected agent. Reads no workspace or database content. |
| `current_sql`, `selection` | Current editor or selected text, with a `masked` flag. An empty selection returns an empty string. Preserve the returned LF and CRLF line endings when editing, including inside multi-line strings. With edit access, an idle, unlocked editor also returns a single-use `edit_id` for the requested range. |
| `results` | Up to 100 rows in grid order, visible columns only. Check `partial`, `simulated` and `editor_changed`. |
| `messages`, `history` | Diagnostics from the last run or up to five recent submissions for the target, newest first. |
| `connection`, `plan` | Current profile, environment, database and transaction status, or a plan summary. |
| `context` | Approved snapshot in `text` and remaining lifetime in `expires_in_seconds`. |
| `draft -` | Accepts a JSON object with `sql` on stdin. The operator opens it in a new tab with **o**. |
| `replace -` | Accepts `edit_id` and `sql` on stdin. Applies a single authorized edit in the current tab. |

Check `.api.methods` in the inspection result before calling a method. If an older plugin lacks `guide`, use the installed skill's `references/rex.md` or `radverk skill guide --blocks` for documentation. If an advertised `guide` call fails, stop. Keep calls on the block. When updating Radverk, update both the plugin and the running Radverk binary. Reloading the plugin disconnects existing blocks.

Check the returned JSON for `error` even if Rex exits successfully. Use stdin for edits and drafts. Never put private SQL or edit IDs in command arguments. Radverk reserves `attach` for initialization. Editor methods cannot save or execute SQL. The separate `query` method accepts a bounded SELECT on an approved target. The [MCP examples](agent-mcp.md) use different method names and the same sharing controls.

### Read the grid or submit a query

Use **`results`** to check what the operator sees. It reads the selected result set in the active tab without saving, running SQL or fetching another page. It follows the grid's filters, sort order and visible column order. Match each row to `columns` by position because names can repeat. SQL NULL is JSON `null`, other cells are strings and an empty result has `rows: []`. Check `partial` for truncation and `simulated` for demo data.

For example, after the operator runs an ordered top-five query, compare the five rows with the grid. If the operator edits the SQL without running it again, the same rows remain and `editor_changed` becomes true. Check that flag on `messages` and `plan` too. A failed statement may have diagnostics even when its rows are unavailable. Local syntax checks and preview errors belong to the operator's snapshot preview.

Radverk checks the profile and database at execution and each result set. A batch that switches from A to B and back to A cannot share its output automatically, even with access to both. Unknown origins and interrupted runs also return `unavailable`. Keep SQL in one database. Use `dbo.Delivery AS d` and `d.City` because the check can reject three-part column names as well as cross-database references. Use brackets around qualified names with special characters, such as `d.[År]`. Avoid `USE`, dynamic execution and remote row sources.

**`history`** uses the database at submission time across tabs. It skips restored entries whose original profile cannot be verified.

Editor SQL, selections and history start masked. Digits in unquoted names stay visible. For example, `WHERE AddressLine2 = 42` becomes `WHERE AddressLine2 = ?`. Masking does not redact grid cells, messages, plans or database replies.

Use **`query`** only when you intend to run a new SELECT. It uses a separate connection and transaction, leaves the editor and grid alone and cannot use the editor's temporary tables. **`explain`** requests a new estimate and needs its own permission. Reading an existing plan uses `plan`.

## Database methods

Workspace calls read the active tab only on an approved target. Each response is limited to 64 KiB. Switching tabs keeps previous database permissions. To add or change a target, open its tab and select the session in **Ctrl+E → 1 Sessions → Enter**. Each database call uses an independent connection outside the editor transaction. The agent receives its own results directly without another prompt. SQL Server permissions determine what the login can read.

| Method | Arguments and output |
| --- | --- |
| `list_databases` | No arguments. Returns only approved profile/database pairs with environment and effective `metadata`, `read` and `explain` flags. An empty list means no visible targets. |
| `list_tables` | Returns sorted qualified table names. Pass `limit` (1–100, default 100) and zero-based `offset`. Continue with `next_offset` until null. |
| `overview` | Visible counts, table rankings and possible key or index issues. |
| `search_schema` | Pass `term` to find objects and columns by name. |
| `describe` | Pass `name` for columns, keys, indexes and estimated row count. |
| `relations` | Pass table `name` for foreign keys and ordered column pairs. |
| `find_join_path` | Pass `from` and `to` for a shortest visible foreign key path. |
| `query` | Pass `sql` for a bounded SELECT. Returns columns and rows, including JSON nulls. |
| `explain` | Pass `sql` for an estimated SELECT plan. Requires SHOWPLAN. |

Use `list_databases` first. For the other methods, supply an exact `profile` and optionally `database` to verify the target. Stop if the target is ambiguous. An omitted target must resolve to one approval for the method. Check `ok`, `target`, `partial` and `error` on each response. A partial response may reflect restricted visibility or a size limit. For composite keys, check `primary_key` on each column in `describe` and keep all ordered column pairs from `relations`. Raw block errors can also be strings.

```sh
rex block call -b radverk list_databases
rex block call -b radverk list_tables '{"profile":"billing"}'
rex block call -b radverk search_schema '{"profile":"billing","term":"City"}'
rex block call -b radverk describe '{"profile":"billing","name":"dbo.Delivery"}'
rex block call -b radverk query - <<'JSON'
{"profile":"billing","sql":"SELECT TOP (5) City FROM dbo.Delivery ORDER BY City","limit":5}
JSON
```

`overview`, `search_schema` and `find_join_path` accept a byte `budget` from 2 to 131072 (default 16384). `query` and `explain` accept up to 64 KiB of SQL via JSON. Optional settings are `limit` (1–10000 rows, default 100), `max_bytes` (1–131072, default 131072), `timeout` (1–4 seconds, default 4) and `summary` (default false). Use a smaller result if the response exceeds 256 KiB.

## Time limits

Each call has up to five seconds from socket acceptance through delivery, including queue time. A lost heartbeat can shorten this window. The SQL timeout above runs within that limit. The plugin allows six seconds for the local command, including startup and the reply, and three seconds for a heartbeat.

Use the bundled Rex bridge for edits. It keeps both directions of the connection open until the reply. Older bridges that close their sending side early can still read, but Radverk cancels their replacements.

If Radverk detects a disconnect before applying a replacement, the editor stays unchanged. If the acknowledgement is lost after the change, **check the editor first**. Never automatically repeat a draft, edit or query. A new edit requires a fresh read and a new `edit_id`. For a one-time edit, ask the operator to approve it again.

## Privacy and limits

Radverk discovers foreground Codex and Claude Code processes in placed terminal panes on the same host and in the current Rex session. It checks the executable against your PATH, OS user, pane, PID and process start time. It checks the destination and process again when you confirm. Ordinary terminals use the regular Agents panel without starting Rex.

Rex supplies the local Unix peer PID for each call. A block ID or label identifies a destination and grants no rights. A separate shell receives `forbidden`. Programs run by the approved agent can use its access. A nested Codex or Claude Code process needs its own review. Trust the selected process tree, command search path, Rex server, local plugins and desktop account. These checks cover block methods only. Other Rex capabilities, shell access and tools retain their own permissions.

The plugin runs the built-in bridge without a shell. The bridge takes a link ID and forwards one request to a private Unix socket. The link key and request travel through standard input. It keeps the link key in memory and never writes arguments or replies to saved block state. Radverk disconnects a process when it exits. Losing the API block or reloading the plugin ends the link after about eight seconds without a heartbeat. Radverk cleans up its own companion block when the last agent disconnects or the link expires. Existing terminals stay open. Review access again and check the new block ID after reconnecting.

Revoking in Radverk stops new reads immediately. An agent may retain answers in conversation history, and terminal scrollback may contain SQL. Keep private SQL and link details out of diagnostics. Use synthetic data for testing.

## Use a signed build with Keychain

When testing a saved SQL login on macOS, use the same signed executable for profile commands and Rex sessions. Rebuild with the same Apple Development identity after source changes so Keychain can recognize Radverk across builds.

```sh
./scripts/build-local.sh
./target/local/radverk --profile billing
```

Replace `billing` with your test profile. For the optional launcher, use `python3 scripts/rex-sharing-demo.py --binary ./target/local/radverk --profile billing`. macOS may still ask for access to a password saved by another build. Signing leaves agent permissions unchanged.
