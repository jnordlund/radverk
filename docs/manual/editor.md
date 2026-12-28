# SQL editor

## Try editing in the demo

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/query-1.webp"><kbd>4</kbd> Check active.sql and the DEV / Demo target in Query</a></li>
  <li><a href="assets/query-2.webp"><kbd>Enter</kbd> Start editing</a></li>
  <li><a href="assets/query-3.webp"><kbd>Ctrl+A</kbd> Select the sample SQL</a></li>
  <li><a href="assets/query-4.webp"><kbd>Type</kbd> Type SELECT 42 AS Answer; and look for SQL Changed above the grid</a></li>
  <li><a href="assets/query-5.webp"><kbd>F5</kbd> Run the simulation and check that SQL Changed clears</a></li>
</ol>
</div>

After scrolling sideways in a long line, press `Ctrl+A` and paste a short query. If the replacement fits, Query shows it from the first character. Check the text before pressing `F5`. Use `Ctrl+Z` to undo the replacement.

A `*` on a query tab means its text or line endings differ from the saved version. Undoing all changes clears the marker. If you type while Radverk saves, the marker stays until you save the newer edits.

In color terminals, highlighting follows nested `/* ... */` comments and multiline strings even when the opening delimiter has scrolled out of view. Names such as `[Order]` and `"Select"` use the normal text color.

In demo mode, Results always contains sample rows. On a live connection, `SELECT 42 AS Answer;` returns one row with the value `42`.

## Run your first query

Check the environment and database beside **Run F5**. The server endpoint and profile appear alongside them or on a second line when space is tight. **PROD** appears in red. Selecting another profile in Connections leaves the current SQL tab on its original target. Use `n` in navigation mode to create a query for the selected profile.

If a long name is clipped, click the environment beside Run or the source name in Results. You can also press `Ctrl+P`, type `>target` and press `Enter`. Compare the full run target, result origin and selected connection without opening a connection. Use the arrow keys to scroll and `Esc` to close.

Before pressing `F5`, check the line below **Query**.

- **Script** means the entire script will run. **Ln** and **Col** show the cursor position.
- **Selection** means only the highlighted text will run. The line numbers highlight the selected rows, even when you scroll sideways. For example, `Selection 2:1–4:1` starts at line 2, column 1 and stops just before the first character on line 4. Click **Run selection F5** or press `F5`. Narrow panels may show **Sel F5**.

A possible `UPDATE` or `DELETE` without `WHERE` brings up a review even outside PROD. This is a keyword check. It can miss complex statements or flag harmless ones. Verify the affected rows yourself.

During execution, **Cancel F6** replaces Run. The line below **Query** shows the submitted scope and elapsed time for this tab. The final time stops when the query worker finishes receiving and processing the response. The grid can finish displaying queued rows a little later. Changing the selection leaves the running query alone. **Changed** means the editor has a different revision. Open **Messages** to check the submitted SQL. The running line shows the connection phase, batch number and incoming result set as space permits. Batch messages include elapsed time, the result count and bytes retained under the result budget. Set `RADVERK_NOTIFY_SECONDS` to a positive number before launch for an in-app notice when a run takes at least that many seconds. Notifications are off by default.

A statement error marks the run **Failed**. SQL Server can still execute later statements in the same batch. Check **Messages** and all result sets for their effects. Use `F4` to jump to the error. Radverk stops before sending the next `GO` batch.

Long loops with `SET NOCOUNT ON` can run without visible row counts. Use a final `SELECT` to check the result. If the driver reports a response limit or the session is lost, check committed changes on the server before retrying. Radverk never replays the batch automatically.

Click **Cancel F6** or press `F6` in the running tab to request cancellation. **Cancelling** means the request is pending. Wait for the outcome and check **Messages** and **F12 TX** before deciding what to do next. Earlier writes may still take effect.

[Connect to a test database](connections.md). Press `Esc`, then `n` to open a new tab. Click in **Query**, paste this SQL and press `F5`. Check **Results** for the database name and server time.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

