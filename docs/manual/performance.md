# Performance

## Choose a diagnostic

Use `F9` for an estimated plan of a single batch. **`F10` executes the SQL after confirmation and can commit writes.** Both open a diagnostics tab. Start with an estimate if execution could change data.

- **A query is still running.** [Watch live row counts](#watch-a-running-query) without submitting it again.
- **Two runs behave differently.** [Compare captured plans](#compare-two-captured-plans) to spot a different join or index.
- **The slowdown happened yesterday.** [Compare Query Store windows](#compare-query-store-performance) to find which statements took longer.
- **You need a trace.** [Capture events or open an XEL file](#capture-and-inspect-extended-events).

## Watch a running query

Click **Live stats** in Results, choose **Show live query statistics** with `Ctrl+P` or press `5` then `u` in navigation mode. Editing can continue. Opening this view never reruns SQL.

| Indicator | Meaning |
| --- | --- |
| Header | Session, request, status and byte offset of the submitted statement. |
| Observed / Estimated | Rows produced per operator / optimizer estimate. Observed can be higher. |
| Δ rows | Change since the previous sample, about one second apart. |
| Stale / gaps | No update for three seconds / missed or failed samples. A gap breaks the delta. A dash means unavailable. |

- Scroll with the wheel, arrows, `PgUp`, `PgDn`, `Home` or `End`. A trailing `+` means more than 256 operators.
- `f` freezes or resumes the display. Sampling continues. Browse the latest 60 samples with `[` and `]`. `y` copies the series as JSON with relative milliseconds, names and counts, excluding SQL.
- **Results**, `Esc` in Results or switching tabs stops sampling and discards the series. `F6` requests query cancellation.

The view opens a separate read connection. Profiling must already be active when the statement starts. Check access to [requests](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-requests-transact-sql) and [operator profiles](https://learn.microsoft.com/en-us/sql/relational-databases/system-dynamic-management-objects/sys-dm-exec-query-profiles-transact-sql). Missing counters leave results intact.

## Explore an execution plan

Click **Tree** or press `5` then `t`. The sample Orders scan returned 26,000 rows against an estimate of 25,000.

**SQL Server required** · **Try it yourself** — Capture an actual plan on a test database. Select a scan and compare actual and estimated rows.

<div class="walkthrough">
<ol>
  <li><a href="assets/plan-1.webp"><kbd>t</kbd> Open Actual plan · Tree from Results</a></li>
  <li><a href="assets/plan-2.webp"><kbd>↓</kbd> Select Nested Loops</a></li>
  <li><a href="assets/plan-3.webp"><kbd>↓</kbd> Inspect the Orders index scan</a></li>
  <li><a href="assets/plan-4.webp"><kbd>Enter</kbd> Open the operator details</a></li>
</ol>
</div>

- `h` reveals the highest known local cost. Select with `↑ ↓` or the wheel. Navigate branches with `← →`. Click a triangle or press `Space` to toggle.
- `Enter` opens original fields. Scroll with arrows or page keys. `Esc` returns to the tree, then the grid. `t` restores your position until you change result sets or rerun.
- `[` and `]` switch statements in the tree or result sets in the grid. Grid filters never hide plan rows.

**Est. rows** includes estimated executions when available. **Actual** shows captured rows. **Est. cost** combines estimated CPU and I/O. Subtree cost includes descendants.

| Mark | Meaning |
| --- | --- |
| `!` | At least 20% of the statement's known local operator costs |
| `~` | At least a tenfold row difference, including zero versus a positive count |
| `—` | Metric unavailable |

## Compare two captured plans

The Orders scan returns 26,000 rows and the seek returns 10. Check SQL and inputs before attributing the difference to the index.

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

1. Keep the plan tabs open. In Results press `t` then `c` (**Compare**). Comparison runs locally without executing SQL.
2. Select baseline **A**, then **B**, confirming each with `Enter`. Check the SQL, result (R), statement (S) and recorded database. **Mixed** refers to the batch. A later `USE` does not change the recorded source. Verify unconfirmed sources separately.
3. Click or scroll to a difference. `Enter` shows fields and ordered inputs. `← →` switches sides, `s` swaps A and B and `Esc` goes back.

**Try it offline.** Download [scan.sqlplan](assets/scan.sqlplan) and [seek.sqlplan](assets/seek.sqlplan). Choose **Ctrl+P → Compare saved plans**. In each picker press **i**, enter the path and press **Enter**. Select the scan as A and the seek as B. Look for **−25990** actual rows.

Saved and captured statements can be combined. Imports stay in the dialog. Use UTF-8 or BOM-marked UTF-16 ShowPlanXML without DTDs. Limits per file are 4 MiB, 128 plans and 10,000 operators.

| Field | Interpretation |
| --- | --- |
| Changed | Inputs, join, access method, index or metrics differ. Removed occurs only in A, added only in B. |
| `?` | Several candidates matched. Check tree order, object and role, especially in partial captures. |
| Δ B − A | Absolute change in optimizer units, rows or executions. Zero is valid. A dash means unavailable. Imported CPU and elapsed times use milliseconds. |
| Parameters | Press `Enter` on matched operators. Compare compiled and runtime values with `← →`. Identical SQL can have different inputs. |
| Arguments | Imported Predicate, Residual, ProbeResidual and PassThru scalar text. Check XML for seek ranges and missing top-level `ScalarString`. Only parsed fields are compared. |

**Share carefully.** In Differences, `m` copies Markdown and `a` selects a Rex agent. Review before **Ctrl+S**. Reports include categories, counts, costs and change types only (64 KiB maximum). SQL, parameters, paths and names stay local. Access expires after five minutes. Revocation stops future reads only.

For raw plan rows, close the tree and press `x`. Check filters and visible columns. These exports may contain SQL and object names.

## Check a procedure

Select a procedure in **Objects** or open its definition. Press `u` or choose **Performance**. The procedure cache shows whole calls across surviving plans. Radverk divides totals by total calls. The oldest cache timestamp is the earliest start among these plans. Recompiles and evictions can shorten coverage.

**SQL Server required** · **Try it yourself** — Compare a procedure with its individual statements.

<div class="walkthrough">
<ol>
  <li><a href="assets/calls-1.webp"><kbd>u</kbd> Check elapsed time for 120 calls across two cached plans</a></li>
  <li><a href="assets/calls-2.webp"><kbd>Enter</kbd> Find the statement whose average duration doubled from 16 to 32 ms</a></li>
</ol>
</div>

[Query Store](#compare-query-store-performance) counts statement executions. Branches may skip a statement and dynamic SQL may lack a procedure ID. A dash means unavailable. Zero is measured. Open a statement with `Enter`, then press `p` to inspect and [compare plans](#compare-two-captured-plans) from its observed intervals. Press `Space` on a plan to inspect its operators and estimated rows. Up to eight plan IDs are read, each up to 4 MiB. Missing permissions, unavailable plans or disabled capture can limit the view. Inspection leaves collection settings and plans unchanged.

## Compare Query Store performance

In **Objects**, press `d`, highlight a database and press `u` (**Query Store**). This read-only dashboard ranks up to 50 query IDs. It neither enables capture nor runs displayed SQL. **Captured text may expose other users’ data.**

**A** is newer than **B**. **Δ** is the percentage change from B to A. Positive average duration means slower runs. A dash means missing data or no usable baseline. **In progress** includes an incomplete interval.

**SQL Server required** · **Try it yourself** — Open a test database with Query Store data. Identify the newer period and check a duration against the baseline.

<div class="walkthrough">
<ol>
  <li><a href="assets/store-0.webp"><kbd>u</kbd> Query 417 took three times as long</a></li>
  <li><a href="assets/store-1.webp"><kbd>↓</kbd> Query 106 rose from 80 to 96 ms</a></li>
  <li><a href="assets/store-2.webp"><kbd>↓</kbd> Query 208 has no baseline for comparison</a></li>
  <li><a href="assets/store-3.webp"><kbd>↓</kbd> Query 312 took 25% less time</a></li>
</ol>
</div>

| Task | Keys and scope |
| --- | --- |
| Rank | `d` duration or `c` CPU in ms, `l` logical reads in 8 KiB pages, `e` executions. `a` toggles totals and per-run averages across plans. `Tab` changes window. |
| Change dates | `w` cycles 24 h, 7 d, 1 h and 6 h (at least one interval). `← →` shifts one window. `r` returns to latest. UTC interval starts include the lower bound and exclude the upper. |
| Inspect | Click or press `Enter` for plan ID changes, available waits, latest 100 plan/interval pairs per window and up to 8,192 SQL characters. Scroll or press `End` for SQL. |
| Compare plans | `Tab` / `Shift+Tab` moves between overview, A plans and B plans. Identical IDs keep separate windows. SQL and waits belong to the overview. |
| Leave | `Esc` goes back or closes. `F6` cancels a read. Each uses a fresh connection with a 20-second timeout, independent of editor transactions and history. |

Query Store requires SQL Server 2016 or later. Ask the database owner about disabled capture or missing permissions. Microsoft lists [database permissions and capture modes](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-database-query-store-options-transact-sql) and [wait statistics availability](https://learn.microsoft.com/en-us/sql/relational-databases/system-catalog-views/sys-query-store-wait-stats-transact-sql).

## Capture and inspect Extended Events

In **Objects**, press `d`, highlight a user database and press `p` or click **Profiler**. Check the target and capture settings before pressing `y`. Creating a server event session requires permission to manage Extended Events and read server performance views. **Other sessions can expose sensitive SQL and literals.** Capture only with permission.

| Task | Keys |
| --- | --- |
| Configure | `t` selects completed batches, RPCs, both or statements. `d` sets 60, 300, 900 or 10 seconds. `b` sets 100, 256, 1,000 or 25 events. Defaults are 60 seconds, 100 events and a 1 MiB rolling target. |
| Manage | `n` reviews another capture on this database (up to four). Click or use `← →` to switch. `F6` or `Esc` stops the selected capture. Stop all before `Enter` closes and discards snapshots. |
| Filter | `f` filters retained events and exports by session, application, whole milliseconds or SQL, leaving server collection unchanged. Text ignores case. `Tab` moves, `Ctrl+U` clears and `Enter` applies. |
| Reuse | `F2` sets one second, `F3` matches Radverk. `F7` selects a slot of three. Clear SQL before `F8` saves remaining fields. `F9` loads for review. Session IDs can recur. |
| Inspect | `s` sorts by time, duration, CPU, reads or application. `t` changes highlighting. `h` toggles peaks for duration, CPU and reads where available. |
| Minimize | `m` keeps capture running. Return via **REC**, **Trace** or **Return to Live Profiler**. Check the original database before quitting. |
| Pause | `Space` or `p` freezes the view, filters and export. Collection continues. `p` resumes even after stopping. |
| Export | `x` freezes filtered events for a new JSON file. **F4 hides SQL onscreen only. Exports remain sensitive.** |

Check server drops, lost buffers, omitted events and XML truncation. Snapshots can contain fewer events than requested. Live SQL and application names are capped at 400 and 256 UTF-16 units respectively.

Radverk requests removal of each session it creates. If **Cleanup unconfirmed** appears or the client exits unexpectedly, ask the server administrator to check the exact session name before removing it.

### Read a local XEL file

Choose **Ctrl+P → Open offline XEL event file**. The [BACPAC helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) reads locally, even in the demo. Enter one path or `multi:a.xel|b.xel` for up to eight files (64 MiB each). The first 1,000 events per file merge newest first in UTC, including ties. `F6` cancels. Only completed files appear. Check the file count and **Partial** before filtering or exporting JSON.

### Share one operator

Select an operator and press `a` (**Share operator**). Choose a Rex session with **Read execution plan summaries** for the target. **Enter** previews category, estimated and actual rows, local cost and partial status. **Ctrl+S** shares for five minutes. **Esc** cancels. SQL, names, predicates and neighbors stay local. Revoke in Sessions to stop future reads.
