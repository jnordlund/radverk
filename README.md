# Radverk

Radverk is a terminal workspace for Microsoft SQL Server on macOS and Linux, inspired by Lazygit and SQL Server Management Studio (SSMS). Browse tables, run queries and inspect results side by side using your keyboard or mouse.

![Radverk demo showing a SQL query, synthetic user records and details for the selected row](assets/radverk-demo.png)

## Install and try the demo

Use a terminal at least 80 columns wide and 24 rows tall.

### macOS

On an Apple Silicon Mac with [Homebrew](https://brew.sh/), run

```sh
brew install jnordlund/radverk/radverk
```

Homebrew includes the SQL formatting and BACPAC/DACPAC tools and downloads their .NET runtime.

### Linux

On x86-64 Linux with glibc 2.34 or newer, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
```

This installs the latest stable Linux release in `~/.local/bin` without `sudo`. It includes SQL formatting and BACPAC/DACPAC tools. The tools require tar, ICU and either unzip or Python 3.

If you installed a preview, run the same command to switch to stable. Your profiles are preserved.

<details>
<summary>Download size and minimal installation</summary>

The installer downloads a private .NET 10 runtime and [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) from Microsoft, checks both downloads and tests both tools before installation. Allow about 116 MiB of extra downloads and 260 MiB of disk space. No system .NET SDK is required. Minimal systems may need the ICU runtime package (`libicu70` on Ubuntu 22.04, `libicu72` on Debian 12, `libicu` on Fedora 45 and Rocky Linux 9, or `icu` on Arch).

To skip the extra downloads and leave existing tools in place, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh -s -- --minimal
```

For [offline installation](#manual-installation-and-development), download the standalone script.

</details>

<details>
<summary>Verify the installer before running it</summary>

Starting with Preview 7, GitHub Actions signs a Sigstore attestation for the Linux release files. The [Pages workflow](.github/workflows/linux-pages.yml) verifies the installer before deployment. The one-line command trusts the script served by GitHub Pages and checks the installer's SHA-256 locally.

To verify the build independently, use a recent [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) in an empty directory. This example checks the repository, workflow and tag for Linux 0.1.2. The release notes also pin the exact source commit.

```sh
tag=v0.1.2
gh release download "$tag" --repo jnordlund/radverk --pattern radverk-linux.sh &&
gh attestation verify radverk-linux.sh --repo jnordlund/radverk \
  --signer-workflow jnordlund/radverk/.github/workflows/linux-package.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners &&
sh radverk-linux.sh --with-tools
```

Omit `--with-tools` for the CLI alone. The extra .NET runtime and SqlPackage downloads use separate checksums pinned in the installer.

</details>

### Start the demo

Run `radverk`. If your Linux shell can't find it, run `~/.local/bin/radverk`.

Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

## Connect to SQL Server

Use **SQL Server authentication** with a username and password. Start with a read-only login on a test database. Radverk requires TLS. macOS stores passwords in Keychain. Linux uses session passwords by default. Windows integrated authentication and Microsoft Entra ID are unsupported.

**Have a connection string?** Run this command and paste your ADO.NET connection string at the hidden prompt.

```sh
radverk profile import lab DEV
```

**Have a server name and login instead?** Replace the server, database and username below. On macOS, Radverk prompts for the password when saving. On Linux, it prompts when you test or open the profile. To save the password in your Linux desktop keyring, append `--secret-service` to `profile add` or `profile import`.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
```

Either command creates a profile called `lab`. Test the connection and open it with

```sh
radverk profile test lab
radverk lab
```

In **Connections**, select your profile and press `Enter` to browse its tables. To switch databases, press `d` and choose one for **new tabs**. Existing tabs keep their original database.

## Run your first query

Press `Esc`, then `n` to open a new tab. Click in **Query**, paste this SQL and press `F5`. Check **Results** for the database name and server time.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

| In Query | Action |
| --- | --- |
| `F5` | Run the selected SQL, or the whole script if nothing is selected |
| `u` in Results | Toggle live query statistics while a statement is running |
| `F6` | Request cancellation. Earlier writes may still take effect |
| `F7` | Format the selection or the whole script |
| `F8` | Run just the statement at the cursor |
| `Ctrl+Space` | Suggest tables, columns and SQL snippets |
| `Ctrl+O` / `Ctrl+S` | Open or save a SQL file |

**Check the active tab before running SQL.** Your login determines what you can change. On a `PROD` profile, Radverk asks you to confirm every custom query, including `SELECT`. The built-in table preview runs immediately.

### Organize connections

In **Connections** (`1`), press `p` to open **Profiles**. Select a profile and press `e`. Set **Group** to a name such as `Team` or a path such as `Team/Orders`. Change the path to move the profile, or clear it with `Ctrl+U` to return it to the top level. Leave the password blank when only moving a profile. Press `Ctrl+S` to review and `y` to save.

- In the connection tree, use `↑` and `↓` to browse, `PgUp` and `PgDn` to page through the list, or `Home` and `End` to jump to the first or last visible entry. Click a group or press `Enter` to toggle it. `←` collapses a group or moves to its parent. `→` expands it or selects its first child. A group never connects to SQL Server. The workspace remembers collapsed groups.
- Select a group and press `g` or click **Edit group** to rename or move the entire branch and set its color. Use a free destination path. Review with `Ctrl+S` and confirm with `y`. Existing tabs keep their databases and sessions.
- Enter a six-digit color such as `18BFAA`, or clear it to inherit. A profile's own diamond color takes precedence over the nearest group color. The environment label keeps its warning color.

### Run a Quick Query

1. Press `F3` and choose **Queries**. To save the entire editor as a new library file, press `Ctrl+N`, enter a name and press `Enter`.
2. Highlight the saved file and press `Ctrl+K` or click **Quick Queries**. Pick a free slot with `1`–`9`, the arrow keys or a click. Press `Enter` to save. Choosing another free slot moves the binding. `Ctrl+R` removes the highlighted binding and keeps the file.
3. In navigation mode, press `Space` to open **Quick Queries**. Check **Run on** for the profile and database selected in Objects, then press the assigned number. For example, press `Space`, release it, then press `1` to run the first slot.

You can also select a query with the arrow keys or mouse wheel and press `Enter`, or click a query to run it. Press `Esc` to cancel or `F3` to manage queries. To find a query by name, use `Ctrl+P`.

While you're typing SQL or filling in a text field, `Space` inserts a space. Press `Esc` to leave SQL editing before using the shortcut.

A Quick Query runs the saved SQL in a new tab with its own session. It uses the same history settings and `F6` cancellation as `F5`. On PROD, review the SQL and press `y` to run or `Esc` to cancel. Other environments run immediately. Opening the file with `Enter` in the library still leaves execution to you.

Bindings persist across restarts. If a file changes, review its contents and save its shortcut again. If you move or rename the file, remove the missing binding and assign the new file.

### Watch a running query

During a query, click **Live stats** in the Results header or choose **Show live query statistics** with `Ctrl+P`. In navigation mode you can also press `5` then `u`. You can keep editing while the view follows the submitted statement.

- The header shows the session, request, status and byte offset of the active statement. **Observed** counts rows produced by each operator. **Δ rows** shows the change since the previous sample, roughly one second apart. **Estimated** shows the optimizer's estimate. Counts can exceed estimates. A dash means unavailable.
- Use the wheel, arrows, `PgUp`, `PgDn`, `Home` or `End` to scroll. The view shows up to 256 operators. A trailing `+` indicates more.
- With Results focused, press `Esc` or click **Results** to stop watching. Switching tabs also stops sampling. Reopening the view never reruns SQL. `F6` requests cancellation of the query.

Each editor session has a unique SQL Server application name (`Radverk <UUID>`). Only opening the view starts a separate read connection. SQL Server must expose [request information](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-requests-transact-sql) and [operator profiles](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-query-profiles-transact-sql). Profiling must already be active when the statement starts. Missing permissions or unavailable counters leave ordinary results intact. Radverk does not enable profiling or change permissions.

### Explore an execution plan

Use `F9` for an estimated plan of one batch. **`F10` runs the SQL after confirmation and can commit writes.** Both open a separate diagnostics tab. After capture, click **Tree** in the Results header or focus **Results** with `5` and press `t`. The tree reads the captured plan without running SQL again.

- Use `↑` and `↓` or the wheel to select an operator. Use `←` and `→` to fold, expand or move between parent and child. Click a triangle or press `Space` to toggle a branch.
- Press `Enter` for the original operator fields. Scroll with the arrows or `PgUp` and `PgDn`. Press `Esc` to return to the tree, then `Esc` to return to the unchanged grid.
- Use `[` and `]` for statements in the tree or result sets in the grid. The tree includes all captured plan rows, even when the grid is filtered.

**Est. rows** includes estimated executions when available. **Actual** shows captured rows. **Est. cost** adds estimated CPU and I/O for the operator. The selected row also shows cumulative subtree cost. Both costs are optimizer estimates.

| Mark | Meaning |
| --- | --- |
| `!` | At least 20% of the statement's known local operator costs |
| `~` | At least a tenfold row difference, including zero versus a positive count |
| `—` | Metric unavailable |

### Compare two captured plans

1. Keep the plan tabs open. In **Results**, open **Tree** with `t`, then click **Compare** or press `c`. Comparing reads captured rows locally and never runs either query.
2. Select baseline **A** and press `Enter`. Repeat for comparison **B**. Each choice shows the tab, plan type, result number (R), statement number (S), connection and database. Check the SQL preview before confirming. You can compare statements within one tab or across tabs, including estimated and actual plans.
3. Browse differences with `↑`, `↓`, the wheel or a click. Press `Enter` for the original operator fields and ordered inputs. Switch between available sides with `←` and `→`. Use `Esc` to step back through the selections to the tree.

**Changed** includes different inputs, join types, access methods, indexes and metrics. **Removed** appears only in A and **Added** only in B. Matching uses operator names and objects, then table or join role. A `?` flags multiple possible matches paired in tree order. Check the details before drawing conclusions, especially with partial captures.

**Δ B − A** is an absolute difference in optimizer cost units, rows or executions. A zero baseline is valid. Missing measurements and differences that require them show `—`.

### Check T-SQL syntax while editing

With the matching [SQL helper](tools/sql), Radverk checks the active tab locally after a 400 ms pause, including in the offline demo. It never connects to SQL Server for this check, resolves object names or blocks execution. The helper from releases 0.1.1 and 0.1.2 predates live checks. For a source build, build the helper from the same checkout.

- Look for a red **!** in the gutter and an underline at the reported column. Focus **Query** to see the error count, line and column. Click **Syntax** for the full ScriptDom message.
- Click **!** to jump to a line's first error. Use `Alt+N` and `Alt+P` or the **›** and **‹** buttons to move through errors. Server errors remain in **Messages** with their own `F4` shortcut.
- Choose **Disable live syntax checks** in `Ctrl+P` to turn checks off for this session. Click **Syntax off** to resume. If **Syntax unavailable** appears, editing still works. Install or update the helper and toggle checks off and on to retry.

Live checks pause for SQLCMD scripts and documents over 1 MiB. Radverk displays up to 100 diagnostics for the current document.

### Run a SQLCMD script

In a live query tab, click **SQLCMD** or press `Ctrl+P` and choose **Toggle SQLCMD mode**. The button moves below the editor when you select SQL in a narrow panel. Look for **SQLCMD ON** in the header. Each new or restored tab starts with the mode off.

```sql
:setvar Region "North West"
SELECT N'$(Region)' AS Region;
GO
:r "./Seed Data/Customers.sql"
```

Press `F5` to review the selected text or the whole script. Check the connection, starting database, included files and expanded SQL before pressing `y`. Every environment requires confirmation. `Esc` cancels. The reviewed text is frozen, so edits to included files take effect on the next run. A SQL Server error can leave earlier batches committed.

- **Variables** use textual substitution, including inside SQL literals. Quote values with spaces and double embedded double quotes. Names are case-insensitive. Use `:setvar Region` to remove a variable. Only definitions within the current run or selection apply. Included files share definitions in script order. Radverk never imports environment variables.
- **Files** must be regular UTF-8 files. Each `:r` path is relative to the file containing it. An unsaved tab uses the directory where Radverk started. Put paths with spaces in double quotes. Only run trusted scripts. Includes can read local files and SQL can change databases.
- **Validation** stops before sending any batch on missing variables, unreadable files, cycles or unsupported commands such as `GO 2`, `:connect` and `:!!`. Shell commands never run. Limits are 8 MiB each for total input and expansion, 200,000 output lines, 256 includes and 32 nesting levels.
- **Errors** in Messages link to the source line when SQL Server reports a direct batch location. Click the error or press `F4` to open the reviewed version of an included file. It may differ from the current file on disk.
- `F9`, `F10` and `F11` also review expanded SQL. Estimated plans require one batch. Formatting and running the current statement (`F7` and `F8`) are unavailable in this mode. SQLCMD runs are omitted from query history to keep included contents and variable values out of local history.

## Capture and inspect Extended Events

In **Objects**, press `d`, highlight a user database and press `p` or click **Profiler**. Check the target and capture settings before pressing `y`. Creating a server event session requires permission to manage Extended Events and read server performance views. **Other sessions can expose sensitive SQL and literals.** Capture only with permission.

- Press `t` for completed batches and RPCs, batches only, RPCs only or completed statements. Use `d` for 60, 300, 900 or 10 seconds and `b` for 100, 256, 1,000 or 25 events. Each capture starts with a 1 MiB rolling target. The defaults are 60 seconds and 100 events.
- Press `n` to review another capture on the same database. Keep up to four captures in the dialog. Click a capture or press `←` or `→` to switch. `F6` or `Esc` stops the selected capture. Stop all live captures before closing with `Enter`. Closing discards the in-memory snapshots.
- Press `f` to filter by session ID, application, minimum duration in whole milliseconds and SQL text. Use `Tab` to move, `Ctrl+U` to clear a field and `Enter` to apply. Text matches ignore case. Filters affect the retained snapshot and export. They do not narrow collection on the server.
- Review server drops, lost buffers, events omitted from the snapshot and XML truncation separately. The latest snapshot can hold fewer events than the configured maximum. Clipped values are marked. Live SQL is limited to 400 UTF-16 units and application names to 256.
- Press `x` to freeze the filtered snapshot for export. Enter a new JSON file path. Radverk never overwrites an existing file here. Treat the exported file as sensitive.

Radverk requests removal of each session it creates. If **Cleanup unconfirmed** appears or the client exits unexpectedly, ask the server administrator to check the exact session name before removing it.

### Read a local XEL file

Press `Ctrl+P`, search for `xel` and choose **Open offline XEL event file**. This works in the demo with the matching [BACPAC helper](tools/bacpac). The reader uses Microsoft XELite locally without a SQL connection. Select a file up to 64 MiB. The first 1,000 events are displayed in reverse file order. Available fields depend on the source events and actions. Use the same filters and JSON export, or `F6` to cancel loading.

## Compare Query Store performance

With a live connection, press `d` in **Objects**, highlight a database and press `u` or click **Query Store**. The dashboard uses a separate read-only workflow. It never enables collection, changes database settings or executes the SQL shown in the list. Captured SQL may include other users' sensitive data.

The dashboard ranks up to 50 query IDs. **A** is the newer window and **B** is the preceding window. **Δ** is the percentage change from B to A. A dash means there are no measurements or no usable baseline. A window marked **in progress** includes the current interval, so its totals cover less elapsed time.

- Press `d` for duration in ms, `c` for CPU in ms, `l` for logical reads in 8 KiB pages or `e` for execution count. Press `a` to switch between totals and averages per execution. Averages include every execution across all plans. Use `Tab` to rank by the other window.
- Press `w` to cycle through 24 hours, 7 days, 1 hour and 6 hours. Each window spans at least one configured interval. Windows use interval start times in UTC, including the start and excluding the end. Move by one window with `←` and `→`. Press `r` to return to the latest data.
- Click a row or press `Enter` for wait totals by category when available, the most recent 100 plan and interval combinations per window, and up to 8,192 characters of SQL. Use the wheel, arrows or page keys to scroll and `End` to reach the SQL. `Esc` goes back or closes the dashboard.
- Press `F6` to cancel a read. Each request uses a new connection with a 20-second timeout. Your editor transaction and local history stay separate.

Query Store requires SQL Server 2016 or later. Ask the database owner about disabled capture or missing permissions. Microsoft lists [database permissions and capture modes](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-database-query-store-options-transact-sql) and [wait statistics availability](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-query-store-wait-stats-transact-sql).

## Compare two live database schemas

In **Objects**, press `d` to open **DBs**. Highlight the source database and press `l` (lowercase L), click **Diff** or choose **Compare two live database schemas** from `Ctrl+P`. To compare a trusted DACPAC with a database, use `m` as before.

1. Press `b` for **Target**. Choose a saved profile, then a database. Type to filter either list and press `Enter` to choose. You can use the same profile for both sides. Press `a` to change **Source**.
2. Check both environments, servers and databases. Press `w` to swap them. Press `Enter` to compare or `F6` to cancel a running comparison.
3. **Add**, **Delete** and **Change** describe what the target would need to match the source. Select a row and press `Enter` to inspect both definitions. Scroll with the arrows, page keys or mouse wheel. `Esc` goes back.
4. Use `Space` to exclude or restore a change. DacFx groups some changes, marked `~`, with their parent object. For example, toggle the table to exclude a grouped column. Review the included rows after each change because dependencies can affect other selections.
5. Press `g` to review the generated target SQL and `s` to save a new private `.sql` file. Existing files are never replaced. Radverk never applies the script. **!** flags possible data loss. Review all SQL and SQLCMD directives before running a script elsewhere. Definitions and scripts may contain sensitive text.

This requires the matching [DacFx helper](tools/bacpac) and `VIEW DEFINITION` on both databases. For a source build, build the helper from the same checkout. On Linux with session passwords, supply each password in **Connections** with `u` first. The comparison stops if the report exceeds 10,000 changes or a helper response exceeds 32 MiB. A separate master script is unsupported.

## Work with a SQL database project

Open an SDK-style `.sqlproj` with `Ctrl+O` or run `radverk path/to/Store.sqlproj`. Use `radverk dev path/to/Store.sqlproj` with a saved development profile. Opening the project reads XML and lists local scripts. It does not evaluate MSBuild, restore packages, build or deploy.

1. Select a script with the arrows or mouse and press `Enter` to open it in a query tab. Use the usual editor controls and `Ctrl+S` to save. `Ctrl+B` opens or returns to the project. You can also search for **SQL project** in `Ctrl+P`.
2. **Only build trusted projects.** MSBuild can execute project code and restore dependencies. Press `b` to build or `a` to build with [SQL code analysis](https://learn.microsoft.com/en-us/sql/tools/sql-database-projects/concepts/sql-code-analysis/sql-code-analysis). Both use the saved files on disk and treat T-SQL warnings as errors. `F6` or `Esc` cancels a running build.
3. `Tab` switches between **Scripts** and **Diagnostics**. Select a diagnostic and press `Enter` to jump to the reported line and column when it points to an indexed script. Fix unresolved names or references, save and rebuild. Press `o` to open another project.
4. After a successful build, press `Esc`, select a **LOCAL** or **DEV** profile and press `d` in **Objects**. Highlight an existing user database in **DBs**, press `Ctrl+B` and choose `p` to review the update. Follow the [DACPAC review](#publish-a-dacpac) and check the target and proposed changes before confirming. The review alone makes no changes.

**Requirements and scope.** Use a UTF-8 project with a `Microsoft.Build.Sql` SDK declaration on the Project element or a child Sdk element. Convert legacy SSDT projects first. The browser lists regular `.sql` files below the project directory, skipping symlinks, `bin`, `obj`, `.vs` and `.git`. This is a folder listing. MSBuild determines which files participate in the build. Linked files outside the directory are not indexed.

Building requires a compatible .NET SDK on `PATH` and access to the project's NuGet dependencies or a populated cache. Tested with .NET SDK 10 and Microsoft.Build.Sql 2.4.0. Publishing also requires the matching [DacFx helper](tools/bacpac). Radverk accepts one DACPAC in a fresh temporary output directory. Starting another build discards the previous package, including on failure or cancellation. Rebuild after input changes, especially changes to external references that the local file checks cannot detect.

## Publish a DACPAC

Use a trusted local schema package and the matching [DacFx helper](tools/bacpac) from this checkout. Publishing can change a SQL Server database. Back up the target first and avoid concurrent schema changes.

1. Select the destination profile in **Connections**. Press `d` in **Objects** to open **DBs**. For an update, highlight the database first. Press `a`, click **Publish** or choose **Publish a trusted DACPAC** from `Ctrl+P`.
2. Enter the path to the `.dacpac` file. **Create new database** is the default. Press `Tab` and enter an unused name. To update the highlighted user database instead, press `F3` or click **Update selected**. The update target is read-only.
3. Press `Enter` for a deployment report. Check the environment, server, database, **CREATE** or **UPDATE**, package path and SHA-256. Scroll with the arrows, page keys or mouse wheel. `Enter` or `Esc` at this stage cancels without publishing.
4. At the end of the report, press `y` or click **Publish DACPAC** to apply the reviewed deployment. Radverk rechecks the package, target and report. Start a new review if anything changed.
5. Follow **Activity**. `F6` requests cancellation. A failed or interrupted publish may have created a database or applied changes. Check the target before retrying. Radverk refreshes the database list and affected catalogs after publishing.

Data loss protection stays on. Deployment alerts and reported drops, deletes or truncations block publication. Resolve them in the package or target and review again. Packages over 128 MiB, packages with table data or pre-plan, pre-deployment or post-deployment scripts, and reports over 501 lines or 24,000 characters are unsupported. For a read-only comparison with an existing database, use `m`.

## Import or export a BACPAC

With a live connection, focus **Objects** and press `d` to open **DBs**.

- **Import** — Press `i`, enter a local file path such as `~/Downloads/Sample.bacpac`, then press `Tab` and enter a new database name. Your login needs permission to create databases.
- **Export** — Select the database, press `x` and enter a new file path such as `~/Sample.bacpac`.

Press `Enter` to review the details. Check the server, database and file before confirming with `y`. If you cancel an import, check for a partially created database before retrying.

## Design a SQL Server table

With **Objects** focused on a live database, press `g`, click **Design** or choose **Table designer** from `Ctrl+P`. The designer uses the database in Objects, which can differ from the active query tab.

1. Choose `n` for a new table or `e` to load the selected table. For a new table, enter the name and use `Tab` to change the default schema (`dbo`). Enter names without brackets. Radverk quotes them for SQL Server.
2. Press `a` to add a column or select a row and press `Enter` to edit it. Use `Tab` and `Shift+Tab` to move, `Ctrl+U` to clear text and `Space` to toggle a checkbox. Press `Enter` to save the column in the draft or `Esc` to discard the edit.
3. Enter a type such as `int`, `nvarchar(80)`, `decimal(12,2)` or `datetime2(3)`. Defaults accept numbers, quoted strings and common functions such as `GETDATE()`. New identity columns use `IDENTITY(1,1)`. Check **Primary key** on multiple columns for a composite key in column order.
4. Use `t` to change a new table's name or schema. `Delete` removes a draft column or marks an existing column for removal. Press it again to restore a marked column. **!** and **DEL** flag changes that need extra review.
5. Press `g` to open the generated SQL in a new editable query tab. Nothing runs automatically. Review the script and back up important data before using `F5`. PROD still requires confirmation. After a successful committed run, Radverk reloads the object catalog.

Existing column names, identity settings and primary keys are protected. Tables with other indexes, foreign keys, checks or triggers only allow additions. Unsupported definitions such as computed columns stop loading. For existing tables, the generated script checks the table identity and modification time and uses its own transaction. Reopen the designer if the table has changed. Changes you make directly in the editor can bypass these checks.

## Create a table from CSV

In **Objects** on a live connection, press `c`, click **CSV** or choose **Create a new table from CSV** from `Ctrl+P`. The destination is the database shown in Objects. To append to an **existing** table instead, open its fixed preview and use `c` in **Results**. That flow requires an exact header match for the columns you supply.

1. Enter a UTF-8 file path, an existing schema (default `dbo`) and a new table name. Use `Tab` or `Shift+Tab` to move and `Ctrl+U` to clear a field. Press `Space` or click to cycle between comma, semicolon, tab and pipe or to toggle **Header row**.
2. Press `Enter` to preview up to five records. The first 100 data rows inform the proposed types, sizes and nullability. Without headers, columns start at `Column1`. Leading zeroes are preserved as text. Unquoted empty fields and unquoted `NULL` become SQL NULL. Use `""` for empty text and `"NULL"` for literal text.
3. Select a column with the arrows or mouse. The sample follows the selected column. Press `Enter` to edit the name, SQL type or **Allow NULL**. Supported types are `int`, `bigint`, `decimal(p,s)`, `bit`, `date` (YYYY-MM-DD) and `nvarchar(n)` or `nvarchar(max)`. Press `Enter` to save the override.
4. Press `r` to validate every data row. If a value does not fit, Radverk shows the offending row and selects the column. Adjust the definition and try again. A quoted multiline field belongs to one record.
5. Review the destination, row count and `CREATE TABLE` statement. Scroll with the arrows or mouse wheel. Only `y` or **Create table** confirms the write, including in PROD. `Esc` steps back. Radverk checks the file again, creates the table and inserts the rows in one transaction. An existing object is never replaced. After success, Objects reloads.

The import accepts up to 8 MiB, 10,000 data rows, 1,024 columns and 250,000 data cells. SQL Server must support `OPENJSON` (database compatibility level 130 or later). The login needs permission to create a table in the chosen schema and insert rows.

## Find objects and columns

Press `/` or click **Find** in **Objects**. Type an object name, `schema.name`, column or parameter. Matches come from the database selected in the tree. Exact names appear first.

- Press `Tab` to switch between the search and an exact schema filter. Use `←` and `→` to cycle through object types. You can also click either field or the arrows beside **Type**. `Ctrl+U` clears all filters.
- Move with `↑`, `↓`, the mouse wheel, `PgUp`, `PgDn`, `Home` or `End`. Press `Enter` or click a match to reveal it. For columns and parameters, Radverk opens the right page and marks the field.
- Press `Esc` to keep your previous selection. If the catalog changes, reopen **Find** to search the new catalog.

## Work with results

- **Preview a table** — Press `v` on a table or view in **Objects** to preview it.
- **Edit a cell** — Open a table preview from **Objects** and press `e` on an eligible cell. Review the row and proposed change before confirming. Results from your own SQL are read-only in the grid.
- **Export rows** — In **Results**, press `x` and enter `~/report.csv`, `~/report.json` or `~/report.xlsx`. The file includes visible columns and filtered rows in their current order. A preview exports only the current page.

Check for **Partial** before relying on an export. A query normally loads up to 10,000 rows per result. `F11` **runs the SQL again** after review and raises the limit to 100,000 rows for that run. Both modes have a 64 MiB limit per run.

## Find commands and shortcuts

Click **Commands** or press `Ctrl+P` to search actions for the current panel. Press `Esc` to leave text input before using navigation shortcuts.

| In navigation mode | Action |
| --- | --- |
| `1` – `5` | Focus Connections, Objects, Queries, Query or Results |
| `?` | Show keyboard shortcuts |
| `z` | Maximize the current panel or restore the layout |
| `h` | Reopen a query from history without running it |
| `q` | Quit |

**Save your SQL before quitting.** Radverk restores tabs, file paths, database targets and layout when you reopen a profile. Unsaved text and result rows are excluded.

**In the source build**, files on an unresponsive network drive show **Loading** during workspace restoration. You can switch tabs and open local files while you wait. When the drive responds, untouched tabs load automatically. If you edited a waiting tab, Radverk keeps your changes as a **Draft** and asks for a path when you save. An unmounted drive normally produces **Missing** tabs. Remount the drive and reopen the workspace to retry.

## Update or uninstall

**Linux** — Run the [Linux installation command](#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

```sh
curl -fsSL https://jnordlund.github.io/radverk/preview | sh
```

Check your build with `radverk --version` or `radverk -V`. For example, `radverk 0.1.2` is the first stable Linux release and `radverk 0.1.2-linux.7` is Preview 7. Previews 1 and 2 both report `radverk 0.1.1`.

If the installer finds an unfamiliar or modified binary, inspect `~/.local/bin/radverk` first. To replace it deliberately, change the end of the command to `| sh -s -- --replace`. To uninstall, run `rm -f ~/.local/bin/radverk ~/.local/share/radverk/installed.sha256`.

To also remove the private runtime and tools installed by Radverk, run

```sh
tools="$HOME/.local/libexec/radverk"
if [ -f "$tools/.radverk-managed" ]; then rm -rf -- "$tools"; fi
```

**macOS** — Update with Homebrew.

```sh
brew update
brew upgrade jnordlund/radverk/radverk
radverk --version
```

To uninstall, run `brew uninstall jnordlund/radverk/radverk`.

Both uninstall methods keep your profiles and saved passwords. To delete a profile and its saved password, run `radverk profile remove lab` before uninstalling.

## Compatibility and requirements

[Radverk 0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1) is available for **Apple Silicon (arm64)**. [Radverk 0.1.2 for Linux](https://github.com/jnordlund/radverk/releases/tag/v0.1.2) requires x86-64, glibc 2.34 or newer, the GCC runtime and system CA certificates. The installer uses curl, gzip and coreutils. There are no release packages for Intel Macs or Windows.

| Test environment | What we verified |
| --- | --- |
| Arch Linux, Fedora 45, Rocky Linux 9.9, Debian 12 and Ubuntu 22.04 on x86-64 | Installation, updates, the interactive demo and SQL Server logins in isolated environments |
| Omarchy 4.6.1 on x86-64, Hyprland and Foot in a VM | Radverk 0.1.2 candidate demo, Wayland clipboard including Super+V, and GNOME Keyring |
| Ubuntu 26.04.1 on x86-64 | SQL Server 2022 Developer logins, queries, transactions, cancellation, BACPAC transfers and DACPAC comparison |
| macOS 27.2.1, Apple Silicon, Rex 1.0.1 | Keyboard and mouse controls, SQL logins, queries, formatting, BACPAC import and export, and DACPAC schema comparison against SQL Server 2022 Developer |
| macOS 27.2.1, Apple Silicon, Homebrew 7.0.21 | Installation from the public tap, upgrade from 0.1.0 and removal with the saved profile intact |
| macOS 15.8.3, Apple Silicon, [GitHub Actions](https://github.com/jnordlund/radverk/actions/runs/50218542909) | Build, automated tests, command-line installation and package checks |

On Omarchy, use the [Linux command](#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.

We tested the interactive interface in Rex. Homebrew and manual installation tests used isolated directories on an existing Mac. First launch on a fresh macOS installation remains unverified.

## Help

<details>
<summary>Manage profiles, passwords and query history</summary>

Press `Esc`, then `1` and `p` to manage profiles in **Connections**, or run `radverk profile list` in your terminal. Use `LOCAL`, `DEV`, `STAGE` or `PROD` to label each environment.

Radverk stores settings in `~/.config/radverk/config.toml`. Passwords stay in macOS Keychain, Linux Secret Service or session memory. History stays in memory by default. Starting with `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive values.

</details>

<details>
<summary>Save a Linux password or connect over SSH</summary>

Linux prompts for a password when opening or testing a connection. With session storage, importing a connection string discards any password it contains. Press `1`, select a profile and press `u` to supply a password for the current process.

- **Save a password** in an unlocked Secret Service keyring such as GNOME Keyring. Use `radverk profile edit lab --secret-service` or choose **Secret Service** under **Password storage** in the profile editor.
- **Bypass the keyring once** with `radverk lab --session-only` or `radverk profile test lab --session-only`. This works over SSH and leaves the saved password intact.
- **Stop saving** with `radverk profile edit lab --session-only`. This removes the keyring entry. Unlock the keyring before changing or deleting a saved login.

Save open SQL before editing credentials or switching storage. These changes reset the profile's workspace.

</details>

<details>
<summary>Copy and paste on Linux</summary>

Install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Press `y` in **Results** to copy a cell or selection. In **Query**, select SQL and press `Ctrl+C`. Paste with your terminal's paste shortcut. Without a display or clipboard helper, press `x` in **Results** to export a file.

</details>

<details>
<summary>Connect to a local SQL Server with a self-signed certificate</summary>

Use a trusted certificate matching the server name whenever possible. For a local server you control, you can add `TrustServerCertificate=True` to the imported connection string or pass `--trust-server-certificate` to `radverk profile add`. This keeps encryption but skips server identity verification. Radverk only permits it for `LOCAL` or `DEV` profiles on loopback addresses such as `127.0.0.1`.

</details>

<details>
<summary>SQL formatting or BACPAC tools are missing</summary>

On Linux, run the [online installer](#linux) without `--minimal` to add both tools. On macOS, [upgrade with Homebrew](#update-or-uninstall) to 0.1.1 or later. For source builds and manual installs, see the [optional tool setup](#manual-installation-and-development).

</details>

## Manual installation and development

<details>
<summary>Install offline or add optional tools</summary>

**Linux** — Download `radverk-linux.sh` from [release v0.1.2](https://github.com/jnordlund/radverk/releases/tag/v0.1.2). Run `sh radverk-linux.sh` to install the CLI offline or `sh radverk-linux.sh --with-tools` to download the tools as well. Append `--replace` to update an existing copy.

**macOS** — Download `radverk-0.1.1-aarch64-apple-darwin.tar.gz` and its `.sha256` file from [release v0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1) into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-0.1.1-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-0.1.1-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Expect `radverk 0.1.1`. Run `./radverk` to open the demo. Queries and table previews work without any additional tools.

**Optional tools** — Skip this step if you used Homebrew or the standard Linux online installer. To build either tool yourself, install the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) and use the tag for your installed release. For example, use `v0.1.2` for Linux 0.1.2 or `v0.1.1` for macOS.

```sh
tag=v0.1.2
git clone --branch "$tag" --depth 1 https://github.com/jnordlund/radverk.git radverk-source
cd radverk-source
```

**[SQL tools](tools/sql)** use Microsoft ScriptDom locally. Current source builds also use this helper for live syntax checks. `F7` formats SQL. `F8` selects and executes the statement at the cursor.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

**[BACPAC and DACPAC operations](tools/bacpac)** use Microsoft DacFx. Open **DBs** to import or export a BACPAC, extract a schema, compare a trusted DACPAC with a database or review a DACPAC deployment. A cancelled import may leave a partially created database. Check it before retrying.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```

</details>

<details>
<summary>Build from source and run tests</summary>

Use stable Rust with Xcode Command Line Tools on macOS. On Linux, install a C toolchain, pkg-config and OpenSSL development files. On Ubuntu, the packages are `build-essential`, `pkg-config` and `libssl-dev`.

```sh
git clone https://github.com/jnordlund/radverk.git
cd radverk
cargo install --locked --path .
```

Make sure Cargo's binary directory (usually `~/.cargo/bin`) is on your `PATH`. To try the demo without installing, run `cargo run --release --locked` from the checkout.

From the repository root, run the common [CI checks](.github/workflows/ci.yml). The Python scripts require Python 3.9 or later.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

With a matching SQL helper installed, run `cargo test --locked --bin radverk scriptdom -- --ignored` to check diagnostics, formatting and statement selection offline.

On Linux, install `dbus-run-session`, `gnome-keyring-daemon` and `secret-tool` for the isolated keyring test.

```sh
cargo test --locked --test secret_service -- --ignored
python3 scripts/test-linux-installer.py
python3 scripts/test-linux-pages.py
python3 scripts/test-linux-draft.py
```

On macOS, also run

```sh
python3 scripts/test-notices.py
python3 scripts/test-install-archive.py
python3 scripts/test-install.py
```

- **Linux package** — On x86-64 Debian 12 with `binutils`, the .NET 10 SDK and the Linux build dependencies, run `python3 scripts/package-linux.py`. Add `--test-tools` to download and test the private runtime and both tools. The standalone installer, archive, their SHA-256 files and the Arch `PKGBUILD` are written to `target/linux/`. The Arch recipe installs the CLI only.
- **Local macOS package** — `python3 scripts/test-install.py --archive` writes a test archive and its SHA-256 file under `target/`. Use the .NET 10 SDK for `--archive` and `--homebrew`. Both modes compile the two managed Radverk assemblies from locked dependencies. CI's default CLI check validates the executable and license files without building the tools.
- **Terminal** — With Rex installed, `python3 scripts/test-terminal.py` exercises the demo, mouse interactions and terminal restoration in isolated sessions.
- **Workspace** — On macOS with Rex, run `python3 -B scripts/test-workspace.py`. The test mounts a temporary read-only WebDAV share on loopback, checks a disconnected volume, then pauses its own server with the volume still mounted. It checks local file access, unsaved edits and recovery, and verifies that no database connection was opened.
- **SQL Server** — The [integration runner](scripts/test-mssql.py) uses OpenSSL and a locally available `mcr.microsoft.com/mssql/server:2022-latest` image with amd64 support. Use Docker Desktop's `desktop-linux` context on macOS or a local Docker Engine Unix socket on Linux. It creates a disposable server on loopback, runs synthetic tests and removes the container.

For repeatable SQL regression tests on macOS, run the driver and app tests first, then the Rex suite. The second command also needs Rex and Swift. Both suites create their own temporary SQL Server and use synthetic data. Rex uses a separate test clipboard. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py &&
  ACCEPT_EULA=Y python3 scripts/test-rex.py
```

Wait for both commands to finish before starting another SQL suite. Each suite verifies committed rows and the contents of the alternate database from a separate connection before removing its container. If a run times out, keep the `TIMING` lines and the failing step. Rex times include terminal input and screen updates.

If macOS asks for Keychain access again after a rebuild, use [the local signing script](scripts/build-local.sh) with an Apple Development identity. Run `./scripts/build-local.sh` and use `./target/local/radverk` consistently for profile commands and interactive sessions.

</details>

<details>
<summary>Build and verify a Linux release candidate</summary>

To try a build without creating a release, run [Package Linux](.github/workflows/linux-package.yml) from the Actions tab. Choose a trusted revision and optionally enter a tag such as `v0.1.2` to test the version shown by the binary. The workflow tests both the offline and full installations in Debian 12 and saves the files as the `radverk-linux-x86_64` artifact for 14 days.

To prepare a release, push a new tag matching the version in `Cargo.toml`. Use `vX.Y.Z-linux.N` for preview number N or `vX.Y.Z` for a stable release. A separate job attests the five Linux files on tag pushes. The draft job verifies the provenance of each file against the workflow, tag and commit before attaching files to a GitHub release draft. It preserves any macOS assets and refuses to replace conflicting files or change a published release. If an upload is interrupted, rerun the failed draft job to reuse the original build.

Review the draft, its channel, checksums and release notes before publishing it on GitHub. Publication triggers the [Pages workflow](.github/workflows/linux-pages.yml) for `/preview` and `/install`.

</details>

<details>
<summary>Build and verify an Apple Silicon release candidate</summary>

Use a trusted Git revision, a native ARM64 Rust toolchain, the .NET 10 SDK and Xcode. From the checkout, run

```sh
python3 scripts/release_macos.py HEAD
```

The script builds the committed source in a temporary directory, using the macOS SDK from `/Applications/Xcode.app`. Pass `--xcode /path/to/Xcode.app` to select another installation. Local changes to the application are excluded. The default build is ad hoc signed for local testing only.

The output directory `target/candidates/<commit>/local/` contains the archive, its SHA-256 file, a generated `radverk.rb` for the tap and a `build.json` record with toolchain versions and file hashes. Publish only the formula generated alongside the final signed archive. Run `shasum -a 256 -c *.sha256` in that directory to check the archive. Move any existing candidate out of the way before rebuilding the same revision and signing mode.

To prepare a distribution candidate, pass `--developer-id SHA1` with the exact fingerprint of a valid Developer ID Application identity from `security find-identity -v -p codesigning`. This uses the signing key and requests a secure timestamp. The script checks the selected certificate, [Apple's Developer ID requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/), hardened runtime and timestamp on the unpacked executable. It saves a successful build under `developer-id/` alongside the local directory. Notarization and publication are separate steps.

### Check a candidate with Homebrew and Rex

On an Apple Silicon Mac with Homebrew and Rex, run the following command from the checkout. Replace the path with a trusted build record. Keep the local archive next to it.

```sh
python3 -u scripts/test-install.py --candidate path/to/build.json
```

This rehearses installation using a loopback download and a temporary tap. The test uses a disposable Homebrew prefix, cache, profile and Rex session. It checks the downloaded archive against the record, verifies the installed executable and license files, runs `brew test`, exercises the demo, then uninstalls Radverk and checks that the synthetic profile survived. Homebrew downloads the pinned Microsoft resources and can download Ruby dependencies for its tests. The installed demo checks F7 and F8 with an empty home directory.

After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --scripts` on macOS with Docker Desktop and Rex to test object scripting and the table designer against a disposable database.

To test an SDK-style SQL project on macOS, use Rex, Docker Desktop, the .NET 10 SDK and NuGet access for Microsoft.Build.Sql 2.4.0. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --project`. The test repairs a view, analyzes the project and publishes to a disposable database after review.

To test DACPAC export, comparison, publishing and live schema comparisons on macOS, use Docker Desktop, Rex and the .NET 10 SDK. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --dacpac`. This builds the client and helper and checks that comparisons leave the synthetic databases unchanged. It also creates and updates a disposable target, repeats the deployment and checks cancellation, stale reviews and blocked destructive changes.

To exercise BACPAC export and import against a disposable local SQL Server, use Docker Desktop, Rex, the .NET 10 SDK for test fixture creation and an installed 0.1.1 build. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 scripts/test-mssql.py --databases --binary "$(brew --prefix jnordlund/radverk/radverk)/bin/radverk"`. The test uses a temporary profile and synthetic data.

For the distribution check, start on a clean Mac with no prior Radverk installation. Bring the trusted Developer ID build record and these test scripts. Append `--tap OWNER/NAME` with the intended GitHub tap. This mode fetches the archive over HTTPS through the tap and requires no local build or archive. Only use a trusted tap. The test grants trust to its Radverk formula in the temporary Homebrew installation. Save the command output, including warnings, and note any macOS prompts separately.

### Check a Homebrew upgrade

Use two trusted build records with different archive and executable hashes. To rehearse locally, place each archive beside its own record and run

```sh
python3 -u scripts/test-install.py --previous-candidate old/build.json --candidate new/build.json
```

The local tap uses a formula revision for two builds of the same version. A higher version works too. The test installs the older build, creates a synthetic profile once, runs `brew upgrade`, checks the new executable and profile after cleanup, then runs the Rex demo and uninstalls.

For the distribution test on a clean Apple Silicon Mac, use two Developer ID records and append `--tap OWNER/NAME --previous-tap-revision OLD_SHA`. Use the full 40-character Git commit of the trusted tap that served the older archive. The current tap tip must serve the newer build with a higher version or formula revision. Both HTTPS downloads must still be available. Save the output with both tap commits, download and installed binary SHA-256 hashes, and warnings. A local rehearsal only tests the temporary tap.

</details>

<details>
<summary>Test the manual SQL and BACPAC setup on a clean Mac</summary>

Use the standalone 0.1.1 executable and run the test from the [source revision with the test runner](https://github.com/jnordlund/radverk/tree/0dcc86549de6eb7677545744b8fb9f997489c634). The runner was added after the v0.1.1 tag. Install Rex, the .NET 10 SDK and the SQL Server test prerequisites listed under **Build from source and run tests**. After accepting the SQL Server Developer license, replace the path below and run

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --manual-tools --binary /path/to/radverk
```

The test checks the missing-tool messages, builds both tools in a temporary home and exercises F7, F8, BACPAC export and import, and DACPAC schema comparison against a disposable SQL Server. The private test home links to your macOS Keychains directory for the temporary profile and can reuse the NuGet package cache. The test removes its profile and temporary files on exit. Record whether the Mac itself was clean.

</details>

## License

Radverk is distributed under the [MIT License](LICENSE). The [bundled license texts](licenses) supplement the dependency notices generated during packaging.
