# Object explorer

## Preview a table

From a fresh demo, select `dbo.Accounts` and open the results at full width.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Start the demo</a></li>
  <li><a href="assets/tour-1.webp"><kbd>2</kbd> Focus Objects</a></li>
  <li><a href="assets/browse-2.webp"><kbd>↓</kbd> Select dbo.Accounts</a></li>
  <li><a href="assets/browse-3.webp"><kbd>v</kbd> Preview up to 100 rows</a></li>
  <li><a href="assets/browse-4.webp"><kbd>z</kbd> Maximize Results</a></li>
</ol>
</div>

Press `z` again to see the generated SQL and your other tabs. You can also double-click a table or view to preview it. On a live connection, this immediately reads data, including on PROD.

## Inspect a live database

1. [Connect](connections.md), press `2` and use `d` to open **DBs**. Choose a database with `Enter`.
2. Press `/` to find an object by name. Select it with the arrows and press `Enter`. Press `Enter` on the object to expand its columns.
3. Use `PgDn` for more columns, `k` for keys, `i` for indexes or `t` for triggers. Type to filter metadata. Use `r` in the tree to refresh the catalog.
4. To inspect its SQL, press `s` and pick an available **Script as** action. Review the generated script in the new tab. Running a DROP script can remove data.

To explore a relationship, [open related rows](results.md#follow-a-relationship) from a table preview.

## Find objects and columns

**Source build only.** This feature is newer than the macOS 0.1.1 and Linux 0.1.2 releases.

Press `/` or click **Find** in **Objects**. Type an object name, `schema.name`, column or parameter. Matches come from the database selected in the tree. Exact names appear first.

- Press `Tab` to switch between the search and an exact schema filter. Use `←` and `→` to cycle through object types. You can also click either field or the arrows beside **Type**. `Ctrl+U` clears all filters.
- Move with `↑`, `↓`, the mouse wheel, `PgUp`, `PgDn`, `Home` or `End`. Press `Enter` or click a match to reveal it. For columns and parameters, Radverk opens the right page and marks the field.
- Press `Esc` to keep your previous selection. If the catalog changes, reopen **Find** to search the new catalog.
