# Performance

## Choose a diagnostic

Use `F9` for an estimated plan of a single batch. **`F10` executes the SQL after confirmation and can commit writes.** Both open a diagnostics tab. Start with an estimate if execution could change data.

- **A query is still running.** [Watch live row counts](#watch-a-running-query) without submitting it again.
- **Two runs behave differently.** [Compare captured plans](#compare-two-captured-plans) to spot a different join or index.
- **The slowdown happened yesterday.** [Compare Query Store windows](#compare-query-store-performance) to find which statements took longer.
- **You need a trace.** [Capture events or open an XEL file](#capture-and-inspect-extended-events).

## Watch a running query

During a query, click **Live stats** in the Results header or choose **Show live query statistics** with `Ctrl+P`. In navigation mode you can also press `5` then `u`. You can keep editing while the view follows the submitted statement.

- The header shows the session, request, status and byte offset of the active statement. **Observed** counts rows produced by each operator. **Δ rows** shows the change since the previous sample, roughly one second apart. **Estimated** shows the optimizer's estimate. Counts can exceed estimates. A dash means unavailable.
- Use the wheel, arrows, `PgUp`, `PgDn`, `Home` or `End` to scroll. The view shows up to 256 operators. A trailing `+` indicates more.
- With Results focused, press `Esc` or click **Results** to stop watching. Switching tabs also stops sampling. Reopening the view never reruns SQL. `F6` requests cancellation of the query.

Press `f` to hold the display while sampling continues. Use `[` and `]` to step through the most recent 60 samples. Press `f` to follow the latest sample again. **Stale** warns after three seconds without an update. **gaps** counts missing requests or failed samples. A missing sample breaks the delta calculation. A measured zero remains zero.

Press `y` to copy the buffered series as JSON, including samples collected while the display was frozen. Times are milliseconds from the oldest retained sample. The export contains operator names and counts and omits the SQL text. Closing the view discards the series.

Each editor session has a unique SQL Server application name (`Radverk <UUID>`). Only opening the view starts a separate read connection. SQL Server must expose [request information](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-requests-transact-sql) and [operator profiles](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-query-profiles-transact-sql). Profiling must already be active when the statement starts. Missing permissions or unavailable counters leave ordinary results intact. Radverk does not enable profiling or change permissions.

## Explore an execution plan

After capturing a plan, click **Tree** in the Results header or focus **Results** with `5` and press `t`. The tree reads the captured plan without running SQL again.

In this sample plan, the Orders scan produced 26,000 rows against an estimate of 25,000. Open the operator to inspect its captured fields.

**SQL Server required** · **Try it yourself** — Capture an actual plan on a test database. Select a scan and compare actual and estimated rows.

<div class="walkthrough">
<ol>
  <li><a href="assets/plan-1.webp"><kbd>t</kbd> Open Actual plan · Tree from Results</a></li>
  <li><a href="assets/plan-2.webp"><kbd>↓</kbd> Select Nested Loops</a></li>
  <li><a href="assets/plan-3.webp"><kbd>↓</kbd> Inspect the Orders index scan</a></li>
  <li><a href="assets/plan-4.webp"><kbd>Enter</kbd> Open the operator details</a></li>
</ol>
</div>

- Press `h` to reveal the operator with the highest known local cost, even inside a folded branch.
- Use `↑` and `↓` or the wheel to select an operator. Use `←` and `→` to fold, expand or move between parent and child. Click a triangle or press `Space` to toggle a branch.
- Press `Enter` for the original operator fields. Scroll with the arrows or `PgUp` and `PgDn`. Press `Esc` to return to the tree, then `Esc` to return to the unchanged grid. Reopen the tree with `t` to return to the same statement and operator. Switching result sets in the grid or running a new query clears that position.
- Use `[` and `]` for statements in the tree or result sets in the grid. The tree includes all captured plan rows, even when the grid is filtered.

**Est. rows** includes estimated executions when available. **Actual** shows captured rows. **Est. cost** adds estimated CPU and I/O for the operator. The selected row also shows cumulative subtree cost. Both costs are optimizer estimates.

| Mark | Meaning |
| --- | --- |
| `!` | At least 20% of the statement's known local operator costs |
| `~` | At least a tenfold row difference, including zero versus a positive count |
| `—` | Metric unavailable |

## Compare two captured plans

This example compares the first statement in two captured plans. The Orders operation changes from an index scan to an index seek. Its actual row count falls from 26,000 to 10. Check the SQL and inputs before attributing the difference to the index.

**SQL Server or saved plans** · **Try it yourself** — With two plans available, compare the same operator on A and B. Use the browser exercise below for the sample numbers.

<div class="walkthrough">
<ol>
  <li><a href="assets/plan-1.webp"><kbd>t</kbd> Open the first plan tree</a></li>
  <li><a href="assets/compare-2.webp"><kbd>c</kbd> Choose a baseline</a></li>
  <li><a href="assets/compare-3.webp"><kbd>Enter</kbd> Use the first tab as A</a></li>
  <li><a href="assets/compare-4.webp"><kbd>Enter</kbd> Compare against the second tab as B</a></li>
  <li><a href="assets/compare-5.webp"><kbd>↓</kbd> Compare Index Scan in A with Index Seek in B under Differences</a></li>
  <li><a href="assets/compare-6.webp"><kbd>Enter</kbd> Inspect the original index scan</a></li>
  <li><a href="assets/compare-7.webp"><kbd>→</kbd> Inspect the index seek in B</a></li>
</ol>
</div>

[Compare a scan and a seek in the browser simulator](https://radverk.dev/keyboard/?demo=plans).

1. Keep the plan tabs open. In **Results**, open **Tree** with `t`, then click **Compare** or press `c`. Comparing reads captured rows locally and never runs either query.
2. Select baseline **A** and press `Enter`. Repeat for comparison **B**. Each choice shows the tab, plan type, result number (R), statement number (S) and the connection and database recorded for that result. **Mixed** refers to the batch. The database shown is the context of that plan result, even if a later `USE` changed the connection. If you see **Source unconfirmed**, verify the source separately. Check the SQL preview before confirming. You can compare statements within one tab or across tabs, including estimated and actual plans.
3. Browse differences with `↑`, `↓`, the wheel or a click. Press `Enter` for the original operator fields and ordered inputs. Switch between available sides with `←` and `→`. Use `Esc` to step back through the selections to the tree.

**Try it offline.** Save [scan.sqlplan](assets/scan.sqlplan) and [seek.sqlplan](assets/seek.sqlplan) locally. These reduced examples contain just the Orders operator from each side. Compare the scan as A with the seek as B and look for **−25990** under actual rows.

To compare saved plans without a connection, press **Ctrl+P** and choose **Compare saved plans**. Press **i** in either picker, enter a local SQL Server `.sqlplan` path and press **Enter**. Choose A, then import B and choose it. The same import works alongside captured statements. Files stay in this dialog. Use UTF-8 or BOM-marked UTF-16 ShowPlanXML up to 4 MiB, 128 plans and 10,000 operators per file. DTDs are disabled. Imported elapsed and CPU times are measured milliseconds when available. Check the original SQL and parameters locally. Matching text alone cannot establish equal inputs.

When the operators match and either plan includes parameters, press `Enter` or click **Parameters**. Switch between A and B with `←` and `→` to check compiled and runtime values. **Not captured** means that the plan did not supply a value. These details stay local. Press `Esc` to return to Differences.

For imported operators, **Arguments** includes changes to the recorded scalar text of Predicate, Residual, ProbeResidual and PassThru. Press `Enter` to inspect these expressions locally. The shared structural report omits their values. Check the original XML for seek ranges and expressions without a top-level `ScalarString`. An empty difference list only covers the fields Radverk read.

In **Differences**, press **m** to copy a Markdown summary, or **a** to select a connected Rex agent. Review the exact report before **Ctrl+S**. Only A and B are included, with operator categories, row counts, costs and change types. Unknown operators appear as Other. SQL, parameters, paths and object names stay local. Reports over 64 KiB cannot be copied or shared. Access expires after five minutes. Revoke in Agents to stop further reads. Copies already read cannot be recalled.

Press `s` in Differences to swap A and B. Radverk recalculates matches and deltas locally. To export captured rows, close the tree and press `x` on the plan result. Check the filter and visible columns first. Plan rows can contain SQL and object names.

**Changed** includes different inputs, join types, access methods, indexes and metrics. **Removed** appears only in A and **Added** only in B. Matching uses operator names and objects, then table or join role. A `?` flags multiple possible matches paired in tree order. Check the details before drawing conclusions, especially with partial captures.

**Δ B − A** is an absolute difference in optimizer cost units, rows or executions. A zero baseline is valid. Missing measurements and differences that require them show `—`.

## Compare Query Store performance

With a live connection, press `d` in **Objects**, highlight a database and press `u` or click **Query Store**. The dashboard uses a separate read-only workflow. It never enables collection, changes database settings or executes the SQL shown in the list. Captured SQL may include other users' sensitive data.

The dashboard ranks up to 50 query IDs. **A** is the newer window and **B** is the preceding window. **Δ** is the percentage change from B to A. A dash means there are no measurements or no usable baseline. A window marked **in progress** includes the current interval, so its totals cover less elapsed time.

In this example, Query Store ranks statements by average duration per run. A positive percentage means the query took longer in the newer window. The numbers below are sample measurements.

**SQL Server required** · **Try it yourself** — Open a test database with Query Store data. Identify the newer period and check a duration against the baseline.

<div class="walkthrough">
<ol>
  <li><a href="assets/store-0.webp"><kbd>u</kbd> Query 417 took three times as long</a></li>
  <li><a href="assets/store-1.webp"><kbd>↓</kbd> Query 106 rose from 80 to 96 ms</a></li>
  <li><a href="assets/store-2.webp"><kbd>↓</kbd> Query 208 has no baseline for comparison</a></li>
  <li><a href="assets/store-3.webp"><kbd>↓</kbd> Query 312 took 25% less time</a></li>
</ol>
</div>

- Press `d` for duration in ms, `c` for CPU in ms, `l` for logical reads in 8 KiB pages or `e` for execution count. Press `a` to switch between totals and averages per execution. Averages include every execution across all plans. Use `Tab` to rank by the other window.
- Press `w` to cycle through 24 hours, 7 days, 1 hour and 6 hours. Each window spans at least one configured interval. Windows use interval start times in UTC, including the start and excluding the end. Move by one window with `←` and `→`. Press `r` to return to the latest data.
- Different observed plan IDs in the two windows are flagged in the detail view. This compares available intervals only. Click a row or press `Enter` for wait totals by category when available, the most recent 100 plan and interval combinations per window, and up to 8,192 characters of SQL. Use the wheel, arrows or page keys to scroll and `End` to reach the SQL. `Esc` goes back or closes the dashboard.
- In the detail view, press `Tab` or click **Next plan** to inspect one plan in one window. Use `Shift+Tab` or **Previous** to go back. The sequence starts with the overview, then plans in A, then plans in B. Even when a plan ID appears in both windows, its intervals stay separate. Wait totals and SQL belong to the query and appear only in the overview.
- Press `F6` to cancel a read. Each request uses a new connection with a 20-second timeout. Your editor transaction and local history stay separate.

Query Store requires SQL Server 2016 or later. Ask the database owner about disabled capture or missing permissions. Microsoft lists [database permissions and capture modes](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-database-query-store-options-transact-sql) and [wait statistics availability](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-query-store-wait-stats-transact-sql).

## Capture and inspect Extended Events

In **Objects**, press `d`, highlight a user database and press `p` or click **Profiler**. Check the target and capture settings before pressing `y`. Creating a server event session requires permission to manage Extended Events and read server performance views. **Other sessions can expose sensitive SQL and literals.** Capture only with permission.

- Press `t` for completed batches and RPCs, batches only, RPCs only or completed statements. Use `d` for 60, 300, 900 or 10 seconds and `b` for 100, 256, 1,000 or 25 events. Each capture starts with a 1 MiB rolling target. The defaults are 60 seconds and 100 events.
- Press `n` to review another capture on the same database. Keep up to four captures in the dialog. Click a capture or press `←` or `→` to switch. `F6` or `Esc` stops the selected capture. Stop all live captures before closing with `Enter`. Closing discards the in-memory snapshots.
- Press `f` to filter by session ID, application, minimum duration in whole milliseconds and SQL text. Use `Tab` to move, `Ctrl+U` to clear a field and `Enter` to apply. Text matches ignore case. Filters affect the retained snapshot and export. They do not narrow collection on the server.
- Review server drops, lost buffers, events omitted from the snapshot and XML truncation separately. The latest snapshot can hold fewer events than the configured maximum. Clipped values are marked. Live SQL is limited to 400 UTF-16 units and application names to 256.
- In Filters, `F2` sets a one-second minimum and `F3` matches Radverk applications. `F7` selects one of three local profiles. `F8` replaces that slot with the session, application and duration fields. Clear the SQL field first. `F9` loads a profile for review. Session numbers can be reused by SQL Server.
- In the event list, `s` cycles time, duration, CPU, reads and application. `t` changes the slow-event highlight. `F4` hides or shows SQL. Hiding SQL does not redact exports. Press `h` for the longest event, highest CPU and most reads in the matching retained snapshot. Press it again for the list. Missing metrics are omitted. Resume a paused capture to include later events.
- Press `m` to minimize the panel and keep working. Click `REC` (running count) or `Trace` (finished) in the status bar, or use `Return to Live Profiler` in the command palette. Returning keeps the original database. Review every capture before quitting.
- Press `Space` or `p` to pause the selected view while collection continues. Filters and exports use the frozen events. Press `p` again to see the latest snapshot, including after stopping. `F6` stops only the selected session.
- Press `x` to freeze the filtered snapshot for export. Enter a new JSON file path. Radverk never overwrites an existing file here. Treat the exported file as sensitive.

Radverk requests removal of each session it creates. If **Cleanup unconfirmed** appears or the client exits unexpectedly, ask the server administrator to check the exact session name before removing it.

### Read a local XEL file

Press `Ctrl+P`, search for `xel` and choose **Open offline XEL event file**. This works in the demo with the matching [BACPAC helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac). The reader uses Microsoft XELite locally without a SQL connection. Select a file up to 64 MiB or enter `multi:a.xel|b.xel` for up to eight files of that size each. Radverk merges the first 1,000 events per file in descending UTC order, keeping equal timestamps. If loading stops early, only fully read files appear. Check the completed file count and **Partial** label before exporting. Available fields depend on the source events and actions. Use the same filters and JSON export, or `F6` to cancel loading.

### Share one operator

In a captured plan tree, select the operator and press `a` or click **Share operator**. Choose a Rex session with **Read execution plan summaries** for the run target. Press Enter to review and Ctrl+S to share for up to five minutes. The summary contains only the category, estimated and actual rows, local cost and any partial flag. SQL, object names, predicates and neighboring nodes stay local. Esc cancels. Revoke in Sessions to stop further reads. This action does not change any existing plan permissions.
