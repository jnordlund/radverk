# Quick Queries

## Save a query in the library

In **Query**, open `F3` and use `Tab` to reach **Queries**. Press `Ctrl+N` to save the editor contents under a name such as `server-time`. Choose the saved file and press `Enter` to open it for review. Check the target before using `F5`.

## Assign a shortcut and run it

**Source build only.** This feature is newer than the macOS 0.1.1 and Linux 0.1.2 releases.

1. Open `F3` and select **Queries**. Choose a saved file you trust.
2. Highlight the saved file and press `Ctrl+K` or click **Quick Queries**. Pick a free slot with `1`–`9`, the arrow keys or a click. Press `Enter` to save. Choosing another free slot moves the binding. `Ctrl+R` removes the highlighted binding and keeps the file.
3. In navigation mode, press `Space` to open **Quick Queries**. Check **Run on** for the profile and database selected in Objects, then press the assigned number. For example, press `Space`, release it, then press `1` to run the first slot.

You can also select a query with the arrow keys or mouse wheel and press `Enter`, or click a query to run it. Press `Esc` to cancel or `F3` to manage queries. To find a query by name, use `Ctrl+P`.

While you're typing SQL or filling in a text field, `Space` inserts a space. Press `Esc` to leave SQL editing before using the shortcut.

A Quick Query runs the saved SQL in a new tab with its own session. It uses the same history settings and `F6` cancellation as `F5`. On PROD, review the SQL and press `y` to run or `Esc` to cancel. Other environments run immediately. Opening the file with `Enter` in the library still leaves execution to you.

Bindings persist across restarts. If a file changes, review its contents and save its shortcut again. If you move or rename the file, remove the missing binding and assign the new file.
