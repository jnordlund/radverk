# Editing and snippets

Press `4`, then `Enter` to edit the active query. Try these commands in a [fresh demo](getting-started.md#start-the-demo).

## Complete and edit SQL

Type a table alias followed by a dot, or press `Ctrl+Space` to open suggestions. Use `↑`, `↓` or the mouse wheel. Press `Tab` or click a row to insert it. `Esc` dismisses suggestions. A second `Esc` returns to navigation.

- Press `F2` for details and use `PageUp` and `PageDown` for long entries. `F3` previews a matching suffix at the end of the line. The preview stays outside the document until you accept it.
- Try `sod` for `SalesOrderDetail`. Direct matches come first. In a table position, look for an **AS** alternative with a short alias. After an alias and a dot, choose **All columns** to insert an explicit list.
- Column suggestions add brackets around SQL Server reserved names. For example, select **Percent** after typing `i.` to insert `i.[Percent]`. Ordinary names such as `i.Status` stay unquoted. Use brackets when typing a reserved alias yourself, as in `FROM dbo.Items AS [Plan]`.
- Column details use cached types, length, nullability, key flags and available SQL Server column descriptions. Function details show signatures. For supported built-in functions the argument hint follows the cursor as you type.
- Type a space after `JOIN` to see declared relationships. Check the full **ON** predicate, including all parts of a composite key. Options marked **via** insert two joins through an intermediate table. Check the join types before running the query.
- After `FROM` or `JOIN`, look for tables, views and sources defined in the script. In expressions, look for columns, declared variables and functions. Refresh the connection to update the cached schema. Requesting suggestions never runs your SQL.
- After `USE Sales`, suggestions use the cached schema for `Sales` on the tab’s profile, including across `GO`. If you see **Schema unavailable**, open that database in **Objects** on the same profile to load its schema, then return to the query and press `Ctrl+Space`. Match the database name exactly. Suggestions never switch the tab’s target or open a connection.

With the list closed, open **Editor tools** (`F2`) and choose **Auto suggestions** to cycle between immediate, 150 ms, 350 ms and off for this tab. Manual completion remains available.

### Complete names from the current script

Open a scratch tab in the offline demo and paste this example into **Query**. Leave the script unexecuted.

```sql
DECLARE @Minimum decimal(12, 2) = 100.00;
CREATE TABLE #Orders (CustomerId int, Amount decimal(12, 2));

WITH Totals AS (
    SELECT CustomerId, SUM(Amount) AS Total
    FROM #Orders
    GROUP BY CustomerId
)
SELECT t
FROM Totals AS t
WHERE t.Total >= @Minimum;
```

1. Put the cursor after `t` in `SELECT t` and type a dot. Choose **Total** with `↓` and `Tab`. The CTE exposes `CustomerId` and `Total`. Its input column `Amount` stays inside the CTE.
2. Inside the CTE, shorten `FROM #Orders` to `FROM #`. Press `Ctrl+Space` and accept **#Orders**. Before `SUM`, press `Ctrl+Space` to see the temporary table’s columns.
3. Shorten the last `@Minimum` to `@Mi` and press `Ctrl+Space`. Check the declared type in the details and accept the suggestion. Press `Ctrl+Z` to undo the insertion.

A CTE belongs to one statement. An explicit column list on a CTE or derived table determines the names you can use outside it. In a correlated subquery you can refer to an outer alias unless an inner source reuses that alias. `GO` ends the scope of local variables. An explicitly created temporary table can remain available across `GO` until a `DROP TABLE` in the script.

The editor offers local suggestions while you type. With [live syntax checks](formatting.md#check-t-sql-syntax-while-editing) enabled, the matching SQL helper can refine them in the background. Basic suggestions still work with incomplete SQL or without the helper. Give calculated columns an alias to make their names available. The editor does not infer a column list from `SELECT *` inside a CTE or derived table.

### Wrap lines and fold a SQL block

Press `F2` in the editor and choose **Enable soft wrap**. Long lines continue at the **↪** marker. Up and Down move between display rows. Line numbers, syntax messages and the SQL sent to the server still refer to the original lines. Resizing the terminal changes only the display. Choose **Disable soft wrap** to return to horizontal scrolling.

To fold a block, clear the selection and put the cursor on the line containing its opening `BEGIN`, `CASE` or `(`. Choose **Fold SQL block** in **Editor tools**. The first and last lines remain visible. A **▶** in the margin marks the folded block. Choose **Expand SQL block** to show the middle lines again.

**Hidden SQL still runs with the script.** Review the whole block before pressing `F5`. Folding is a visual aid for one block per tab. Edits, a selection across hidden lines or a jump into the block expand it. These display options do not change the file or create undo entries.

### Expand a snippet

Try this in the demo with **Query** in editing mode. `Ctrl+A` selects all text in the editor, so use a scratch tab if you want to keep your SQL.

**Offline demo** · **Try it yourself** — In Query, press Enter and Ctrl+A. Expand sel and check that the editor contains SELECT * FROM.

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
