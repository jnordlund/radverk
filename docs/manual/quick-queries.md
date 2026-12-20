# Quick Queries

## Save a query in the library

In **Query**, press `F3` to open **Queries**. Use `Tab` and `Shift+Tab` or `←` and `→` to switch between **Favorites**, **Queries** and **Snippets**. Press `Ctrl+N` to save the editor contents under a name such as `server-time`. Choose the saved file and press `Enter` to open it for review. Check the target before using `F5`.

## Assign a shortcut and run it

This example moves `Active sessions.sql` from slot 1 to slot 4 in a sample library. The shortcut changes without running the saved SQL.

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
2. Highlight the saved file and press `Ctrl+K` or click **Quick Queries**. Pick a free slot with `1`–`9`, the arrow keys or a click. Press `Enter` to save. Choosing another free slot moves the binding. `Ctrl+R` removes the highlighted binding and keeps the file.
3. In navigation mode, press `Space` to open **Quick Queries**. Check **Run on** for the profile and database selected in Objects, then press the assigned number. For slot 4, press `Space`, release it, then press `4`. On PROD, review the SQL before confirming with `y`. Other environments run the query immediately.

## Review a Quick Query on PROD

The sample profile targets **Operations** on **Northwind**. Check **Run on** before choosing slot 4. In the confirmation dialog, verify the server, database and SQL. Press `Esc` to leave the SQL open for inspection without running it.

<div class="walkthrough">
<ol>
  <li><a href="assets/bind-6.webp"><kbd>Space</kbd> Check the Northwind profile and Operations database</a></li>
  <li><a href="assets/bind-7.webp"><kbd>4</kbd> Review the saved SQL on PROD</a></li>
  <li><a href="assets/bind-8.webp"><kbd>Esc</kbd> Cancel without executing the query</a></li>
</ol>
</div>

You can also select a query with the arrow keys or mouse wheel and press `Enter`, or click a query to run it. Press `Esc` to cancel or `F3` to manage queries. To find a query by name, use `Ctrl+P`.

While you're typing SQL or filling in a text field, `Space` inserts a space. Press `Esc` to leave SQL editing before using the shortcut.

A Quick Query runs the saved SQL in a new tab with its own session. It uses the same history settings and `F6` cancellation as `F5`. Opening the file with `Enter` in the library still leaves execution to you.

Bindings persist across restarts. If a file changes, review its contents and save its shortcut again. If you move or rename the file, remove the missing binding and assign the new file.
