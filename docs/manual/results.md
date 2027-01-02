# Results

## Check where the rows came from

| Indicator | What to check |
| --- | --- |
| **From** | Click for the recorded environment, database and server. |
| **Row 3 of 100** | Position after local filtering within this result or preview page. |
| **Partial** | Loading stopped early. Rows may be missing. |
| **SQL Changed** | The editor has changed since the last run. Click to see the submitted SQL in **Messages**. Press `f` until **All** appears, [inspect errors](editor.md#review-run-messages) or press `m` to return with your selection intact. |
| **Mixed** | The database shown is the selected result’s context or the starting context for messages. A batch can read other databases. |
| **Source unconfirmed** or **Unknown database** | Verify the script and connection before using the output. |

**Offline demo** · **Try it yourself** — Press `4`, `Enter` and `Ctrl+A`. Replace the query with `SELECT TOP (3) Id, FirstName, LastName, City FROM dbo.Users;` and press `Esc` without running it. Press `5` then `Shift+↓` to select two cells. Press `m` to compare the submitted `TOP (100)` with the draft.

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

`/` filters only rows already in memory. While **Filtering…** is visible, you can navigate the previous view. Sorting during the search applies the filter and sort keys together. Hiding, showing or resetting columns keeps the pending filter. Press `/` to revise the pending search and `Enter` to replace it, or press `Esc` in Results to cancel the pending filter and sort. Wait for the new view or cancel before exporting.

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

**Hidden columns are searchable.** **hidden match** means at least one row needs a hidden column to match. For example, `:2 = Anna` can match hidden column 2. A complete visible alternative can satisfy the filter without a warning. Review columns with `v`. Exports exclude hidden columns.

- **Local** — `s` sorts loaded rows. Numeric `sql_variant` values compare across types. Text and GUID order may differ from SQL Server. `Esc` closes row detail first, then clears the filter. With no matches, **Clear filter** or one `Esc` restores rows and any open detail.
- **Server** — Use `ORDER BY` or, in a live preview, `f` to filter and `o` to sort. Choose a rule with `↑ ↓` and adjust it with ◀ ▶, `← →` or `Shift+Tab` and `Tab`. Review before applying. `[` and `]` switch pages or script result sets.

### Combine local conditions and sort keys

Find original column numbers in **v Columns**. They survive moves and hiding. In `/`, try `:2 starts Sa && 1 between 1,10 || 3 null`. This matches the first two conditions together (inclusive range) or a NULL in column 3.

- Use `contains`, `starts`, `=`, `!=`, `>`, `<`, `between`, `in` and `null`. Separate lists and ranges with commas. Empty text differs from SQL NULL.
- Numeric comparisons match `61.00` to 61. Invalid operands never match numbers, even with `!=`. Text preserves the distinction. Use `contains` or `starts` for a number’s text representation.
- Surround `&&` and `||` with spaces. AND precedes OR. Use `:!` for case sensitivity and `::` for a literal leading colon.
- Click a header or press `s` for a single sort. Shift-click or press `S` to add a key. Repeat to reverse. Arrows show priority and direction. As rows arrive, they join the sorted view on each refresh. Rows with equal sort keys keep their arrival order. The cursor and range endpoints stay on their rows.

### Reuse local filters

In `/`, press `Enter` to apply or `Esc` to cancel. No query runs.

| Key | Action |
| --- | --- |
| `F2` then `Enter` | Name and save the filter and sort keys. Up to 32 stay in memory for this result. |
| `F3` / `F4` | Cycle saved combinations / the last 12 views. |
| `F5` | Undo the last applied local change immediately. |
| `F6` | Copy draft SQL for column rules and sorting. Free text cannot convert. Review types, comparisons and collation. |

Right-click a cell or press `M` to draft a comparison. Rule separators and control characters cannot be used directly. **Remove column filter** drops that column’s conditions and empty OR groups, preserving sort keys. **Clear local filter** also clears free text.

## Adjust column widths

Drag a divider or use `-` and `+`. Double-click or press `a` to fit loaded values. Manual widths survive sorting, filtering, resizing and preview paging. Automatic widths share spare space up to 60 cells. An ellipsis affects only display.

Open **Columns** with `v`.

| Task | Keys |
| --- | --- |
| Find columns | `/` for name or type, `F2` for all, hidden or pinned. |
| Group changes | Mark with `m`. Use `p` to pin, `Space` on a mark to toggle visibility or `o` to show only marked columns. |
| Fit widths | `w` for 5–60 cells, `t` for header, `a` for content, `F3` for all. |
| Undo or reset | `u` undoes the last successful change, even after a rejected attempt to hide the last visible column. `r` restores widths, order and visibility. Pins stay. |
| Save or load | `s` and `l` manage named layouts in memory for this result and matching preview pages. |

**Reselect ranges after hiding or showing columns.** The active cell stays if visible, otherwise focus moves right or, if necessary, left.

## Inspect and copy

Click or use arrows to move. A wheel step moves three rows vertically or one visible column horizontally. Drag or use `Shift+Arrows` for a range. **2 × 3 selected** includes offscreen cells. Click once to clear. The active cell is bold and others underlined, even with `NO_COLOR=1 radverk` on supported terminals.

Press `Enter` to open or close **Row detail**. Click a field or use arrows. Scroll with `Alt+↓` or `Alt+↑`. For large text values, the selected field can appear while Radverk prepares the full row. Formatted JSON may take longer. Copy and search use the complete value.

| Task | Keys |
| --- | --- |
| Search detail | `G` finds the next visible name or original value, ignoring case. A match selects only that cell. |
| Adjust detail | `P` pins a field independently of grid pins. `Z` expands or restores it. `H` hides empty strings and NULLs except the current field. `R` toggles raw and formatted text. |
| Copy a selection | `y` copies original values as tab-separated text. `=` sums selected numbers. |
| Copy a field | Right-click or use `M`. `N` copies the name, `Y` the original value and `B` both. |
| Copy a row | `J` for a JSON array, `C` for CSV with headers or `I` for an INSERT template. All visible columns count, including empty ones. Check the placeholder table, column names and types before running a template. |

In an INSERT template, binary values appear as hexadecimal literals such as `0x00FF10`. Text that looks like the same value stays quoted as `N'0x00FF10'`. Empty binary data is `0x` and SQL NULL is `NULL`.

Radverk joins SQL Server’s `FOR JSON` or `FOR XML` chunks into one cell per result. Incoming chunks count toward row and byte limits. **Partial** means the copied document may be incomplete.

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

Try hiding a column in a saved demo query. Press `F4` in **Columns**, wait for **Saved**, then `Esc` and `F5`. The layout survives restart for the same target and matching schema.

Live layouts use the recorded profile and result set’s database, even after a later `USE`. Unconfirmed sources disable automatic layouts, remembering and forgetting. Only a fingerprint and display settings are stored. Toggle a checkbox to restore one column or press `r` to reset all except pins.

## Follow a relationship

Select a live preview row and press `l`. Search by table or mapped column with `/`. `Esc` clears the search. `F2` cycles all, parents and children. Choose with arrows. Masked, encrypted and NULL keys cannot be followed.

- `p` or `F3` previews up to five rows and six columns. `F4` counts visible matches. Both read separately using the source profile. Changing selection or closing cancels pending reads. Permissions may hide matches.
- Click or press `Enter` for a read-only preview. `b` returns with filters, sort and selection intact. Reopen **Related rows** and click a path tab or use `F7`, `F8` and `F9` to navigate.
- `F5` drafts a JOIN for one relationship. `F10` drafts the open path. Check the unsaved SQL before running. It includes all key pairs and a 100-row limit, omitting values and filters. Closing tabs or refreshing schema can invalidate paths.
- `F6` copies preview SQL **including key values**. `NCHAR` preserves tabs and line breaks. Manual filters are single-line. SQL Server `datetime` keys and exports use millisecond precision.

## Review a change or export rows

In **Objects**, press `v` on a live table. Select one cell and press `e`. Use `Ctrl+U` to clear the value or `Ctrl+N` to toggle SQL NULL. Press `Enter` to review the key and changes, then `y` to update or `Esc` to cancel. Use `i` to insert or `Delete` to propose deletion. **Views and your own SQL results are read-only in the grid.**

### Which cells can I edit?

Use a complete preview of a table with a primary key and permission to update the selected column. The key must use supported types. Keys, computed columns, identity columns and other generated values are read-only. Hidden, masked, encrypted or FILESTREAM columns block editing. The editor accepts single-line values up to 8,192 bytes.

| SQL Server type | Input |
| --- | --- |
| `tinyint`, `smallint`, `int`, `bigint`, `bit`, `uniqueidentifier` | An integer in range, `0` or `1` for a bit, or a UUID |
| `char`, `varchar`, `nchar`, `nvarchar` | Text within the column length. Radverk checks the target encoding for `char` and `varchar` and rejects lossy conversions. |
| `decimal`, `numeric`, `money`, `real`, `float` | Use a decimal point. Respect the precision and scale, for example `12.50` for `decimal(5,2)`. |
| `date`, `time`, `datetime`, `datetime2` | Use `2026-03-04`, `14:15:16` or `2026-03-04 14:15:16.1234567` for `datetime2(7)`. Legacy `datetime` accepts milliseconds ending in 0, 3 or 7. |

Radverk checks the original `rowversion` if available. Otherwise it compares every stored, noncomputed column with the preview. A table with `CreatedAt datetime2` works without `rowversion`. An unsupported type such as `xml` requires `rowversion` to edit other columns. If someone changed the row, reload with `r` and review it again.

An **AFTER UPDATE** trigger can change other data. Radverk warns in the review, checks the key and edited values after the trigger runs and rolls back if they differ. **INSTEAD OF UPDATE** triggers and triggers Radverk cannot verify block editing. INSERT and DELETE triggers block their respective operations. A referencing foreign key also blocks deletion.

### Export loaded rows

Appending CSV rows differs from [creating a table](database-tools.md#create-a-table-from-csv).

**Before export**, check **Partial**, filters and visible columns. Only loaded rows in current order and the current preview page are included. The usual limit is 10,000 rows per result. **F11 runs the SQL again** after review for up to 100,000 rows. Both runs have a 64 MiB limit each.

Press `x` in Results. Check the row and column counts and any **Partial** warning. Press `F2` or click **Use selection** to export just the selected cells. Press `Enter` to accept the **Suggested path** for a dated CSV in your home folder, or type or paste a different path. `Ctrl+U` restores the suggestion. For long paths, use `↑` and `↓` or the mouse wheel to inspect the full name. The extension sets the format, marked with **›**. An unsupported extension keeps the path open for correction. The size estimate samples up to 16 rows and 128 columns before formatting.

| Extension | Options |
| --- | --- |
| `.csv` | `F3` cycles comma, semicolon and tab. `F4` toggles headers and `F5` the UTF-8 byte order mark. |
| `.json` | `F6` switches between indented and compact. SQL NULL becomes `null`. SQL Server 2025 `vector` values remain strings. Use `CONVERT(nvarchar(max), [embedding])` for SQL text. |
| `.xlsx` | Frozen header, sampled widths and an autofilter for nonempty results. |

JSON exports and rows copied with `J` use a unique key for each column. The first occurrence of each alias keeps its name. Unnamed columns use `column_N` based on their position in the export. Radverk adds a numeric suffix when a key would conflict with an alias or another generated key.

CSV prefixes text and headers starting with `=`, `+`, `-`, `@`, a tab or carriage return with `'` for spreadsheet safety. Numbers stay unchanged. Choose JSON or Excel for exact text.

- **Preset** saves CSV and JSON options. `F7` cycles through three local slots, `F8` saves to the displayed slot and `F9` loads it.
- Use an existing writable folder. A rejected paste leaves the path unchanged. Edit it or press `Ctrl+U` before exporting.
- If Radverk cannot write the file, **Export result** reopens with the path, format settings and scope. Correct the path, check the dimensions and press `Enter` to retry. If you started another action during export, Radverk shows the error without interrupting you. Press `x` to reopen export and `F2` for **Selection only**.
- **Existing file** — `y` replaces it, `Enter` keeps it. If the destination changes or another session is writing, review the conflict or choose another path.
- **Cancel** or `Esc` requests cancellation between rows or before publication. Completed exports remain on disk.

### Export a selection or trace a difference

Press `x` then `F2` for **Selection only**. Check dimensions, row range, filter and **Partial**. Export includes visible selected cells and headers. CSV formula protection still applies. `F2` again restores whole-view export.

Wait for **Filtering…** to finish on the current result, then press `d` for **Compare Data**. Both sides need result sets (zero rows is valid). If B shows **Filtering…**, wait for its row count before pressing `Enter` or swapping sides with `F2`. You can also choose another result. Check each source, including **Mixed** or unconfirmed contexts. Only filtered rows and visible columns on loaded pages count. Partial results may hide differences. Export fetches nothing extra.

1. Choose B or swap sides with `F2` first. Mark keys with `Space`. Names match automatically. Use `F2` to map each visible B column exactly once. Hide extras before starting.
2. `F3` ignores case, `F4` trims whitespace and `F5` tolerates absolute differences up to 0.001 for like numeric types. Keys stay exact. `F8` saves one local preset. `F9` requires matching names, types and positions.
3. Press `Enter`. Duplicate keys stop comparison. Add another key or press `a` or `b` to select the source row in the Results grid, even if that tab was showing Messages.
4. `F2` cycles differences, changed, only A, only B and identical rows. Search with `/` then `Enter`. Counts cover the full comparison even when no rows match your search. Press `Ctrl+U` in the report to clear the search and keep the selected status. Numeric change is B minus A. Percentages use the absolute baseline, with **n/a** for zero.
5. Press `x` for a **new** CSV, JSON or XLSX file of matching rows (16 MiB detail limit). While editing a path or search, `Ctrl+U` clears the field. **Status** and **Keys and differences** come first. Scope fields record row and column counts and limits. **Report view** records status, search activity and matches without search or filter values. Exclude the lone **Scope** record when no rows match.

### Review several fields on one row

Double-click an editable cell in a complete table preview. Read-only cells open row detail. `D` drafts an insert from visible, supported fields. Supply required keys yourself. SQL Server manages generated columns.

| Key | Effect in the draft |
| --- | --- |
| `Tab` / `Shift+Tab` | Validate and move between visible editable fields. |
| `Ctrl+U` / `Ctrl+N` | Clear the field / toggle NULL. |
| `Ctrl+Z` / `F3` | Restore this field / reset the entire draft. |
| `F2` | Toggle a bit. |
| `F4` | Fill the entire foreign key from the selected parent row in another preview on the same connection. Show all key parts in both previews first. Protected, ambiguous or noneditable keys are unavailable. |

Press `Enter` and scroll through the target, keys, old and new values and parameterized SQL. Only `y` submits. `Esc` discards the draft. Reload a changed row before retrying. **If the outcome is unknown, check the server before another change.**

During review, `F6` creates an unsaved **Row SQL** template with placeholders. Nothing runs. For updates or inserts the draft stays open. Press `Enter` to review again or `Esc` twice to discard changed input. For deletes it cancels review and opens the template directly.
