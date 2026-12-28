# Pair a local agent with the TUI

For two local Rex panes, [start the block prototype](#try-the-two-pane-prototype-in-rex). For other terminals, follow the MCP setup below.

Check **Sessions** before granting access. **MCP** precedes the name supplied by a paired client, even when the client calls itself Rex or Codex. A local **Rex** session identifies the process and pane. **Activity** retains the actual transport for each call after disconnect. A process visible in the picker has no access until you confirm.

## Pair through MCP

First [connect an MCP client](agent-mcp.md). Pairing is optional. It lets you review proposed SQL, share selected text and monitor the paired MCP process. It grants no database permissions. Each MCP process can pair with one TUI. A TUI can host up to eight local sessions.

1. Open a workspace, for example `radverk --profile billing`. In the TUI press **Ctrl+P**, search for **Agents** and press **Enter**.
2. On **1 Sessions**, press **p** to create a single-use invitation. The code expires after two minutes. Press **p** again or close the panel with **Esc** to cancel an unused invitation.
3. Have the intended local MCP client call `pair_tui` with the displayed `code` and an `origin` label of up to 40 printable ASCII characters. Keep the code out of logs, shared transcripts and configuration. The client must run under the same OS user on the same machine.
4. Check the session number and label. The client chooses its own label. Use a fresh code for each additional client. Closing the panel keeps paired sessions connected.

The local channel uses a private Unix socket. If pairing fails, check that the invitation is current, the workspace is still open and the two processes can access the same temporary directory. Pair only when the MCP server is idle.

## Try the two-pane prototype in Rex

This optional integration targets **Rex Server 1.1.0-preview.4** (API revision 69) on macOS and Linux. Install Codex CLI or Claude Code locally and make it available on PATH. The packaged demo needs neither Cargo nor a checkout. The experimental [Rex block plugin API](https://www.superlogical.com/rex/changelog?platform=server) lets the agent call a companion block while you work in Radverk's Rust terminal UI. Editor sharing works without database access. Database methods require both a saved grant and session approval. The dedicated Linux Codex pane calls the block through a built-in MCP server. Other Rex connections call the block directly. Neither path reads terminal output.

### Check compatibility

In the intended Rex pane, use `rex version` to check the CLI and `rex whoami` to check the connected server. They can differ. Keep identity and session details private.

| Environment | Coverage |
| --- | --- |
| macOS, Preview 4 (revision 69) | On Apple Silicon, the signed 0.9.2 build passed 11 demo cases each with Codex CLI 0.180.0 and Claude Code 2.1.352. These included masked selections, unsaved edits, undo and revocation. With both agents connected, a simulated click on **EDIT once** opened the displayed session at 80 × 24 and 132 × 40. |
| Preview 3 (revision 65) | The CLI accepts the declaration. Preview 4 block key settings do not apply. |
| Linux, Preview 4 (revision 69) | Requires Radverk 0.8.1 or later. On Ubuntu x86-64, Codex CLI 0.180.0 and Claude Code 2.1.358 each read a selection, applied an unsaved edit and lost read access after revocation in the demo. |
| Remote panes or terminals without the local Rex integration | Use [MCP pairing](#pair-through-mcp) for sharing. The TUI, CLI and MCP work independently of Rex. |

The macOS checks used local agent processes without sending prompts to a model. The 0.9.2 release candidate also passed read checks against AdventureWorks2025 and shortcut checks with two CLI clients. [Physical mouse input, two graphical Rex clients and protected Keychain prompts](https://github.com/jnordlund/radverk/issues/187) still need separate testing.

Keep the Radverk terminal focused for **Ctrl+E** (Agents), **Ctrl+P** (Commands), **F5** (run) and **F6** (cancel). The companion block has no default shortcuts. If a viewer opens or keys go missing, [check the client's keymap](agent-troubleshooting.md#rex-intercepts-a-key).

### Set up the plugin

Installing Radverk leaves your Rex settings alone. Enable the plugin explicitly on the machine that runs Rex Server and Radverk.

Radverk 0.8.1 and later include the local bridge on Linux and macOS. If you already use the 0.8.0 plugin, [update it](#update-or-remove-the-plugin) to use the bridge.

On Linux, Rex Server and Radverk must share the same local user, PID namespace and `/tmp`. Radverk uses `/proc` to verify agent processes and inotify to detect changes to saved permissions during an edit.

Check `radverk --version` first. With Radverk 0.8.1 or later, save the matching Lua source to a temporary file for review. This command leaves your Rex configuration alone. For a source build, run `cargo build --locked` from the checkout and substitute `./target/debug/radverk` for `radverk` throughout the demo.

```sh
plugin="$(mktemp)" &&
  radverk skill rex-plugin > "$plugin"
```

The plugin starts `radverk rex-bridge` using Rex Server’s PATH. Use this default only if that PATH resolves to the intended, trusted installation. For a source build, a standalone archive or a server with a different PATH, generate the plugin with the absolute path to the executable. For example, from a checkout run

```sh
plugin="$(mktemp)" &&
  ./target/debug/radverk skill rex-plugin --pin-executable > "$plugin"
```

For an extracted archive, use `./radverk skill rex-plugin --pin-executable` from the directory where you will keep the executable. Regenerate a pinned plugin if the executable moves, including after an upgrade to a new versioned directory.

1. Run `rex config check` in the intended environment and locate your `init.lua`. The example assumes the default configuration directory.
2. Locate the plugin for the **same build** as your executable. Use the generated file above or, for a standard PATH installation, set `plugin=./radverk.lua` in a matching extracted archive. Arch packages install it at `/usr/share/radverk/rex/radverk.lua`. For Homebrew, set `plugin="$(brew --prefix jnordlund/radverk/radverk)/share/radverk/rex/radverk.lua"`.
3. Review the Lua file. Copy it alongside `init.lua` without overwriting an existing file. If the comparison reports a difference, stop and [review the upgrade](#update-or-remove-the-plugin).

```sh
mkdir -p ~/.config/rex &&
  cp -n "$plugin" ~/.config/rex/radverk.lua &&
  cmp "$plugin" ~/.config/rex/radverk.lua
```

Add this declaration once to `init.lua` in the same directory. Review the plugin before loading it. It runs locally with your account's permissions.

```lua
rex.plugin{name="dev.radverk", module="radverk"}
```

Run `rex config check`. Confirm that it lists `dev.radverk` as enabled with the intended module path. A missing file can produce only a warning and leave the older plugin in use. The check does not start the plugin. When ready to disconnect existing links, run `rex config reload` and verify that `rex block types` lists `dev.radverk.share` as available.

### Update or remove the plugin

- **Update.** After upgrading Radverk, compare the new packaged file with your copy. Back up local edits and move the old copy aside. Repeat the copy and comparison above, keeping just one declaration. Check and reload Rex, restart Radverk and reconnect each agent. Recheck the block ID and access. [Update managed skills](agent-skill.md#update-or-remove-the-skill) separately.
- **Remove.** Disconnect the agent in **Agents → Sessions** with **d**. Remove only the Radverk declaration from `init.lua`, check the configuration and reload. Move your copy of `radverk.lua` aside if no longer needed. Homebrew removes its own file on uninstall. Your Rex configuration, skill copies and Radverk profiles are separate.
- **Recover.** If the expected block or method is missing, [check the versions and file path](agent-troubleshooting.md#pairing-or-sharing-fails). Never retry an edit with an uncertain outcome.

### Connect an agent

1. In a local Rex terminal, allow at least 80 × 24 cells for Radverk. Run `radverk`, `./radverk` from the extracted archive or `./target/debug/radverk` from the Linux checkout and press **d** for synthetic data. This demo needs no database grant. For an approved test profile, use `radverk --profile billing` with your own profile name. Source builders can use a [signed build](#use-a-signed-build-with-keychain).
2. Press **Ctrl+E**. With no sessions connected, Radverk opens the Rex picker. Otherwise press **4**. Even one discovered process stays in the picker until you choose it. Match the window, pane ID suffix and PID. Click a Rex row to review that agent, or click **New Codex** or **Refresh**. Select Codex or Claude Code with the arrow keys and **Enter**, or press **n** to review [starting a dedicated Codex pane](#start-a-dedicated-codex-pane). Choose **y Start Codex** to proceed or **Esc** to return without launching it.
3. **Agent access** opens with drafts preselected. Nothing is shared yet. Check the pane, PID, environment, profile and database. Widen the terminal if any of them are cut off. Confirmation stays disabled until the details fit. To share only the selection, press **N** to clear the choices, then **L** for **Read selection**. For broader access, **A** selects **Allow all**, including repeated edits when **E** is checked. Review the checked rows and press **Enter** or click **Connect**. **Esc** cancels a new connection.
4. Select a few lines of SQL. Switch to the approved pane and ask “Use the Radverk Rex block to explain only my selection.” For a dedicated Linux Codex pane, try “Use `radverk_rex` to call `guide`, then `selection`. Explain just that SQL without running it.” Change the selection and ask again. The agent can request fresh content without another snapshot. Clearing the selection returns empty text.
5. Click the access indicator in the footer or choose **Ctrl+P → Manage agent access**. Both open the same review. To choose another agent, use **Ctrl+E → 1 Sessions**, select the session number and press **Enter**. Press **r** in Sessions to revoke all access or **d** to disconnect. With the mouse, select the session row first and click **Revoke** or **Disconnect**. Use **s** for a [one-time snapshot](#share-selected-context).

The footer shows the session number, agent and access for the active tab. For example, **#1 Codex · EDIT SQL** means that session can edit here. The editor takes priority when several agents have access. **+1 here** counts another approval on this target and **+1 other** counts one on another target. **Other target** alone means no Rex session has access to this tab. The indicator then opens Sessions with the recipient selected. Switch to the approved target to review its permissions or press **r** to revoke the session everywhere.

**Existing terminals.** Start `codex --no-daemon` or `claude` in another pane or tab in the same local Rex session. Press **4** again to refresh the list. Radverk checks the foreground executable against the installed commands on PATH. A Codex process using the shared daemon may appear in the list, but calls from that daemon cannot be attributed to your pane. Use **n** for a dedicated process. On Linux this also sets up the block tools for sandboxed Codex. Existing panes do not receive them. You may need to sign in to Claude Code before it can call Rex.

**What needs approval again?** A new chat in the same process keeps the existing connection. A restarted agent or a new process in the same pane needs a new connection and sharing permission. With **Edit SQL for this session**, subsequent edits need no new prompt on the approved target. Rex choices last for the connected session. They never change the saved profile policy.

The optional Python 3 launcher `python3 scripts/rex-sharing-demo.py` starts the offline demo with an isolated configuration and opens the same Codex confirmation as **n**. Press **y** before reviewing **Agent access**. Until you confirm, even drafts are denied. Cancelling leaves existing approvals and the new terminal pane alone.

### Start a dedicated Codex pane

Choose **Ctrl+E → 4 Rex → n New Codex**. Review the connection and press **y** to start a new pane with a temporary [Codex permissions profile](https://learn.chatgpt.com/docs/permissions). The ordinary `radverk` MCP server is disabled for this launch. Codex still needs its usual model connection.

**Linux.** Codex starts `radverk_rex` over standard input and output using the same Radverk executable. No separate installation, pairing code or permanent MCP configuration is needed. The shell stays read-only with networking disabled. Only the MCP server needs the local Rex socket. Its 20 tools call named methods on this specific Radverk block. They cannot choose another block, control a terminal or run arbitrary Rex commands.

**macOS.** Use a dedicated local Rex server. The profile gives the shell read-only filesystem access and a loopback proxy with no allowed domains and one allowed Unix socket. That socket lets Codex control other panes on the same Rex server. Continue only if you trust Codex with the entire server. This path was tested with Codex CLI 0.180.0.

**Review access separately.** In **Agent access**, press **N** then **L** and **Enter** to share only the masked selection. Even with a read-only shell, **E** can authorize unsaved editor changes through the block. Codex may ask you to approve individual tools as well. To test revocation, press **Ctrl+E → 1 Sessions → r** and ask for the selection again. Expect `not_shared`.

The profile is a separate, private `radverk-rex-*.config.toml` file under `CODEX_HOME` (normally `~/.codex`). Radverk leaves `config.toml` alone. Initialize Codex first and use a directory you own that other users cannot write to. Existing agent panes keep their own configuration.

**Close the dedicated Codex pane when finished.** Disconnecting from Radverk leaves the pane running. On Linux the tools lose access to the block. On macOS the pane retains access to the Rex socket. Radverk removes the temporary profile when it detects the end of that process or exits normally. Close Codex before quitting Radverk. An abrupt exit can leave a profile file behind. Remove only the unused file after closing its pane. For startup errors, see [Codex cannot reach the Rex server](agent-troubleshooting.md#codex-cannot-reach-the-rex-server).

See [Privacy and limits](#privacy-and-limits) before granting access to a local process.

### Use a signed build with Keychain

When testing a saved SQL login on macOS, use the same signed executable for profile commands and Rex sessions. Rebuild with the same Apple Development identity after source changes so Keychain can recognize Radverk across builds.

```sh
./scripts/build-local.sh
./target/local/radverk --profile billing
```

Replace `billing` with your test profile. For the optional launcher, use `python3 scripts/rex-sharing-demo.py --binary ./target/local/radverk --profile billing`. macOS may still ask for access to a password saved by another build. Signing leaves agent permissions unchanged.

### Call the block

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

Check the returned JSON for `error` even if Rex exits successfully. Use stdin for edits and drafts. Never put private SQL or edit IDs in command arguments. Radverk reserves `attach` for initialization. Editor methods cannot save or execute SQL. The separate `query` method accepts a bounded SELECT on an approved target. The MCP examples below use different method names and the same sharing controls.

### Read the grid or submit a query

Use **`results`** to check what the operator sees. It reads the selected result set in the active tab without saving, running SQL or fetching another page. It follows the grid's filters, sort order and visible column order. Match each row to `columns` by position because names can repeat. SQL NULL is JSON `null`, other cells are strings and an empty result has `rows: []`. Check `partial` for truncation and `simulated` for demo data.

For example, after the operator runs an ordered top-five query, compare the five rows with the grid. If the operator edits the SQL without running it again, the same rows remain and `editor_changed` becomes true. Check that flag on `messages` and `plan` too. A failed statement may have diagnostics even when its rows are unavailable. Local syntax checks and preview errors belong to the operator's snapshot preview.

Radverk checks the profile and database at execution and each result set. A batch that switches from A to B and back to A cannot share its output automatically, even with access to both. Unknown origins and interrupted runs also return `unavailable`. Keep SQL in one database. Use `dbo.Delivery AS d` and `d.City` because the check can reject three-part column names as well as cross-database references. Use brackets around qualified names with special characters, such as `d.[År]`. Avoid `USE`, dynamic execution and remote row sources.

**`history`** uses the database at submission time across tabs. It skips restored entries whose original profile cannot be verified.

Editor SQL, selections and history start masked. Digits in unquoted names stay visible. For example, `WHERE AddressLine2 = 42` becomes `WHERE AddressLine2 = ?`. Masking does not redact grid cells, messages, plans or database replies.

Use **`query`** only when you intend to run a new SELECT. It uses a separate connection and transaction, leaves the editor and grid alone and cannot use the editor's temporary tables. **`explain`** requests a new estimate and needs its own permission. Reading an existing plan uses `plan`.

### Approve database access in Rex

Use a dedicated restricted SQL login and check the [saved agent permissions](agent-permissions.md). Grant SELECT only on the required objects in one database and SHOWPLAN only when needed. Check what views and synonyms expose. Radverk checks the execution context but cannot trace every underlying object. SQL Server permissions enforce the data boundary. The offline demo supports simulated workspace content. Real database calls require a saved target.

| Agent access | Effect after **Enter** |
| --- | --- |
| **A** Allow all | Selects all available reads, drafts and [direct editing](#edit-sql-for-a-rex-session). Restores SQL masking. Editing never saves or executes SQL. |
| **T** Drafts | Receive SQL drafts only. |
| **O** Read only | Select available schema, read-only queries, estimates, result rows, messages and plan summaries. Excludes drafts, editor access, connection details and history. |
| **M** Schema + drafts | Selects schema access when available and allows drafts. No workspace reads or custom queries. |
| **N** None | Clears permissions for this target and removes the session's shared snapshot. Other target grants remain active. |
| **1–9**, **D** | Toggle individual permissions by key, click or arrow keys and **Space**. **D** controls drafts. |
| **L** | Read the current selection on this target. **4** includes **L** and also shares the entire editor. Clearing **L** clears **4** and **E**. |
| **R** | Toggle masking for editor SQL, selections and history. Results, names, errors and plan details can contain unmasked values. |
| **E** | Toggle direct editing for this session and target. Enabling it selects **4** for SQL access. Clearing **4** also clears **E**. |

Use **V** to expand **Review permissions** or return to the summary. Each preset restores masking and opens the detailed list. **A** then **Enter** selects and confirms all available rights. Review the checked rows before pressing **Enter**. **Esc** discards changes. Unavailable options show a dash. Saved `metadata` makes schema, editor SQL, history, connection details and session editing available in this dialog. The **Schema + drafts** preset leaves editing off. Saved `read` also permits results, messages, plan summaries, custom SELECTs and estimated plans. Custom reads are blocked on PROD and for `sa`. Masking can miss sensitive identifiers. Use a snapshot when you need to preview the exact content.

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

### Stop a Rex request

- To cancel one operation, open **Ctrl+E → 2 Activity**, select the operation and press **c**. A completed worker can still have a reply waiting for delivery. Cancellation leaves session permissions in place.
- In **1 Sessions**, press **r** to revoke access for the selected session on all targets or **d** to disconnect it. Applying new permissions also cancels that session's outstanding call. **Esc** in the access dialog keeps the previous settings.
- Radverk discards pending edits and stops sending queued content, including snapshots, selection, history, results and database replies. It cannot recall bytes already sent or undo an edit already applied. Other sessions keep their own permissions.

Radverk checks the saved policy for each protected operation and again before sending its output. Changes to the profile or permissions file during a pending session edit can cancel it, even if a later change restores the same settings. While Rex has access to a saved profile, Radverk also checks for reductions in the background about every two seconds. The footer can briefly lag behind an external change. Restoring a saved permission does not restore session rights that were removed. Review **Agent access** again to enable them.

Each call has up to five seconds from socket acceptance through delivery, including queue time. A lost heartbeat can shorten this window. The SQL timeout above runs within that limit. The plugin allows six seconds for the local command, including startup and the reply, and three seconds for a heartbeat.

Use the bundled Rex bridge for edits. It keeps both directions of the connection open until the reply. Older bridges that close their sending side early can still read, but Radverk cancels their replacements.

If Radverk detects a disconnect before applying a replacement, the editor stays unchanged. If the acknowledgement is lost after the change, **check the editor first**. Never automatically repeat a draft, edit or query. A new edit requires a fresh read and a new `edit_id`. For a one-time edit, ask the operator to approve it again.

### Privacy and limits

Radverk discovers foreground Codex and Claude Code processes in placed terminal panes on the same host and in the current Rex session. It checks the executable against your PATH, OS user, pane, PID and process start time. It checks the destination and process again when you confirm. Ordinary terminals use the regular Agents panel without starting Rex.

Rex supplies the local Unix peer PID for each call. A block ID or label identifies a destination and grants no rights. A separate shell receives `forbidden`. Programs run by the approved agent can use its access. A nested Codex or Claude Code process needs its own review. Trust the selected process tree, command search path, Rex server, local plugins and desktop account. These checks cover block methods only. Other Rex capabilities, shell access and tools retain their own permissions.

The plugin runs the built-in bridge without a shell. The bridge takes a link ID and forwards one request to a private Unix socket. The link key and request travel through standard input. It keeps the link key in memory and never writes arguments or replies to saved block state. Radverk disconnects a process when it exits. Losing the API block or reloading the plugin ends the link after about eight seconds without a heartbeat. Radverk cleans up its own companion block when the last agent disconnects or the link expires. Existing terminals stay open. Review access again and check the new block ID after reconnecting.

Revoking in Radverk stops new reads immediately. An agent may retain answers in conversation history, and terminal scrollback may contain SQL. Keep private SQL and link details out of diagnostics. Use synthetic data for testing.

## Live SQL selection

Live sharing starts off. Only one session at a time can read live selections. Moving focus to another pane preserves the selection. The agent requests it when needed.

**Rex.** In **Agent access**, press **N**, then **L** and **Enter**. This gives the selected session access to `selection` on the approved target. It grants no whole-editor read, edit, draft or database access. Masking starts on. To share exact text including literals, comments and original line endings, review **R** before confirming. With masking off, check every selection for secrets. Press **r** in **Sessions** to revoke access.

**MCP.** In **Sessions**, check the number and label, then press **l** and **y**. The footer shows **LIVE selection** and the recipient. Click it to open Agents. The client calls the tool with empty arguments.

```json
{"name":"get_live_selection","arguments":{}}
```

The MCP response contains the exact selection in `data.text`, including lines outside the viewport. Switching tabs changes which editor is read. With either method, clearing the selection returns `""` without an edit ID. For `selection_too_large` or `context_too_large`, select less text. The selection limit is 64 KiB in UTF-8. Rex workspace reads also limit the encoded response to 64 KiB.

**MCP live SQL is unmasked**, including comments, literals and any secrets you select. Snapshot masking and the five-minute snapshot expiry apply only to snapshots. Live access lasts until you revoke it with **r**, disconnect with **d**, or close the session. Revoke before selecting sensitive text in any tab.

## Edit SQL for a Rex session

Choose **Allow all** in **Agent access**, or select **E** for editing and SQL access. Press **Enter** once. The footer shows **EDIT SQL**. The agent can change unsaved SQL in an active, unlocked tab on this approved profile and database. To prevent replacements in just one tab, choose **Lock agent edits for this tab** in `F2` or `Ctrl+P`. Reads remain available under the existing permissions. Unlocking requires a fresh read before replacement. Click the indicator and clear **E** to stop editing while keeping reads. Press **Enter** to apply.

Try this in a blank demo tab. Ask “Write a query for City from Places directly in this editor.” Then ask “Add Region and sort by City.” Both changes appear in the same editor without an intermediate draft or confirmation. In edit mode, **Ctrl+Z** undoes one change at a time. Review the SQL before saving or running it.

For each change the agent reads `current_sql` for the whole editor, including an empty tab, or `selection` for a nonempty selection. The agent sends the returned `edit_id` and replacement `sql` to `replace` on stdin. The ID is valid once for that session, tab, revision and range. A new editor read, local input, changing tabs, revocation or five minutes of elapsed time invalidates it. When a call times out, inspect the editor before doing anything else.

**Masking stays on with Allow all.** A read can replace literals, quoted names and comments with `?`. If that happened, Radverk rejects a replacement containing a question mark with `masked_input` and invalidates the ID. This includes a question mark intended as literal text. Radverk cannot reconstruct the hidden values. Select just the column to change and request a fresh `selection` read. Review **R** before sharing unmasked SQL.

## Edit the current selection once

Select just the SQL to replace, or press **Ctrl+A** in edit mode for the entire query. Open **Agents → Sessions**, highlight the intended recipient and press **e**. Check the recipient, then press **y** to allow one edit. **Esc** cancels. The footer shows **EDIT once** or **LIVE + EDIT**. This gives the recipient unmasked access to this selection for up to five minutes even if live sharing is off.

Clicking **EDIT once** cancels the pending edit and opens the indicated session for review, even when another agent can send drafts. Use **Ctrl+E → 1 Sessions**, select the displayed session number and press **Enter** to review Rex access with the keyboard. Local input cancels the one-time edit. Reviewing permissions does not restore it.

For Rex, use `selection` followed by `replace`. For MCP, ask the client to read the selection again with `get_live_selection`. The response now includes `data.edit_id`. The client passes this ID and replacement SQL to `replace_selection`. The edit appears in the same tab immediately. Radverk never saves or runs the replacement. Check the entire query before running it. **Ctrl+Z** undoes the replacement in one step.

- Local keyboard, paste, mouse input or a resize cancels the outstanding permission. Switching focus to the other Rex pane is fine.
- Only the latest selection read after approval supplies a valid ID. Reading again invalidates the previous ID and leaves the five-minute deadline unchanged. Keep IDs and SQL out of logs.
- Changing the tab, target, document, revision or range invalidates the edit. Revoking or disconnecting also cancels it. A stale or reused ID returns `edit_unavailable`. Any separate live read permission remains active after the edit.
- The selection and replacement are each limited to 64 KiB. Replacement text must contain visible SQL. A pending edit cannot create another tab, save a file or run SQL.
- An MCP replacement has a five-second deadline. A cancellation or timeout while waiting for the reply disconnects that pairing. Pair again before requesting a fresh edit.
- If the reply is lost, stop. The edit may already have arrived. Inspect the editor and use **Ctrl+Z** if necessary. Never replay the request. If a correction is still needed, select the intended text, approve a new edit and ask for a fresh read.

### Check the recipient before an edit

In this simulated workspace, session **#1** can send drafts. Only **#2** should edit the selection. Both agents have the same name, so check the session number and pane before approving. The last step cancels the edit so you can inspect the recipient.

<div class="walkthrough">
<ol>
  <li><a href="assets/once-1.webp"><kbd>Ctrl+E</kbd> In Sessions, select #2 and check that Drafts belongs to #1</a></li>
  <li><a href="assets/once-2.webp"><kbd>e</kbd> Read the one-time permission and check the recipient and pane</a></li>
  <li><a href="assets/once-3.webp"><kbd>y</kbd> Check that EDIT once points to #2 in the footer</a></li>
  <li><a href="assets/once-4.webp"><kbd>Click EDIT once</kbd> Cancel the pending edit and inspect Agent access for #2</a></li>
</ol>
</div>

### Try a correction in the offline demo

1. In edit mode, enter `SELECT FROM dbo.Users;`. Press **F5** to add it to simulated history. With the SQL helper installed, wait for the local syntax warning at line 1, column 8.
2. Open **Agents → Sessions**, choose your client, press **s**, then **7** and **8**. Check the preview and share with **Ctrl+S**. Ask the client to read the snapshot and explain the error.
3. Return to the editor and select the statement. In **Sessions** press **e**, then **y**. Ask “Read my selection and replace it in place with a query for Id and City. Leave it unexecuted.”
4. Check the new SQL. Press **Ctrl+Z** to restore the previous text. The history still shows only what you submitted.

## Receive a query draft

A paired client can call `send_query_draft` with up to 64 KiB of SQL, even with live sharing off.

```json
{"name":"send_query_draft","arguments":{"sql":"SELECT Id, City FROM dbo.Users ORDER BY City, Id;"}}
```

`pending: true` means the draft is waiting. Each session has room for one draft. Open **Ctrl+E → 1 Sessions**, select the sender and press **o** to open a new unsaved tab or **x** to discard the draft. Opening a draft never runs it, saves it, adds it to query history or inherits an open transaction.

- **Rex** binds the draft to the active tab's approved profile and database when it arrives. Check the target beside **Open draft**. If you switch targets, the draft stays pending even if the agent has access to both. Return to a tab on the original target and press **o**. Removing draft access on that target, replacing the profile, revoking the session or disconnecting drops the pending draft.
- **MCP** drafts have no assigned target. Choose the intended tab before pressing **o**.

If the active tab switched databases through SQL, choose a tab on the original profile database first. Check the target and SQL before running anything. For a tracked decision on a specific target use [proposals](agent-review.md).

## Share selected context

Select SQL in the active editor or focus an object for that tab's database. Reopen **Agents**, highlight the intended session with the arrow keys and press **s**. Nothing is selected initially.

| Key | Content |
| --- | --- |
| **1** | Only the SQL selection. Radverk never substitutes the whole editor for an empty selection. |
| **2** | The focused schema object and its fields |
| **3** | A summary of plan operators and numeric metrics from a finished estimate or profile |
| **4** | The current result cell or a rectangle of up to 100 visible cells from a finished grid, in display order. Values are unmasked. SQL NULL is JSON `null`. Other values are strings. |
| **5** | The active tab’s profile name, environment, database and transaction flag. Server address, login and credentials are omitted. |
| **6** | Database names already loaded in Databases for the active tab’s profile |
| **7** | Local syntax diagnostics, preview or update errors and the last finished run’s messages in this tab. The generated connection header and the appended SQL script are excluded. Message text is unmasked. |
| **8** | Up to five recent history entries for this tab’s profile and database, newest first. Includes local start time, duration when available, outcome and masked SQL. |
| **9** | Names of loaded profiles, excluding retired entries. No host, port, login or credentials. |
| **r** | Toggle masking for literals, quoted names and comments in both the SQL selection and history. Changing either SQL choice resets masking. |

History uses the database at submission time. It can include other tabs on that target and previously loaded entries when using `--local-history`. Large statements may be marked as omitted. Messages can contain values, SQL fragments or file names. An edited query may differ from the last run.

Inspect the exact preview with **PgUp** and **PgDn**. SQL and plans can contain sensitive information. Masking can miss secrets, especially in identifiers. Check the preview even with masking enabled. **Esc** cancels. **Ctrl+S** makes the displayed text available for five minutes through Rex `context` or MCP `get_shared_context` on that session. The limit is 64 KiB. Only option **4** includes result cells. Check their contents separately from the editor text. The grid may still show an earlier run. The agent can read the same share again until it expires or you replace it.

For approved targets, use `list_databases` in Rex or [`list_profiles`](agent-mcp.md) in MCP. A snapshot never grants database access.

In **Sessions**, use **r** to revoke both live and snapshot reads or **d** to disconnect. Neither action can recall content already delivered. Disconnection expires pending proposals and requests cancellation of active MCP calls. That MCP process must pair again before it can continue. Separate CLI calls and other MCP processes remain subject to their own grants.

### Walk through a masked share

The example has one query in a maximized editor and one paired client. Start in edit mode. **Ctrl+A** selects the entire query in this tab. Before sharing, check the intended recipient and the masked customer ID.

<div class="walkthrough">
<ol>
  <li><a href="assets/agent-share-1.webp"><kbd>Ctrl+A</kbd> Select the only query in this example tab</a></li>
  <li><a href="assets/agent-share-2.webp"><kbd>Ctrl+E</kbd> Check #1 MCP · SQL helper in Sessions</a></li>
  <li><a href="assets/agent-share-3.webp"><kbd>s</kbd> Open Share context before adding any text</a></li>
  <li><a href="assets/agent-share-4.webp"><kbd>1</kbd> Include the selection and check that a question mark replaces 42</a></li>
  <li><a href="assets/agent-share-5.webp"><kbd>Ctrl+S</kbd> Share the preview with session #1 for five minutes</a></li>
  <li><a href="assets/agent-share-6.webp"><kbd>r</kbd> Revoke future reads in Sessions</a></li>
</ol>
</div>

## Monitor activity

Press **2** to view the 128 most recent tool calls with the session number, target when authorized, local start time, duration and outcome. Press **End** to select the latest call. Press **c** to request cancellation, or select a row and click **Request cancellation**. Wait for the final outcome. A cancellation request can race with completion. A lost session can leave the outcome unknown. The activity list omits SQL, credentials and result values.

Select a session and press **a** to show just that recipient's calls. Press **Enter** on a call to inspect it. Successful in-process Rex queries and estimates can show the submitted SQL and returned row count. Applied edits show the changed text before and after the edit. Details can contain unmasked values. Radverk retains up to 64 KiB per fragment in session memory only. External MCP telemetry supplies no SQL.

Press **y** to copy SQL or the replacement text, or **o** to put it in a new unsaved tab on the active target. Verify the destination yourself. Press **u** to undo an applied edit in its original tab while that document and revision are still current and idle. After any intervening edit, use the displayed difference to review your own work. Undo never runs SQL or saves a file.

Use **3** to [review proposals](agent-review.md) from paired clients. If an invitation fails or a share is unavailable, see [Agent troubleshooting](agent-troubleshooting.md).

## Pause one session

Press **Ctrl+E**, then **1**. Select the recipient and press **Shift+P** or click **P Pause**. Lowercase **p** still creates an MCP invitation. A paused session retains its permissions. Radverk blocks new workspace requests, cancels pending Rex calls and clears snapshots and outstanding edit approvals. Other sessions continue. Copies already delivered cannot be recalled.

Use **Shift+P** again to resume. Rex must still identify the same process in the original pane. If it changed, disconnect and review the new recipient separately. For MCP, the pause covers the paired workspace connection. Independent MCP database permissions remain separate.

Use **r** to revoke access while keeping the connection, or **d** to disconnect. Press **3** for the [Inbox](agent-review.md#inbox).

### Identify a session

In **Sessions**, select a row and press `i` or click **Session details**. Compare the session number, start time, process ID and Rex block before granting access to similarly named agents. Press `i` again to restore the sharing status. MCP labels are supplied by the client and have no verified Rex identity. Viewing details grants no access.

### Inspect returned metadata

Open **Activity**, select a completed local Rex metadata request and press Enter. Review the object and column names or both ends of a relationship. **Partial metadata** means the response or the local display was limited. Names stay in session memory and cannot be opened as executable SQL. External MCP telemetry does not include these details.
