# Database tools

With a live connection, press `2` then `d` for **DBs**. Check the highlighted database and environment before starting an operation. Use `F6` to request cancellation when available and check the final status in **Activity**.

Press `Shift+M` or click **M Tools** (**M** in a narrow sidebar) in the focused database list. Search for a tool and check **Selected** against the active tab. A blocked item shows the reason and cannot start a job. The menu distinguishes server backup paths from local package files. Restore and BACPAC import require a new name. Radverk rejects names already in the list before contacting the server.

| Goal | Key in DBs | File |
| --- | --- | --- |
| Transfer schema and data | `x` export, `i` import | Local `.bacpac` |
| Extract or compare a schema | `s` extract, `m` compare | Local `.dacpac` |
| Back up or restore on the server | `b` backup, `o` restore | Server-side `.bak` |

For a BACPAC, DACPAC or live schema comparison, open the dialog first, then press `F2` or click **Diagnostics** to [diagnose one operation](troubleshooting.md#diagnose-one-operation). In the database list itself, `F2` renames a database.

## Certificate pins

On macOS and Linux, install the matching Radverk helper and [pin the server certificate](passwords.md#pin-a-server-certificate) on a SQL login profile. Use that profile for BACPAC import and export, DACPAC extraction, comparison and publishing, or publishing a SQL project. For live schema comparisons, each side uses its own profile.

Radverk checks the certificate's validity and saved SHA-256 fingerprint before starting the helper. Each connection must use the verified copy, including connections DacFx creates during a transfer. The helper rejects a different server certificate even if the operating system trusts it. Radverk removes temporary copies when the helper exits.

Review and publish are separate operations. If the certificate changes between them, verify the replacement independently, [update the pin](passwords.md#rotate-a-pinned-certificate) and start a new review. After an interrupted import or publish, check the target before retrying.

## Back up or restore a database

- **Backup** — Select the source, press `b` and enter an unused absolute path on the SQL Server host. The SQL Server service must be able to write there. Radverk verifies the file after writing it.
- **Restore** — Press `o`, enter the path to a trusted full backup the SQL Server service can read, then press `Tab` or `↓` and enter a new database name. Check the source database and backup date before confirming.

In **Backup**, enter a server folder ending in a slash or backslash and press `F3` for a dated filename. With an empty field, `F3` reuses the last verified backup folder on that server during this session. `F4` reads up to 50 completed backups for the selected database from `msdb`. The history requires access to the backup sets and database identity. It omits paths and does not verify that files still exist. Press `Esc` to return.

In **Restore**, leave the database name blank and press `Enter` to suggest a name from the backup header. Edit it if needed. Press `Enter` again to inspect the file for review. The server checks the destination again before restoring.

Press `Enter` to review and `y` to confirm. To stop a transfer, press `F6` and wait for the final message. **Finished** means the job ended. Check the result above the activity log before relying on the copy.

After an interruption, check the destination on the server. A backup file may be missing, incomplete or written but unverified. An interrupted restore can leave a database in `RESTORING` with data and log files still on disk. Radverk does not remove these automatically. Use a fresh file path or database name for a new attempt.

## Import or export a BACPAC

Use a BACPAC to transfer schema and data. Keep a native backup for recovery.

With a live connection, focus **Objects** and press `d` to open **DBs**.

- **Import** — Press `i`, enter a local file path such as `~/Downloads/Sample.bacpac`, then press `Tab` or `↓` and enter a new database name. Your login needs permission to create databases.
- **Export** — Select the database, press `x` and enter a new file path such as `~/Sample.bacpac`.

Press `Enter` to review the details. Check the server, database and file before confirming with `y`.

After you confirm an import, Radverk checks the name on the server. If the name is available, DacFx creates the database and imports the schema and data. If the name is taken, Radverk stops, even if the database is empty.

The check does not reserve the name. Avoid creating a database with the same name during import, since DacFx can use an empty database created after the check. If the import fails or you cancel it, check for a partially created database before retrying.

### Read the activity log

During import, the timer next to the database shows total time. **Step** shows how long the current operation has been running. Each event has a timestamp on the left. When a step finishes, its duration appears on the right if Radverk saw a matching start. Steps can overlap, so adding their durations can overstate the total.

Radverk shows simple table and index names when DacFx provides them. An index event may only name the index. Unrecognized events appear as **DacFx step**. The log omits SQL text, connection details, row values and raw provider messages.

After three seconds without an event, **Last event** shows how long the log has been quiet. Radverk checks for an active SQL Server request from this import. For example, **Alter table · Lock wait** means a table change is waiting for a lock. **Unavailable** means there is no recent sample, no matching request or insufficient access. The import can continue in all three cases.

**Log position** shows the last visible event and the number received so far. Even at `201 / 201`, SQL Server may still be working. Wait for **Finished** and check the result. Press `F6` to request cancellation.

Use the mouse wheel, arrow keys or `PgUp` and `PgDn` to read earlier events. **Paused** means the view has stopped following new events. The transfer continues and the timer keeps running. Press `End` to follow again.

Press `m` during import or export to minimize the BACPAC job. Select **BACPAC job** in the footer or search for it in `Ctrl+P`. The job stays bound to its original target, including after `F6`. Check the final outcome before retrying. Quitting with a minimized job returns to its log first.

Press `y` to copy the retained activity events. Check object names before sharing them. Radverk keeps the latest 500 events. After **Finished** appears, use `Home` for the oldest retained event and `End` for the result. Press `Enter` to close the log.

## Compare a DACPAC with a database

For interactive review, press `m` on the database in **DBs**, supply a trusted DACPAC, leave **Save SQL** blank and choose `F4 Select objects`. Verify the file and fixed target, then press `Enter`. Use the matching DacFx helper. Filter and inspect objects as for live comparisons below. Press `Space` to change selection, `g` to review generated SQL and `s` to save a new script. The package stays on the source side. This workflow cannot publish or execute the script. Reopen comparison after changing the package or target.

For a single report, follow these steps.

Select the target in **DBs**, press `m` and choose a trusted local schema package. Use `Tab` or `↑` and `↓` to move between **DACPAC** and the optional **Save SQL** path. Review differences and use `Tab` to switch between the report and activity. Comparison leaves the target unchanged. Publishing is a separate operation.

## Compare two live database schemas

In **Objects**, press `d` to open **DBs**. Highlight the source database and press `l` (lowercase L), click **Diff** or choose **Compare two live database schemas** from `Ctrl+P`. To compare a trusted DACPAC with a database, use `m`.

1. Press `b` for **Target**. Choose a saved profile, then a database. Type to filter either list and press `Enter` to choose. You can use the same profile for both sides. Press `a` to change **Source**.
2. Check both environments, servers and databases. Press `w` to swap them. Press `Enter` to compare or `F6` to cancel a running comparison.
3. **Add**, **Delete** and **Change** describe what the target would need to match the source. Select a row and press `Enter` to inspect both definitions. Scroll with the arrows, page keys or mouse wheel. `Esc` goes back.
4. Press `/` and type part of a name, action or object type. Press `Enter` to finish filtering. Toggle `F2` for possible data loss and `F3` for included rows. `F4` clears all filters. You must reveal every included change before generating SQL.
5. Use `Space` to exclude or restore a change. DacFx groups some changes, marked `~`, with their parent object. For example, toggle the table to exclude a grouped column. Review the included rows after each change because dependencies can affect other selections.
6. Press `g` to review the generated target SQL and `s` to save a new private `.sql` file. Existing files are never replaced. Radverk never applies the script. **!** flags possible data loss. Review all SQL and SQLCMD directives before running a script elsewhere. Definitions and scripts may contain sensitive text.

This requires the matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) and `VIEW DEFINITION` on both databases. For a source build, build the helper from the same checkout. On Linux with session passwords, supply each password in **Connections** with `u` first. The comparison stops if the report exceeds 10,000 changes or a helper response exceeds 32 MiB. A separate master script is unsupported.

## Publish a DACPAC

In the Publish form use `F4` to inspect the last 50 publication attempts across all targets in this session. The history includes the local time, package filename, profile, database and outcome. Report generation alone creates no entry. If completion is unconfirmed, check the target before retrying. Press `Esc` to return.

In the deployment report press `F4` and type a name, action or risk marker to filter lines. Use `F5` for the read-only DacFx SQL preview. Blocked or oversized scripts have no preview. DacFx regenerates the deployment from the verified package and target. The preview itself is never executed. Press Esc to return to the full report and review it again before confirming. For an update, `F8` leaves the report for interactive Schema Compare and discards approval.

In update mode, `F7` opens a separate backup form for the selected database. `F8` opens a read-only comparison with the package path filled in. Both leave the publication form and require their own review. Return to Publish afterwards and obtain a fresh report.

Use a trusted local schema package and the matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac). Publishing can change a SQL Server database. Back up the target first and avoid concurrent schema changes.

1. Select the destination profile in **Connections**. Press `d` in **Objects** to open **DBs**. For an update, highlight the database first. Press `a`, click **Publish** or choose **Publish a trusted DACPAC** from `Ctrl+P`.
2. Enter the path to the `.dacpac` file. **Create new database** is the default. Press `Tab` or `↓` and enter an unused name. To update the highlighted user database instead, press `F3` or click **Update selected**. The update target is read-only.
3. Press `Enter` for a deployment report. Check the environment, server, database, **CREATE** or **UPDATE**, package path and SHA-256. Scroll with the arrows, page keys or mouse wheel. `Esc` cancels without publishing.
4. On **PROD**, type the exact destination database name again and press `Enter` to verify it. Use `Ctrl+U` to clear a mistake. Pasting does not fill the verification field. Verification alone does not publish.
5. At the end of the report, press `y` or click **Publish DACPAC** to apply the reviewed deployment. Radverk rechecks the package, target and report. Start a new review if anything changed.
6. Follow **Activity**. `F6` requests cancellation. A failed or interrupted publish may have created a database or applied changes. Check the target before retrying. Radverk refreshes the database list and affected catalogs after publishing.

Data loss protection stays on. Deployment alerts and reported drops, deletes or truncations block publication. Resolve them in the package or target and review again. Packages over 128 MiB, packages with table data or pre-plan, pre-deployment or post-deployment scripts, and reports over 501 lines or 24,000 characters are unsupported. For a read-only comparison with an existing database, use `m`.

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

Use **n New object** and press **Tab** to choose a table, view, procedure or scalar function. Type a name or `schema.name` without brackets and press **Enter**. Review the unsaved draft and save it under the project as a `.sql` file with **Ctrl+S**. Creating a draft does not run SQL, write files or start MSBuild.

Press **/** to search saved script paths and SQL identifiers. For example, search for `dbo.Orders` to include definitions, qualified references and possible unqualified matches. This is a case-insensitive lexical search. It skips comments and strings, including dynamic SQL, and can include unrelated identifiers. **Enter** jumps to a match. **Ctrl+B** returns to the list and **Esc** returns to the project. If the script has changed since the search or the open tab differs from disk, Radverk stops the jump. Save any edits or reopen the file, then repeat the search. Search supports UTF-8 scripts up to 2 MiB each, 64 MiB total and 2,000 matches.

1. Select a script with the arrows or mouse and press `Enter` to open it in a query tab. Use the usual editor controls and `Ctrl+S` to save. `Ctrl+B` opens or returns to the project. You can also search for **SQL project** in `Ctrl+P`.
2. **Only build trusted projects.** MSBuild can execute project code and restore dependencies. Press `b` to build or `a` to build with [SQL code analysis](https://learn.microsoft.com/en-us/sql/tools/sql-database-projects/concepts/sql-code-analysis/sql-code-analysis). Review the project path and press `y` to trust this one build or analysis. `Esc` cancels without launching MSBuild. Both use the saved files on disk and treat T-SQL warnings as errors. `F6` or `Esc` cancels a running build.
3. Press `Tab` or use `←` and `→` to switch between **Scripts** and **Diagnostics**. Select a diagnostic and press `Enter` to jump to the reported line and column when it points to an indexed script. Fix unresolved names or references, save and rebuild. Press `o` to open another project.
4. After a successful build, press `Esc`, select a **LOCAL** or **DEV** profile and press `d` in **Objects**. Highlight an existing user database in **DBs**, press `Ctrl+B` and choose `p` to review the update. Follow the [DACPAC review](#publish-a-dacpac) and check the target and proposed changes before confirming. The review alone makes no changes.

**Requirements and scope.** Use a UTF-8 project with a `Microsoft.Build.Sql` SDK declaration on the Project element or a child Sdk element. Convert legacy SSDT projects first. The browser lists regular `.sql` files below the project directory, skipping symlinks, `bin`, `obj`, `.vs` and `.git`. This is a folder listing. MSBuild determines which files participate in the build. Linked files outside the directory are not indexed.

Building requires a compatible .NET SDK on `PATH` and access to the project's NuGet dependencies or a populated cache. Tested with .NET SDK 10 and Microsoft.Build.Sql 2.4.0. Publishing also requires the matching [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac). Radverk accepts one DACPAC in a fresh temporary output directory. Starting another build discards the previous package, including on failure or cancellation. Rebuild after input changes, especially changes to external references that the local file checks cannot detect.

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

In either column preview, press `F3` to save a template beside the file. For `orders.csv` this creates `orders.csv.create.json` or `orders.csv.append.json` without replacing an existing file. These files contain column names and choices, so keep them private. They omit samples, credentials, the database and the destination table. Copy the template beside another CSV with the corresponding name. Choose the same format and press `F4` in the preview to load it. Source headers must match in order. With no header, check the positions yourself. Review the mappings and validate again before confirming.

For **Append**, press `F6` in the path or mapping dialog to switch between Standard and Swedish. Check the format and normalized samples before confirming. Decimal and numeric destinations reject excess precision or scale. Date destinations accept ISO dates. Text is preserved literally. Use `F8` to copy cell errors with the original row and column numbers. Templates store mappings separately from this format choice.

By default, use a decimal point and ISO dates. In the file dialog press `F6` for **Swedish** to also accept decimal commas and dates like `31/12/2026`. Use a semicolon delimiter or quote decimal commas in comma-separated files. Do not use thousands separators. The sample shows the original input. Conversion applies to decimal and date destinations only. Choose `nvarchar` to keep the literal spelling. Leading plus signs and leading zeroes suggest text. When creating a table, validation checks every row, including those beyond the first 100. If a leading plus sign conflicts with a numeric type, select `nvarchar` for the reported column to keep the sign.

In **Objects** on a live connection, press `c`, click **CSV** or choose **Create a new table from CSV** from `Ctrl+P`. The destination is the database shown in Objects. To append to an **existing** table instead, open its fixed preview and use `c` in **Results**. Press `Enter` for exact header matches or `F2` to map columns. In the mapping preview, use `↑` and `↓` to inspect each source and its first value, `←` and `→` to cycle writable destinations and `x` to skip. Unmatched headers start skipped. Press `F2` to change the file or `Enter` to validate all records. Check every mapping, omission and sample before confirming. Required columns must occur exactly once. A changed header requires a new mapping. If append validation finds invalid values, press `F8` or click **Copy report**. The CSV lists all detected cell errors by data row and original source position, including positions after skipped columns. No values or column names are copied. Fix malformed records or quoting first so every field can be located.

1. Enter a UTF-8 file path, an existing schema (default `dbo`) and a new table name. Use `Tab` or `Shift+Tab` to move and `Ctrl+U` to clear a field. On **Delimiter**, click ◀ or ▶ or press `←` or `→` to cycle through comma, semicolon, tab and pipe. From comma, ◀ wraps to pipe. `Space` selects the next delimiter. Click **Header row** or press `Space` on that field to toggle it.
2. Press `Enter` to preview up to five records. The first 100 data rows inform the proposed types, sizes and nullability. Without headers, columns start at `Column1`. Leading zeroes are preserved as text. Unquoted empty fields and unquoted `NULL` become SQL NULL. Use `""` for empty text and `"NULL"` for literal text. Radverk skips blank lines, so a one-column file needs `""` or `NULL` on a line for an empty value. Appending rows to an existing table follows the same rule.
3. Use `↑` and `↓` or `←` and `→` to select a column. You can also click a column in the sample or the list. Both views highlight the same column. Press `Enter` to edit the name, SQL type or **Allow NULL**. Supported types are `int`, `bigint`, `decimal(p,s)`, `bit`, `date` (YYYY-MM-DD) and `nvarchar(n)` or `nvarchar(max)`. Press `Enter` to save the override.
4. Press `x` to skip or restore a column. At least one column must be included. Press `r` to validate every data row against the included columns. Radverk selects the first invalid cell. Press `y` in the column list to copy a CSV report of all invalid cells with one-based data row and original column numbers. The report omits headers and values. Adjust the definition and try again. A quoted multiline field belongs to one record.
5. Review the destination, row count and `CREATE TABLE` statement. Scroll with the arrows or mouse wheel. Only `y` or **Create table** confirms the write, including in PROD. `Esc` steps back. Radverk checks the file again, creates the table and inserts the rows in one transaction. If **Name already in use** appears, choose another name. An existing object stays untouched even if another session created it after review. After success, Objects reloads.

SQL Server may treat different spellings as the same column name under the destination collation. In that case the wizard returns to the columns and identifies the conflicting positions when available. Press `Enter` to rename a column, press `r` to validate again, then review and confirm the revised definition.

The import accepts up to 8 MiB, 10,000 data rows, 1,024 columns and 250,000 data cells. SQL Server must support `OPENJSON` (database compatibility level 130 or later). The login needs permission to create a table in the chosen schema and insert rows.
