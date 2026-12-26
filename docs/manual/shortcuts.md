# Keyboard shortcuts

Use `Esc` to leave text input. Press `?` for help in the current panel. Use `Tab` to switch panes or press `→` to focus the shortcut list and `←` to return to the categories.

Press `/` to search. For example, type `export` to find the shortcut for saving results. Press `Esc` twice to return.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/help-1.webp"><kbd>?</kbd> Open keyboard shortcuts</a></li>
  <li><a href="assets/help-2.webp"><kbd>/</kbd> Search across categories</a></li>
  <li><a href="assets/help-3.webp"><kbd>export</kbd> Find the export key in Results</a></li>
</ol>
</div>

## Find a shortcut

**All** applies in both the demo and a connected workspace. **Live** requires a SQL Server connection. Keys can have different meanings in different panels and dialogs. In profile, Docker and CSV forms, clicking ◀ or ▶ focuses the field and has the same effect as pressing `←` or `→` on it.

<div id="shortcut-filter"></div>

### Navigation

| Key | Action | Context |
| --- | --- | --- |
| <kbd>1–5</kbd> | Focus a panel in navigation mode | All |
| <kbd>Ctrl+P</kbd> | Open command palette | All |
| <kbd>z</kbd> | Maximize panel or restore split view | All |
| <kbd>F1</kbd> | Adjust or reset panel layout | All |
| <kbd>Tab</kbd> | Focus next panel | All |
| <kbd>Shift+Tab</kbd> | Focus previous panel | All |
| <kbd>Esc</kbd> | Leave text input or close a dialog | All |
| <kbd>n</kbd> | New query tab | All |
| <kbd>↑ ↓</kbd> | Select a tab in Queries | All |
| <kbd>Enter</kbd> | Switch to selected query | All |
| <kbd>Ctrl+W</kbd> | Close current tab | All |
| <kbd>h</kbd> | Query history | All |
| <kbd>?</kbd> | Keyboard shortcuts | All |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | Switch between categories and the shortcut list | Help |
| <kbd>q</kbd> | Quit Radverk | All |
| <kbd>Space</kbd> | Quick Queries in navigation mode | All |

### Connections

