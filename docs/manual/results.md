# Results

## Check where the rows came from

**From** identifies the recorded environment, database and server. Click the source to see the full details. **Row 3 of 100** means the cursor is on the third row of the current result set or preview page. The count follows your local filter. **Partial** warns that loading stopped before all rows arrived.

**SQL Changed** means the rows belong to an earlier revision of the SQL. Click **SQL Changed** to see the submitted SQL in **Messages**. If a level filter is active, press `f` until **All** appears. You can [review and copy an individual error](editor.md#review-run-messages) or click **Results** to return. Your draft, selected cells and column widths stay in place.

In a fresh demo, press `4`, `Enter` and `Ctrl+A`. Replace the sample with `SELECT TOP (3) Id, FirstName, LastName, City FROM dbo.Users;` and press `Esc` without running it. Press `5` to focus **Results**, then `Shift+↓` to select two cells. Press `m` to check that **Messages** still shows `TOP (100)`. Scroll vertically or horizontally over **Messages**, then press `m` again to return to the same selection. The demo always uses sample rows.

A batch can change databases or reference several sources. **Mixed** shows the recorded database context of the selected result set or the starting context for messages. It cannot identify every table the batch read. Treat **Source unconfirmed** or **Unknown database** as a reason to check the script and connection before using the output.

**Offline demo** · **Try it yourself** — In active.sql, change TOP (100) to TOP (3) without running. Compare the editor with Messages.

<div class="walkthrough">
<ol>
  <li><a href="assets/changes-4.webp"><kbd>Edit</kbd> Change the query to request three rows. SQL Changed appears above the old results</a></li>
  <li><a href="assets/changes-6.webp"><kbd>Esc → 5</kbd> Leave the draft unexecuted and focus Results</a></li>
  <li><a href="assets/changes-7.webp"><kbd>Shift+↓</kbd> Check the 2 × 1 selection in the grid</a></li>
  <li><a href="assets/changes-8.webp"><kbd>m</kbd> Compare TOP (100) in Messages with TOP (3) in Query</a></li>
  <li><a href="assets/changes-9.webp"><kbd>m</kbd> Return to the same selection in Results</a></li>
</ol>
</div>

## Filter loaded rows

Start with the original active.sql tab in a fresh demo. Watch the Results count change to **17/100 rows** as you filter for Stockholm. It filters the rows already in memory.

**Offline demo** · **Try it yourself** — Start with active.sql. Filter for Stockholm and check for 17 of 100 rows.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/filter-1.webp"><kbd>Esc</kbd> Close Row detail</a></li>
  <li><a href="assets/filter-2.webp"><kbd>/</kbd> Open the local filter</a></li>
  <li><a href="assets/filter-3.webp"><kbd>Stockholm</kbd> Type the city name</a></li>
  <li><a href="assets/filter-4.webp"><kbd>Enter</kbd> Apply the filter</a></li>
</ol>
</div>

[Find invoice 501 in the browser simulator](https://radverk.dev/keyboard/).

A filter searches hidden columns too. **hidden match** appears when at least one row needs a hidden column to match. For example, hiding column 2 and filtering with `:2 = Anna` shows the warning if any rows match. If every matching row also satisfies a complete `||` alternative using visible columns alone, the warning stays off. Press `v` to review hidden columns. Exports still include only visible columns.

Local sorting compares numeric values across types in a `sql_variant` column. Local text and GUID order can differ from SQL Server collation and GUID ordering. Use `ORDER BY` in a query or `o` in a live preview for server order.

Press `Esc` to clear the local filter. If **Row detail** is visible, the first `Esc` closes it. If no rows match, one `Esc` or a click on **Clear filter** restores the rows and reopens any previously open detail.

With **Results** focused, `s` sorts loaded rows. In a live table preview, `f` filters and `o` sorts on the server. Click ◀ or ▶ to change the comparison or sort direction. You can also use `←` and `→` or `Shift+Tab` and `Tab`. Use `↑` and `↓` to select an existing rule. Review the rules before applying them. Use `[` and `]` to change pages, or to switch result sets after running a script.

### Combine local conditions and sort keys

You can sort while rows are arriving. Radverk updates the order once per refresh and keeps the cursor and range endpoints on the same rows, even when new rows sort ahead of them.

Use the original column number in **v Columns**. Moving or hiding a column preserves its number. In the local `/` filter, enter `:2 starts Sa && 1 between 1,10 || 3 null`. This matches rows where column 2 starts with Sa and column 1 is in the inclusive range, plus rows with SQL NULL in column 3.

- Operators are `contains`, `starts`, `=`, `!=`, `>`, `<`, `between`, `in` and `null`. Use commas for lists and ranges. Empty text and SQL NULL are different.
- For numbers, `=`, `!=` and `in` use the same numeric comparison as `between`. For example, `:1 = 61.00` matches the integer 61. An invalid numeric operand cannot match a number, even with `!=`. For text, `61` and `61.00` remain distinct. Use `contains` or `starts` to search the text representation of a number.
- Use spaces around `&&` and `||`. AND groups are evaluated before OR. Use `:!` for case-sensitive terms and `::` to search for text starting with a colon. Local conditions never become server SQL.
- Click a column header or press `s` for one sort key. Shift-click another header or press `S` to add a key. Repeat to reverse that key. The arrows show direction and priority. A plain click starts a new sort.

### Reuse local filters

Open `/` in Results. Use `F2` to name the draft and its current sort keys, then press `Enter` to save. `F3` cycles saved combinations and `F4` cycles the last 12 local views. Press `Enter` to apply or `Esc` to cancel. `F5` immediately undoes the last applied local change. Up to 32 named filters stay in memory with this result. A new result starts with an empty list.

Right-click a cell or press `M` in Results and choose **Remove column filter** to review the remaining local rules. This removes every condition on that column and drops any empty OR groups. Other conditions and sort keys stay in place. Press `Enter` to apply or `Esc` to cancel. To undo, press `/` then `F5`. **Clear local filter** clears all local conditions, including a free-text search.

Right-click a cell to draft an exact match, exclusion, substring or comparison. Review the rule before applying it. Values that contain rule separators or control characters cannot be used directly. `F6` copies a SQL draft for column rules and sort keys. Free-text searches cannot be converted. Review data types, string comparisons and database collation before using it. None of these actions sends a query.

## Adjust column widths

Columns start compact. As you widen the terminal, columns with clipped values share the extra space until they fit or reach 60 character cells. Long text shows both ends around an ellipsis. Press `Enter` for the whole value. Copying and exporting use the full value.

Drag a column divider or press `-` or `+` to set a width. Double-click the divider or press `a` to fit the loaded values. Both methods set a manual width that survives sorting, filtering, resizing and paging through the same preview. To restore automatic sizing, press `v` then `r`. This also restores the original column order and shows hidden columns. Pinned columns stay pinned.

In `v`, use `/` to search by name or type and `F2` to cycle through all, hidden and pinned columns. Mark several columns with `m`. Use `p` to pin them, `Space` on a marked column to change visibility, or `o` to show only marked columns. Press `w` for a width of 5–60 cells, `t` for header width, `a` for loaded content, or `F3` to fit all. Use `u` to undo the last layout change. Save a named layout with `s` and load it with `l`. Layouts stay in memory for this result and its matching preview pages.

Changing column visibility clears a multi-cell selection. If the active column is still visible, its cell stays selected. Otherwise, the next visible column to the right becomes active, or the nearest one to the left if there is none to the right. Select a new range before copying or exporting multiple cells. The **hidden match** warning updates when you show or hide columns.

## Inspect and copy

SQL Server can split a long `FOR JSON` or `FOR XML` document across many rows. Radverk joins the chunks in each result into one cell. For example, run `SELECT name FROM sys.objects ORDER BY name FOR JSON PATH`, select the cell and copy it to get the JSON array. The row and byte limits still apply to the incoming chunks. If you see **Partial**, the copied document may be incomplete.

In row detail, use `R` to switch between raw and formatted text. Use `H` to hide empty strings and SQL NULL. The selected field stays visible as you move between rows. Formatted view labels whitespace explicitly. Copying continues to use the underlying value.

Move with the arrow keys or click a cell. If your terminal supports horizontal scrolling, each horizontal wheel step over the grid moves the cursor one visible column. A vertical step moves it three rows.

Press `Enter` to see the row with types and full values. Scroll details with `Alt+↓` and `Alt+↑`. Press `Enter` again to go back.

Drag across cells or use `Shift+Arrows` to select a range. Check the size below the column headings before copying. **2 × 3 selected** means two rows and three columns, including any selected cells scrolled out of view. The active cell is bold and the other selected cells are underlined. Click a single cell to clear the range.

To turn off color for one session, start Radverk with `NO_COLOR=1 radverk`. The selection still uses bold and underline if your terminal supports them.

Press `y` to copy as tab-separated text or `=` to sum selected numbers. Pin a column with `p`, fit it with `a` or use `v` to hide and reorder columns.

Inside **Row detail**, click a field heading or use the arrow keys. Press `G` to find the next visible field by name or original value, ignoring case. A match selects just that cell, even in expanded view. Press `y` to copy it or choose **Selection only** when exporting. If no field matches, the previous selection stays intact.

`P` pins the field above other fields in the inspector independently of grid pins. `Z` expands the selected value across Results. Press it again to restore the previous layout. `H` hides empty fields except the current one. `R` switches between original text and formatted JSON.

Right-click in Results or use `M` for copy choices. `N` copies the field name, `Y` the original value and `B` both. `J` copies the row as a JSON array with one object, `C` as CSV with headers and `I` as an INSERT template. These row copies use all visible grid columns, including empty ones, even with one value expanded. Hidden columns are excluded. Review the placeholder table, column names and data types before using the template. Copying never runs SQL.

## Sum a range

Start with the [Accounts preview](objects.md#preview-a-table) open in the split view and the first **Id** cell selected. The first three balances are 53, 106 and 159. Check their total without writing another query.

**Offline demo** · **Try it yourself** — Preview Accounts in split view. Select the first three balances and check for 318.

<div class="walkthrough">
<ol>
  <li><a href="assets/sum-4.webp"><kbd>→</kbd> Move from Id to Account</a></li>
  <li><a href="assets/sum-5.webp"><kbd>→</kbd> Select the first Balance value</a></li>
  <li><a href="assets/sum-6.webp"><kbd>Shift+↓</kbd> Include the second balance</a></li>
  <li><a href="assets/sum-7.webp"><kbd>Shift+↓</kbd> Include the third balance</a></li>
  <li><a href="assets/sum-8.webp"><kbd>=</kbd> Check the total of 318</a></li>
</ol>
</div>

The summary counts numeric cells and shows how many NULL and non-numeric values it skipped. Press `Esc` to close it.

## Hide a column before export

In the demo, close **Row detail** with `Esc`. With **Results** focused, `v` opens **Columns**. Hiding a column removes it from the grid and the export. It leaves the database unchanged.

**Offline demo** · **Try it yourself** — Start in active.sql with Row detail closed. Hide LastName and check that three columns remain.

<div class="walkthrough">
<ol>
  <li><a href="assets/columns-2.webp"><kbd>v</kbd> Open Columns in Results</a></li>
  <li><a href="assets/columns-3.webp"><kbd>↓</kbd> Select LastName</a></li>
  <li><a href="assets/columns-4.webp"><kbd>Space</kbd> Hide LastName</a></li>
  <li><a href="assets/columns-5.webp"><kbd>Esc</kbd> Check the three visible columns</a></li>
</ol>
</div>

Drag a column name onto another in the same pin group to move it. Use the arrow keys for the same change and `u` to undo. A warning appears when pins take up more than half the terminal. Right-click a grid header for **Hide current column**, **Copy column name**, pinning, fitting, sorting and **Columns**.

In **Columns**, press `s` to name a layout for the current result and `l` to load it. `F4` remembers the current arrangement across restarts for this table or saved query file. It applies on completion when the profile, server, database, object or path, result number and ordered column names and types match. `F5` forgets the saved choice without changing this grid. If you change your mind while **Saving…** is visible, the last choice takes effect when the status reads **Saved**.

In the demo, open a saved query file, hide a column and press `F4` in **Columns**. Wait for **Saved**, press `Esc`, then run the file again with `F5`. The column stays hidden for the same demo target and matching result schema, even after a restart.

For live results, Radverk uses the profile recorded at execution and the database context of the selected result set. A later `USE` does not change this match. If the source is unconfirmed, Radverk skips automatic layouts and disables remembering and forgetting for that result. After upgrading, press `F4` again to remember each live layout. Earlier fingerprints cannot identify the database of an individual result reliably.

The local file stores a fingerprint and presentation settings, not query text or values. Hidden columns remain excluded from export.

To restore just that column, open **Columns** again and toggle its checkbox. Press `r` in that dialog to reset visibility, order and widths together. Pinned columns stay pinned. Use `p` to unpin them.

## Follow a relationship

In a live table preview, select one row and press `l`. In **Related rows**, press `/` to search by table or mapped column and `F2` to switch between all, parents and children. Press `Esc` to clear the search. Use the arrows to select a relationship. A masked, encrypted or NULL key cannot be followed.

- Press `p` or `F3` for up to five matching rows. The compact view shows up to six columns and shortens long values. Press `F4` to count all visible matches on the server. These are separate reads on the source tab's connection profile. Changing the selection or closing the dialog cancels a pending read. Zero visible rows can also reflect access restrictions.
- Click a relationship or press `Enter` to open a separate read-only preview. Press `b` to return to the source selection, sort and filters. Reopen **Related rows** to click an earlier tab in the path or use `F7` and `F8` to move along the path and `F9` to go there.
- In this dialog, `F5` creates a JOIN for the selected relationship. `F10` joins the open path from the first source through the current tab. Both open an unsaved SQL tab with all key pairs and a limit of 100 rows. The template omits row values and filters. Review it before running it yourself. A closed source tab or a refreshed schema can invalidate the path.
- `F6` copies the related preview SQL **including the selected key values** to the clipboard. Text keys retain tabs and line breaks through `NCHAR` expressions. Manual filters still accept a single line. Legacy `datetime` keys and exports use SQL Server millisecond precision.

## Review a change or export rows

- **Preview a table** — Press `v` on a table or view in **Objects** to preview it.
- **Edit a cell** — Open a table preview from **Objects** and press `e` on an eligible cell. Review the row and proposed change before confirming. Results from your own SQL are read-only in the grid.
- **Export rows** — In **Results**, press `x` and enter `~/report.csv`, `~/report.json` or `~/report.xlsx`. The file includes visible columns and filtered rows in their current order. A preview exports only the current page. In CSV files, text and column names that start with `=`, `+`, `-`, `@`, a tab or a carriage return get a leading `'` so spreadsheets treat them as text, not formulas. Numbers are unchanged. Use JSON or Excel to keep text exactly. If the file changed or another Radverk session is replacing it, review the destination and export again or choose a new path.

Press `x` and `Enter` to use the suggested dated CSV name in your home folder, or type another path. The estimate samples up to 16 rows and 128 columns. Actual sizes vary with quoting, JSON keys and workbook compression. A partial result stays partial.

- `F3` cycles comma, semicolon and tab. `F4` toggles headers and `F5` toggles the UTF-8 byte order mark for CSV. `F6` switches between indented and compact JSON. Excel freezes the header, adds an autofilter for non-empty results and samples column widths.
- `F7` selects one of three local profiles. `F8` replaces that profile with the current CSV and JSON options. `F9` loads it. Profiles store no paths, selections, SQL or values. The path extension selects the file type.
- While writing, press `Esc` in the workspace or click **Cancel** in the status bar to request cancellation. Radverk checks between rows and before publishing the temporary file. An already completed export stays on disk.

If an export path contains a tab, line break or other control character, Radverk rejects the entire paste and keeps the previous path. Edit the path or press `Ctrl+U` to clear it before trying again.

If the file already exists, press `y` to replace it or `Enter` to keep it. If another program creates the file while the export runs, Radverk keeps that file and reports the conflict. For **Permission denied**, choose a writable folder. For **File or directory not found**, create the destination folder first.

SQL Server 2025 `vector` values appear as text such as `[0.5,-1.0,2.25]` in queries and table previews. JSON exports store that text as a string and SQL NULL as `null`. To convert a vector to text in SQL, use `CONVERT(nvarchar(max), [embedding])` with your column name.

Check for **Partial** before relying on an export. A query normally loads up to 10,000 rows per result. `F11` **runs the SQL again** after review and raises the limit to 100,000 rows for that run. Both modes have a 64 MiB limit per run.

For an eligible live table preview, `i` opens a new row and `Delete` proposes deleting the current row. Review the target and values with `Enter`. Confirm a reviewed change with `y` or cancel with `Esc`. For CSV files, distinguish appending rows in Results from [creating a table in Objects](database-tools.md#create-a-table-from-csv).

### Export a selection or trace a difference

Select a rectangle in Results, press `x`, then `F2` for **Selection only**. Check the dimensions, filter and **Partial** warning. For example, **1 row × 2 columns** means two cells on the same row. The next line shows the row number or range in the current view. The file contains just those visible cells in their current order, plus headers. CSV keeps spreadsheet formula protection. Press `F2` again to export the whole visible view.

To compare loaded results, press `d` in Results. A query needs a result set on each side. A SELECT that returns zero rows still counts. A batch that produces only messages or a row count cannot be compared. Only visible columns and filtered rows on the current pages are compared. In **Compare Data**, check the recorded profile and database for each side. **Mixed** marks a batch that may involve several sources. **Source unconfirmed** means that the original context is unavailable. Verify the script before relying on the comparison.

Choose B or press `F2` to swap sides first. On the key screen, use `Space` to select keys. Matching names are paired automatically. Use `F2` on each field to cycle through visible B columns. Map each exactly once. Hide extra columns before opening the comparison.

- `F3` ignores case, `F4` trims surrounding whitespace and `F5` ignores absolute differences up to 0.001 between numbers of the same type. Keys always match exactly. `F8` saves one local preset with mappings, keys and these options. `F9` restores it only for matching column names, types and positions on both sides.
- In the report, `F2` cycles differences, changed, only A, only B and identical rows. Type `/` and a search term, then press `Enter`. Clear the term to reset the search. Counts describe the full comparison. Numeric changes use B minus A and divide by the absolute value of A for percentages. A zero baseline shows **n/a**.
- Press `x` in the report and enter a new CSV, JSON or XLSX path to export the current matches with keys and differences (up to 16 MiB of detail text). No existing file is replaced.

Check **Partial** for each side before pressing `Enter`. A partial result or batch can omit matches. **Only A**, **Only B** and an empty difference list apply only to the loaded data. Export never fetches missing rows or additional pages.

Comparison files keep **Status** and **Keys and differences** as the first two fields. **Scope A** and **Scope B** show visible and loaded row counts, visible and total column counts, and any limits such as a filter, a single preview page or partial data. **Report view** records the status filter, whether search was active and the number of matches. Search terms and filter values are omitted from this metadata. With zero matches, the file contains one **Scope** record with no difference details. Exclude that record when counting matches.

In **Compare Data** (`d`), press `a` or `b` to return to the corresponding original row. A duplicate key stops comparison. Jump to the indicated side to inspect the first duplicate, or add another key column and retry.

### Review several fields on one row

Double-click an editable cell to open its draft. Read-only cells still open row detail. Press `D` to start an insert from the selected row when inserts are allowed. Only visible, supported input fields are copied. Provide any required key yourself. Generated columns stay under SQL Server control.

In an edit or insert draft, `F2` toggles a bit value. `F3` resets the whole draft to the original row or insert defaults.

During review of an update or insert, press `F6` or click **SQL template** to copy the statement to a new unsaved **Row SQL** tab in the background. Radverk returns to the same field with your draft intact. Press `Enter` to review again before confirming with `y`, or press `Esc` twice to discard changed input. You can then switch to **Row SQL**. For a delete, `F6` switches directly to the new tab and cancels the delete review. Templates contain placeholders without parameter values. Creating one never runs SQL or saves a file.

In a complete table preview press `e` on an editable value. Use `Ctrl+U` to clear it or `Ctrl+N` to toggle NULL. Press `Tab` or `Shift+Tab` to validate and move between visible editable fields. Use `Ctrl+Z` to restore the current field. The other changes stay in the draft.

To fill a foreign key, first select a row in one open preview of the referenced table on the same connection. Return to the child table, edit a foreign key field and press `F4` (**FK**). This replaces the draft values for the whole key. Show every part of the key in both previews and make sure the child fields are editable. If any part is hidden, **FK** leaves the entire draft unchanged. Press `v` in Results to show hidden columns before editing. Protected or ambiguous relationships are unavailable.

Press `Enter` to review the destination, key, old and new values and parameterized SQL. Scroll to check every field. `Esc` discards the whole draft. Only `y` in the review submits the update. A changed row blocks the write. Reload before trying again. After submission, wait for the outcome. If it is unknown, check the server before making another change.
