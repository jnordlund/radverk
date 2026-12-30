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

## Read a procedure

Select a procedure in **Objects** and press `o`, or right-click and choose **Read definition**. Check the target and modification date. The original source opens without changing a tab. Use `↑ ↓` to move by line, `← →` to scroll sideways, `/` to find literal text and `n` for the next match. `y` copies the whole definition.

**SQL Server required** · **Try it yourself** — Check an optional input and an output before drafting a script.

<div class="walkthrough">
<ol>
  <li><a href="assets/routine-1.webp"><kbd>o</kbd> Read sales.InvoiceSummary and find the NULL default on line 2</a></li>
  <li><a href="assets/routine-2.webp"><kbd>p</kbd> Check the precision, scale and OUTPUT direction of @total</a></li>
  <li><a href="assets/routine-3.webp"><kbd>p</kbd> Return to the numbered source</a></li>
  <li><a href="assets/routine-4.webp"><kbd>s</kbd> Choose a script for a new tab or press Esc to go back</a></li>
</ol>
</div>

**Script as** opens an editable draft on the inspected database. Nothing runs. Use `u` for [performance](performance.md#check-a-procedure). Encrypted, restricted or oversized definitions may still have visible parameters. For T-SQL defaults check the source. Press `r` to refresh, `F6` to cancel a read and `Esc` to go back.

## Execute a procedure

Select a procedure in **Objects** and press `E` or right-click and choose **Execute procedure**. Type a value and move between parameters with `Tab` or `↑ ↓`. Use `← →` to switch between a value, `NULL` and `DEFAULT`. Use `F7` for an empty string. An unset field blocks review.

**SQL Server required** · **Try it yourself** — Review an invoice summary without running it.

<div class="walkthrough">
<ol>
  <li><a href="assets/execute-1.webp"><kbd>E</kbd> Check the database, procedure and parameter types</a></li>
  <li><a href="assets/execute-2.webp"><kbd>North</kbd> Enter the region without SQL quotes</a></li>
  <li><a href="assets/execute-3.webp"><kbd>↓</kbd> Select the decimal OUTPUT parameter</a></li>
  <li><a href="assets/execute-4.webp"><kbd>→</kbd> Start the output at NULL</a></li>
  <li><a href="assets/execute-5.webp"><kbd>F5</kbd> Check the bound values and target</a></li>
  <li><a href="assets/execute-6.webp"><kbd>End</kbd> Inspect the call and return code column. Press Esc to go back</a></li>
</ol>
</div>

**Run** · Press `F5`, review the SQL through the last line, then press `y`. This opens a new tab and session. Writes can commit independently of your current transaction. Use `F6` to cancel, `[ ]` to switch result sets and **Messages** for server output. The last set contains the return code and OUTPUT values.

### Enter values

Enter one line per field, up to 4,096 bytes. Press `Del` to unset a field before typing a replacement. Empty text (`F7`), the text `NULL` and SQL `NULL` are distinct.

| SQL type | What to enter |
| --- | --- |
| `tinyint`, `smallint`, `int`, `bigint` | A whole number in the type’s range. |
| `bit`, `uniqueidentifier` | `0`, `1`, `true` or `false` for a bit. Use a UUID for an identifier. |
| `decimal`, `numeric`, `money` | Use a decimal point, without currency symbols or separators. Respect precision and scale. Money ranges from `-922337203685477.5808` to `922337203685477.5807`. |
| `float`, `real` (including `float(24)`) | Zero or a finite, normal floating-point number such as `-1.25e3`. These types are approximate. |
| `date`, `time` | `YYYY-MM-DD` or `HH:MM:SS`. A time can include fractional seconds up to the declared scale, for example `14:30:00.1234567` for `time(7)`. |
| `datetime2`, `datetime` | Combine date and time with a space or `T`, without a time zone. For `datetime2`, respect the declared scale. For `datetime`, start at 1753-01-01 and use milliseconds ending in 0, 3 or 7, such as `2026-03-15 14:30:00.007`. |
| `nvarchar`, `nchar`, `varchar`, `char` | Type plain text without surrounding SQL quotes. Stay within the declared length. Use ASCII for `varchar` and `char`. |

**Defaults and other types** · The catalog may report an optional argument. For **Default unknown**, check the procedure definition. Choosing `DEFAULT` passes that keyword to SQL Server even for an unsupported input type. SQL Server rejects the call if there is no usable default. For OUTPUT, supply a value or `NULL`. For other types, encrypted parameters or non-ASCII `varchar` and `char`, press `F8` or use **Script as → EXEC** to open an editable template without running it.

### Edit and run again

Press `E` on the same procedure and target. Radverk remembers the last submitted inputs, including sensitive values, in memory until you quit. Unsaved edits and previous approvals are never restored. Changing only the procedure body keeps compatible values. After a signature change, Radverk matches names, checks type, size, precision, scale and direction, and flags new or incompatible fields. A change after review blocks the call. Reopen and review again.

**SQL Server required** · **Try it yourself** — After running the invoice summary with North and NULL, change the region and review the new bindings.

<div class="walkthrough">
<ol>
  <li><a href="assets/execute-7.webp"><kbd>E</kbd> Reopen the procedure with the last submitted values</a></li>
  <li><a href="assets/execute-8.webp"><kbd>Del South</kbd> Change only the region and keep the OUTPUT input</a></li>
  <li><a href="assets/execute-9.webp"><kbd>F5</kbd> Review South and NULL. To run again, use End and y</a></li>
</ol>
</div>

### Manage named sets

Use `F4` or the checkboxes to select fields, then `F2`, a new name and `Enter`. Selected values persist in plain text under `procedure-sets/` beside `config.toml`. Leave sensitive fields unchecked. Recalling a set replaces the whole form, clears omitted fields and runs nothing.

**SQL Server required** · **Try it yourself** — From the review above, press `Esc` and select the region with `F4`. Save it, then recall it to see what happens to the unchecked field.

<div class="walkthrough">
<ol>
  <li><a href="assets/execute-10.webp"><kbd>F2 Region</kbd> Name the set and check which fields will be saved</a></li>
  <li><a href="assets/execute-11.webp"><kbd>Enter</kbd> Save the selected field on disk</a></li>
  <li><a href="assets/execute-12.webp"><kbd>F3</kbd> Select a set to recall, replace or delete</a></li>
  <li><a href="assets/execute-13.webp"><kbd>Enter</kbd> Recall the region. The omitted OUTPUT field is unset</a></li>
</ol>
</div>

Press `F3` and use `↑ ↓` or click a name. `Enter` recalls compatible fields. **Needs review** marks sets to check, including older sets from 0.9.4 whose original parameter order can no longer be verified. Those older sets reopen with all fields unset if their metadata has changed.

To replace a set, select the fields in the form first, then open `F3`, select the set and press `F2`. To delete it, press `Del` in the list. Confirm either action with `Enter` or cancel with `Esc`. Deleted names are available again.

## Follow dependencies

Press `L` or choose **Dependencies**. **Depends on** and **Referenced by** show confirmed links between visible objects in this database.

`EXEC dbo.MinProc` identifies a target. With `EXEC MinProc`, SQL Server can resolve the schema at run time. **Possible caller** marks the calling module. **Possible target** lists each visible match, such as `dbo.MinProc` and `archive.MinProc`. Even a single match is only a possibility.

Zero confirmed callers does not mean a procedure is unused. Permissions, dynamic SQL, unresolved names and cross-database calls can leave gaps.

**SQL Server required** · **Try it yourself** — Follow a reference in either direction.

<div class="walkthrough">
<ol>
  <li><a href="assets/links-1.webp"><kbd>L</kbd> Compare MonthlyReport, a confirmed caller, with LegacyReport, a possible caller</a></li>
  <li><a href="assets/links-2.webp"><kbd>Enter</kbd> Follow Invoices and check who references it</a></li>
  <li><a href="assets/links-3.webp"><kbd>Esc</kbd> Return to the same selection</a></li>
</ol>
</div>

Click a row or press `Enter` to follow one link at a time, including self-references. Use `o` for a module’s source. Radverk shows up to 500 direct links and keeps 32 steps of history. A permissions warning means the list could not be read.

## Search definitions

Press `F` or choose **Search definitions** in **Objects**. Search visible procedures, views, functions and SQL triggers in the selected database. Leave the schema blank to include database-level triggers. Text is case-sensitive. `%`, `_` and `[` are literal. Use `Tab` for an exact schema and `← →` for type.

**SQL Server required** · **Try it yourself** — Find every use of a column in a test procedure.

<div class="walkthrough">
<ol>
  <li><a href="assets/source-1.webp"><kbd>F</kbd> Check the database before searching</a></li>
  <li><a href="assets/source-2.webp"><kbd>InvoiceStatus</kbd> Enter the column name</a></li>
  <li><a href="assets/source-3.webp"><kbd>Enter</kbd> Check the match count, line and column</a></li>
  <li><a href="assets/source-4.webp"><kbd>↓</kbd> Select the second occurrence</a></li>
  <li><a href="assets/source-5.webp"><kbd>Enter</kbd> Inspect the highlighted occurrence on line 11</a></li>
  <li><a href="assets/source-6.webp"><kbd>Esc</kbd> Return to the selected match and filters</a></li>
</ol>
</div>

Click a match to open it. If the definition changed, go back and press `r` to search again. `Tab` edits the search. Counts can be partial at 500 hits, 1 MiB per definition or 8 MiB total. Hidden sources can also leave gaps.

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
