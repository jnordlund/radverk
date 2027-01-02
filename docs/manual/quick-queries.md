# Quick Queries

## Save a query in the library

In **Query**, select the SQL you want to keep. Press `F3` and choose **Queries**. Use `Tab` and `Shift+Tab` or `←` and `→` to change sections. Press `Ctrl+N`, enter a name such as `Sales/Orders` and press `Enter`. This creates `library/queries/Sales/Orders.sql` without changing the open tab. With no selection, Radverk saves the whole editor. The same rule applies in **Snippets**.

## Find and reuse SQL

1. Use the arrow keys to highlight the file. Press `M` or right-click the row, choose **Tags** and enter `weekly sales`. Use **Description** to add context and **Toggle favorite** to pin the query near the top. These details live in `library/catalog.json`. **Favorites** is a separate list of database objects.
2. Type `weekly` in the library. Search includes folder names, tags, descriptions and SQL. `Ctrl+U` clears the field. `F2` toggles the preview and `F4` switches to recent files for this session. Content search and preview read up to 8 MiB per file and 32 MiB per listing.
3. Check **Open on** before opening a query with `Enter`. Use **M → Insert into editor** to check the current tab's destination and replace its selection at the cursor. In **Snippets**, `Enter` inserts directly. Use `Ctrl+Z` to undo.

**Open in new tab** creates an unsaved copy. **Open on…** lets you select a connection with the arrows and enter a database. **Edit file** opens the saved file. None of these commands runs SQL. **Ask agent** prepares a local question for review. It grants no access and sends nothing.

Use **Rename**, **Duplicate** or **Move to folder** to organize ordinary SQL files. Use forward slashes for nested folders, up to 12 levels. **Delete** requires a separate confirmation with `y`. Review shortcuts after moving or deleting a file.

Press `F9` in **Queries** to add five optional SQL Server examples under **Diagnostics** for sessions, blocking, table sizes, indexes and slow requests. Existing files are kept. Installation runs no SQL. Review the examples and check your database permissions before running them.

## Assign a shortcut and run it

This example moves `Active sessions.sql` from slot 1 to slot 4 in a sample library. The shortcut changes without running the saved SQL.

**Saved query required** · **Try it yourself** — Use a disposable library. Move a shortcut to an unused slot and verify the new number before closing.

<div class="walkthrough">
<ol>
  <li><a href="assets/bind-1.webp"><kbd>F3</kbd> Open the library with Active sessions.sql selected</a></li>
  <li><a href="assets/bind-2.webp"><kbd>Ctrl+K</kbd> Inspect the current shortcut</a></li>
  <li><a href="assets/bind-3.webp"><kbd>4</kbd> Choose the unused fourth slot</a></li>
  <li><a href="assets/bind-4.webp"><kbd>Enter</kbd> Save and verify Space 4 in the library</a></li>
  <li><a href="assets/bind-5.webp"><kbd>Esc</kbd> Return to navigation mode</a></li>
</ol>
</div>

1. Open `F3` and select **Queries**. Choose a saved file you trust.
2. Highlight the saved file and press `Ctrl+K` or click **Quick Queries**. Pick a free slot with `1`–`9`, the arrow keys or a click. Use `F2` to switch between **Global** and **This profile**, and `F4` to choose **Always review** or **Standard review**. Press `Enter` to save. The nine slots are shared across profiles. Profile-specific shortcuts appear only for their profile. Choosing another free slot moves the binding. `Ctrl+R` removes the highlighted binding and keeps the file.
3. In navigation mode, press `Space` to open **Quick Queries**. Check **Run on** for the profile and database selected in Objects, then press the assigned number. For slot 4, press `Space`, release it, then press `4`. Review is mandatory on PROD, for parameters, for **Always review**, and when Objects and your active tab have different targets. Confirm with `y` only after checking the SQL and destination. The same [review warnings](editor.md#run-your-first-query) apply to `DROP`, `TRUNCATE` and a possible `UPDATE` or `DELETE` without an outer `WHERE`. Other shortcuts run immediately.

## Review a Quick Query on PROD

The sample profile targets **Operations** on **Northwind**. Check **Run on** before choosing slot 4. In the confirmation dialog, verify the server, database and SQL. Press `Esc` to leave the SQL open for inspection without running it.

**SQL Server profile required** · **Try it yourself** — Use Always review on a test shortcut to practice safely. Check Run on and cancel the review with Esc.

<div class="walkthrough">
<ol>
  <li><a href="assets/bind-6.webp"><kbd>Space</kbd> Check Run on for PROD, Northwind and Operations</a></li>
  <li><a href="assets/bind-7.webp"><kbd>4</kbd> Review the saved statement in Confirm SQL · PROD</a></li>
  <li><a href="assets/bind-8.webp"><kbd>Esc</kbd> Cancel without executing the query</a></li>
</ol>
</div>

Use the arrow keys or mouse wheel to preview each shortcut. Press `/` to search names, tags, descriptions or SQL. While searching, digits enter text. Press `Esc` to clear the search. Use `F4` to cycle through slot order, recent and most used. Run counts, elapsed time and row counts are local to the session. Press `O` to open a copy without running it, `Ctrl+K` to manage the shortcut, or `F3` for the library. **Clicking a query or pressing Enter requests execution.**

While typing SQL or filling in a text field, `Space` inserts a space. Press `Esc` to leave SQL editing before using shortcuts.

## Bind parameters

Save this example and assign a shortcut. Keep declarations in the leading block of line comments.

```sql
-- @param CustomerId int
-- @param Label nvarchar = Sample
SELECT @CustomerId AS CustomerId, @Label AS Label;
```

1. Choose the shortcut. Enter a customer number. A star marks a required value. Use `Tab` to move and `Ctrl+U` to clear a default.
2. Enter text such as `O'Neil` without SQL quoting. Press `Enter` and review the values, SQL and destination. Use `Esc` to cancel.
3. Confirm with `y`. Radverk sends values as typed SQL Server parameters. Use them for data values only. Running the file manually with `F5` does not supply these parameters.

Use one batch with up to 32 unique parameters of type `int`, `bigint`, `bit` (0 or 1) or `nvarchar` (one line, up to 4096 bytes). Omit `= default` for required fields. Values are visible during review. Keep secrets out of defaults and saved files.

A Quick Query uses a new tab and session. Press `F6` to request cancellation. Parameterized runs are excluded from query history. Other Quick Queries follow the usual history settings.

Bindings persist across restarts. Radverk checks the saved file and shortcut again after approval. If the file, binding or target changes during review, start again. Inspect changed files and rebind trusted SQL in `F3`. Remove missing bindings after moving or renaming files.