| In Query | Action |
| --- | --- |
| `F5` | Run the selected SQL, or the whole script if nothing is selected |
| `u` in Results | Toggle live query statistics while running |
| `F6` | Request cancellation. Earlier writes may still take effect |
| `F7` | Format the selection or the whole script with your default style |
| `Shift+F7` | Review formatting, change scope or customize a style |
| `F8` | Run just the statement at the cursor |
| `Ctrl+Space` | Suggest tables, columns and SQL snippets |
| `Ctrl+O` / `Ctrl+S` | Open or save a SQL file |

**Check the active tab before running SQL.** Your login determines what you can change. On a `PROD` profile, Radverk asks you to confirm every custom query, including `SELECT`. The built-in table preview runs immediately.

<a id="waiting-for-keychain-on-macos"></a>

### Waiting for a saved password

**Waiting for Keychain** on macOS or **Waiting for Secret Service** on Linux means the editor is still signing in. **Results** shows the profile and elapsed time out of 60 seconds. No SQL from this run has been sent. You can keep editing or switch tabs. Approval during the wait continues the run you requested, using the SQL you submitted.

- On macOS, check the system prompt for Radverk and `radverk.sql-login`. Only approve a request you recognize. On Linux, check that your desktop keyring is unlocked.
- To stop the run, click **Cancel F6** or press `F6` in its tab. This cancels only that run. A system prompt may remain open. A late reply cannot start a cancelled or timed-out run.
- **Objects pending** means the same profile is still loading its schema. If both jobs share a password prompt, approving it after you cancel the query can still let **Objects** connect.
- To try again after a failed sign-in, click **Copy SQL to new tab** in **Results** or press `D` in navigation mode. This copies the current editor contents, including edits made while waiting, into an unsaved tab for the same target. Review the target and SQL before pressing `F5`.
- If **Objects** also needs a retry, choose **Reload schema** or press `R` in navigation mode. This reloads only the selected profile’s schema. A brief **Connected · Schema loaded** confirms recovery.

## Organize query tabs

Press `Esc` and then `3` to browse **Queries**. The arrows move the highlight. Click a tab or press `Enter` to activate it. Press `i` to inspect the highlighted tab's target and file, or `/` to search by tab name, filename, server or database.

Try this in the demo. Highlight a tab, press `r`, type `Sales` and press `Enter`. Press `p` to pin it above ordinary tabs. Drag a tab or use `Shift+↑` and `Shift+↓` to reorder tabs within the same pin group. Renaming changes only the display name. Submit an empty name to restore the original label. Names and pins last for the current session.

**●** marks the active tab, **◆** a pin, **\*** unsaved text, **◌** a pending job, **!** an error and **TX** an open transaction. **AI** identifies the revision supplied by an agent. **AI×** marks a tab locked against agent edits.

To keep editing locally while an agent works in other tabs, close suggestions and press `F2`, then choose **Lock agent edits for this tab**. You can also use `Ctrl+P` in the editor or with the active tab highlighted in **Queries**. If you highlighted a different tab, press `Enter` to switch to it first. The lock blocks direct replacements through Rex and MCP and cancels outstanding edit IDs. Existing read access stays active. Drafts still open separately. Use **Unlock agent edits for this tab** to resume under existing permissions. The agent must read again. The lock lasts until you unlock or close the tab and is not restored on restart.

Right-click a tab or press `M` for more actions. Use `n` to start a blank query on that tab's connection or `d` to duplicate its SQL. **Change connection** asks you to review the destination and opens an unsaved copy there. The original session, results and transaction stay together. None of these actions runs SQL.

