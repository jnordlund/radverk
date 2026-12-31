# Manage connections

[Create your first connection](connections.md) or [open a saved profile](#open-a-saved-profile). Save your SQL before editing credentials or changing targets.

## Open a saved profile

Run `radverk` for the alphabetical picker or `radverk lab` to open a profile directly. After a normal exit, the picker highlights your last workspace profile when available. Browsing never connects.

1. Press `/` to search name, group, host, environment or database. `Ctrl+U` clears the search and `Esc` restores the list. Click or navigate with arrows, wheel, page keys, `Home` or `End`.
2. Check environment, server, database and authentication. `F2` (**Saved tabs**) previews workspace metadata only. Scroll through all **PRODUCTION** and `!` targets. A dot marks the active tab and **SKIP** an unavailable target. `F2` or `Esc` returns.
3. Press `Enter` or click **Open**. Restored files never run automatically. Check **LIVE SQL** and the active tab’s target. Objects loads the opened profile, but each restored tab retains its own target.

`F3` toggles a profile-wide favorite without reordering. Right-click or press `F4` for the menu, even during search. `M` also works outside search.

- `n` opens the workspace with a new blank query on the selected profile’s default database. Existing tabs keep their targets.
- `r` opens [local recovery](files.md#recover-a-workspace) without signing in. Outside search, you can also press `r` directly in the list or click **Recover**.
- `d` **inside the menu** opens the workspace and browses databases on the selected profile. In the main list, `d` still starts the demo.
- `t` tests the saved connection and can prompt for credentials. `e` opens the profile for editing. Use `Ctrl+S` to review changes, then `y` to save and return to the list. Testing alone never saves changes or opens the workspace.

When **Objects** and a query tab need the same saved login at the same time, they share one [password lookup](editor.md#waiting-for-a-saved-password). Each request has its own 60-second limit and database target. Pressing `F6` in the query tab leaves the schema request running. Session passwords bypass Keychain and Secret Service.

Two sessions using the same profile can save identical workspaces even when they exit together. A session waits briefly for an overlapping save to finish before checking for changes. If both save different changes, Radverk keeps the first save and reports a conflict in the second session.

Use `radverk lab -d Sample --file report.sql` to open a file on a specific database. Without `-d`, the file uses the profile’s default database. While the file loads, Radverk selects an empty query on that database. If the file cannot be opened, the error appears in the footer and `F5` reports **No SQL to run**. You can open another file with `Ctrl+O` or switch back to a restored tab.

Choose **Add** (`a`) or **Import** (`i`) to set up another profile. Press `Esc` in the form to go back. From the list, `d` or `Esc` opens the offline demo and `q` quits.

In the demo, save or close edited tabs, finish running tasks and disconnect agents. Click **Connect** or press `Esc` then `c` to reopen the picker. Demo tabs, results and query history stay out of the live workspace. **Profiles** (`1` then `p`) manages settings and tests connections while the editor stays simulated.

### Start a query on another profile

Press `Esc`, then `1`. Select a profile with one click or `↑ ↓`. **›** marks the target for new tabs. **●** marks the active SQL tab. Selecting a profile leaves the `F5` target unchanged.

- `i` (**Info**) compares the selected profile, active tab and current result source.
- `Enter`, **Connect** or a double-click loads **Objects**. Press `r` to retry.
- Right-click or press `M` for actions. `d` browses databases, `t` tests (credentials may be required), `e` edits and `F3` toggles a star.

| Status | Meaning |
| --- | --- |
| ○ Disconnected | No current lookup result for this target. |
| ◌ Connecting… | Radverk is signing in or loading objects. Check **Objects** for a Keychain prompt. |
| ✓ Connected | The last lookup succeeded, even if your account cannot see any objects. |
| ! Error | The last lookup failed. Check **Objects** or **Info** for details. |

Press `n` or click **New** in **Connections** for a blank tab on the selected profile. Each tab has its own SQL session. Nothing runs or saves. In **Queries**, `n` uses the highlighted tab’s connection.

## Create a profile from the command line

**Have a connection string?** Run this command and paste your ADO.NET connection string at the hidden prompt.

```sh
radverk profile import lab DEV
```

**Have a server name and login instead?** Replace the server, database and username below. On macOS, Radverk prompts for the password when saving. On Linux, it prompts when you test or open the profile. To save the password in your Linux desktop keyring, append `--secret-service` to `profile add` or `profile import`.

```sh
radverk profile add lab DEV --host sql.example.test --port 1433 --database Sample --user reader
```

Both methods create a profile called `lab`. Test the connection and open it with

```sh
radverk profile test lab
radverk lab
```

To change a profile, supply the full connection settings again. For example, to use a different database and put the profile in a group, run

```sh
radverk profile edit lab DEV --host sql.example.test --database Reporting --user reader --group "Analytics Team"
```

Keep the profile name and environment (`LOCAL`, `DEV`, `STAGE` or `PROD`) first. Named options can follow in any order. The default TCP port is 1433. Include any certificate and authentication options you still need. Run `radverk profile edit --help` to see them. On Linux, `radverk profile edit lab --session-only` and `radverk profile edit lab --secret-service` change password storage without repeating connection fields.

The old positional form `NAME ENV HOST[,PORT] DATABASE USER [GROUP]` is deprecated. It still works for one transition release and prints a warning on standard error. Use either positional or named connection fields in a command.

In **Connections**, select your profile and press `Enter` to browse its tables. To switch databases, press `d` and choose one for **new tabs**. Existing tabs keep their original database.

If a saved Microsoft Entra ID or Kerberos profile fails, press `1`, then `p`, select it and press `d` for [one test with diagnostics](troubleshooting.md#diagnose-one-operation). The CLI equivalent is `radverk profile test lab --diagnostics`. Use `t` for a normal test.

## Advanced settings and review

Press `F1` for field help. Open **Advanced** with `F4`.

| Section | Controls |
| --- | --- |
| Certificates (`F6`) | `F9` restores certificate verification and clears the pin. |
| Group and color (`F7`) | `F10` clears both. Collapsing keeps values. |
| Limits (`F5`) | Set connection and editor timeouts in seconds (1–65535). `Ctrl+U` restores the default (20 and 60 respectively). `F9` resets both and disables **Read-only editor**. |

**Read-only editor** requires the [SQL helper](getting-started.md). It checks the final batch including SQLCMD expansion before execution or plan generation and accepts only one SELECT-only batch. Use a restricted SQL login for access control. Other tools and [agents](agent-permissions.md) have separate controls.

In **Profiles** (`p`), `e` edits and `F8` duplicates without passwords or grants. Press `Ctrl+S` to review and `F2` for full settings. Check target, TLS and storage. Agent access reflects when Profiles opened.

Changing login, target, storage or limits creates a new workspace without inherited agent grants. Re-enter SQL passwords. Existing tabs disconnect but keep text and results. If another session changes the profile, reopen Profiles, reapply changes and review again before `y`.

## If a profile fails to save

**Profile not saved** shows the cause and what happened to your settings. Press `Esc` to return to the draft with the password masked. After correcting the problem, press `Enter` (**Retry**) when offered to repeat the approved save.

On Linux, if Secret Service cannot save a new password, press `S` (**Session only**) to review saving the settings with the password held in memory until exit. Press `y` to confirm or `Esc` to go back. Replacing a profile that already uses Secret Service requires access to the previous entry.

If the profile was saved but the previous password could not be removed, check the old entry in the credential store. If the outcome is uncertain, check the saved profile and credential store before changing it again. Radverk disables retry in both cases.

## Check the active database

Before running SQL, read the environment and database in **Query**. Each tab keeps its own target. Select a different database in **Objects** and open a new tab to use it. On PROD, review every custom query before confirming. The fixed table preview runs immediately.

## Manage profiles, passwords and query history

Press `Esc`, `1`, `p` or run `radverk profile list`. Environment labels are `LOCAL`, `DEV`, `STAGE` and `PROD`. Profiles live in `config.toml`. [Passwords](passwords.md) stay in the OS keyring or session memory.

**History is in memory by default.** `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including sensitive values. On exit, completed entries merge newest first (100 entries, 8 MiB). Clearing removes entries loaded by this session. Others can still save new queries.

On quit, SIGHUP or SIGTERM, Radverk attempts to save enabled history and workspace file references. Unsaved SQL is excluded. SIGKILL prevents saving. Check interrupted writes on the server before retrying.

### Choose a settings directory

Radverk uses the first applicable directory for profiles, workspaces, the SQL library and agent settings.

1. On any platform, `RADVERK_CONFIG_DIR` selects the exact directory. It must be an absolute path.
2. On Linux, an absolute `XDG_CONFIG_HOME` selects `$XDG_CONFIG_HOME/radverk`. Empty and relative values are ignored.
3. Otherwise Radverk uses `~/.config/radverk`.

Missing profiles? Check `RADVERK_CONFIG_DIR="$HOME/.config/radverk" radverk profile list`. To keep this directory, set the variable for your shell and MCP clients.

To switch to XDG, close Radverk and MCP servers. Back up `~/.config/radverk` and move it intact to `$XDG_CONFIG_HOME/radverk` only if the destination does not exist. Unset `RADVERK_CONFIG_DIR` and verify with `radverk profile list`.

## Organize connections

- **Move a profile** — In Connections press `p`, `e`, `F4`. Set **Group** to a path like `Team/Orders` or clear it with `Ctrl+U` for the top level. Leave the password blank for moves. Review with `Ctrl+S` and save with `y`.
- **Browse** — Use `↑ ↓`, `PgUp`, `PgDn`, `Home` or `End`. Click or press `Enter` to toggle groups. `← →` collapses, expands or moves between parent and child. Groups remember their state and never connect.
- **Move a branch** — Press `g` on a group. Choose an unused path and optional six-digit color such as `18BFAA`. Confirm with `Ctrl+S` then `y`. Tabs keep their sessions. Profile colors override inherited group colors. Environment warnings keep their color.
