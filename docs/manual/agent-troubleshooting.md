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
| `authentication` | For a local password lookup failure, [check the credential store](agent-permissions.md#upgrade-a-saved-password) even if `profile test` passed. If SQL Server rejected the login, check credentials or [change an expired password](passwords.md#change-an-expired-sql-password). |
| `connection_failed` | Have the operator test the same profile with `radverk profile test billing`. Check the SQL Server name, port, database, login and TLS certificate. |
| `permission_denied` | Check the SQL login's permissions on the requested objects. An estimated plan also needs SHOWPLAN. A Radverk grant cannot add SQL Server permissions. |
| `comparison_failed` | Verify the [matching DacFx helper](troubleshooting.md#sql-formatting-or-bacpac-tools-are-missing), both logins and database-level VIEW DEFINITION on both databases. |

For a remote SQL Server, use a server name covered by its certificate and a certificate chain trusted by the client. A reachable TCP port alone does not verify the server. The [development exception](passwords.md#development-servers) allows remote DEV servers and limits LOCAL to loopback. Changing certificate settings can invalidate an existing agent grant.

## A result is incomplete or out of date

- For Rex `unavailable`, check the active tab, the selected result and whether the run finished on one approved database. A switch back to the original database does not make mixed output shareable. If `editor_changed` is true, the output predates the current text. Ask the operator to verify the run before requesting new SQL. [Reading a grid and submitting a query](rex-reference.md#read-the-grid-or-submit-a-query) require different permissions.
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

If the agent is missing, verify that its native executable is on Radverk’s PATH and visible through `/proc` for the same user. If the bridge is unavailable, check that Rex Server can find the matching `radverk` on its PATH, or [generate a plugin with `--pin-executable`](rex.md#set-up-the-plugin) and reload it. If the link drops, check that both programs see the same `/tmp`. A service with a private temporary directory may isolate the socket. Keep isolation in place and use [MCP pairing](agent-tui.md#pair-through-mcp) when the local Rex setup is unavailable.

## Codex cannot reach the Rex server

If `rex block inspect` fails with `Operation not permitted`, the shell could not connect to the Unix socket. **Allow all** in Radverk cannot fix this. Leave the sandbox and managed policies in place.

**Linux.** The shell socket is blocked by design in a [dedicated Codex pane](rex.md#start-a-dedicated-codex-pane). Review both prompts, check `/mcp` for `radverk_rex` and ask Codex to call `guide`. Replacing the block changes its ID and requires a new pane.

**macOS.** Check the server with `rex whoami` in the operator pane. Use **New Codex** on a dedicated local server. The tested profile needs the network proxy for Unix socket access.

If the pane closes immediately, check `codex --version` and its startup diagnostics. Check `ls -ld "${CODEX_HOME:-$HOME/.codex}"` in your own shell. Radverk needs an existing directory owned by you with group and other write permissions off. A private directory with mode `0700` works. Radverk leaves those permissions unchanged.

## Pairing or sharing fails

For [Rex block calls](rex-reference.md#call-the-block), match the full block ID in **Agents → Sessions**. For direct connections from an existing pane, its `RADVERK_BLOCK` may still point to the old block. Use the current ID explicitly. Use **4 Rex** and **n** if Codex uses a shared daemon or cannot find the Rex command. A separate shell or a remote connection receives `forbidden`. If Lua reports that the stream is not attached, use `rex do -s "$REX_BLOCK"`. For `disconnected`, check whether the agent exited or the plugin restarted. Press **4** in Agents to refresh local panes and reconnect the intended process. If the pane or block changed while reviewing access, check the PID and pane ID again. Resolve duplicate labels before connecting.

For `busy`, wait for the other call on this session to finish. For `timeout`, `cancelled` or a lost connection, check [Activity and the editor](rex.md#stop-a-rex-request). A missing reply does not tell you whether an edit took effect. Never replay the operation automatically. If you still need an edit, verify the current text and request a fresh edit ID.

If only editor methods appear, compare the `rex config check` module path with the [packaged file](rex.md#set-up-the-plugin). `cp -n` skips existing files. Update both components, reload and reconnect. Verify `guide` and the advertised methods before sharing. Stop if a call fails.

| Symptom | What to check |
| --- | --- |
| Empty `list_databases` | The offline demo has no saved target. Check the active tab’s saved grant and [session permissions](rex.md#approve-database-access-in-rex) under **Ctrl+E → 1 Sessions → Enter**. Use **1** for metadata, **2** for reads and **3** for estimates. |
| `pairing_failed` | For [MCP pairing](agent-tui.md), use the same host, user and temporary directory. Finish pending calls and [create a fresh invitation](agent-tui.md#pair-through-mcp). Each works once for two minutes. |
| `not_shared` | Check the recipient, target and revocation status. Rex **L** shares the selection, **4** the whole editor. Confirm snapshots with **Ctrl+S**. They expire after five minutes. Enable [MCP live selections](agent-tui.md#live-sql-selection) with **l → y** only if you intend to share unmasked SQL across tabs. |
| `400 bad_request` on `replace` | A read returns `text`. Supply nonempty `sql` and a fresh `edit_id`. In jq, bind the replacement to `$sql` and use `{edit_id: .edit_id, sql: $sql}`. |
| `edit_unavailable` | Check the editor before retrying. Local input cancels approval. With [Rex session editing](agent-tui.md#edit-sql-for-a-rex-session) (**E**), read the idle tab again for a fresh ID. For [one edit](agent-tui.md#edit-the-current-selection-once), press **e → y** and reread the selection. |
| `masked_input` | The editor is unchanged. Select only visible SQL and read again. Never guess hidden values or reuse the ID. |
| **Draft belongs to** | Switch to the indicated profile and database, reopen Sessions and press **o** on the sender. |
| **7** or **8** unavailable | **7** needs completed messages or a current syntax error (SQL helper). **8** needs history on this profile and database. |

## A proposal has an uncertain outcome

Look up the original ID with `proposal_status`. If the result is `unknown`, inspect the target database and [review the outcome](agent-review.md#check-the-outcome) before taking further action. Reusing the SQL under a new ID can run a change twice. Keep the local execution receipts.
