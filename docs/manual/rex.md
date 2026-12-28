# Rex Blocks

[Set up the plugin](#set-up-the-plugin), [connect a local agent](#connect-an-agent) and try sharing a masked selection. Check [privacy and limits](rex-reference.md#privacy-and-limits) before granting access.

[Share, edit or revoke](agent-tui.md) · [Block reference](rex-reference.md) · [Rex testing and limitations](https://github.com/jnordlund/radverk/issues/187)

## Try the two-pane prototype in Rex

Use a local Codex CLI or Claude Code installation on PATH. The [Rex plugin](https://www.superlogical.com/rex/changelog?platform=server) shares content through a companion block. Agents can read a selection without database access. Database calls need both [profile permissions](agent-permissions.md) and session approval.

The dedicated Linux Codex pane calls the block through a built-in MCP server. Other Rex connections call the block directly. Neither path reads terminal output.

### Check compatibility

Check the CLI with `rex version` and the connected server with `rex whoami`. They can differ. Keep session details private.

| Environment | What to use |
| --- | --- |
| Local macOS or Linux | Rex Server **1.1.0-preview.4** (API 69). The block API is experimental. Preview 3 (API 65) lacks the Preview 4 block key settings. |
| Linux | Rex Server and Radverk need the same user, PID namespace and `/tmp`, plus access to `/proc` and inotify. |
| Remote or outside Rex | Use [MCP pairing](agent-tui.md#pair-through-mcp). |

Focus the Radverk terminal for **Ctrl+E**, **Ctrl+P**, **F5** and **F6**. If a viewer intercepts a key, [check the keymap](agent-troubleshooting.md#rex-intercepts-a-key).

### Set up the plugin

On the machine running Radverk and Rex Server, check `radverk --version` and save the bundled plugin for review. This leaves Rex settings unchanged. For a source build, run `cargo build --locked` and use `./target/debug/radverk` throughout.

```sh
plugin="$(mktemp)" &&
  radverk skill rex-plugin > "$plugin"
```

The plugin launches `radverk rex-bridge` from Rex Server’s PATH. If that path might select the wrong executable, pin a trusted absolute path. From a source checkout, run

```sh
plugin="$(mktemp)" &&
  ./target/debug/radverk skill rex-plugin --pin-executable > "$plugin"
```

For an archive, use `./radverk skill rex-plugin --pin-executable` in its permanent directory. Regenerate the plugin whenever the executable moves.

1. Run `rex config check` to locate `init.lua`. The example uses the default directory.
2. Use the generated file or the matching plugin from your installation. For a standard PATH setup, set `plugin=./radverk.lua` in the archive, `plugin=/usr/share/radverk/rex/radverk.lua` on Arch or `plugin="$(brew --prefix jnordlund/radverk/radverk)/share/radverk/rex/radverk.lua"` for Homebrew.
3. Review the Lua code. Copy it beside `init.lua`. If the files differ, [review the update](#update-or-remove-the-plugin) before continuing.

```sh
mkdir -p ~/.config/rex &&
  cp -n "$plugin" ~/.config/rex/radverk.lua &&
  cmp "$plugin" ~/.config/rex/radverk.lua
```

Add this line once to `init.lua`. The plugin runs with your account’s permissions.

```lua
rex.plugin{name="dev.radverk", module="radverk"}
```

Run `rex config check`. Verify that `dev.radverk` is enabled at the expected path and resolve any warnings. **Reloading disconnects existing links.** Run `rex config reload`, then look for `dev.radverk.share` in `rex block types`.

### Update or remove the plugin

- **Update** — Back up local edits, move your copy aside and repeat the steps above. Keep one declaration. Restart Radverk, reconnect and verify the block ID and permissions. [Update skills separately](agent-skill.md#update-or-remove-the-skill).
- **Remove** — Press **d** in **Agents → Sessions**, delete only the Radverk declaration, check and reload Rex. You can move the plugin file aside. Profiles and skills are separate.
- **Missing method** — [Check the plugin path](agent-troubleshooting.md#pairing-or-sharing-fails). Never retry an edit if its outcome is uncertain.

### Connect an agent

1. Open a local Rex terminal of at least 80 × 24. Run `radverk` and press **d** for the demo. For an approved test profile, use `radverk --profile billing`. Source builds may need [signing for Keychain](rex-reference.md#use-a-signed-build-with-keychain).
2. Press **Ctrl+E**, then **4** if the picker is closed. Match the window, pane ID suffix and PID. Click an agent or select it with the arrows and **Enter**. Press **n** for [New Codex](#start-a-dedicated-codex-pane).
3. **Agent access** starts with drafts selected and nothing shared. Check the recipient, environment, profile and database. Widen the terminal if confirmation is disabled. Press **N**, then **L** for selection only. Review the checked rows. Press **Enter** or click **Connect**. **Esc** cancels.
4. Select some SQL and ask the agent “Use the Radverk block to explain only my selection.” In a dedicated Linux pane, ask Codex to call `guide` and `selection` through `radverk_rex`. Change the selection and ask again. Clearing it returns empty text.
5. Click the footer indicator or choose **Ctrl+P → Manage agent access**. Use **Ctrl+E → 1 Sessions** to select another recipient, **s** for a [snapshot](agent-tui.md#share-selected-context), **r** to revoke or **d** to disconnect.

**Read the footer.** **#1 Codex · EDIT SQL** can edit this tab. The editor appears first. **+1 here** and **+1 other** count additional approvals on this or another target. **Other target** opens Sessions. Switch targets to review access.

**Use an existing pane.** Start `codex --no-daemon` or `claude` in the same local Rex session, sign in if prompted and press **4** to refresh. Radverk checks the foreground executable against PATH. Shared daemon calls cannot identify the pane. Use **n** for a dedicated process or sandboxed Linux Codex.

**Reconnect after restarting the agent.** A new chat in the same process keeps its connection. A new process needs fresh approval. Session permissions never change the saved profile.

### Start a dedicated Codex pane

Choose **Ctrl+E → 4 Rex → n New Codex**. Review the connection and press **y** to start a new pane with a temporary [Codex permissions profile](https://learn.chatgpt.com/docs/permissions). The ordinary `radverk` MCP server is disabled for this launch. Codex still needs its usual model connection.

**Linux.** Codex uses `radverk_rex` over standard input and output. Only this MCP server needs the Rex socket. Its tools target one block and cannot control terminals or run arbitrary Rex commands. The shell stays read-only and offline.

**macOS.** Use a dedicated local Rex server. The read-only shell has a loopback proxy with no allowed domains and one allowed Unix socket. That socket permits control of other panes. **Continue only if you trust Codex with the entire server.**

**Review access separately.** Even with a read-only shell, **E** permits repeated unsaved changes. Codex may also request tool approval. After revoking with **Ctrl+E → 1 Sessions → r**, a selection request should return `not_shared`.

Initialize Codex first. Only you should have write access to `CODEX_HOME` (normally `~/.codex`). Radverk creates a private `radverk-rex-*.config.toml` there and leaves `config.toml` unchanged.

**Close Codex before quitting Radverk.** Disconnecting leaves the pane running. Linux tools lose block access, but macOS retains socket access. Radverk normally removes its temporary profile on process termination or exit. After a crash, close the pane before deleting only its unused profile. [Troubleshoot startup](agent-troubleshooting.md#codex-cannot-reach-the-rex-server).

## Approve database access in Rex

Review [profile permissions](agent-permissions.md#enable-reads-deliberately) first. Use a dedicated SQL login limited to the required objects in one database. Check views and synonyms. Grant SHOWPLAN only when needed. SQL Server enforces these limits.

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

Press **V** for details. Presets restore masking and expand the list. Review every checked row before **Enter**. **Esc** discards changes. A dash means unavailable.

Saved `metadata` enables schema, SQL, history, connection details and session editing. `read` adds results, messages, plan summaries, custom SELECTs and estimates. Custom reads are blocked on PROD and for `sa`. Masking can miss identifiers. Use a snapshot to inspect the exact text.

## Stop a Rex request

| Scope | Action |
| --- | --- |
| One operation | **Ctrl+E → 2 Activity → c** cancels the selected request, including an undelivered reply. Permissions stay active. |
| All targets for one session | **Ctrl+E → 1 Sessions → r** revokes access. **d** disconnects. Other sessions keep their permissions. |

Changing permissions cancels outstanding calls and pending edits. Revocation cannot recall delivered data or undo applied edits.

Radverk checks saved permissions before protected operations and delivery. A profile or permission change can cancel an edit even if quickly reversed. Background checks run about every two seconds, so the footer can lag. Reapprove removed rights in **Agent access**.
