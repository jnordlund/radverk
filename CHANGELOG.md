# Radverk 0.9.6

This release focuses on protecting your SQL, preserving data integrity
and making everyday database work more reliable.

## Workspace recovery and SQL files

- **Offline recovery** · Press `r` on a saved profile or run
  `radverk --recover --profile lab` to recover local drafts without
  signing in.
- **Automatic copies** · Settings sync across windows. Keep working
  while Radverk copies large scripts in the background.
- **Safer closing** · Radverk verifies drafts marked **Kept** before
  closing tabs. If another window deleted a draft, the tab stays open.
  Discarding changes removes the automatic copy before the tab closes.
- **Save all** · Failed saves and filename conflicts remain visible.
  Press `Ctrl+S` in each affected tab to retry.
- **External changes** · Reopening a SQL file loads changes from disk
  unless you have unsaved edits.

## Results and export

- **Reliable filtering** · Sorting and changing visible columns
  preserve pending filters. Export and **Compare Data** wait for
  filtering to finish.
- **Export retries** · Correct the destination path and retry without
  losing your selection or format settings.
- **JSON results** · Every column receives a unique key when you
  export results or copy a row with `J`, even with duplicate aliases
  and unnamed columns. Thanks to @forsakenhug for independently
  reproducing [#246](https://github.com/jnordlund/radverk/issues/246)
  on Windows and sharing a regression check.
- **Unicode** · `FOR JSON` and untyped `FOR XML` preserve Unicode
  characters split across rows.
- **Copy INSERT** · Binary values use hexadecimal literals while
  similar-looking text remains quoted.
- **Compare Data** · Jump directly to the source row, even from
  Messages.
- **Columns** · Rejected changes preserve undo history.

## Editor and connections

- **Database search** · Search while the database list loads.
  Radverk highlights the first match when the list is ready. If
  nothing matches, the search stays open so you can edit the name.
- **IntelliSense** · Column suggestions follow `USE` across `GO`
  batches when the profile has the database schema cached.
- **Authentication** · Switching between SQL and Entra preserves
  separate account names and clears the password.
- **Connection diagnostics** · Press `F2` to revisit connection test
  details after moving between fields.

## Linux

- The installer uses `flock` from util-linux to prevent concurrent
  installations and rolls back failed updates.
- Installing an older preview requires `--allow-downgrade`.
- The installation command stops if the download fails.
- Copying falls back to X11 when the Wayland socket is missing or
  refuses connections.

[Installation guide](https://radverk.dev/docs/getting-started/)

[Keyboard shortcuts](https://radverk.dev/docs/shortcuts/)

# Radverk 0.9.5

- **Workspace recovery** · Choose whether to keep local plain-text SQL copies every 30 seconds for each profile. Automatic copies are off by default. After a terminal hangup, review affected tabs and any available drafts. Your latest edits may be missing.
- **Changed shortcuts** · In live Objects, use **[CSV]** instead of `c` to create a table. In Databases, use **[Create]** and **[Restore]** instead of `c` and `o`. All three commands are in `M` and `Ctrl+P`. Demo `c` still opens connection setup and Objects `o` still reads definitions.
- **Query editor** · Type a dot after a CTE or derived table alias to see its projected columns. Press `Ctrl+Space` for local variables and temporary tables. Suggestions respect nested query scopes.
- **SQL highlighting** · With live syntax checks enabled, the local SQL helper refines colors for functions, types, aliases and other identifiers after you pause. Neither highlighting nor suggestions run your SQL.
- **Results** · Jump across wide grids faster and preview large text in Row detail while the rest is indexed. The grid reuses memory while drawing cells and keeps seven-digit row numbers distinct.
- **CSV import** · Files larger than 8 MiB now report the size limit even when the read stops inside a UTF-8 character.

**Run a stored procedure again** · Press `E` in Objects to reopen the last submitted inputs for this target and procedure during this session. Edit one field and review again with `F5`. Changes to the procedure body preserve compatible inputs. Changes after review require a fresh review.

Use `F4` to select fields and `F2` to save them in plain text. `F3` lists sets for recall, replacement or deletion. Omitted fields reopen unset. Older 0.9.4 files require unchanged metadata because they lack parameter names.

- Added `datetime`, `datetime2`, `time`, `money`, `float` and `real`. Use `YYYY-MM-DD HH:MM:SS` or `HH:MM:SS` with optional fractions up to the declared scale. For `datetime`, use dates from 1753 and milliseconds ending in 0, 3 or 7. Use a decimal point and up to four fractional digits for money. Floating-point inputs accept zero or finite normal numbers, including scientific notation.
- Also supported are `tinyint`, `smallint`, `int`, `bigint`, `bit` (0/1), `uniqueidentifier` (UUID), `decimal`, `numeric`, `date` (YYYY-MM-DD), `nvarchar`, `nchar`, `varchar` and `char`. Text is a single line of up to 4,096 bytes, ASCII only for `varchar` and `char`.
- `DEFAULT` passes through to SQL Server even for unsupported inputs. Check the definition when the default is unknown. OUTPUT requires a value or NULL. Press `F8` for an editable EXEC script when the form cannot bind a value.

# Radverk 0.9.4

Select a stored procedure in **Objects** and press `E` to enter typed parameters, review the call and run it. You can save selected values for reuse.

- **Dependencies** distinguishes confirmed links from possible procedure calls made without a schema.
- **Results** stays responsive while filtering large grids. When you sort a result that is still loading, Radverk merges new rows into the sorted view as they arrive.
- **Settings and files** make it easier to locate configuration errors and tell long SQL filenames apart. The demo keeps the results grid in view.

CLI integration tests now keep synthetic events out of your agent audit log.

# Radverk 0.9.3

Explore stored procedures directly from **Objects**. Read the original SQL, follow dependencies, find references across your database and investigate performance without leaving your current query or losing unsaved changes.

## What’s new

- **Read stored procedures.** Press `o` to open a read-only definition with syntax highlighting, line numbers, search and copy. Inspect parameters and modification dates, or use **Script as** to open an editable copy in a new tab.
- **Follow dependencies.** Press `L` to see which objects a procedure uses and which objects reference it. Follow links in either direction and return to your previous selection with `Esc`.
- **Search SQL definitions.** Press `F` to search across procedures, views, functions and triggers. Filter by schema or object type and jump directly to a matching line.
- **Investigate procedure performance.** Press `u` to see execution counts, elapsed time, CPU and logical reads across cached plans. Compare two periods in Query Store, identify slower statements and inspect changes in execution plans.

All four features respect SQL Server permissions. Inspection never executes a procedure or changes Query Store settings.

## Documentation and compatibility

- **Updated manual.** A shorter, reorganized manual with four new interactive walkthroughs and updated keyboard shortcuts.
- **SQL Server 2022 and 2025.** Expanded automated testing covers the new inspection tools, restricted permissions, encrypted definitions, large databases, connection profiles and TLS.

# Radverk 0.9.2

When you work with multiple agents in Rex, clicking **EDIT once** now opens the session shown in the footer. Previously, Radverk could open another agent’s permissions if that agent could send drafts. The click still cancels the pending edit.

## Compatibility checks

- **SQL Server 2025.** The integration suite now checks connections and queries on both SQL Server 2022 and 2025. The 2025 tests also cover regular expressions, JSON aggregates and native vectors.
- **macOS Keychain.** A new automated check waits the full 60 seconds and verifies that a late password response cannot start a query after it times out.

# Radverk 0.9.1

You can now copy a long JSON or XML document straight from one cell. Queries that return many small result sets finish faster, and sorting stays responsive as rows arrive.

## Results

- **Copy long JSON and XML results.** Radverk joins the chunks SQL Server sends for `FOR JSON` and `FOR XML` into a single cell. If a row or size limit cuts the document short, Radverk marks the result as **Partial**.
- **Sort while rows arrive.** The grid sorts incoming rows once per refresh and keeps your selection on the same rows.
- **See when a query finished.** Radverk collects results between screen updates. The final elapsed time excludes the time the grid spends displaying results already received.

## SQL Server 2025

The local SQL helper now recognizes regular expressions, JSON aggregates and indexes, vector indexes and search, and embedding expressions. You can check syntax, format SQL with F7 and run just the statement at the cursor with F8. Your server still needs to support the SQL you run.

Radverk blocks agent read requests that use `AI_GENERATE_EMBEDDINGS` because the function can send data to an external model.

# Radverk 0.9.0

Radverk 0.9.0 brings a redesigned SQL Server workspace to macOS and Linux.

## Before you upgrade

Close Radverk and its MCP servers. Back up your entire settings directory and keep the 0.8.1 executable and its matching tools. Radverk 0.8.1 may reject newer profile settings. To roll back, [restore the complete backup](docs/manual/getting-started.md#before-upgrading-or-rolling-back) instead of deleting fields that protect your connections.

## What’s new

- **Arrange your workspace.** Press F1 to choose a layout. Use 1–5 in navigation mode to switch panels, 0 to hide the sidebar and z to maximize the focused panel.
- **Review SQL before running it.** Preview formatting with Shift+F7, compare runs in query history and review the exact SQL before rerunning a selection.
- **Check what produced your results.** Click **From** to verify the server and database. If you edit a query, **SQL Changed** shows the SQL that produced the rows. Return to the grid with your selection and column widths intact.
- **Explore rows locally.** Combine filters and sort keys, select a range and review exactly what you’re about to export.
- **Track background work.** Open running jobs from the status bar and stop a specific query, even in another tab. Cancelling a query during sign-in can leave **Objects** loading independently.
- **Review agent activity.** Pause one session, inspect proposed changes and undo an applied edit while the document still matches.
- **Linux credentials.** When you change an expired password saved in Secret Service, Radverk saves the new password for the current environment before removing the older entry.

## Fixes and performance

- **Large scripts.** Typing and scrolling stay responsive on long lines such as generated IN lists. Unchanged tabs no longer rebuild the script to check for unsaved edits.
- **SQL highlighting.** Nested block comments, multiline strings and quoted names keep their colors as you scroll and edit.
- **Formatting.** F7 and Shift+F7 now handle more common statements, including SET NOCOUNT, DECLARE, LEFT JOIN, DELETE FROM, EXEC and BEGIN TRAN. Radverk keeps your identifiers and literals intact.
- **Profile commands.** A reader that closes its pipe early no longer causes a panic or turns a successful profile change into a reported failure.

# Radverk 0.8.1

## Optional Rex Blocks on Linux

- Share a SQL selection with a local Codex or Claude Code process in Rex Server 1.1.0-preview.4. Review drafts or approve an edit you can undo with **Ctrl+Z**. The edit stays unsaved and never runs automatically.
- Choose **New Codex** in Radverk on Linux to open a dedicated pane. Radverk starts its own MCP server for that block. The Codex shell stays read-only with networking disabled. Claude Code calls the block directly through Rex.
- Radverk now includes the local bridge on Linux and macOS. [Enable or update the matching Lua plugin](docs/manual/agent-tui.md#set-up-the-plugin). Linux archives include `radverk.lua`. Run `radverk skill rex-plugin` to print the plugin from your executable without changing Rex settings.
- On Ubuntu x86-64, Codex CLI 0.180.0 and Claude Code 2.1.358 each read a synthetic selection, applied an edit and lost access after revocation. The [macOS verification limits from 0.8.0](#verification-limits-on-macos) remain open.

# Radverk 0.8.0

## Optional Rex Blocks on macOS

- Connect a local Codex or Claude Code process from **Ctrl+E**. Review access for the current target before sharing selections, editor text, results or history. Grid cells are unmasked. Saved permissions still limit metadata, reads and estimates.
- **New Codex** asks before giving a dedicated pane access to the local Rex server. Its temporary profile keeps Radverk MCP off without the startup override that disrupted Codex title generation. Use a dedicated server and close the pane when finished.
- Review drafts or allow direct editing. Each replacement requires a fresh read and can be undone. It leaves the file and execution history unchanged.
- The Apple Silicon archive and Homebrew formula include the [Lua plugin](docs/manual/agent-tui.md#set-up-the-plugin). Activation and updates are manual. The primary compatibility target is Rex Server 1.1.0-preview.4.
- On macOS and Linux, `radverk skill upgrade` adds both offline references to managed Codex and Claude Code installations. Back up local changes before upgrading. Rex is optional.

## Editor and connection safeguards

- On macOS, the editor stays responsive while waiting for Keychain. Cancel a waiting query with **F6**. A late reply cannot start a cancelled query.
- With a paired MCP client, share a live selection, approve one replacement or receive an unsaved draft. An interrupted replacement ends the pairing. Check the editor before reconnecting.

## Verification limits on macOS

- [Rex clients](https://github.com/jnordlund/radverk/issues/161) · Testing covered server keymaps and isolated Codex and Claude Code sessions. Focus, physical mouse input and remapped shortcuts with two graphical clients remain unverified.
- [Keychain](https://github.com/jnordlund/radverk/issues/155) · A locked test keychain denied access immediately. Controlled tests covered cancellation, the 60-second timeout and late replies. The interactive macOS unlock dialog remains unverified.

# Radverk 0.7.5

## Safer pasting and file handling

- On macOS and Linux, consecutive pastes now keep their original order, even when a terminal read splits a paste marker. Arrow keys, Home, End and Delete immediately after a paste work as expected.
- **Open**, **Save As** and **Export** reject an entire pasted path if it contains a tab, line break or other control character. The previous path stays visible. Edit it or press `Ctrl+U` to clear it before continuing.

## Database discovery for AI agents

- Use `radverk overview` or MCP `overview` to explore a database without a search term. The report uses metadata only and highlights relationships and areas to review.
- `radverk describe` accepts up to 16 objects in one call. Use `--fields` to select details such as indexes or foreign keys and `--budget` to limit the response.
- The [Radverk skill](https://radverk.dev/docs/agent-skill/) now guides agents through database design reviews and limits follow-up requests for partial metadata. Run `radverk skill upgrade` to refresh managed copies. Agent clients also get clearer guidance when a saved password is unavailable.

## BACPAC imports

- DacFx now creates the target database after Radverk checks that the name is available. The activity log shows step timings and, when available, what SQL Server is waiting for.

# Radverk 0.7.4

## CSV import and export

- CSV exports prefix text and column names starting with `=`, `+`, `-`, `@`, a tab or a carriage return with an apostrophe to prevent spreadsheets from interpreting them as formulas. Numbers are unchanged. Use JSON or Excel to preserve the original text.
- CSV imports skip blank lines. In a one-column file, use `""` for empty text and `NULL` for SQL NULL.

## Large SQL scripts

- Scrolling, typing and undo stay responsive in large scripts. Undo keeps up to 100 edits within a 64 MiB history limit.
- **Messages** reuses wrapped SQL across redraws so long scripts no longer slow down navigation.

## Agent review and SQL Server

- Radverk rejects agent proposals and explanations containing invisible characters or lone carriage returns. Use LF or CRLF line endings. Shared text shows hidden characters as escapes.
- **Objects** skips individual keys, indexes and triggers with control characters in their names and displays a warning. Agent module searches and dependency links mark incomplete results with `partial`.
- If you changed the `sa` password after creating a Docker container, **Ready · new password** tells you the server is available. Press `p` and enter the current password.

# Radverk 0.7.3

## Install the Radverk agent skill offline

Run `radverk skill install` to install or update the bundled instructions for your user. For Claude Code, add `--harness claude`. To install in the current project, add `--project`. Installing the skill leaves database permissions unchanged.

- Review the instructions with `radverk skill print` and check installed versions with `radverk skill status`.
- After updating Radverk, run `radverk skill upgrade` to refresh existing managed copies in your home and current directory. Local edits are protected by default.
- Use `radverk skill remove` to remove an unmodified copy. If you previously copied the skill by hand, [follow the migration instructions](https://radverk.dev/docs/agent-skill/#update-or-remove-the-skill).
- To open a saved profile named `skill`, use `radverk --profile skill`.

# Radverk 0.7.2

## Safer saves and startup

- If two Radverk sessions try to replace the same SQL file or export, the second session reports a conflict. Use `Ctrl+G` to save your edits to another file or review the export destination again.
- Sessions that save identical workspaces can now exit together. Different edits still trigger a conflict.
- If `--file` cannot open a script, Radverk keeps previously restored SQL inactive so `F5` cannot run it by mistake.

## Editing and navigation

- SQL files, pasted text, library snippets and generated scripts retain their line endings when saved, copied or run. The editor stays responsive after large pastes. Use `~/` for paths relative to your home directory.
- Query tabs distinguish files with the same name. Form arrows now follow keyboard navigation.
- `F7` handles consecutive line and block comments before a comma.

## SQL Server and results

- **Script as** preserves more key settings, user-defined type aliases and computed column nullability. Review the generated comments about inferred nullability and optional procedure arguments before running the SQL.
- **Objects** keeps ordinary objects available when another identifier contains control characters. **Related rows** handles legacy `datetime` values and text keys with tabs or line breaks.
- Results display native vector values and sort mixed numeric `sql_variant` values numerically. Use `ORDER BY` for SQL Server text and GUID ordering.
- A hidden match explains why a filtered row is visible. Exports still omit hidden columns. The CSV import wizard lets you rename headers that SQL Server treats as identical.

# Radverk 0.7.1

## Agent access and upgrade notes

- Granting agent access now requires a terminal and the exact profile name. Revocation remains scriptable.
- New saved SQL passwords are bound to the profile environment. [Re-enter older passwords](docs/manual/agent-permissions.md#upgrade-a-saved-password) before agent use. Ordinary connections can still use existing entries.
- Agent activity under `RADVERK_CONFIG_DIR` also appears in the default audit log with the active configuration path. The local PROD label helps prevent mistakes. [Isolate agents with shell access](docs/manual/agent-permissions.md#isolate-the-agent).
- The SQL guard rejects writes and session commands immediately after numeric literals. Keep using a restricted SQL login.

## Connections and CLI

- Use the arrow keys to navigate the welcome screen. The connection form can list databases, show connection diagnostics and retry failed profile saves.
- Run `radverk profile add --help` for named connection options or add `--help` to an individual command. Existing positional connection arguments still work.
- The compact layout shows the active script beside the layout controls so the server address can stay visible.
- Local file errors now distinguish a locked or missing file from other failures.

# Radverk 0.7.0

## Connect to SQL Server

- Run `radverk` to set up your first connection. Press `Enter` to enter the details or `i` to import an ADO.NET connection string. Test with `Ctrl+T` and review the target before saving.
- If you already have profiles, [choose one at startup](https://jnordlund.github.io/radverk/docs/connections/#open-a-saved-profile). Highlight a row to check the environment, server and database. Only **Open** or `Enter` starts the selected profile. Use `d` to try the offline demo and `c` in navigation mode to return to the picker.
- Microsoft Entra MFA now uses tenant-specific signing keys and tolerates small differences between clocks.

## Upgrade notes

- **Linux settings** now follow an absolute `XDG_CONFIG_HOME` unless `RADVERK_CONFIG_DIR` is set. Radverk leaves existing files in place. If profiles appear to be missing, run `RADVERK_CONFIG_DIR="$HOME/.config/radverk" radverk` to use the old location or [move your settings](https://jnordlund.github.io/radverk/docs/connections/#choose-a-settings-directory).
- **Certificate pins** now apply to BACPAC, DACPAC and live schema comparisons with SQL logins and the matching DacFx helper. Use [profile repin](https://jnordlund.github.io/radverk/docs/connections/#rotate-a-pinned-certificate) to verify a replacement certificate against its expected SHA-256 fingerprint. Rotation starts a new workspace. Review agent grants and reconnect existing sessions.

## SQL error guidance

CLI and MCP queries and estimated plans now suggest how to fix unclosed quotes, unrecognized functions, date conversion errors and arithmetic overflow (SQL Server errors 105, 195, 241, 242 and 8115).

# Radverk 0.6.0

## Sign in and connect

- Sign in with Microsoft Entra MFA directly in Radverk without Python or MSAL. Save the public application’s client ID in the profile or use `--client-id`. Existing profiles can keep using `RADVERK_ENTRA_CLIENT_ID`.
- Connect to Azure SQL Database and Managed Instance in Azure public, US Government and China clouds. For a trusted custom DNS name, [map the host to its cloud](https://jnordlund.github.io/radverk/docs/connections/#private-link-and-custom-dns).
- Enter `HOST\INSTANCE` with the port blank to discover a named SQL Server instance through SQL Server Browser. This works with SQL passwords and Kerberos.
- Pin a server certificate per profile with **Pin certificate** or `--server-certificate`. Check the fingerprint before saving. BACPAC, DACPAC and live schema comparisons cannot use pinned profiles.

## Diagnose a failed operation

- Press `d` on a saved Entra or Kerberos profile or run `radverk profile test lab --diagnostics`. For BACPAC, DACPAC or live schema comparisons, press `F2` in the dialog before starting. Diagnostics are off by default and apply to one operation. Recognized failures show the stage, code and next step.
- CLI and MCP `query` and `explain` errors now include guidance for common SQL mistakes and, when available, the SQL error number and batch line. Raw server messages and row values stay out of error responses.

## Editor and dialogs

- Live syntax checks, formatting and current-statement selection reuse a ScriptDom process to avoid repeated startup work.
- Dialogs discard stale controls when changing steps. CSV table creation requires the current review to appear before confirmation.

# Radverk 0.5.0

## Native ARM64 Linux support

- Install Radverk on ARM64 Linux with the same [installation command](https://jnordlund.github.io/radverk/docs/getting-started/#linux) as on x86-64. The installer selects the matching binary and .NET runtime. SQL formatting and BACPAC/DACPAC tools run natively on both architectures.
- For an offline ARM64 installation, download `radverk-linux-aarch64.sh`. On Arch Linux ARM, use `PKGBUILD-aarch64` with the matching archive. The existing x86-64 filenames and update command are unchanged.
- Both Linux builds require glibc 2.34 or newer. Local SQL Server containers still require amd64 emulation on ARM64. Connecting to a remote SQL Server needs no emulation.

## Verification

- GitHub Actions now tests installation, updates, the demo, clipboard and keyring on both Linux architectures. The release workflow checks all ten Linux files against their Sigstore attestations.
- The SQL Server integration suite now uses Microsoft's Rust driver throughout. New tests cover large BACPAC transfers and cancelling native backups and restores in progress.

# Radverk 0.4.1

## Review and confirmation

- After you resize the terminal or scroll a SQL review, Radverk enables approval only when the current page shows SQL and the confirmation button. If the SQL cannot be displayed, approval stays disabled.
- Creating a database, importing or exporting a BACPAC and creating a table from CSV now require the review to appear before you can confirm.
- When a dialog opens, closes or switches to a review step, clicks on controls from the previous screen no longer carry over. This also applies when a background job opens the review.

## Maintenance

The terminal UI now groups rendering, input handling and tests by feature. Existing profiles, keyboard shortcuts, CLI commands and MCP tools work as before. No migration is needed when upgrading from 0.4.0.

# Radverk 0.4.0

## Work with a coding agent

- Find tables, columns and foreign keys from the command line. For example, `radverk context "customer invoice" --profile billing --budget 2000 --json` returns relevant objects and join predicates within a byte budget. Check `partial` before relying on the result.
- Run bounded reads with `radverk query` or request an estimated plan with `radverk explain`. Both accept SQL from a file or stdin. Custom reads require a separate grant and a dedicated, restricted SQL login. Radverk blocks custom agent queries for profiles labeled PROD locally.
- Start a local MCP server with `radverk mcp`. It reuses catalog snapshots for related requests, supports batched object descriptions and can trace dependencies or compare two schemas. Schema comparison requires the matching DacFx helper.
- Press `Ctrl+P` and choose **Agents** to pair a local client. Preview and share selected SQL, schema details or a plan summary. Inspect activity, cancel a request or revoke access. Review, edit or reject proposed SQL before it runs. Execution requires explicit approval in Radverk.

## SQL Server sign-in

- Change an expired SQL login password during interactive sign-in or `radverk profile test`. Radverk updates the saved credential after SQL Server accepts the change. Non-interactive clients report the error without prompting.

## Upgrading

Existing profiles stay private. To opt in, start with metadata access to a test database and check the visible targets with `radverk profile list --json`. SQL Server permissions determine what the login can read. Local grants cannot isolate an agent with unrestricted access to your shell.

If you have a profile named `mcp`, open it with `radverk --profile mcp`. Running `radverk mcp` now starts the MCP server.

See the [agent guide](https://jnordlund.github.io/radverk/docs/agents/) for setup, the [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) and a synthetic billing example.

# Radverk 0.3.0

## Connections and local development

- Sign in to Azure SQL with Microsoft Entra device authentication or Azure CLI. Use an existing Kerberos ticket for SQL Server on macOS and Linux. Kerberos requires a trusted server with a verified certificate because the driver requests delegation.
- Organize profiles in collapsible groups with inherited colors.
- Create a local SQL Server Developer container, check its status and review a LOCAL profile before saving it. This requires Docker and acceptance of Microsoft's license terms.

## Writing and running SQL

- Search objects and columns with `/`. In the SQL library, use `Ctrl+K` to assign a Quick Query. In navigation mode, press `Space` then `1`–`9` to run it against the selected database. Spaces in the editor still insert text.
- See local syntax errors as you type. Enable SQLCMD per tab to review expanded scripts before execution and follow errors back to included files.
- Keep working while a file on a slow network share loads during workspace restoration.

## Performance

- Explore estimated and actual plans as trees, compare operators across tabs and track row counts during execution.
- Compare Query Store history across adjacent time windows. Filter concurrent Extended Events captures, export JSON or open a local XEL file.

## Schema and data

- Compare two live database schemas, review selected changes and publish trusted DACPACs to new or existing databases.
- Design tables or create a table from a CSV preview. Open trusted SDK-style SQL projects to build, analyze and review deployments.

## Upgrading

Update the optional SQL and DacFx tools together with Radverk. Older helpers lack live syntax checks and the new deployment and XEL features. Homebrew and the full Linux installer handle the tools automatically. Manual builds should use the same revision for the client and both tools.

See the [manual](https://jnordlund.github.io/radverk/docs/) for authentication prerequisites, supported SQLCMD commands and deployment safeguards.