**Compare with** shows differing lines by line number, up to 1,000 output lines. Use **Save as** or **Save to library** to keep a copy. **Close others**, **Close tabs to the right** and **Close all saved tabs** skip pinned tabs. The last command selects clean file-backed tabs. [Review a close](#review-a-close-or-exit) if work needs attention.

## Open and save SQL files

Radverk recognizes a leading UTF-8 byte order mark (BOM) when opening a SQL file. The editor excludes the mark from selections, statement boundaries, error positions and submitted SQL. Save and Save As preserve the original mark. A change to the mark on disk still triggers the file conflict check.

Press `Ctrl+O`, type a path such as `~/queries/report.sql` and press `Enter`. Leave spaces unquoted. The host at the top is the computer running Radverk, including over SSH or in Rex. Relative paths start in the displayed folder. Radverk remembers the last folder per profile, along with recent file paths and pins for this host. Sessions can save identical lists on exit. If another session saved different locations, Radverk keeps its changes and reports the conflict.

To browse, type part of a name, then click a row or use `↑` and `↓`. Press `Enter` to open the selection. Use `Tab` to complete a path, click a folder in the path above the list or press `Shift+Tab` to go up. End a typed folder path with `/`. Press `F4` to show hidden files or `F7` to create a folder.

- Press `F6` to pin or unpin the selected file or folder. With no selection, it toggles the current folder. **★** marks pins and **●** marks open files.
- Choose **Quick Open** in `Ctrl+P` or press `F2` in the picker. Search pinned, recent and open paths by name or by part of a path. Press `F2` again to browse the folder.
- Press `F3` to hide or show the preview. It samples up to 256 KiB and displays the opening lines, byte size, line count, encoding check and modification time. A **+** indicates a partial count. For a SQL project the preview counts Build entries in the sample.
- To try multi-select, highlight a SQL file and press `F8`. Mark a second file and press `Enter`. Each marked file opens in a tab. Mark up to 32 files and press `F8` again to remove a mark.

Use `Ctrl+S` to save and `Ctrl+G` for **Save as**. Press `F9` to start with the suggested filename. Radverk adds `.sql` when you omit the extension. `Ctrl+Shift+S` saves edited files and asks for a path for each unnamed tab in turn. Press `Esc` to skip the remaining prompts. If your terminal sends the same key for both save shortcuts, use **Save all edited files** in `Ctrl+P`.

If you save again while a write is in progress, Radverk keeps the latest version you asked to save. Later edits stay unsaved. A failed write stops the queued save. Resolve the error or conflict before saving again. You can open **Save as** during a write. If the write is still in progress when you submit the path, press `Enter` again after it finishes.

When you paste a path, Radverk keeps spaces and Unicode characters. A tab, line break or other control character triggers **Paste rejected**. Edit the path or press `Ctrl+U` to clear it and paste again.

If the destination exists or an external edit conflicts with your save, compare **− Disk** with **+ Editor**. Press `n` alone to save under the suggested free name, `Ctrl+G` to choose another path or `Esc` to keep editing. Neither `Ctrl+N` nor `Alt+N` saves a copy. Press `y` only if you intend to replace the disk version. Radverk checks it again before writing. If a background save fails, return to that tab and use `Ctrl+S` to review it.

If two open files have the same name, **Queries** and the editor show enough of each path to tell them apart, such as `finance/report.sql` and `support/report.sql`. Press `3` in navigation mode and use `↑` or `↓`, then `Enter`, or click a tab. Press `z` in **Queries** to see more of a long path.

A prefix such as `#2` identifies the tab by its position when a path is shortened or the same file is open on multiple connections. Closing a tab or using **Save As** updates the labels automatically.

Radverk preserves LF and CRLF line endings when you save, run or copy SQL, even when both occur in one file. When you paste SQL or insert a saved snippet from **F3 → Snippets**, Radverk keeps the incoming line endings so multiline strings retain their values. Press `Ctrl+Z` to undo the insertion in one step.

`Enter` uses the first line ending in the file when you opened it. New files and files without a line break use LF.

## Recover a workspace

When you reopen a profile, Radverk restores its layout, tabs, active tab, targets and file references. It restores the cursor and scroll position where possible. Restoring opens no transactions or agent connections, restores no results and never runs the SQL.

Choose **Restore previous workspace** in `Ctrl+P` on a live profile. Press `w` to reopen previous files alongside your current tabs. For a missing file, select its row and use `l` to locate it, `r` to retry or `s` to skip the file and keep a blank tab.

**Automatic SQL copies are off by default.** Press `t` in the recovery panel to toggle them for the active tab’s profile. While enabled, Radverk copies unsaved SQL every 30 seconds. Copies contain plain text, including any secrets in the script. They are stored under `recovery` in the configuration directory with access restricted to your user. Normal exit removes this session's automatic copies. Use **Keep local draft** during close to keep a copy explicitly, even with automatic copies off.

After an unexpected exit, review available copies by time, target and file. Press `o` for an unsaved draft or `b` to open both the draft and the current disk file. Saving the draft requires a path. To remove a stored copy, press `d`, check the selection and press `d` again. On startup, Radverk removes inactive copies older than seven days for loaded profiles.

## Review a close or exit

Press `Ctrl+W` to close the active tab or `Esc` then `q` to quit. When there is work to review, select each tab with the arrows or mouse. Use `PgUp` and `PgDn` to inspect changes. **Esc** returns to the workspace and cancels any pending exit. Saves and cancellation requests you already sent still take effect.

- Press `s` to save, `a` to save all affected files, `d` to mark or unmark a discard, or `k` to keep a local draft on a live profile. If asked for a path, finish saving and start the close again.
- Press `c` to finish your choices. **y** discards all remaining unsaved changes in the review. Check the list first.
- Press `w` to wait for active jobs. Press `F6` or click **Cancel query** to request cancellation of the selected query. Once the last job finishes or confirms cancellation, Radverk closes the tab or exits automatically if all choices are resolved. Press `w` again before cancellation to stop waiting and keep the review open.
- For each **TX**, review the recent SQL submissions and available row counts. This summary can be truncated and cannot confirm which statements completed inside a batch. Press `F12` to choose **Commit** or **Rollback** for that tab, confirm separately, then start the close again.
- Agent requests pause during review. Press `e` to leave the review and [inspect pending drafts](agent-tui.md). Open a draft and save it from its tab. Quitting disconnects the agents and leaves their terminals running.

## Complete and edit SQL

Type a table alias followed by a dot, or press `Ctrl+Space` to open suggestions. Use `↑`, `↓` or the mouse wheel. Press `Tab` or click a row to insert it. `Esc` dismisses suggestions. A second `Esc` returns to navigation.

- Press `F2` for details and use `PageUp` and `PageDown` for long entries. `F3` previews a matching suffix at the end of the line. The preview stays outside the document until you accept it.
- Try `sod` for `SalesOrderDetail`. Direct matches come first. In a table position, look for an **AS** alternative with a short alias. After an alias and a dot, choose **All columns** to insert an explicit list.
- Column suggestions add brackets around SQL Server reserved names. For example, select **Percent** after typing `i.` to insert `i.[Percent]`. Ordinary names such as `i.Status` stay unquoted. Use brackets when typing a reserved alias yourself, as in `FROM dbo.Items AS [Plan]`.
- Column details use cached types, length, nullability, key flags and available SQL Server column descriptions. Function details show signatures. For supported built-in functions the argument hint follows the cursor as you type.
- Type a space after `JOIN` to see declared relationships. Check the full **ON** predicate, including all parts of a composite key. Options marked **via** insert two joins through an intermediate table. Check the join types before running the query.
- Simple CTEs, derived tables and temporary table definitions can supply names from the open script. These local suggestions are approximate. Refresh the connection to update the cached schema. Requesting suggestions never runs your SQL.

With the list closed, open **Editor tools** (`F2`) and choose **Auto suggestions** to cycle between immediate, 150 ms, 350 ms and off for this tab. Manual completion remains available.

### Wrap lines and fold a SQL block

Press `F2` in the editor and choose **Enable soft wrap**. Long lines continue at the **↪** marker. Up and Down move between display rows. Line numbers, syntax messages and the SQL sent to the server still refer to the original lines. Resizing the terminal changes only the display. Choose **Disable soft wrap** to return to horizontal scrolling.

To fold a block, clear the selection and put the cursor on the line containing its opening `BEGIN`, `CASE` or `(`. Choose **Fold SQL block** in **Editor tools**. The first and last lines remain visible. A **▶** in the margin marks the folded block. Choose **Expand SQL block** to show the middle lines again.

**Hidden SQL still runs with the script.** Review the whole block before pressing `F5`. Folding is a visual aid for one block per tab. Edits, a selection across hidden lines or a jump into the block expand it. These display options do not change the file or create undo entries.

### Expand a snippet

Try this in the demo with **Query** in editing mode. `Ctrl+A` selects all text in the editor, so use a scratch tab if you want to keep your SQL.

<div class="walkthrough">
<ol>
  <li><a href="assets/query-3.webp"><kbd>Ctrl+A</kbd> Select the sample SQL</a></li>
  <li><a href="assets/complete-4.webp"><kbd>sel</kbd> Type the snippet name</a></li>
  <li><a href="assets/complete-5.webp"><kbd>Ctrl+Space</kbd> Show snippets and keywords</a></li>
  <li><a href="assets/complete-6.webp"><kbd>Tab</kbd> Insert SELECT * FROM</a></li>
</ol>
</div>

Type a table name to complete the statement. Inserting a snippet leaves execution up to you.

For your own templates, save a SQL snippet in the library. Type the start of its file name and press `Ctrl+Space`. Choose **Library snippet**. For example, `SELECT ${1:column} FROM ${2:table}` selects `column` first. Type its replacement, then press `Tab` to select `table`. Placeholders follow document order. Press `Esc` to end navigation. Manual completion loads up to 32 matching snippets of at most 32 KiB each.

### Find and review replacements

1. Press `Ctrl+F` in Query. A single-line selection fills **Find**. Open replacement with `Ctrl+H` or use `Tab` to change fields. `Ctrl+U` clears the current field.
2. Use `F2` to switch between the current tab, all open tabs and the original selection. `Ctrl+Shift+F` opens all tabs directly in terminals that distinguish it from `Ctrl+F`. Use `F10` to restrict all-tab searches to the starting connection or its database.
3. Press `F4` to change case sensitivity, `F6` for whole words and `F7` for regular expressions. `F8` skips comments and string literals. `F9` cycles through table, column and alias names. These filters use SQL tokens and can misclassify complex expressions. Inspect the matches before applying changes.
4. Use `Enter` and `Shift+Enter` to visit matches. `F11` cycles through the last 20 searches in this session. `Ctrl+R` replaces a selected match immediately. Otherwise it selects the next match.
5. Press `Ctrl+T` to **review** all changes. Use `↑` and `↓` to inspect the red and green text, and `←` and `→` to read long values. Press `Space` or click a row to toggle that match. `F4` toggles its whole tab. Check the profile and database for each affected tab.
6. Press `Enter` to apply the selected changes or `Esc` to go back. A changed document or target requires a fresh review. Changes stay in the editors. Nothing runs or saves automatically.

To save after replacing text, press `Esc` and wait for **Find and replace** to close before pressing `Ctrl+S`. If your terminal merges the two keys, Find stays open and shows **Not saved**. Press the keys separately to retry.

Try this in two scratch tabs. Enter `SELECT x11, x12` in one and `SELECT x13` in the other. Search all tabs for `x(1[1-3])` with regex enabled and enter `item$1` as the replacement. Review, exclude the first hit and apply. Close Find with `Esc`, then use `Ctrl+Z` in an affected tab to undo both edits together. `Ctrl+Y` redoes them. Keep all affected tabs open and undo newer edits first.

Search works one line at a time. Regex replacements accept capture groups such as `$1` and `${name}`. A zero-length match or more than 10,000 hits requires a narrower search.

### Edit and save

Use `Ctrl+F` to find and replace, `Ctrl+K` to comment lines and `Ctrl+Z` to undo. Undo keeps the last 100 edits. After very large replacements, Radverk drops the oldest edits to keep the history within 64 MiB. Press `Ctrl+S` to save or `Ctrl+G` to save a copy. Use `h` in navigation mode to reopen a statement from history for review.

## Manage a transaction

On a live connection, use `F12` to begin a transaction in the active tab. Run statements in that same tab. Use `F12` again to choose **Commit** to keep changes or **Rollback** to discard them. Review the target and transaction state before confirming. Cancelling a statement with `F6` does not roll back earlier work.

In **F12 TX**, check the target, tabs with open transactions and elapsed time since Radverk first observed the transaction. The long transaction warning starts at five minutes. Set `RADVERK_TX_WARN_SECONDS` before launch to change the delay or use `0` to disable it.

- Choose `b`, `c` or `r` and review the exact SQL before confirming with `y`. Commit checks for one committable level on the server. Rollback discards all levels.
- Use `←` and `→` to browse the last 50 submissions in this transaction. Each summary shows local time, duration, outcome and any reported affected counts. Use `o` for a new unsaved tab or `x` to copy SQL. Control commands, agent proposals, SQLCMD expansions and bound queries omit reusable SQL. Statements over 64 KiB have a preview only.
- **Outcome unknown** means the server may have received the command. The session is unavailable and Radverk will not retry. Check the actual state in another session before taking further action. The local transaction log is cleared on confirmed closure and never saved to disk.

## Check T-SQL syntax while editing

With the matching [SQL helper](https://github.com/jnordlund/radverk/tree/main/tools/sql), Radverk checks the active tab locally after a 400 ms pause, including in the offline demo. It never connects to SQL Server for this check, resolves object names or blocks execution. For a source build, build the helper from the same checkout.

The helper uses SQL Server 2025 syntax for diagnostics, formatting and statement selection. Try `SELECT 1 WHERE REGEXP_LIKE('abc', '^a');` in the offline editor. Press `Shift+F7` to preview formatting. On a connection, `F8` runs the statement at the cursor. Your server and database must support the syntax you run.

A red **!** marks the line and an underline marks the reported column. The tab badge shows the number of local errors for the last checked revision, up to 100. Move the cursor to a marked position to see its message. Server errors stay in **Messages**, where `F4` jumps to the selected error when SQL Server reports a direct source line.

1. Click **!** to jump to the first error on a line. Use `Alt+N` and `Alt+P` or **›** and **‹** to move through errors.
2. Click **Syntax** or choose **Show syntax error details** in `Ctrl+P`. Choose an error with the mouse or `↑` and `↓`. Press `Enter` to jump to the line and column, `C` to copy the diagnostic, or `Esc` to close the list.
3. When **Quick Fix** appears, compare the red and green lines. Press `F` or click the button to apply that one edit. The helper currently offers to remove an extra comma before `FROM` only if the entire corrected script parses. A changed document, selection or target invalidates the review. Radverk checks the new revision again.
4. For help, **Ask agent** (`A`) prepares a question in a separate tab. The message may contain SQL fragments. Review it before using `Ctrl+E` and the usual [agent permissions](agent-permissions.md). Creating the draft grants no access and sends nothing.

The footer shows when Radverk is checking, paused or unavailable. Checks pause in SQLCMD mode and above 1 MiB. In `Ctrl+P`, choose **Cycle syntax delay** to switch between 400, 800, 1500 and 200 ms, or **Disable live syntax checks** to stop checking for this session. Click **Syntax off** to resume. After installing or updating a missing helper, toggle checks off and on to retry.

## Review and format SQL

Press `F7` to format the selection or, with no selection, the whole document. For a preview use `Shift+F7`, **F2 → Review SQL formatting and styles** or the same command in `Ctrl+P`. The current SQL helper is required for previews, custom styles and Quick Fix. Older helpers can still provide basic formatting with **Standard**.

- Use `R` to cycle through the selection, current statement and document. **Statement** uses the cursor and the same top-level boundaries as `F8`. Formatting never runs the statement.
- Press `Tab` to try **Standard**, **Compact**, **Expanded** and saved styles. Click options or press `1`–`9` in the formatter to change keyword case, indentation, SELECT lists, commas, JOIN, ON, AND/OR, wrapping and alignment. The preview refreshes after each change. Wrapping targets 80, 100 or 120 characters and keeps tokens intact. Alignment groups consecutive lines with aliases or comparisons. The layout depends on the statement.
- Use `V` to switch between color-coded changes and side-by-side text. Scroll with the wheel or `PgUp` and `PgDn`. Pan with `←` and `→`. A **⇥** represents a tab.
- Choose **Apply** or press `Enter` after reviewing the result. `Esc` leaves the SQL unchanged. `Ctrl+Z` in the editor undoes the entire edit. Neither formatting nor Quick Fix saves the SQL file or executes it.

Try `set nocount on; select a.id from dbo.A a left join dbo.B b on a.id=b.id;` in a scratch tab. Press `Shift+F7` to preview the layout. Radverk keeps `LEFT JOIN` as written instead of inserting `OUTER`. It also keeps short forms such as `EXEC` and `BEGIN TRAN`.

The helper checks tokens across the entire document, including comments and string values, and parses the formatted fragment again. It preserves consecutive comments before a comma and line endings inside literals. A selection that cuts through a token or a result the helper cannot verify leaves the original SQL intact.

### Save and share a style

After a verified preview, press `S` to save a new name. Press `G` to make the named style the global default for `F7`. On a connection, `P` sets a profile override. Select that style and press **Clear profile** to return to the global default. Radverk stores these preferences in `formatter.json` beside its configuration. Explicitly saved preferences survive closing the preview.

Press `E` to copy just the style settings as JSON. To try a teammate's style, press `I`, paste the JSON and press `Enter`. Inspect the result before saving it under a new name. The export excludes SQL, style names and connection details.

**Try it in the offline demo.** Open a new query and enter `select  42, from dbo.T;`. Click **Syntax**, review the comma removal and press `F`. Open `Shift+F7`, compare both views and apply. Press `Ctrl+Z` twice to return to the original text.

Radverk starts one local helper on first use and reuses it for live checks, `F7` and `F8` until you quit. SQL travels through private pipes. Each request and reply can contain up to 8 MiB of encoded JSON. If the helper stops responding for 10 seconds, Radverk stops it and leaves the SQL unchanged.

Live checks pause for SQLCMD scripts and documents over 1 MiB. Radverk displays up to 100 diagnostics for the current document.

## Run a SQLCMD script

In a live query tab, click **SQLCMD** or press `Ctrl+P` and choose **Toggle SQLCMD mode**. The button moves below the editor when you select SQL in a narrow panel. Look for **SQLCMD ON** in the header. Each new or restored tab starts with the mode off.

```sql
:setvar Region "North West"
SELECT N'$(Region)' AS Region;
GO
:r "./Seed Data/Customers.sql"
```

Press `F5` to review the selected text or the whole script. Check the connection, starting database, included files and expanded SQL before pressing `y`. Every environment requires confirmation. `Esc` cancels. After confirmation Radverk rechecks every included path and file against the reviewed copy. A changed or unavailable include stops the run before submission. Press `Esc`, then `F5` to review again. A SQL Server error can leave earlier batches committed.

The review shows expanded SQL with source file and line numbers. An asterisk marks a substitution. File 0 is the editor. During execution, the status shows the current batch.

| Review key | Action |
| --- | --- |
| `F2` | Browse nested includes. Choose an included file and press `F4` to open the reviewed source as an unsaved copy. |
| `F3` | Inspect definitions, uses and unused variables. Page through uses with `←` and `→`. Press `Enter`, type a temporary value and press `Enter` again to expand the script. This overrides all definitions of that name for this run. |
| `F6` | Compare substituted lines with the source or return to expanded SQL. |
| `F7` | Reveal or mask values. Reveal masked SQL and return to the expanded view before approving. |
| `F8` / `Shift+F8` | Move to the next or previous batch. |
| `Ctrl+O` | Open the visible, unmasked expansion in a new unsaved tab. This ends the review. |
| `Esc` | Leave a detail view or cancel review. |

Masking covers text substitutions and sensitive names such as `Token` or `Password`. Ordinary numeric substitutions remain visible. Original files, literal SQL, expanded copies and server responses can contain sensitive data. Treat them accordingly. Preflight checks SQLCMD expansion. SQL Server can still report SQL errors at execution time.

- **Variables** use textual substitution, including inside SQL literals. Quote values with spaces and double embedded double quotes. Names are case-insensitive. Use `:setvar Region` to remove a variable. Only definitions within the current run or selection apply. Included files share definitions in script order. Radverk never imports environment variables.
- **Files** must be regular UTF-8 files. Each `:r` path is relative to the file containing it. An unsaved tab uses the directory where Radverk started. Put paths with spaces in double quotes. Only run trusted scripts. Includes can read local files and SQL can change databases.
- **Validation** stops before sending any batch on missing variables, unreadable files, cycles or unsupported commands such as `GO 2`, `:connect` and `:!!`. Shell commands never run. Limits are 8 MiB each for total input and expansion, 200,000 output lines, 256 includes and 32 nesting levels.
- **Errors** in Messages link to the source line when SQL Server reports a direct batch location. Click the error or press `F4` to open the reviewed version of an included file. It may differ from the current file on disk.
- `F9`, `F10` and `F11` also review expanded SQL. Estimated plans require one batch. Formatting and running the current statement (`F7` and `F8`) are unavailable in this mode. SQLCMD runs are omitted from query history to keep included contents and variable values out of local history.

## Compare previous runs

Press `h` in navigation mode. A count such as **×2** groups consecutive identical statements on the same target and database. The newest run represents the group. Press `F2` to show each run. Searching always shows individual matches.

Select a run and press `F3` to mark A. Find another run and press `F3` again to compare times and SQL by line number. Use the arrow keys to scroll through changes. Press `Esc` to return to history. Comparing runs leaves the editor and server untouched.

Press `F4` to compare the highlighted run with the entire active editor, including unsaved edits. This ignores the editor selection. Press `F9` to save the run as a named query in the SQL library. Check for sensitive values before saving. The copy contains the submitted SQL, even when your editor now contains something else.

- `F6` cycles through **All**, **Success**, **Failed** (including timeouts and disconnects) and **Other** (including running, cancelled and partial runs). Filtering by outcome shows individual runs.
- `F7` limits the list to the selected profile. `F8` limits it to the database name. Press the same key again to release that filter. You can combine these filters with text search. `Ctrl+U` clears the text.
- **Run by You** marks a manual submission. **You · agent edit** means you submitted from an editor revision last changed by an agent. **Earlier session** has no recorded author. Private agent proposals are excluded from query history.

## Review run messages

A failed run opens **Messages**. A successful run with rows or an empty result set opens **Results**. A run without result sets shows its messages. Press `5` to focus the output pane and `m` to switch views.

- Press `f` to cycle through **All**, **Errors**, **Warnings** and **Info**. **All** includes the submitted SQL. **Warnings** includes positive-severity informational messages and Radverk warnings. Ordinary `PRINT` output is informational, even if it looks like an error.
- Press `,` or `.` for the previous or next error. The highlighted message is the one used by `F4`, copy and sharing. Click a linked error to jump directly to its source. Errors inside stored procedures can be copied even when there is no editor link.
- Press `y` to copy just that error, or `Y` to append the SQL submitted in this run. Both copies are unmasked. Changing the editor does not change the submitted SQL. SQL attachments are unavailable for SQLCMD expansions, bound parameters, agent proposals and transaction controls.
- Press `a` for **Ask agent**. Choose a connected session and press `Enter`. Review the recipient and exact text. Errors are **unmasked** and may include sensitive values. Press `1` to add submitted SQL if available. SQL masking starts on. Press `R` to toggle it when permitted. The entire preview must fit within 64 KiB.
- Press `Esc` to cancel or `Ctrl+S` to make the reviewed request available through the selected agent’s shared context for five minutes. This replaces any previous snapshot for that recipient. Ask the agent to read the shared context. Radverk does not start a model or execute SQL. In **Sessions**, press `r` to revoke access. Copies already read cannot be recalled.

A paired MCP client receives only the explicitly reviewed snapshot through this action. A Rex session also needs message access for the run’s target. Including SQL requires SQL access. A session that requires masking cannot switch it off. A changed target, missing run origin or mixed databases can prevent sharing.

A direct error link in Messages requires the original document and revision. After changing or replacing the SQL, review the message before locating the error yourself.

### Inspect a statement or agent edit

Use **Select current statement without running** in the command palette with no selection. The SQL helper selects the original statement at the caret. Check the highlighted range before using F5. Selecting a single word also highlights other matching tokens on visible lines (up to 256 matches for words up to 128 characters).

A yellow gutter mark identifies lines in the latest direct agent edit. Click **Review** beside the agent name when space permits or choose **Review last agent edit** in the palette. Press `u` in the local before/after view to undo on the same unchanged document and target. Your next edit clears the markers and prevents this undo. Review depends on the local activity still being available.

### Review a previous execution

Click the target in the SQL header after a run. The summary shows elapsed time, rows, retained bytes (not network traffic) and warnings. Use `m` for Messages, `h` for History or `p` for an available plan.

Choose **Review rerun** (`r`) to inspect the exact SQL previously sent, including just the earlier selection or statement if applicable. Editor changes are left alone. Confirm only after checking the target and SQL. This runs in a new tab and session with standard limits, without temporary tables or session settings. Esc cancels. Only completed, non-partial, ordinary editor runs on an unchanged, unambiguous original database are eligible. Open transactions, uncertain outcomes, SQLCMD, Quick Queries and proposals cannot use this shortcut.
