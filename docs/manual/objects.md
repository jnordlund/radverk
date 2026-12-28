# Object explorer

## Inspect an object or draft a JOIN

In a live **Objects** tree, `T`, `V`, `P` and `F` identify tables, views, procedures and functions. Press `/` to find a qualified name, column or parameter. Use `F4` to check the schema and browse fields with their types, lengths, keys and nullability where available. Scroll long names with `←` and `→`. Select a column and press `i` to insert its quoted name into a query on the same target, or `y` to copy its qualified name.

Right-click an object or press `M`. **New SELECT** opens an unsaved draft. **Preview** reads rows immediately. The menu also offers name insertion and copying, favorites, scripts and available metadata. **Ask agent** prepares a selected question in a separate tab. Review it before using `Ctrl+E` to manage sharing. Creating the question grants no access and sends nothing.

To join two tables, select the first and press `j`. Choose the related table by its schema and key columns. Press `Enter` to open a draft containing all column pairs from that foreign key. Check both aliases and the target before running it. Only relationships visible to your account appear. Use `l` instead to follow a relationship in the tree without creating SQL.

## Preview a table

From a fresh demo, select `dbo.Accounts` and open the results at full width.

**Offline demo** · **Try it yourself** — Start with Users selected. Preview Accounts and look for a first balance of 53.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/tour-1.webp"><kbd>2</kbd> Focus Objects</a></li>
  <li><a href="assets/browse-2.webp"><kbd>↓</kbd> Move the highlight from dbo.Users to dbo.Accounts</a></li>
  <li><a href="assets/browse-3.webp"><kbd>v</kbd> Check Table preview and the first Balance value in Results</a></li>
  <li><a href="assets/browse-4.webp"><kbd>z</kbd> Maximize Results</a></li>
</ol>
</div>

Press `z` again to see the generated SQL and your other tabs. You can also double-click a table or view to preview it. On a live connection, this immediately reads data, including on PROD.

## Inspect a live database

1. [Connect](connections.md), press `2` and use `d` to open **DBs**. Choose a database with `Enter`.
2. Press `/` to find an object by name. Select it with the arrows and press `Enter`. Press `Enter` on the object to expand its columns.
3. Use `PgDn` for more columns, `k` for keys, `i` for indexes or `t` for triggers. Type to filter metadata. Use `r` in the tree to refresh the catalog.
4. To inspect its SQL, press `s` and pick an available **Script as** action. Review the generated script in the new tab. Running a DROP script can remove data.

When **Objects** reports skipped names, the catalog omits entire objects whose identifiers contain control characters. Other objects remain available. Keys, indexes and triggers skip only the entries with such names and end the list with **Skipped entries with control characters in names**. Once the names are corrected, press `r` to refresh.

**Script as** preserves CRLF and LF inside string literals, including column defaults. For computed columns, **CREATE TABLE** keeps `PERSISTED` and includes `NOT NULL` when the persisted column disallows nulls. Primary keys and unique constraints keep `IGNORE_DUP_KEY`. Text alias types inherit their collation from the type, which must exist in the destination. Ordinary text columns keep their explicit collation. CREATE and EXEC distinguish schema-qualified aliases such as `reports.[cursor]` from built-in types.

If a generated script asks you to review computed column nullability, check the expression and its primary key inputs before pressing `F5`. SQL Server can infer different nullability when an input declares `NOT NULL` explicitly. Where possible, Radverk lets the primary key enforce that constraint and preserves the computed column metadata.

If **CREATE TABLE** identifies a `text`, `ntext` or `vector` column, write the table definition manually. If it reports missing `VIEW DEFINITION`, ask for permission to read the table definition.

In an **EXEC** template, uninitialized variables pass SQL NULL. To use a procedure's default, replace the argument value with `DEFAULT` (for example, `@qty = DEFAULT`) or omit that optional argument. Keep the variable and `OUTPUT` for any result you want to collect.

To explore a relationship, [open related rows](results.md#follow-a-relationship) from a table preview.

## Find objects and columns

Press `/` or click **Find** in **Objects**. Type an object name, `schema.name`, column or parameter. Matches come from the database selected in the tree. Exact names appear first.

### Choose the right schema

This sample catalog contains both a table and a view named `Accounts`. Filter by schema to select the view without scrolling through the object tree.

**SQL Server required** · **Try it yourself** — Search a test catalog with repeated names. Filter by schema and check the qualified name after Enter.

<div class="walkthrough">
<ol>
  <li><a href="assets/find-1.webp"><kbd>/</kbd> Open Find in Objects</a></li>
  <li><a href="assets/find-2.webp"><kbd>accounts</kbd> Find both objects named Accounts</a></li>
  <li><a href="assets/find-3.webp"><kbd>Tab</kbd> Focus the schema filter</a></li>
  <li><a href="assets/find-4.webp"><kbd>report</kbd> Keep only the report schema</a></li>
  <li><a href="assets/find-5.webp"><kbd>Enter</kbd> Reveal the report.Accounts view</a></li>
</ol>
</div>

[Follow an order to its customer in the browser simulator](https://radverk.dev/keyboard/?demo=schemas).

### Jump to a column

If you know a column name, search for it directly. At 120 × 40, the sample table has 25 columns. `Field23` is on the second page. Radverk opens the right page and marks the matching field.

**SQL Server required** · **Try it yourself** — Find a column near the end of a wide table. Look for the arrow beside it without paging manually.

<div class="walkthrough">
<ol>
  <li><a href="assets/find-1.webp"><kbd>/</kbd> Search the catalog</a></li>
  <li><a href="assets/column-2.webp"><kbd>field23</kbd> Find Field23 in dbo.Accounts</a></li>
  <li><a href="assets/column-3.webp"><kbd>Enter</kbd> Find the arrow beside Field23 under dbo.Accounts</a></li>
</ol>
</div>

### Refine the search

- Press `Tab` to switch between the search and an exact schema filter. Use `←` and `→` to cycle through object types. You can also click either field or the arrows beside **Type**. `Ctrl+U` clears all filters.
- Move with `↑`, `↓`, the mouse wheel, `PgUp`, `PgDn`, `Home` or `End`. Press `Enter` or click a match to reveal it. For columns and parameters, Radverk opens the right page and marks the field.
- Press `Esc` to keep your previous selection. If the catalog changes, reopen **Find** to search the new catalog.
