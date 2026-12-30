# Syntax and formatting

Use the [matching SQL helper](advanced-installation.md#sql-formatting-and-syntax-checks) to check and format SQL locally.

## See SQL highlighting in the editor

Paste this example into **Query** in the offline demo and pause briefly without running it.

```sql
/* Draft query
   SELECT only paid orders */
DECLARE @Minimum decimal(12, 2) = 100.00;
SELECT o.[Order], SUM(o.Amount) AS Total
FROM dbo.Orders AS o
WHERE o.Amount >= @Minimum
GROUP BY o.[Order];
```

As you type, the editor colors keywords, comments, strings and numbers. The first `SELECT` stays inside the comment. After the live syntax check, look for distinct colors on the type `decimal`, the function `SUM`, the column `[Order]` and the alias `Total`. The check also identifies variables such as `@Minimum` and operators such as `>=`.

On a connection, the editor can distinguish a view by its schema and name using the tab’s cached catalog. Highlighting never runs SQL or requests database metadata. Colors do not guarantee that an object exists.

Basic highlighting stays available while you edit, when the script has syntax errors, and when checks are off, paused or unavailable. Older helpers and scripts with unusually many tokens can also show basic colors only.

## Check T-SQL syntax while editing

With the matching [SQL helper](https://github.com/jnordlund/radverk/tree/main/tools/sql), Radverk checks the active tab locally after a 400 ms pause, including in the offline demo. It never connects to SQL Server for this check, resolves object names or blocks execution. For a source build, build the helper from the same checkout.

The helper uses SQL Server 2025 syntax for diagnostics, formatting and statement selection. Try `SELECT 1 WHERE REGEXP_LIKE('abc', '^a');` in the offline editor. Press `Shift+F7` to preview formatting. On a connection, `F8` runs the statement at the cursor. Your server and database must support the syntax you run.

A red **!** marks the line and an underline marks the reported column. The tab badge shows the number of local errors for the last checked revision, up to 100. Move the cursor to a marked position to see its message. Server errors stay in **Messages**, where `F4` jumps to the selected error when SQL Server reports a direct source line.

1. Click **!** to jump to the first error on a line. Use `Alt+N` and `Alt+P` or **›** and **‹** to move through errors.
2. Click **Syntax** or choose **Show syntax error details** in `Ctrl+P`. Choose an error with the mouse or `↑` and `↓`. Press `Enter` to jump to the line and column, `C` to copy the diagnostic, or `Esc` to close the list.
3. When **Quick Fix** appears, compare the red and green lines. Press `F` or click the button to apply that one edit. The helper currently offers to remove an extra comma before `FROM` only if the entire corrected script parses. A changed document, selection or target invalidates the review. Radverk checks the new revision again.
4. For help, **Ask agent** (`A`) prepares a question in a separate tab. The message may contain SQL fragments. Review it before using `Ctrl+E` and the usual [agent permissions](agent-permissions.md). Creating the draft grants no access and sends nothing.

The footer shows when Radverk is checking, paused or unavailable. Checks pause in SQLCMD mode and above 1 MiB. In `Ctrl+P`, choose **Cycle syntax delay** to switch between 400, 800, 1500 and 200 ms, or **Disable live syntax checks** to stop checking for this session. Click **Syntax off** to resume. After installing or updating a missing helper, toggle checks off and on to retry.

## Review and format SQL

Press `F7` to format the selection or, with no selection, the whole document. For a preview use `Shift+F7`, **F2 → Review SQL formatting and styles** or the same command in `Ctrl+P`. The current SQL helper is required for previews, custom styles and Quick Fix. Older helpers can still provide basic formatting with **Standard**.

- Use `R` to cycle through the selection, current statement and document. **Statement** uses the cursor and the same top-level boundaries as `F8`. Formatting never runs the statement.
- Press `Tab` to try **Standard**, **Compact**, **Expanded** and saved styles. Click options or press `1`–`9` in the formatter to change keyword case, indentation, SELECT lists, commas, JOIN, ON, AND/OR, wrapping and alignment. The preview refreshes after each change. Wrapping targets 80, 100 or 120 characters and keeps tokens intact. Alignment groups consecutive lines with aliases or comparisons. The layout depends on the statement.
- Use `V` to switch between color-coded changes and side-by-side text. Scroll with the wheel or `PgUp` and `PgDn`. Pan with `←` and `→`. A **⇥** represents a tab.
- Choose **Apply** or press `Enter` after reviewing the result. `Esc` leaves the SQL unchanged. `Ctrl+Z` in the editor undoes the entire edit. Neither formatting nor Quick Fix saves the SQL file or executes it.

Try `set nocount on; select a.id from dbo.A a left join dbo.B b on a.id=b.id;` in a scratch tab. Press `Shift+F7` to preview the layout. Radverk keeps `LEFT JOIN` as written instead of inserting `OUTER`. It also keeps short forms such as `EXEC` and `BEGIN TRAN`.

The helper checks tokens across the entire document, including comments and string values, and parses the formatted fragment again. It preserves consecutive comments before a comma and line endings inside literals. A selection that cuts through a token or a result the helper cannot verify leaves the original SQL intact.

### Save and share a style

After a verified preview, press `S` to save a new name. Press `G` to make the named style the global default for `F7`. On a connection, `P` sets a profile override. Select that style and press **Clear profile** to return to the global default. Radverk stores these preferences in `formatter.json` beside its configuration. Explicitly saved preferences survive closing the preview.

Press `E` to copy just the style settings as JSON. To try a teammate's style, press `I`, paste the JSON and press `Enter`. Inspect the result before saving it under a new name. The export excludes SQL, style names and connection details.

**Try it in the offline demo.** Open a new query and enter `select  42, from dbo.T;`. Click **Syntax**, review the comma removal and press `F`. Open `Shift+F7`, compare both views and apply. Press `Ctrl+Z` twice to return to the original text.

Radverk starts one local helper on first use and reuses it for live checks, `F7` and `F8` until you quit. SQL travels through private pipes. Each request and reply can contain up to 8 MiB of encoded JSON. If the helper stops responding for 10 seconds, Radverk stops it and leaves the SQL unchanged.

Live checks pause for SQLCMD scripts and documents over 1 MiB. Radverk displays up to 100 diagnostics for the current document.
