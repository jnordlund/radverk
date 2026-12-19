# Results

## Filter loaded rows

This demo narrows 100 sample rows to the 17 containing Stockholm. It filters the rows already in memory.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Start the demo</a></li>
  <li><a href="assets/filter-1.webp"><kbd>Esc</kbd> Close Row detail</a></li>
  <li><a href="assets/filter-2.webp"><kbd>/</kbd> Open the local filter</a></li>
  <li><a href="assets/filter-3.webp"><kbd>Stockholm</kbd> Type the city name</a></li>
  <li><a href="assets/filter-4.webp"><kbd>Enter</kbd> Apply the filter</a></li>
</ol>
</div>

Press `Esc` to clear the filter. With **Results** focused, `s` sorts loaded rows. In a live table preview, `f` filters and `o` sorts on the server. Review the rules before applying them. Use `[` and `]` to change pages, or to switch result sets after running a script.

## Inspect and copy

Move with the arrow keys or click a cell. Press `Enter` to see the row with types and full values. Scroll details with `Alt+↓` and `Alt+↑`. Press `Enter` again to go back.

Drag across cells or use `Shift+Arrows` and press `y` to copy as tab-separated text. Use `=` to sum selected numbers. Pin a column with `p`, fit it with `a` or use `v` to hide and reorder columns.

## Follow a relationship

In a live table preview, press `l` and choose a relationship to open matching rows in another tab. Press `b` to return to the source. To compare loaded results, press `d`, select the second result and choose key columns. The comparison uses visible columns and filtered rows on the current pages.

## Review a change or export rows

- **Preview a table** — Press `v` on a table or view in **Objects** to preview it.
- **Edit a cell** — Open a table preview from **Objects** and press `e` on an eligible cell. Review the row and proposed change before confirming. Results from your own SQL are read-only in the grid.
- **Export rows** — In **Results**, press `x` and enter `~/report.csv`, `~/report.json` or `~/report.xlsx`. The file includes visible columns and filtered rows in their current order. A preview exports only the current page.

Check for **Partial** before relying on an export. A query normally loads up to 10,000 rows per result. `F11` **runs the SQL again** after review and raises the limit to 100,000 rows for that run. Both modes have a 64 MiB limit per run.

For an eligible live table preview, `i` opens a new row and `Delete` proposes deleting the current row. Review the target and values with `Enter`. Confirm a reviewed change with `y` or cancel with `Esc`. For CSV files, distinguish appending rows in Results from [creating a table in Objects](database-tools.md#create-a-table-from-csv).
