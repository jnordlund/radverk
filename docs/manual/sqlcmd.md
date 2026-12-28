# SQLCMD

Review file paths and expanded SQL before confirming a script. Only use files you trust.

## Run a SQLCMD script

In a live query tab, click **SQLCMD** or press `Ctrl+P` and choose **Toggle SQLCMD mode**. The button moves below the editor when you select SQL in a narrow panel. Look for **SQLCMD ON** in the header. Each new or restored tab starts with the mode off.

```sql
:setvar Region "North West"
SELECT N'$(Region)' AS Region;
GO
:r "./Seed Data/Customers.sql"
```

Press `F5` to review the selected text or the whole script. Check the connection, starting database, included files and expanded SQL before pressing `y`. Every environment requires confirmation. `Esc` cancels. After confirmation Radverk rechecks every included path and file against the reviewed copy. A changed or unavailable include stops the run before submission. Press `Esc`, then `F5` to review again. A SQL Server error can leave earlier batches committed.

The review shows expanded SQL with source file and line numbers. An asterisk marks a substitution. File 0 is the editor. During execution, the status shows the current batch.

| Review key | Action |
| --- | --- |
| `F2` | Browse nested includes. Choose an included file and press `F4` to open the reviewed source as an unsaved copy. |
| `F3` | Inspect definitions, uses and unused variables. Page through uses with `←` and `→`. Press `Enter`, type a temporary value and press `Enter` again to expand the script. This overrides all definitions of that name for this run. |
| `F6` | Compare substituted lines with the source or return to expanded SQL. |
| `F7` | Reveal or mask values. Reveal masked SQL and return to the expanded view before approving. |
| `F8` / `Shift+F8` | Move to the next or previous batch. |
| `Ctrl+O` | Open the visible, unmasked expansion in a new unsaved tab. This ends the review. |
| `Esc` | Leave a detail view or cancel review. |

Masking covers text substitutions and sensitive names such as `Token` or `Password`. Ordinary numeric substitutions remain visible. Original files, literal SQL, expanded copies and server responses can contain sensitive data. Treat them accordingly. Preflight checks SQLCMD expansion. SQL Server can still report SQL errors at execution time.

- **Variables** use textual substitution, including inside SQL literals. Quote values with spaces and double embedded double quotes. Names are case-insensitive. Use `:setvar Region` to remove a variable. Only definitions within the current run or selection apply. Included files share definitions in script order. Radverk never imports environment variables.
- **Files** must be regular UTF-8 files. Each `:r` path is relative to the file containing it. An unsaved tab uses the directory where Radverk started. Put paths with spaces in double quotes. Only run trusted scripts. Includes can read local files and SQL can change databases.
- **Validation** stops before sending any batch on missing variables, unreadable files, cycles or unsupported commands such as `GO 2`, `:connect` and `:!!`. Shell commands never run. Limits are 8 MiB each for total input and expansion, 200,000 output lines, 256 includes and 32 nesting levels.
- **Errors** in Messages link to the source line when SQL Server reports a direct batch location. Click the error or press `F4` to open the reviewed version of an included file. It may differ from the current file on disk.
- `F9`, `F10` and `F11` also review expanded SQL. Estimated plans require one batch. Formatting and running the current statement (`F7` and `F8`) are unavailable in this mode. SQLCMD runs are omitted from query history to keep included contents and variable values out of local history.
