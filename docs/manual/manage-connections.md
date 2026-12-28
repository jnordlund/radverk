# Manage connections

[Create your first connection](connections.md) or [open a saved profile](#open-a-saved-profile). Save your SQL before editing credentials or changing targets.

## Open a saved profile

With saved profiles, `radverk` shows **Open a saved profile**. To open one directly, run `radverk lab` with your profile name.

Run `radverk` again. After a normal exit, the picker highlights the last workspace profile if it still exists. It lists saved profiles alphabetically across groups without connecting or asking for credentials. Press `/` to search by name, group, host, environment or database. `Ctrl+U` clears the search and `Esc` returns to the full list. Select a row and press `F3` or click **Favorite** to add or remove a star. The picker and **Connections** share the same favorites. A star applies to the saved profile across databases and leaves the list order unchanged.

1. Click a row or use `↑` and `↓`. For longer lists, use the mouse wheel, `Page Up`, `Page Down`, `Home` or `End`. Check the environment, server, database and authentication method before opening a profile.
2. Press `F2` or click **Saved tabs** to preview file names, profiles and databases. The dot marks the saved active tab. Check **PRODUCTION** and any target marked `!`, including tabs outside the first page. **SKIP** means the saved target is unavailable. Use the arrow keys or mouse wheel to scroll. The preview reads only workspace metadata. It never opens SQL files, prompts for credentials or runs SQL. Press `F2` or `Esc` to return to the same search.
3. Click **Open** or press `Enter`. Sign in as you would with `radverk lab` or `radverk --profile lab`. Radverk restores that profile’s saved workspace when available. Restored SQL files open without running.
4. Check **LIVE SQL** and the active tab’s target. Objects load automatically for the opened profile. If the restored object tree pointed to another profile, Radverk loads the opened profile’s default database. Restored tabs retain their own targets.

Right-click a row or press `F4` (**Menu**) to act on the selected profile, even during a search. Outside search, `M` also opens the menu. Use the arrows and `Enter`, click an action or use its shortcut.

- `n` opens the workspace with a new blank query on the selected profile’s default database. Existing tabs keep their targets.
- `d` **inside the menu** opens the workspace and browses databases on the selected profile. In the main list, `d` still starts the demo.
- `t` tests the saved connection and can prompt for credentials. `e` opens the profile for editing. Use `Ctrl+S` to review changes, then `y` to save and return to the list. Testing alone never saves changes or opens the workspace.

When **Objects** and a query tab need the same saved login at the same time, they share one [password lookup](editor.md#waiting-for-a-saved-password). Each request has its own 60-second limit and database target. Pressing `F6` in the query tab leaves the schema request running. Session passwords bypass Keychain and Secret Service.

Two sessions using the same profile can save identical workspaces even when they exit together. A session waits briefly for an overlapping save to finish before checking for changes. If both save different changes, Radverk keeps the first save and reports a conflict in the second session.

Use `radverk lab -d Sample --file report.sql` to open a file on a specific database. Without `-d`, the file uses the profile’s default database. While the file loads, Radverk selects an empty query on that database. If the file cannot be opened, the error appears in the footer and `F5` reports **No SQL to run**. You can open another file with `Ctrl+O` or switch back to a restored tab.

Choose **Add** (`a`) or **Import** (`i`) to set up another profile. Press `Esc` in the form to go back. From the list, `d` or `Esc` opens the offline demo and `q` quits.

In the demo, save or close edited tabs, finish running tasks and disconnect agents. Click **Connect** or press `Esc` then `c` to reopen the picker. Demo tabs, results and query history stay out of the live workspace. **Profiles** (`1` then `p`) manages settings and tests connections while the editor stays simulated.

### Start a query on another profile

Press `Esc` to leave the editor, then `1` for **Connections**. Click once or use `↑` and `↓` to choose a profile. The `›` marks the target for new tabs. The `●` stays beside the active SQL tab’s profile. Browsing does not sign in or change the tab that `F5` will run.

- Press `i` or click **Info** to compare the selected profile, the active tab and the source of the displayed results. Check the server and port or named instance, database and authentication method here if the list is clipped.
- Press `Enter`, click **Connect** or double-click the profile to load **Objects**. Press `r` to retry. The status at the bottom of **Connections** describes the selected profile’s object lookup.

Right-click a profile or press `M` to open its menu. Use `n` for a new query, `d` to browse databases, `t` to test the connection, `e` to edit the saved profile or `F3` to toggle its star. Testing can ask for credentials. Editing and cancelling leaves the saved profile unchanged.

| Status | Meaning |
| --- | --- |
| ○ Disconnected | No current lookup result for this target. |
| ◌ Connecting… | Radverk is signing in or loading objects. Check **Objects** for a Keychain prompt. |
| ✓ Connected | The last lookup succeeded, even if your account cannot see any objects. |
| ! Error | The last lookup failed. Check **Objects** or **Info** for details. |

Press `n` or click **New** in **Connections** to open a blank query on the selected target. You can also right-click the profile or press `M` and choose **New query tab**. Opening this tab does not run SQL or save the previous tab. Each tab has its own SQL session and may need to sign in when you run a query.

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

Press `F1` for help with the current field. In **Advanced** (`F4`), use `F6` for certificates and `F7` for group and color. Collapsing a group keeps its values. `F9` restores certificate verification and clears the pin. `F10` clears group and color only.

Press `F5` in **Advanced** to switch between groups and **Limits**. Enter whole seconds from 1 to 65535. The default connection timeout is 20 seconds and the editor query timeout is 60 seconds. Clear a value with `Ctrl+U` to use its default. In **Limits**, `F9` resets both timeouts and turns off **Read-only editor**.

**Read-only editor** checks the final SQL batch, including expanded SQLCMD input, before running it or generating a plan. It requires the [SQL helper](getting-started.md) and accepts only a single batch of SELECT statements. Use a restricted SQL Server login for real access control. This setting applies to editor execution. Other database tools and [agent permissions](agent-permissions.md) have separate controls.

In **Profiles** (`p`), edit a profile with `e`. Press `F8` to duplicate its settings with a new identity and no password or agent permissions. Press `Ctrl+S` to review changes before saving. Use `F2` to see all settings, including the default limits. The agent level is a snapshot from when you opened Profiles. Check the environment, server, database, TLS and password storage. Changing the login, target, storage or editor limits creates a new workspace and requires a fresh SQL password for password logins. Existing tabs retain their text and results and disconnect. Agent grants do not follow the new identity. If another session changes the profile during review, Radverk shows **Profile not saved** and disables retry. Close and reopen **Profiles** to load the latest version, then reapply your changes and review the target and agent access before pressing `y`.

## If a profile fails to save

**Profile not saved** shows the cause and what happened to your settings. Press `Esc` to return to the draft with the password masked. After correcting the problem, press `Enter` (**Retry**) when offered to repeat the approved save.

On Linux, if Secret Service cannot save a new password, press `S` (**Session only**) to review saving the settings with the password held in memory until exit. Press `y` to confirm or `Esc` to go back. Replacing a profile that already uses Secret Service requires access to the previous entry.

If the profile was saved but the previous password could not be removed, check the old entry in the credential store. If the outcome is uncertain, check the saved profile and credential store before changing it again. Radverk disables retry in both cases.

## Check the active database

Before running SQL, read the environment and database in **Query**. Each tab keeps its own target. Select a different database in **Objects** and open a new tab to use it. On PROD, review every custom query before confirming. The fixed table preview runs immediately.

## Manage profiles, passwords and query history

You can pipe `radverk profile list` to a command such as `grep -q`. When the reader exits early, a successful profile command still exits with code 0. Other output errors and failed operations return a nonzero code.

Press `Esc`, then `1` and `p` to manage profiles in **Connections**, or run `radverk profile list` in your terminal. Use `LOCAL`, `DEV`, `STAGE` or `PROD` to label each environment.

Radverk stores profiles in `config.toml`. Passwords stay in macOS Keychain, Linux Secret Service or session memory. History stays in memory by default. Starting with `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive values.

On a normal quit, terminal hangup (SIGHUP) or SIGTERM, Radverk tries to save the workspace and completed entries in enabled local history before restoring the terminal. The workspace stores file references, not unsaved SQL. A forced kill (SIGKILL) cannot save state. Check the server before retrying interrupted writes.

Sessions using local history for the same profile merge completed entries on exit, newest first, up to 100 entries and 8 MiB of SQL. Clearing history removes the entries loaded by that session. Another session can still save its own new queries. Workspace and recent-file conflicts are handled separately.

### Choose a settings directory

Radverk uses the first applicable directory for profiles, workspaces, the SQL library and agent settings.

1. On any platform, `RADVERK_CONFIG_DIR` selects the exact directory. It must be an absolute path.
2. On Linux, an absolute `XDG_CONFIG_HOME` selects `$XDG_CONFIG_HOME/radverk`. Empty and relative values are ignored.
3. Otherwise Radverk uses `~/.config/radverk`.

If your profiles disappear after an upgrade, check the old location with `RADVERK_CONFIG_DIR="$HOME/.config/radverk" radverk profile list`. To keep using it, export that variable in your shell and set it for any MCP clients that launch Radverk.

To switch to the Linux XDG location, close Radverk and its MCP servers, back up the old directory and move the entire `~/.config/radverk` directory to `$XDG_CONFIG_HOME/radverk`. Check that the destination does not already exist. Unset `RADVERK_CONFIG_DIR` and run `radverk profile list` to verify the move. Radverk never moves or merges settings automatically.

## Organize connections

In **Connections** (`1`), press `p` to open **Profiles**. Select a profile and press `e`. Open **Advanced** with `F4` if needed. Set **Group** to a name such as `Team` or a path such as `Team/Orders`. Change the path to move the profile, or clear it with `Ctrl+U` to return it to the top level. Leave the password blank when only moving a profile. Press `Ctrl+S` to review and `y` to save.

- In the connection tree, use `↑` and `↓` to browse, `PgUp` and `PgDn` to page through the list, or `Home` and `End` to jump to the first or last visible entry. Click a group or press `Enter` to toggle it. `←` collapses a group or moves to its parent. `→` expands it or selects its first child. A group never connects to SQL Server. The workspace remembers collapsed groups.
- Select a group and press `g` or click **Edit group** to rename or move the entire branch and set its color. Use a free destination path. Review with `Ctrl+S` and confirm with `y`. Existing tabs keep their databases and sessions.
- Enter a six-digit color such as `18BFAA`, or clear it to inherit. A profile's own diamond color takes precedence over the nearest group color. The environment label keeps its warning color.
