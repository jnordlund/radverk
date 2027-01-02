# Write and run SQL

<a id="sql-editor"></a>

| Task | Default keys |
| --- | --- |
| Focus Query and start editing | `4`, then `Enter` |
| Run selection or script | `F5` |
| Request cancellation | `F6` |
| Format SQL | `F7` |
| Run current statement | `F8` |
| Request suggestions | `Ctrl+Space` |

Formatting and current statement detection need the [SQL helper](advanced-installation.md). See [editing and snippets](editing.md), [files and tabs](files.md), [transactions](transactions.md), [SQLCMD](sqlcmd.md) and [syntax and formatting](formatting.md).

## Try editing in the demo

**Offline demo** · **Try it yourself** — Replace the SQL in active.sql and press F5. Results clears the previous rows and explains which queries the demo supports.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/query-1.webp"><kbd>4</kbd> Check active.sql and the DEV / Demo target in Query</a></li>
  <li><a href="assets/query-2.webp"><kbd>Enter</kbd> Start editing</a></li>
  <li><a href="assets/query-3.webp"><kbd>Ctrl+A</kbd> Select the sample SQL</a></li>
  <li><a href="assets/query-4.webp"><kbd>Type</kbd> Type SELECT 42 AS Answer; and look for SQL Changed above the grid</a></li>
  <li><a href="assets/query-5.webp"><kbd>F5</kbd> Check that Results says the demo supports only sample queries</a></li>
</ol>
</div>

After scrolling sideways in a long line, press `Ctrl+A` and paste a short query. If the replacement fits, Query shows it from the first character. Check the text before pressing `F5`. Use `Ctrl+Z` to undo the replacement.

A `*` on a query tab means its text or line endings differ from the saved version. Undoing all changes clears the marker. If you type while Radverk saves, the marker stays until you save the newer edits.

In color terminals, highlighting follows nested `/* ... */` comments and multiline strings even when the opening delimiter has scrolled out of view. Names such as `[Order]` and `"Select"` use the normal text color.

The demo uses fixed data. Press `Esc`, then `2` and `v` to open a table preview. Press `F5` to simulate the same 100-row query again. The separate `wide.sql` example streams up to 10,000 rows. To run your own SQL, [connect to a test database](connections.md). There, `SELECT 42 AS Answer;` returns one row with the value `42`.

## Run your first query

Check the environment and database beside **Run F5**. The server endpoint and profile appear alongside them or on a second line when space is tight. **PROD** appears in red. Selecting another profile in Connections leaves the current SQL tab on its original target. **To use the selected profile, press `1` for Connections and then `n`.** In **Queries** (`3`), `n` uses the highlighted tab’s connection, which can be different. Check the new tab before running SQL.

If a long name is clipped, click the environment beside Run or the source name in Results. You can also press `Ctrl+P`, type `>target` and press `Enter`. Compare the full run target, result origin and selected connection without opening a connection. Use the arrow keys to scroll and `Esc` to close.

Before pressing `F5`, check the line below **Query**.

- **Script** means the entire script will run. **Ln** and **Col** show the cursor position.
- **Selection** means only the highlighted text will run. The line numbers highlight the selected rows, even when you scroll sideways. For example, `Selection 2:1–4:1` starts at line 2, column 1 and stops just before the first character on line 4. Click **Run selection F5** or press `F5`. Narrow panels may show **Sel F5**.

Radverk asks you to review `DROP`, `TRUNCATE` and a possible `UPDATE` or `DELETE` without an outer `WHERE` in every environment. A `WHERE` inside a subquery only filters that subquery. Press `Esc` to cancel before submission. This keyword check can miss complex statements or flag harmless ones. Verify the target and affected rows yourself.

During execution, **Cancel F6** replaces Run. The line below **Query** shows the submitted scope and elapsed time for this tab. The final time stops when the query worker finishes receiving and processing the response. The grid can finish displaying queued rows a little later. Changing the selection leaves the running query alone. **Changed** means the editor has a different revision. Open **Messages** to check the submitted SQL. The running line shows the connection phase, batch number and incoming result set as space permits. Batch messages include elapsed time, the result count and bytes retained under the result budget. Set `RADVERK_NOTIFY_SECONDS` to a positive number before launch for an in-app notice when a run takes at least that many seconds. Notifications are off by default.

For a single `SELECT` that Radverk recognizes as a read, it stops the response when another row would exceed the [row or memory limit](results.md#export-loaded-rows). The grid shows **Partial**. Errors in the unread part may go unreported. Scripts with later statements keep running so a write after a large result can still take effect. Radverk also keeps reading for open transactions, diagnostic runs and SQL it cannot classify.

A statement error marks the run **Failed**. SQL Server can still execute later statements in the same batch. Check **Messages** and all result sets for their effects. Use `F4` to jump to the error. Radverk stops before sending the next `GO` batch.

Long loops with `SET NOCOUNT ON` can run without visible row counts. Use a final `SELECT` to check the result. If the driver reports a response limit or the session is lost, check committed changes on the server before retrying. Radverk never replays the batch automatically.

Click **Cancel F6** or press `F6` in the running tab to request cancellation. **Cancelling** means the request is pending. Wait for the outcome and check **Messages** and **F12 TX** before deciding what to do next. Earlier writes may still take effect.

[Connect to a test database](connections.md). In navigation mode, press `1`, check the selected profile and press `n` to open a new tab. Click in **Query**, paste this SQL and press `F5`. Check **Results** for the database name and server time.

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

<a class="moved" id="complete-and-edit-sql" href="editing.md#complete-and-edit-sql">Continue to Complete and edit SQL</a>

<a class="moved" id="wrap-lines-and-fold-a-sql-block" href="editing.md#wrap-lines-and-fold-a-sql-block">Continue to Wrap lines and fold a SQL block</a>

<a class="moved" id="expand-a-snippet" href="editing.md#expand-a-snippet">Continue to Expand a snippet</a>

<a class="moved" id="find-and-review-replacements" href="editing.md#find-and-review-replacements">Continue to Find and review replacements</a>

<a class="moved" id="edit-and-save" href="editing.md#edit-and-save">Continue to Edit and save</a>

<a class="moved" id="organize-query-tabs" href="files.md#organize-query-tabs">Continue to Organize query tabs</a>

<a class="moved" id="open-and-save-sql-files" href="files.md#open-and-save-sql-files">Continue to Open and save SQL files</a>

<a class="moved" id="recover-a-workspace" href="files.md#recover-a-workspace">Continue to Recover a workspace</a>

<a class="moved" id="review-a-close-or-exit" href="files.md#review-a-close-or-exit">Continue to Review a close or exit</a>

<a class="moved" id="manage-a-transaction" href="transactions.md#manage-a-transaction">Continue to Manage a transaction</a>

<a class="moved" id="check-t-sql-syntax-while-editing" href="formatting.md#check-t-sql-syntax-while-editing">Continue to Check T-SQL syntax while editing</a>

<a class="moved" id="review-and-format-sql" href="formatting.md#review-and-format-sql">Continue to Review and format SQL</a>

<a class="moved" id="save-and-share-a-style" href="formatting.md#save-and-share-a-style">Continue to Save and share a style</a>

<a class="moved" id="run-a-sqlcmd-script" href="sqlcmd.md#run-a-sqlcmd-script">Continue to Run a SQLCMD script</a>