| Key | Action | Context |
| --- | --- | --- |
| <kbd>↑ ↓</kbd> then <kbd>Enter</kbd> | Highlight an option and open it | Welcome |
| <kbd>c</kbd> / <kbd>i</kbd> / <kbd>d</kbd> | [Connect, import an ADO.NET string or try the demo](connections.md#connect-to-sql-server) | Welcome |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Advance or use the arrows for the previous or next value in fields marked ◀ ▶. | Setup, import and profile forms |
| <kbd>c</kbd> | Return to connection setup in navigation mode | Demo |
| <kbd>Ctrl+S</kbd> | Parse the hidden connection string | Import |
| <kbd>Ctrl+T</kbd> | Test or retry the connection, or list databases if Database is empty | Setup |
| <kbd>F3</kbd> | Sign in to list accessible databases | Setup or profile form |
| <kbd>↑ ↓</kbd> / <kbd>Enter</kbd> / <kbd>Esc</kbd> | Move, choose or cancel. Type to filter and use <kbd>Ctrl+U</kbd> to clear | Database picker |
| <kbd>F4</kbd> | Show or hide certificate settings, group and color | Setup or profile form |
| <kbd>Enter</kbd> / <kbd>S</kbd> / <kbd>Esc</kbd> | Retry if offered, review session-only storage on Linux if offered, or go back | [Profile save error](connections.md#if-a-profile-fails-to-save) |
| <kbd>F2</kbd> | Show or hide [connection failure details](troubleshooting.md#troubleshoot-a-sql-password-connection) without retrying | Setup or Profiles after a failed SQL password test |
| <kbd>y</kbd> | Save and open the verified profile | Setup review |
| <kbd>1</kbd> | Focus Connections in navigation mode | All |
| <kbd>↑ ↓</kbd> | Select a profile or group | All |
| <kbd>PgUp PgDn</kbd> | Move one page in Connections | Live |
| <kbd>Home End</kbd> | First or last visible tree entry | Live |
| <kbd>← →</kbd> | Collapse, expand or move to parent / child | Live |
| <kbd>Enter</kbd> | Expand or collapse selected group | Live |
| <kbd>g</kbd> | Rename or color selected group | Live |
| <kbd>p</kbd> | Manage connection profiles | All |
| <kbd>a</kbd> | [Add a profile](connections.md#choose-an-authentication-method) | Profiles |
| <kbd>e</kbd> | Edit the selected profile | Profiles |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Choose SQL password, [Entra](connections.md#sign-in-with-microsoft-entra-id) or [Kerberos](connections.md#sign-in-with-kerberos) | Authentication field |
| <kbd>Ctrl+T</kbd> / <kbd>t</kbd> | Sign in and test a draft / selected profile | Profiles |
| <kbd>d</kbd> | [Test once with diagnostics](troubleshooting.md#diagnose-one-operation) | Saved Entra or Kerberos profile |
| <kbd>Esc</kbd> | Cancel Entra sign-in | Profiles |
| <kbd>Ctrl+P</kbd> Docker | [Manage local SQL Server containers](connections.md#run-sql-server-locally-with-docker) | All |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Change image or storage | New Docker container |
| <kbd>n</kbd> / <kbd>Ctrl+S</kbd> | New container / create and start after license acceptance | Docker |
| <kbd>r</kbd> / <kbd>p</kbd> | Refresh containers / review LOCAL profile when ready | Docker |
| <kbd>s</kbd> / <kbd>t</kbd> | Start / stop container | Docker |
| <kbd>d</kbd> | Review removal of stopped container | Docker |
| <kbd>Space</kbd> / <kbd>y</kbd> | Toggle volume deletion / confirm removal | Docker review |
| <kbd>Enter</kbd> | Connect and show objects | Live |
| <kbd>Enter</kbd> | Focus demo objects | Demo |
| <kbd>u</kbd> | Re-enter session password and refresh | Live · Linux · SQL password |
| <kbd>d</kbd> | Show databases | Live |
| <kbd>r</kbd> | Refresh objects | Live |
| <kbd>Esc</kbd> | Return to results | All |

### Objects

| Key | Action | Context |
| --- | --- | --- |
| <kbd>2</kbd> | Focus Objects in navigation mode | All |
| <kbd>↑ ↓</kbd> | Select an object | All |
| <kbd>Enter</kbd> | Expand or collapse | All |
| <kbd>v</kbd> | Preview up to 100 rows in a new tab | All |
| <kbd>/</kbd> | Find objects and columns | Live |
| <kbd>d</kbd> | Show databases | Live |
| <kbd>r</kbd> | Refresh objects | Live |
| <kbd>PgDn</kbd> | Show more columns | Live |
| <kbd>k</kbd> | Show keys | Live |
| <kbd>F3</kbd> | Open favorites | Live |
| <kbd>i</kbd> | Show indexes | Live |
| <kbd>t</kbd> | Show triggers | Live |
| <kbd>Type</kbd> | Filter open metadata details | Live |
| <kbd>c</kbd> | Create a new table from CSV | Live |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Change delimiter | New table from CSV |
| <kbd>↑ ↓</kbd> / <kbd>← →</kbd> | Select a column | CSV preview |
| <kbd>g</kbd> | Table designer · New or edit | Live |
| <kbd>s</kbd> | Script as… | Live |
| <kbd>c / a / d / e</kbd> | Script as · Create, alter, drop, exec | Live |

### Databases

| Key | Action | Context |
| --- | --- | --- |
| <kbd>Enter</kbd> | Select database | Live |
| <kbd>/</kbd> | Find a database | Live |
| <kbd>d</kbd> | Return to objects | Live |
| <kbd>c</kbd> | Create database | Live |
| <kbd>F2</kbd> | Rename database | Live |
| <kbd>F2</kbd> | [Toggle diagnostics for this operation](troubleshooting.md#diagnose-one-operation) | BACPAC, DACPAC or live schema comparison dialog |
| <kbd>Del</kbd> | Drop database | Live |
| <kbd>i</kbd> | Import BACPAC | Live |
| <kbd>x</kbd> | Export BACPAC | Live |
| <kbd>b</kbd> | Database backup (.bak) | Live |
| <kbd>o</kbd> | Restore database (.bak) | Live |
| <kbd>s</kbd> | Export DACPAC | Live |
| <kbd>m</kbd> | Compare schema from DACPAC | Live |
| <kbd>l</kbd> | Compare two live database schemas | Live |
| <kbd>p</kbd> | Live Profiler | Live |
| <kbd>a</kbd> | Publish a trusted DACPAC | Live |
| <kbd>u</kbd> | Query Store history | Live |
| <kbd>F3</kbd> | Drop dialog · Toggle disconnect | Live |
| <kbd>F4</kbd> | Drop dialog · Toggle history cleanup | Live |
| <kbd>s</kbd> | Drop dialog · Preview SQL | Live |
| <kbd>Space</kbd> | Drop dialog · Toggle checkbox | Live |
| <kbd>r</kbd> | Database in use · Review options | Live |
| <kbd>Tab</kbd> | Switch fields or options | Live |
| <kbd>Tab</kbd> / <kbd>↑ ↓</kbd> | Move between editable fields | Restore, BACPAC import, DACPAC compare or publish |
| <kbd>y</kbd> | Confirm reviewed operation | Live |

### SQL editor

| Key | Action | Context |
| --- | --- | --- |
| <kbd>4</kbd> | Focus SQL editor in navigation mode | All |
| <kbd>Enter</kbd> | Start editing SQL | All |
| <kbd>Esc</kbd> | Dismiss suggestions or navigate | All |
| <kbd>F5</kbd> | Run selection or entire script | Live |
| <kbd>F5</kbd> | Simulate execution | Demo |
| <kbd>F6</kbd> | Cancel query, including a [Keychain wait](editor.md#waiting-for-keychain-on-macos) on macOS | All |
| <kbd>F7</kbd> | Format selection or entire script | All |
| <kbd>F8</kbd> | Run current statement | All |
| <kbd>F9</kbd> | Show estimated execution plan | Live |
| <kbd>F10</kbd> | Run with actual plan and statistics | Live |
| <kbd>F11</kbd> | Run large result for export | Live |
| <kbd>F12</kbd> | Transactions · Begin, Commit, Rollback | Live |
| <kbd>Ctrl+Space</kbd> | Suggest SQL, columns and snippets | All |
| <kbd>Tab</kbd> | Accept suggestion or indent | All |
| <kbd>Shift+Arrows</kbd> | Select text | All |
| <kbd>Ctrl+A</kbd> | Select all SQL | All |
| <kbd>Ctrl+C</kbd> | Copy selection | All |
| <kbd>Ctrl+Z</kbd> | Undo | All |
| <kbd>Ctrl+Y</kbd> | Redo | All |
| <kbd>F2</kbd> | Editor tools | All |
| <kbd>Ctrl+F</kbd> | Find and replace | All |
| <kbd>Ctrl+L</kbd> | Go to line | All |
| <kbd>Ctrl+K</kbd> | Toggle line comments | All |
| <kbd>Ctrl+D</kbd> | Duplicate lines | All |
| <kbd>Alt+↑ / ↓</kbd> | Move lines up or down | All |
| <kbd>F4</kbd> | Go to first SQL error in Messages | Live |
| <kbd>Alt+N</kbd> | Next syntax error | All |
| <kbd>Alt+P</kbd> | Previous syntax error | All |
| <kbd>Ctrl+P</kbd> | Command palette · Enable or disable live syntax checks | All |
| <kbd>Ctrl+P</kbd> | Command palette · Toggle SQLCMD mode for this tab | Live |
| <kbd>JOIN + Space</kbd> | Suggest joins from foreign keys | All |
| <kbd>↑ / ↓</kbd> | Browse suggestions or use wheel | All |
| <kbd>Ctrl+Space</kbd> | Snippets · sel, top100, cnt, cte | All |
| <kbd>F3</kbd> | Open SQL library | All |

### Results

| Key | Action | Context |
| --- | --- | --- |
| <kbd>5</kbd> | Focus Results in navigation mode | All |
| <kbd>Arrows</kbd> | Move between cells | All |
| <kbd>u</kbd> | Toggle live query statistics while running | Live |
| <kbd>t</kbd> | Explore F9/F10 plan tree · c compares plans | Live |
| <kbd>← →</kbd> | Plan tree · Collapse or expand branch | Live |
| <kbd>[ ]</kbd> | Plan tree · Previous or next statement | Live |
| <kbd>Enter</kbd> | Plan tree · Operator details | Live |
| <kbd>Shift+Arrows</kbd> | Select a range | All |
| <kbd>PgUp / PgDn</kbd> | Move one page | All |
| <kbd>Home / End</kbd> | First or last row | All |
| <kbd>y</kbd> | Copy cell or selection | All |
| <kbd>x</kbd> | Export CSV, JSON or Excel | All |
| <kbd>v</kbd> | Columns · hide, show or move | All |
| <kbd>Space</kbd> | Columns · Toggle visibility | All |
| <kbd>← / →</kbd> | Columns · Move within pin group | All |
| <kbd>r</kbd> | Columns · Reset order and visibility | All |
| <kbd>=</kbd> | Sum selected numeric values | All |
| <kbd>d</kbd> | Compare data across results | All |
| <kbd>s</kbd> | Sort loaded rows | All |
| <kbd>p</kbd> | Pin or unpin column | All |
| <kbd>/</kbd> | Filter loaded rows | All |
| <kbd>- / +</kbd> | Change column width | All |
| <kbd>a</kbd> | Fit column to contents | All |
| <kbd>Enter</kbd> | Toggle row detail | All |
| <kbd>Esc</kbd> | Close detail or clear filter | All |
| <kbd>m</kbd> | Toggle messages | All |
| <kbd>[ / ]</kbd> | Previous or next result set | Live |
| <kbd>[ / ]</kbd> | Preview · Previous or next page | Live |
| <kbd>l</kbd> | Preview · Open related rows | Live |
| <kbd>b</kbd> | Related · Back to source tab | Live |
| <kbd>f</kbd> | Preview · Filter on server | Live |
| <kbd>o</kbd> | Preview · Sort on server | Live |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | Server · Operator or direction | Live |
| <kbd>↑ / ↓</kbd> | Server · Select rule | Live |
| <kbd>Ctrl+N</kbd> | Server · Add another filter | Live |
| <kbd>Ctrl+R</kbd> | Server · Remove selected rule | Live |
| <kbd>Ctrl+X</kbd> | Server · Clear filters or sorts | Live |
| <kbd>r</kbd> | Preview · Reload page | Live |
| <kbd>Alt+↑ / ↓</kbd> | Scroll row detail | All |
| <kbd>Alt+PgUp/PgDn</kbd> | Page through row detail | All |
| <kbd>Alt+Home/End</kbd> | Start or end of row detail | All |
| <kbd>e</kbd> | Show demo editing status | Demo |

### Row editing

| Key | Action | Context |
| --- | --- | --- |
| <kbd>e</kbd> | Edit cell | Live |
| <kbd>i</kbd> | Insert row | Live |
| <kbd>Del</kbd> | Delete row | Live |
| <kbd>c</kbd> | Import CSV rows | Live |
| <kbd>Tab</kbd> | Insert · Next field | Live |
| <kbd>Shift+Tab</kbd> | Insert · Previous field | Live |
| <kbd>Ctrl+D</kbd> | Insert · Use default | Live |
| <kbd>Ctrl+N</kbd> | Toggle SQL NULL | Live |
| <kbd>Ctrl+U</kbd> | Clear value | Live |
| <kbd>Enter</kbd> | Review changes | Live |
| <kbd>y</kbd> | Confirm reviewed change | Live |

### Files and library

| Key | Action | Context |
| --- | --- | --- |
| <kbd>Ctrl+P xel</kbd> | Open offline XEL event file | All |
| <kbd>Ctrl+B</kbd> | SQL project · Open or return | All |
| <kbd>Ctrl+O</kbd> | Open a SQL file or .sqlproj, including paths starting with `~/` | All |
| <kbd>Ctrl+S</kbd> | Save SQL file | All |
| <kbd>Ctrl+G</kbd> | Save SQL as a new file, including paths starting with `~/` | All |
| <kbd>Ctrl+U</kbd> | Clear file path | All |
| <kbd>F3</kbd> | Open SQL library | All |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | SQL project · Scripts or Diagnostics | All |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | Library · Change section | All |
| <kbd>Ctrl+N</kbd> | Library · Add favorite or save copy | All |
| <kbd>Ctrl+R</kbd> | Library · Remove favorite | All |
| <kbd>Ctrl+O</kbd> | Library · Edit snippet as a file | All |
| <kbd>Ctrl+K</kbd> | Library · Quick Query shortcuts | All |
| <kbd>Space then 1–9</kbd> | Run Quick Query in navigation mode | Live |

### Agents

These keys apply in the focused Radverk terminal. The [optional Rex plugin](agent-tui.md#set-up-the-plugin) defines no default shortcuts. Check [client bindings](agent-troubleshooting.md#rex-intercepts-a-key) if a key opens a viewer instead.

| Key | Action | Context |
| --- | --- | --- |
| <kbd>Ctrl+E</kbd> | Open Agents or the Rex picker | All |
| <kbd>4</kbd> | Rex · Refresh local agents and check pane and PID. Enter reviews access. **n** reviews [New Codex](agent-tui.md#start-a-dedicated-codex-pane) with block tools on Linux or Rex socket access on macOS. **y** starts the pane. **Esc** cancels. Review SQL access separately | Agents in local Rex on macOS and Linux |
| <kbd>Enter</kbd> | Sessions · Review [Rex agent access](agent-tui.md#approve-database-access-in-rex) | Rex |
| <kbd>A</kbd> / <kbd>M</kbd> / <kbd>N</kbd> | Allow all / Metadata only / None | Agent access |
| <kbd>1–9</kbd> / <kbd>D</kbd> / <kbd>E</kbd> / <kbd>R</kbd> | Toggle reads / drafts / session editing / SQL masking | Agent access |
| <kbd>N</kbd> then <kbd>L</kbd> | Clear choices and select [Read selection](agent-tui.md#live-sql-selection) with masking on | Rex agent access |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Connect or apply / Cancel | Agent access |
| <kbd>Ctrl+P</kbd> then <kbd>Agents</kbd> | Open the [Agents panel](agent-tui.md) | All |
| <kbd>Ctrl+P</kbd> then <kbd>Manage agent access</kbd> | Open the same review as the footer indicator | Active sharing on macOS |
| <kbd>1</kbd> then <kbd>p</kbd> | Sessions · Create or cancel an invitation | Agents |
| <kbd>l</kbd> then <kbd>y</kbd> | Sessions · Share unmasked selections across tabs | MCP |
| <kbd>e</kbd> then <kbd>y</kbd> | Sessions · Allow one replacement of the current selection | Agents |
| <kbd>s</kbd> | Sessions · Preview content for the selected client | Agents |
| <kbd>Ctrl+S</kbd> | Preview · Share the displayed content | Agents |
| <kbd>r</kbd> | Sessions · Revoke all access and snapshots for this session | Agents |
| <kbd>d</kbd> | Sessions · Disconnect the selected client | Agents |
| <kbd>o</kbd> / <kbd>x</kbd> | Sessions · Open an unsaved [draft](agent-tui.md#receive-a-query-draft) / discard it. Rex requires the original target | Agents |
| <kbd>2</kbd> then <kbd>c</kbd> | Activity · Request cancellation of the selected call | Agents |
| <kbd>3</kbd> then <kbd>Enter</kbd> | Proposals · [Inspect selected SQL](agent-review.md) | Agents |
| <kbd>x</kbd> | Review · Reject a pending proposal | Agents |

### Activity

| Key | Action | Context |
| --- | --- | --- |
| <kbd>↑ ↓</kbd> | Scroll activity log | Live |
| <kbd>PgUp / PgDn</kbd> | Scroll one page | Live |
| <kbd>Home</kbd> | Oldest retained event | Live |
| <kbd>End</kbd> | Follow latest events | Live |
| <kbd>Tab</kbd> | Schema Compare · Activity or report | Live |
| <kbd>F6</kbd> | Request cancellation when available | Live |
