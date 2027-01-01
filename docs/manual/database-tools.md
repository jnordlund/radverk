# Database tools

With a live connection, press `2` then `d` for **DBs**. Check the highlighted database and environment before starting an operation. Use `F6` to request cancellation when available and check the final status in **Activity**.

Press `/`, type part of a database name and press `Enter` to highlight the first match. If the list is still loading, Radverk waits for it. Editing the text cancels the pending search. If there is no match, the search stays open so you can correct the name. Use `Ctrl+U` to clear it or `Esc` to cancel. Check the highlighted row, then press `Enter` to open it in **Objects**. Existing query tabs keep their targets.

Press `Shift+M` or click **M Tools** (**M** in a narrow sidebar) in the focused database list. Search for a tool and check **Selected** against the active tab. A blocked item shows the reason and cannot start a job. The menu distinguishes server backup paths from local package files. Restore and BACPAC import require a new name. Radverk rejects names already in the list before contacting the server.

| Goal | Action in DBs | File |
| --- | --- | --- |
| Transfer schema and data | `x` export, `i` import | Local `.bacpac` |
| Extract or compare a schema | `s` extract, `m` compare | Local `.dacpac` |
| Back up or restore on the server | `b` backup, **[Restore]** to restore | Server-side `.bak` |

For a BACPAC, DACPAC or live schema comparison, open the dialog first, then press `F2` or click **Diagnostics** to [diagnose one operation](troubleshooting.md#diagnose-one-operation). In the database list itself, `F2` renames a database.

## Certificate pins

If you [pin a server certificate](passwords.md#pin-a-server-certificate) on a SQL login profile, use the matching Radverk helper for packages, project publishing and live comparisons. Each side of a comparison uses its own profile.

Radverk checks the certificate’s validity and saved SHA-256 fingerprint before starting the helper. Every DacFx connection using that profile must match the pin, even if the OS trusts another certificate.

If the certificate changes after review, verify the replacement independently, [rotate the pin](passwords.md#rotate-a-pinned-certificate) and review again. Check interrupted operations on the server before retrying.

## Create a database

Press `2` to focus **Objects**, then `d` to show **Databases**. Click **[Create]** or press `M` and choose **Create database**. Type an unused name and press `Enter` to review the SQL and target. Press `y` to create or `Esc` to cancel.

## Back up or restore a database

Backup and restore paths belong to the **SQL Server host**. Check service account permissions there.

- **Backup** — Select the source, press `b` and enter an unused absolute path. Radverk verifies the written file. For a dated filename, end a folder with a slash or backslash and press `F3`. In an empty field, `F3` reuses this session’s last verified folder on that server.
- **History** — `F4` lists up to 50 completed backups from `msdb` with sufficient access. It omits paths and cannot confirm files still exist. `Esc` returns.
- **Restore** — Click **[Restore]** or press `M` and choose **Restore database (.bak)**. Enter a trusted full backup path. Press `Tab` or `↓` for a new database name. `Enter` on a blank name suggests one from the header. Check source and backup date.

Press `Enter` to review and `y` to confirm. `F6` requests cancellation. Check the result even after **Finished**. An interruption may leave incomplete or unverified files or a database in `RESTORING`. Inspect the server and retry with a fresh path or name. Radverk does not remove leftover files.

## Import or export a BACPAC

A BACPAC transfers schema and data. Keep a native backup for recovery. Open **Objects → d DBs**.

- **Import** — Press `i` and enter a local path such as `~/Downloads/Sample.bacpac`. Press `Tab` or `↓` for a new database name. Your login needs database creation rights.
- **Export** — Select a database, press `x` and enter a new local path.

Press `Enter`, verify the server, database and file, then confirm with `y`. Radverk rejects existing names but cannot reserve one. **Avoid concurrent creation** because DacFx can use an empty database created after the check. Check for partial imports before retrying.

### Read the activity log

| Indicator | Meaning |
| --- | --- |
| Timer / **Step** | Total time / current operation. Steps may overlap. |
| **Last event** | After three quiet seconds, Radverk checks for a server request. **Unavailable** can mean missing permissions or samples. Work may continue. |
| **Paused** | Only scrolling has stopped. Use the wheel, arrows or page keys to read, `End` to follow again. |
| **Finished** | Check the outcome. Reaching the last log entry alone does not mean success. |

Press `m` to minimize. Return through **BACPAC job** in the footer or `Ctrl+P`. `F6` requests cancellation on the original target. Check the result before retrying.

`y` copies retained events (latest 500). Check object names before sharing. After completion, `Home` and `End` show the oldest entry and outcome. `Enter` closes the log.

## Compare a DACPAC with a database

In **DBs**, select the target and press `m`. Choose a trusted DACPAC and the matching DacFx helper. Use `Tab` or `↑ ↓` to move between fields.

- **Report** — Optionally supply a **Save SQL** path. `Tab` switches between differences and activity.
- **Interactive** — Leave **Save SQL** blank. Press `F4 Select objects`, verify the package and fixed target, then press `Enter`. Use the selection and script controls below.

The package stays on the source side. Comparison never applies a script. Reopen after package or target changes.

## Compare two live database schemas

In **Objects → d DBs**, highlight the source. Press `l` (lowercase L), click **Diff** or find **Compare two live database schemas** with `Ctrl+P`.

1. Press `b` to choose the target profile and database. Type to filter and `Enter` to select. `a` changes source. `w` swaps sides. Check both environments, servers and databases before `Enter`. `F6` cancels.
2. **Add**, **Delete** and **Change** describe changes to the target. `Enter` shows both definitions. Scroll with arrows, page keys or wheel. `Esc` returns.
3. Filter with `/` and `Enter` by name, action or type. `F2` shows data loss risks, `F3` included changes and `F4` clears filters.
4. Toggle inclusion with `Space`. For grouped changes (`~`), toggle the parent. Recheck dependencies and reveal all included rows.
5. Press `g` to review SQL and `s` to save a new private `.sql` file. **!** flags possible data loss. Review SQL and SQLCMD directives before running elsewhere. Definitions and scripts can contain secrets.

Use the matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) and `VIEW DEFINITION` on both databases. Supply Linux session passwords with `u` in Connections. Limits are 10,000 changes and 32 MiB per helper response. Separate master scripts are unsupported.

## Publish a DACPAC

**Back up the target first.** Use a trusted package and matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac). Avoid concurrent schema changes.

1. Select the destination profile and open **Objects → d DBs**. Highlight the database for an update. Press `a`, click **Publish** or find **Publish a trusted DACPAC** with `Ctrl+P`.
2. Enter the package path. For **Create new database**, press `Tab` or `↓` and type an unused name. For **Update selected**, press `F3`. The target is fixed.
3. Press `Enter`. Verify the environment, server, database, CREATE or UPDATE, path and SHA-256. Review the entire report. `Esc` cancels.
4. On **PROD**, retype the exact database name and press `Enter`. `Ctrl+U` clears mistakes. Pasting is disabled. Verification alone does not publish.
5. At the end, confirm with `y` or **Publish DACPAC**. Radverk rechecks the package, target and report. Review again after any change.
6. Monitor **Activity**. `F6` requests cancellation. **Check the server before retrying.** Failed or interrupted deployments can leave databases or changes in place.

| Where | Review options |
| --- | --- |
| Publish form | `F4` shows this session’s last 50 publication attempts across targets. Reports alone are excluded. `Esc` returns. |
| Report | `F4` filters by name, action or risk. `F5` previews SQL unless blocked or oversized. `Esc` returns to the full report. DacFx regenerates deployment from the verified inputs. |
| Update | `F7` in the form opens backup. `F8` opens read-only comparison. Both leave publishing and require a fresh report. |

**Blocked** — Deployment alerts, drops, deletes and truncations. Resolve and review again. Packages cannot exceed 128 MiB or contain table data, pre-plan, pre-deployment or post-deployment scripts. Reports cannot exceed 501 lines or 24,000 characters.

## Work with a SQL database project

Open an SDK-style `.sqlproj` with `Ctrl+O` or run `radverk path/to/Store.sqlproj`. Use `radverk dev path/to/Store.sqlproj` with a saved development profile. Opening the project reads XML and lists local scripts. It does not evaluate MSBuild, restore packages, build or deploy.

[Download the Store example](assets/Store.zip) and extract it in an empty directory. Start Radverk in that directory and choose the demo. You can inspect both scripts without a server or a build. The project is also available in [examples/Store](https://github.com/jnordlund/radverk/tree/main/examples/Store).

**Offline demo · Store files** · **Try it yourself** — Open the extracted project. Find Price in Products.sql and return to the project with Ctrl+B.

<div class="walkthrough">
<ol>
  <li><a href="assets/project-1.webp"><kbd>Ctrl+O</kbd> Open the file picker in the folder containing Store</a></li>
  <li><a href="assets/project-2.webp"><kbd>Type</kbd> Enter Store/Store.sqlproj</a></li>
  <li><a href="assets/project-3.webp"><kbd>Enter</kbd> Browse the two project scripts</a></li>
  <li><a href="assets/project-4.webp"><kbd>↓</kbd> Select Products.sql</a></li>
  <li><a href="assets/project-5.webp"><kbd>Enter</kbd> Check Products.sql in the Query header and read the table definition</a></li>
  <li><a href="assets/project-6.webp"><kbd>Ctrl+B</kbd> Return to the project</a></li>
</ol>
</div>

### Build and review a deployment

**Create** — Press `n` and `Tab` for table, view, procedure or scalar function. Enter `schema.name` without brackets and press `Enter`. Review and save the draft under the project as `.sql` with `Ctrl+S`. Nothing executes.

**Search** — `/` searches saved paths and identifiers, ignoring case, comments and strings. Unqualified names can match unrelated objects. Dynamic SQL may be missed. `Enter` jumps to a match. If disk and editor differ, save or reopen before searching again. Limits are 2 MiB per UTF-8 script, 64 MiB total and 2,000 matches.

1. Open a script with `Enter`. Save changes. `Ctrl+B` returns to the project, `Esc` leaves search and `o` opens another project.
2. **MSBuild can execute project code and restore dependencies.** Check the path before `y` authorizes one build (`b`) or [analysis](https://learn.microsoft.com/en-us/sql/tools/sql-database-projects/concepts/sql-code-analysis/sql-code-analysis) (`a`). Both read saved files and treat T-SQL warnings as errors. `F6` or `Esc` cancels.
3. Use `Tab` or `← →` for Diagnostics. `Enter` jumps to an indexed location. Fix, save and rebuild.
4. After success, press `Esc`. Select a **LOCAL** or **DEV** profile. In **Objects → d DBs**, highlight an existing user database. Press `Ctrl+B` then `p` for [DACPAC review](#publish-a-dacpac). Review alone changes nothing.

**Requirements** — UTF-8 `Microsoft.Build.Sql` SDK project, compatible .NET SDK on PATH and NuGet dependencies online or cached. Convert SSDT projects first. The browser excludes symlinks, external files, `bin`, `obj`, `.vs` and `.git`. MSBuild determines build inputs.

Publishing needs the matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) and one DACPAC in fresh output. Starting a build discards the previous package even on failure. Rebuild whenever inputs change, including external references.

## Design a SQL Server table

With **Objects** focused on a live database, press `g`, click **Design** or choose **Table designer** from `Ctrl+P`. The designer uses the database in Objects, which can differ from the active query tab.

1. Choose `n` for a new table or `e` to load the selected table. For a new table, enter the name and use `Tab` to change the default schema (`dbo`). Enter names without brackets. Radverk quotes them for SQL Server.
2. Press `a` to add a column or select a row and press `Enter` to edit it. Use `Tab` and `Shift+Tab` to move, `Ctrl+U` to clear text and `Space` to toggle a checkbox. Press `Enter` to save the column in the draft or `Esc` to discard the edit.
3. Enter a type such as `int`, `nvarchar(80)`, `decimal(12,2)` or `datetime2(3)`. Defaults accept numbers, quoted strings and common functions such as `GETDATE()`. New identity columns use `IDENTITY(1,1)`. Check **Primary key** on multiple columns for a composite key in column order.
4. Press `d` to duplicate the selected column’s type and nullability. Enter a fresh name. The new column starts without keys, identity or defaults. Select a changed existing column to compare its original name, type and nullability with the draft. Use `t` to change a new table's name or schema. `Delete` removes a draft column or marks an existing column for removal. Press it again to restore a marked column. **!** and **DEL** flag changes that need extra review.
5. Press `g` to open the generated SQL in a new editable query tab. Nothing runs automatically. Review the script and back up important data before using `F5`. PROD still requires confirmation. After a successful committed run, Radverk reloads the object catalog.

### Copy and review a table design

In the column list, press `F9` to copy the current structure. Change the proposed name or schema and press `Enter`. Review the new CREATE draft before using it. It keeps the remaining supported columns, simple defaults and primary key. Identity columns start at 1 with increment 1. Data, source indexes, permissions, triggers, foreign keys and check constraints are omitted. A copy is a starting point for a new table.

- In a column form, `F2` cycles common types and sizes. Edit the text to specify another supported type.
- In the list, `Ctrl+Z` and `Ctrl+Y` undo and redo up to 16 accepted draft changes, including copying the structure. Use `F4` to toggle the SQL preview and `PgUp` or `PgDn` to scroll it. Accepted changes refresh the preview.
- On a new table, `Ctrl+Up` and `Ctrl+Down` reorder columns. `F7` adds or removes the selected column from one composite unique key. `F8` cycles through ascending, descending, included and off for one additional nonclustered index. Choose at least one key before including columns. The key order follows the grid unless a copied primary key retains its original ordering.
- For example, copy a table, select a lookup column and press `F8` once. Select another column and press `F8` three times. Press `F4` to inspect the index and its included column. Press `g` to open the SQL as an unsaved draft.

Existing column names, identity settings and primary keys are protected. Tables with other indexes, foreign keys, checks or triggers only allow additions. Unsupported definitions such as computed columns stop loading. For existing tables, the generated script checks the table identity and modification time and uses its own transaction. Reopen the designer if the table has changed. Changes you make directly in the editor can bypass these checks.

## Create a table from CSV

Use a UTF-8 CSV. SQL Server needs `OPENJSON` (compatibility level 130+) and your login needs the appropriate create and insert permissions.

| Limit | Maximum |
| --- | --- |
| File size | 8 MiB |
| Data rows | 10,000 |
| Columns | 1,024 |
| Data cells | 250,000 |

**Create a new table**

1. Check the database in **Objects**. Click **[CSV]** or choose **Create a new table from CSV** in `M` or `Ctrl+P`. Enter the path, existing schema (default `dbo`) and unused table name. `Tab` and `Shift+Tab` move, `Ctrl+U` clears.
2. Use ◀ ▶, `← →` or `Space` for comma, semicolon, tab or pipe. `Space` toggles **Header row**. `Enter` previews five records. The first 100 inform type, size and nullability. Without headers, names start at `Column1`.
3. Click or use arrows to select a column. `Enter` edits and saves its name, type or **Allow NULL**. `x` skips or restores it. Keep at least one. Types include `int`, `bigint`, `decimal(p,s)`, `bit`, `date`, `nvarchar(n)` and `nvarchar(max)`.
4. Press `r` to validate all records. Correct the first invalid cell or copy the error report with `y` **in the column list**. Rename conflicting columns under the destination collation and revalidate.
5. Review the database, row count and `CREATE TABLE`. Only `y` **in review** or **Create table** confirms, including on PROD. `Esc` goes back. Radverk rechecks the file and creates and fills the table in one transaction. If the name is taken, choose another. Existing objects stay untouched.

**Append to an existing table**

Open its fixed preview and press `c` in **Results**. `Enter` accepts exact headers. `F2` opens mapping. Inspect sources with `↑ ↓`, select writable destinations with `← →` and skip with `x`. Unmatched headers start skipped. Map required columns exactly once. `F2` changes file. Remap changed headers.

Press `Enter` to validate all records. Check omissions, normalized samples and mappings before confirming. Excess decimal precision or scale is rejected. `F8` copies errors. Both reports give one-based data rows and original column positions without headers or values. Fix malformed quoting first.

**Interpreting values**

- Unquoted empty fields and `NULL` become SQL NULL. Use `""` and `"NULL"` for literal text. Blank lines are skipped. Quoted multiline fields count as one record.
- Use decimal points and ISO dates. `F6` switches to **Swedish** for decimal commas and dates like `31/12/2026`. Quote decimal commas or use semicolons. Omit thousands separators. Conversion affects only decimal and date destinations. Use `nvarchar` to preserve leading zeroes, plus signs and literal spelling.
- `F3` in either preview saves a new private template beside the CSV, such as `orders.csv.create.json` or `orders.csv.append.json`. Templates include column choices but omit samples, credentials and targets. Match filenames, format and header order before `F4` loads a template. Check positions without headers. Review and validate again.
