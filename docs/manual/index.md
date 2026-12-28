# Explore SQL Server in the terminal

Radverk puts the object tree, SQL editor and results side by side. [Install Radverk](getting-started.md) and run `radverk`. Choose **Try the demo** (`d`) to follow this tour without a SQL Server login.

The walkthroughs show Radverk 0.9.2 at 120 × 40 with the default dark theme. Start with **Row detail** open beside the grid. The footer says **SIMULATED · Samples**. On a narrow terminal, press `2` to bring **Objects** into view. Select a key below any walkthrough, then use `←` and `→` to step through it. Open the image to read it at full size.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/tour-1.webp"><kbd>2</kbd> Focus Objects</a></li>
  <li><a href="assets/tour-2.webp"><kbd>v</kbd> Preview dbo.Users</a></li>
  <li><a href="assets/tour-3.webp"><kbd>↓</kbd> Select the second row</a></li>
  <li><a href="assets/tour-4.webp"><kbd>Enter</kbd> Open Row detail beside the grid</a></li>
</ol>
</div>

The highlighted row opens in **Row detail**. Press `Enter` again to return to the same cell. With a mouse, double-click the table and then double-click a result cell.

## Find your way around

Press `Esc` to leave text input. In navigation mode, press a number or click a panel. Look for the heavier lines above and below the focused panel. The footer changes with focus. For example, `v` previews a table in **Objects** and opens **Columns** in **Results**.

| Key | Panel | What to do here |
| --- | --- | --- |
| `1` | [Connections](connections.md) | Choose a profile and database for new tabs. |
| `2` | [Objects](objects.md) | Look up columns and preview tables. |
| `3` | Queries | Select an open tab with the arrows and press `Enter`. |
| `4` | [Query](editor.md) | Press `Enter` to edit SQL. Run it with `F5`. |
| `5` | [Results](results.md) | Filter, inspect and export rows or read messages. |

Press `z` to maximize a panel and again to restore the split. Press `0` to toggle the sidebar or `F1` to [choose a layout](getting-started.md#arrange-the-workspace). When the sidebar is hidden during a live connection, look beside **F1 Layout** for the active script name. Syntax errors take priority there while you edit.

Right-click a row or press uppercase `M` for its actions. Use `Ctrl+P` to [search the workspace](shortcuts.md#search-the-workspace).

[Run your first query](editor.md#run-your-first-query) once you have [connected to a test database](connections.md).

## Work with an AI agent

[Enable a test profile](agents.md) and ask an agent to follow foreign keys without reading customer rows. Use the [CLI](agent-cli.md) or [connect an MCP client](agent-mcp.md).

## Interactive guides

Choose a task to watch it step by step. Click any key below a recording to jump to that step, or tap the terminal to open a full-size image. All examples use synthetic data.

| Task | Walkthroughs |
| --- | --- |
| Set up the workspace | [Connect to SQL Server](connections.md#connect-to-sql-server) · [Switch tabs](getting-started.md#switch-between-query-tabs) · [Resize panels](troubleshooting.md#find-a-command-by-name) · [Choose authentication](connections.md#choose-an-authentication-method) |
| Browse a database | [Preview a table](objects.md#preview-a-table) · [Filter by schema](objects.md#choose-the-right-schema) · [Find a column](objects.md#jump-to-a-column) |
| Write SQL | [Edit a query](editor.md#try-editing-in-the-demo) · [Expand a snippet](editor.md#expand-a-snippet) · [Browse a project](database-tools.md#work-with-a-sql-database-project) |
| Reuse SQL | [Assign a shortcut](quick-queries.md#assign-a-shortcut-and-run-it) · [Review a Quick Query](quick-queries.md#review-a-quick-query-on-prod) |
| Inspect results | [Filter rows](results.md#filter-loaded-rows) · [Sum a range](results.md#sum-a-range) · [Hide a column](results.md#hide-a-column-before-export) |
| Diagnose performance | [Inspect an operator](performance.md#explore-an-execution-plan) · [Compare plans](performance.md#compare-two-captured-plans) · [Read Query Store](performance.md#compare-query-store-performance) |
| Work with an agent | [Use Rex blocks](agent-tui.md#try-the-two-pane-prototype-in-rex) · [Check the edit recipient](agent-tui.md#check-the-recipient-before-an-edit) · [Share a masked query](agent-tui.md#walk-through-a-masked-share) · [Reject a proposed index](agent-review.md#reject-a-proposal-without-running-it) |
| Get help | [Search shortcuts](shortcuts.md) · [Troubleshoot a problem](troubleshooting.md) |

## Which version am I using?

Run `radverk --version` and compare it with the [published releases](https://github.com/jnordlund/radverk/releases). [Update Radverk](getting-started.md#update-or-uninstall) to keep the application and its SQL tools in sync.
