# Rex Blocks

[Set up the plugin](#set-up-the-plugin), [connect a local agent](#connect-an-agent) and try sharing a masked selection. Check [privacy and limits](rex-reference.md#privacy-and-limits) before granting access.

[Share, edit or revoke](agent-tui.md) · [Block reference](rex-reference.md)

## Try the two-pane prototype in Rex

This optional integration targets **Rex Server 1.1.0-preview.4** (API revision 69) on macOS and Linux. Install Codex CLI or Claude Code locally and make it available on PATH. The packaged demo needs neither Cargo nor a checkout. The experimental [Rex block plugin API](https://www.superlogical.com/rex/changelog?platform=server) lets the agent call a companion block while you work in Radverk's Rust terminal UI. Editor sharing works without database access. Database methods require both a saved grant and session approval. The dedicated Linux Codex pane calls the block through a built-in MCP server. Other Rex connections call the block directly. Neither path reads terminal output.

### Check compatibility

In the intended Rex pane, use `rex version` to check the CLI and `rex whoami` to check the connected server. They can differ. Keep identity and session details private.

| Environment | Coverage |
| --- | --- |
| macOS, Preview 4 (revision 69) | On Apple Silicon, the signed 0.9.2 build passed 11 demo cases each with Codex CLI 0.180.0 and Claude Code 2.1.352. These included masked selections, unsaved edits, undo and revocation. With both agents connected, a simulated click on **EDIT once** opened the displayed session at 80 × 24 and 132 × 40. |
| Preview 3 (revision 65) | The CLI accepts the declaration. Preview 4 block key settings do not apply. |
| Linux, Preview 4 (revision 69) | Requires Radverk 0.8.1 or later. On Ubuntu x86-64, Codex CLI 0.180.0 and Claude Code 2.1.358 each read a selection, applied an unsaved edit and lost read access after revocation in the demo. |
| Remote panes or terminals without the local Rex integration | Use [MCP pairing](agent-tui.md#pair-through-mcp) for sharing. The TUI, CLI and MCP work independently of Rex. |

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

1. In a local Rex terminal, allow at least 80 × 24 cells for Radverk. Run `radverk`, `./radverk` from the extracted archive or `./target/debug/radverk` from the Linux checkout and press **d** for synthetic data. This demo needs no database grant. For an approved test profile, use `radverk --profile billing` with your own profile name. Source builders can use a [signed build](rex-reference.md#use-a-signed-build-with-keychain).
2. Press **Ctrl+E**. With no sessions connected, Radverk opens the Rex picker. Otherwise press **4**. Even one discovered process stays in the picker until you choose it. Match the window, pane ID suffix and PID. Click a Rex row to review that agent, or click **New Codex** or **Refresh**. Select Codex or Claude Code with the arrow keys and **Enter**, or press **n** to review [starting a dedicated Codex pane](#start-a-dedicated-codex-pane). Choose **y Start Codex** to proceed or **Esc** to return without launching it.
3. **Agent access** opens with drafts preselected. Nothing is shared yet. Check the pane, PID, environment, profile and database. Widen the terminal if any of them are cut off. Confirmation stays disabled until the details fit. To share only the selection, press **N** to clear the choices, then **L** for **Read selection**. For broader access, **A** selects **Allow all**, including repeated edits when **E** is checked. Review the checked rows and press **Enter** or click **Connect**. **Esc** cancels a new connection.
4. Select a few lines of SQL. Switch to the approved pane and ask “Use the Radverk Rex block to explain only my selection.” For a dedicated Linux Codex pane, try “Use `radverk_rex` to call `guide`, then `selection`. Explain just that SQL without running it.” Change the selection and ask again. The agent can request fresh content without another snapshot. Clearing the selection returns empty text.
5. Click the access indicator in the footer or choose **Ctrl+P → Manage agent access**. Both open the same review. To choose another agent, use **Ctrl+E → 1 Sessions**, select the session number and press **Enter**. Press **r** in Sessions to revoke all access or **d** to disconnect. With the mouse, select the session row first and click **Revoke** or **Disconnect**. Use **s** for a [one-time snapshot](agent-tui.md#share-selected-context).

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

See [Privacy and limits](rex-reference.md#privacy-and-limits) before granting access to a local process.

## Approve database access in Rex

Use a dedicated restricted SQL login and check the [saved agent permissions](agent-permissions.md). Grant SELECT only on the required objects in one database and SHOWPLAN only when needed. Check what views and synonyms expose. Radverk checks the execution context but cannot trace every underlying object. SQL Server permissions enforce the data boundary. The offline demo supports simulated workspace content. Real database calls require a saved target.

| Agent access | Effect after **Enter** |
| --- | --- |
| **A** Allow all | Selects all available reads, drafts and [direct editing](agent-tui.md#edit-sql-for-a-rex-session). Restores SQL masking. Editing never saves or executes SQL. |
| **T** Drafts | Receive SQL drafts only. |
| **O** Read only | Select available schema, read-only queries, estimates, result rows, messages and plan summaries. Excludes drafts, editor access, connection details and history. |
| **M** Schema + drafts | Selects schema access when available and allows drafts. No workspace reads or custom queries. |
| **N** None | Clears permissions for this target and removes the session's shared snapshot. Other target grants remain active. |
| **1–9**, **D** | Toggle individual permissions by key, click or arrow keys and **Space**. **D** controls drafts. |
| **L** | Read the current selection on this target. **4** includes **L** and also shares the entire editor. Clearing **L** clears **4** and **E**. |
| **R** | Toggle masking for editor SQL, selections and history. Results, names, errors and plan details can contain unmasked values. |
| **E** | Toggle direct editing for this session and target. Enabling it selects **4** for SQL access. Clearing **4** also clears **E**. |

Use **V** to expand **Review permissions** or return to the summary. Each preset restores masking and opens the detailed list. **A** then **Enter** selects and confirms all available rights. Review the checked rows before pressing **Enter**. **Esc** discards changes. Unavailable options show a dash. Saved `metadata` makes schema, editor SQL, history, connection details and session editing available in this dialog. The **Schema + drafts** preset leaves editing off. Saved `read` also permits results, messages, plan summaries, custom SELECTs and estimated plans. Custom reads are blocked on PROD and for `sa`. Masking can miss sensitive identifiers. Use a snapshot when you need to preview the exact content.

## Stop a Rex request

- To cancel one operation, open **Ctrl+E → 2 Activity**, select the operation and press **c**. A completed worker can still have a reply waiting for delivery. Cancellation leaves session permissions in place.
- In **1 Sessions**, press **r** to revoke access for the selected session on all targets or **d** to disconnect it. Applying new permissions also cancels that session's outstanding call. **Esc** in the access dialog keeps the previous settings.
- Radverk discards pending edits and stops sending queued content, including snapshots, selection, history, results and database replies. It cannot recall bytes already sent or undo an edit already applied. Other sessions keep their own permissions.

Radverk checks the saved policy for each protected operation and again before sending its output. Changes to the profile or permissions file during a pending session edit can cancel it, even if a later change restores the same settings. While Rex has access to a saved profile, Radverk also checks for reductions in the background about every two seconds. The footer can briefly lag behind an external change. Restoring a saved permission does not restore session rights that were removed. Review **Agent access** again to enable them.
