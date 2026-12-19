# Explore SQL Server in the terminal

Radverk puts the object tree, SQL editor and results side by side. [Install Radverk](getting-started.md) and run `radverk` without arguments to try this tour with sample data. No SQL Server login is needed.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Start the demo</a></li>
  <li><a href="assets/tour-1.webp"><kbd>2</kbd> Focus Objects</a></li>
  <li><a href="assets/tour-2.webp"><kbd>v</kbd> Preview dbo.Users</a></li>
  <li><a href="assets/tour-3.webp"><kbd>↓</kbd> Select the second row</a></li>
  <li><a href="assets/tour-4.webp"><kbd>Enter</kbd> Inspect the row</a></li>
</ol>
</div>

The highlighted row opens in **Row detail**. Press `Enter` again to return to the same cell. With a mouse, double-click the table and then double-click a result cell.

## Find your way around

Press `Esc` to leave text input. In navigation mode, press a number or click a panel. The green border follows focus.

| Key | Panel | What to do here |
| --- | --- | --- |
| `1` | [Connections](connections.md) | Choose a profile and database for new tabs. |
| `2` | [Objects](objects.md) | Look up columns and preview tables. |
| `3` | Queries | Select an open tab with the arrows and press `Enter`. |
| `4` | [Query](editor.md) | Press `Enter` to edit SQL. Run it with `F5`. |
| `5` | [Results](results.md) | Filter, inspect and export rows or read messages. |

Press `z` to maximize a panel and again to restore the split. Use `F1` to adjust the layout. In a narrow terminal, use **Panels** to bring back the sidebar.

## Where to go next

- [Connect to a test database](connections.md) and [run your first query](editor.md#run-your-first-query).
- [Save a reusable query](quick-queries.md), [investigate a slow statement](performance.md) or [move a database](database-tools.md).
- Search [keyboard shortcuts](shortcuts.md) or [troubleshoot a problem](troubleshooting.md).

## Which version am I using?

Run `radverk --version` and check the [published releases](https://github.com/jnordlund/radverk/releases). This guide covers Radverk 0.3.0. If your platform still lists an earlier release, [build from source](https://github.com/jnordlund/radverk#manual-installation-and-development) to try the features marked **0.3.0**. Build the optional tools from the same revision.
