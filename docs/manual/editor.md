# SQL editor

## Try editing in the demo

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/query-1.webp"><kbd>4</kbd> Focus Query</a></li>
  <li><a href="assets/query-2.webp"><kbd>Enter</kbd> Start editing</a></li>
  <li><a href="assets/query-3.webp"><kbd>Ctrl+A</kbd> Select the sample SQL</a></li>
  <li><a href="assets/query-4.webp"><kbd>Type</kbd> Replace with SELECT 42 AS Answer;</a></li>
  <li><a href="assets/query-5.webp"><kbd>F5</kbd> Simulate execution</a></li>
</ol>
</div>

In demo mode, Results always contains sample rows. On a live connection, `SELECT 42 AS Answer;` returns one row with the value `42`.

## Run your first query

[Connect to a test database](connections.md). Press `Esc`, then `n` to open a new tab. Click in **Query**, paste this SQL and press `F5`. Check **Results** for the database name and server time.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

| In Query | Action |
| --- | --- |
| `F5` | Run the selected SQL, or the whole script if nothing is selected |
| `u` in Results | Toggle live query statistics while running |
| `F6` | Request cancellation. Earlier writes may still take effect |
| `F7` | Format the selection or the whole script |
| `F8` | Run just the statement at the cursor |
| `Ctrl+Space` | Suggest tables, columns and SQL snippets |
| `Ctrl+O` / `Ctrl+S` | Open or save a SQL file |

**Check the active tab before running SQL.** Your login determines what you can change. On a `PROD` profile, Radverk asks you to confirm every custom query, including `SELECT`. The built-in table preview runs immediately.

### Waiting for Keychain on macOS

When **Waiting for Keychain** appears in **Results**, Radverk is waiting for the saved SQL login. No SQL from this request has been sent. Unlock your Mac and check for a macOS prompt for Radverk and `radverk.sql-login`. Only approve the request if you recognize it. The **Objects** panel can also be waiting for its own login.

Press `F6` to cancel the query while it waits. Radverk stops waiting after 60 seconds. A system prompt may remain open, but a late reply cannot start the cancelled or timed-out request. Your SQL stays in the editor. If **Messages** reports a closed session, open a new tab to reconnect and review the SQL before running it again.

## Open and save SQL files

1. Press `Ctrl+O`, type `~/queries/report.sql` and press `Enter`. The path starts in your home folder. Spaces are part of the name, so leave out quotes.
2. Press `Ctrl+S` to save. For a new tab, enter a path in an existing folder.
3. Press `Ctrl+G` to save under a new name, such as `~/queries/report copy.sql`. The tab now uses the new file. If another program changed the original, use this command to keep both versions.

When you paste a path in **Open** or **Save As**, Radverk keeps spaces and Unicode characters. If the paste contains a tab, line break or other control character, **Paste rejected** appears and the field stays unchanged. Edit the path to continue, or press `Ctrl+U` to clear it and paste a new path.

If two Radverk sessions save different edits to the same file at once, one writer gets a conflict. The editor keeps its unsaved text. Press `Ctrl+G` to save a separate copy before comparing the versions.

If two open files have the same name, **Queries** and the editor show enough of each path to tell them apart, such as `finance/report.sql` and `support/report.sql`. Press `3` in navigation mode and use `↑` or `↓`, then `Enter`, or click a tab. Press `z` in **Queries** to see more of a long path.

A prefix such as `#2` identifies the tab by its position when a path is shortened or the same file is open on multiple connections. Closing a tab or using **Save As** updates the labels automatically.

Radverk preserves LF and CRLF line endings when you save, run or copy SQL, even when both occur in one file. When you paste SQL or insert a saved snippet from **F3 → Snippets**, Radverk keeps the incoming line endings so multiline strings retain their values. Press `Ctrl+Z` to undo the insertion in one step.

`Enter` uses the first line ending in the file when you opened it. New files and files without a line break use LF.

## Complete and edit SQL

Press `Ctrl+Space` after a table alias and a dot to see column suggestions. Move with `↑` and `↓` and accept with `Tab`. After `JOIN`, type a space for suggestions based on foreign keys. Use `Esc` to dismiss the list and again to return to navigation.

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

### Edit and save

Use `Ctrl+F` to find and replace, `Ctrl+K` to comment lines and `Ctrl+Z` to undo. Undo keeps the last 100 edits. After very large replacements, Radverk drops the oldest edits to keep the history within 64 MiB. Press `Ctrl+S` to save or `Ctrl+G` to save a copy. Use `h` in navigation mode to reopen a statement from history for review.

## Manage a transaction

On a live connection, use `F12` to begin a transaction in the active tab. Run statements in that same tab. Use `F12` again to choose **Commit** to keep changes or **Rollback** to discard them. Review the target and transaction state before confirming. Cancelling a statement with `F6` does not roll back earlier work.

## Check T-SQL syntax while editing

With the matching [SQL helper](https://github.com/jnordlund/radverk/tree/main/tools/sql), Radverk checks the active tab locally after a 400 ms pause, including in the offline demo. It never connects to SQL Server for this check, resolves object names or blocks execution. For a source build, build the helper from the same checkout.

- Look for a red **!** in the gutter and an underline at the reported column. Focus **Query** to see the error count, line and column. Click **Syntax** for the full ScriptDom message.
- Click **!** to jump to a line's first error. Use `Alt+N` and `Alt+P` or the **›** and **‹** buttons to move through errors. Server errors remain in **Messages** with their own `F4` shortcut.
- Choose **Disable live syntax checks** in `Ctrl+P` to turn checks off for this session. Click **Syntax off** to resume. If **Syntax unavailable** appears, editing still works. Install or update the helper and toggle checks off and on to retry.

`F7` keeps consecutive `--` and `/* … */` comments before a comma in their original order. It preserves line endings inside string literals. If Radverk cannot verify the formatted SQL, the original text stays in the editor.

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

Press `F5` to review the selected text or the whole script. Check the connection, starting database, included files and expanded SQL before pressing `y`. Every environment requires confirmation. `Esc` cancels. The reviewed text is frozen, so edits to included files take effect on the next run. A SQL Server error can leave earlier batches committed.

- **Variables** use textual substitution, including inside SQL literals. Quote values with spaces and double embedded double quotes. Names are case-insensitive. Use `:setvar Region` to remove a variable. Only definitions within the current run or selection apply. Included files share definitions in script order. Radverk never imports environment variables.
- **Files** must be regular UTF-8 files. Each `:r` path is relative to the file containing it. An unsaved tab uses the directory where Radverk started. Put paths with spaces in double quotes. Only run trusted scripts. Includes can read local files and SQL can change databases.
- **Validation** stops before sending any batch on missing variables, unreadable files, cycles or unsupported commands such as `GO 2`, `:connect` and `:!!`. Shell commands never run. Limits are 8 MiB each for total input and expansion, 200,000 output lines, 256 includes and 32 nesting levels.
- **Errors** in Messages link to the source line when SQL Server reports a direct batch location. Click the error or press `F4` to open the reviewed version of an included file. It may differ from the current file on disk.
- `F9`, `F10` and `F11` also review expanded SQL. Estimated plans require one batch. Formatting and running the current statement (`F7` and `F8`) are unavailable in this mode. SQLCMD runs are omitted from query history to keep included contents and variable values out of local history.
