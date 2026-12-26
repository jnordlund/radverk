# Agent troubleshooting

Start in the same environment as the agent. These checks show the binary and the targets available to agent commands. They do not run a query against SQL Server.

```sh
command -v radverk
radverk profile list --json
```

## The client cannot find Radverk or its tools

- **Missing command.** Check [installation and PATH](troubleshooting.md#the-terminal-cannot-find-radverk). Verify that `radverk --help` lists `mcp` and `context`.
- **Missing MCP tools.** Verify the executable path and the single argument `mcp` in the [client configuration](agent-mcp.md). Restart the server in your client and try `list_profiles`. Running `radverk mcp` by hand waits for protocol messages on stdin.
- **Missing skill.** Check that your agent can [find and load the skill](agent-skill.md#verify-discovery) in the current project. The skill and MCP server are installed independently.

## The list is empty or a request is denied

| Symptom | What to check |
| --- | --- |
| `ok: true` and `data: []` from profile listing | New profiles are private. As the operator, check `radverk profile access billing` with the intended name. Confirm the same OS user, home and configuration directory in both environments. |
| `forbidden` | Check the exact database and [access level](agent-permissions.md). A renamed profile or changed target can invalidate a grant. Metadata alone does not permit `query` or `explain`. |
| `authentication` | If Radverk could not read the password without a prompt, the failure was local. Check that the agent's session can access the unlocked credential store, even if `profile test` worked. For older profiles, read [Upgrade a saved password](agent-permissions.md#upgrade-a-saved-password) before editing. If SQL Server rejected the login, verify the SQL credentials and [change an expired password interactively](connections.md#change-an-expired-sql-password). |
| `connection_failed` | Have the operator test the same profile with `radverk profile test billing`. Check the SQL Server name, port, database, login and TLS certificate. |
| `permission_denied` | Check the SQL login's permissions on the requested objects. An estimated plan also needs SHOWPLAN. A Radverk grant cannot add SQL Server permissions. |
| `comparison_failed` | Verify the [matching DacFx helper](troubleshooting.md#sql-formatting-or-bacpac-tools-are-missing), both logins and database-level VIEW DEFINITION on both databases. |

For a remote SQL Server, use a server name covered by its certificate and a certificate chain trusted by the client. A reachable TCP port alone does not verify the server. The [development exception](connections.md#development-servers) allows remote DEV servers and limits LOCAL to loopback. Changing certificate settings can invalidate an existing agent grant.

## A result is incomplete or out of date

- For Rex `unavailable`, check the active tab, the selected result and whether the run finished on one approved database. A switch back to the original database does not make mixed output shareable. If `editor_changed` is true, the output predates the current text. Ask the operator to verify the run before requesting new SQL. [Reading a grid and submitting a query](agent-tui.md#read-the-grid-or-submit-a-query) require different permissions.
- For `partial: true`, check the [response scope and limits](agent-cli.md#parse-the-response). Look at each item in a batch. A prefix count is not a total.
- For `ambiguous`, qualify the object with its schema. If multiple join paths exist, inspect the relationships instead of picking one arbitrarily.
- For `not_found`, verify the target and object visibility. Hidden objects can look absent. A visible object can still have an unavailable definition.
- For `stale_metadata`, verify the target and request [fresh metadata](agent-mcp.md#reuse-metadata-and-request-less-data) with `refresh: true`. After a timeout, cancellation or disconnect, verify the outcome before considering another operation.

## Rex intercepts a key

On [Preview 4](https://www.superlogical.com/rex/changelog?platform=server), a binding for the focused block type can take precedence over a terminal shortcut. Two clients viewing the same session can resolve keys differently.

1. Check focus in each client. In a built-in viewer, **?** shows its shortcuts. Return to the Radverk terminal before typing SQL.
2. Check the **BLOCK TYPE** column in `rex keymap`. The plain command shows configuration bindings and omits the block's default keys. If you have the client's keymap request, use `rex keymap --request client.json` with that file to include its settings and built-in bindings. Compare each client's result and check the block's advertised keys separately.
3. Use a disposable demo tab to test text entry, including `?`, `Y`, `g` and `G` in insert mode. Check **Ctrl+E**, **Ctrl+P**, **F5** and **F6** there. **F5** submits SQL on a connected tab.

Viewer actions and key bindings do not grant sharing permission. Keep sensitive methods off shortcuts. Calls without an identifiable local Unix peer or outside the approved agent process tree should return `forbidden`. If a shortcut unexpectedly reads or edits the workspace, disconnect the agent and stop the test.

## Rex on Linux

Check `rex server status` in both panes. With a custom socket, set `REX_SERVER` to the same local `unix:///absolute/path` endpoint before starting each program. Selecting a server with `rex -S` outside the panes may leave the processes inside them using the default endpoint.

If the agent is missing, verify that its native executable is on Radverk’s PATH and visible through `/proc` for the same user. If the bridge is unavailable, check that Rex Server can find the matching `radverk` on its PATH, or [generate a plugin with `--pin-executable`](agent-tui.md#set-up-the-plugin) and reload it. If the link drops, check that both programs see the same `/tmp`. A service with a private temporary directory may isolate the socket. Keep isolation in place and use [MCP pairing](agent-tui.md#pair-through-mcp) when the local Rex setup is unavailable.

## Codex cannot reach the Rex server

If `rex block inspect` fails with `Operation not permitted`, the shell could not connect to the Unix socket. **Allow all** in Radverk cannot fix this. Leave the sandbox and managed policies in place.

**Linux.** A blocked shell socket is expected with the tested Codex CLI 0.180.0. Choose [New Codex](agent-tui.md#start-a-dedicated-codex-pane) and review both prompts. In that pane check `/mcp` for `radverk_rex`. Ask Codex to call its `guide` tool directly. If the block was removed or replaced, close that dedicated pane and start a fresh one. Its tools are bound to the original block ID.

**macOS.** Check the server with `rex whoami` in the operator pane. Use **New Codex** on a dedicated local server. The tested profile needs the network proxy for Unix socket access.

If the pane closes immediately, check `codex --version` and its startup diagnostics. Check `ls -ld "${CODEX_HOME:-$HOME/.codex}"` in your own shell. Radverk needs an existing directory owned by you with group and other write permissions off. A private directory with mode `0700` works. Radverk leaves those permissions unchanged.

## Pairing or sharing fails

For [Rex block calls](agent-tui.md#call-the-block), match the full block ID in **Agents → Sessions**. For direct connections from an existing pane, its `RADVERK_BLOCK` may still point to the old block. Use the current ID explicitly. Use **4 Rex** and **n** if Codex uses a shared daemon or cannot find the Rex command. A separate shell or a remote connection receives `forbidden`. If Lua reports that the stream is not attached, use `rex do -s "$REX_BLOCK"`. For `disconnected`, check whether the agent exited or the plugin restarted. Press **4** in Agents to refresh local panes and reconnect the intended process. If the pane or block changed while reviewing access, check the PID and pane ID again. Resolve duplicate labels before connecting.

For `busy`, wait for the other call on this session to finish. For `timeout`, `cancelled` or a lost connection, check [Activity and the editor](agent-tui.md#stop-a-rex-request). A missing reply does not tell you whether an edit took effect. Never replay the operation automatically. If you still need an edit, verify the current text and request a fresh edit ID.

If Rex lists only editor methods, compare the module path from `rex config check` with the [packaged file](agent-tui.md#set-up-the-plugin). A previous `cp -n` can leave an older copy in place. Update both components, reload and reconnect. Verify the flavor, advertised methods and running version via `guide` before sharing data. A failed call is a reason to stop, even if another transport is available.

For an empty `list_databases` response, check the saved grant and [session permissions](agent-tui.md#approve-database-access-in-rex) for the active query tab. Open **Ctrl+E → 1 Sessions → Enter**. Check **1** for metadata, **2** for reads and **3** for estimates. **A** selects available reads, drafts and direct editing. Confirm with **Enter**. The offline demo has no saved SQL target.

For `pairing_failed`, check that the MCP process and Radverk run as the same user on the same host with access to the same temporary directory. Wait for in-flight calls to finish, then [create a new invitation](agent-tui.md). Invitations expire after two minutes and work once.

For `not_shared`, check the selected session. In Rex check the active tab, target and **L** for selection access. **4** also shares the full editor. For `get_shared_context`, confirm the preview with **Ctrl+S**. Snapshots expire after five minutes. For `get_live_selection`, check the **LIVE selection** indicator and session number. Enable it with **l** then **y** only if you intend to share unmasked selections across tabs. Revocation and disconnection also prevent future reads.

If Rex returns `400 bad_request` for `replace` because `sql` is null, input validation stopped the call before it reached Radverk. The [editor read](agent-tui.md#edit-sql-for-a-rex-session) returns `text`. Send the replacement in `sql` with a fresh `edit_id`, both as nonempty strings. With the new text bound to `$sql` in jq, use `{edit_id: .edit_id, sql: $sql}`. The shorthand `{edit_id, sql}` reads the missing `.sql` field.

For `edit_unavailable`, check whether the editor already changed. Local input cancels a pending edit. For a Rex session with **E** enabled, check the idle tab and obtain a fresh `edit_id` from `current_sql` or `selection`. For one-time edits use **e** → **y** in Sessions and read the selection again. Live reads alone never grant permission to edit.

For `masked_input`, the last read hid text and the replacement contains `?`. The editor is unchanged. Select only the visible SQL that needs correction and request a fresh read. Never guess a hidden value or reuse the rejected ID.

For **Draft belongs to**, leave Sessions and switch to a tab on the indicated profile and database. Reopen Sessions and press **o** on the sender. A second approval on another database cannot move the draft.

If **7** is unavailable, check for a completed run with messages or a current syntax error. The demo needs the SQL helper for syntax checks. For **8**, submit a query in the same profile and database first.

## A proposal has an uncertain outcome

Look up the original ID with `proposal_status`. If the result is `unknown`, inspect the target database and [review the outcome](agent-review.md#check-the-outcome) before taking further action. Reusing the SQL under a new ID can run a change twice. Keep the local execution receipts.
