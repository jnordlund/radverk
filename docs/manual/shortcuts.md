# Keyboard shortcuts

**Changed in 0.9.5** · In navigation mode, `c` still opens connection setup in the demo. In live **Objects**, use **[CSV]** to create a table from a file. In **Databases**, use **[Create]** or **[Restore]**. Press `M` or `Ctrl+P` to find these commands by name. Switching lists with `d` no longer changes `o` from reading a definition to opening a database restore form.

## 15 everyday shortcuts

| Key | Action |
| --- | --- |
| `Esc` | Dismiss suggestions or leave editing mode |
| `1` | Connections |
| `2` | Objects |
| `3` | Queries |
| `4` | Query editor |
| `5` | Results |
| `Enter` | Start editing in Query or inspect a row in Results |
| `n` | New query on the selected profile in Connections, or the highlighted tab’s target in Queries |
| `v` | Preview a table in Objects or manage columns in Results |
| `F5` | Run the selection or script |
| `F6` | Request cancellation |
| `Ctrl+P` | Search commands |
| `Ctrl+E` | Open Agents or the Rex picker |
| `?` | Show help for the focused panel |
| `q` | Quit in navigation mode |

**Navigation or typing?** When **INSERT** is visible, digits and ordinary letters go into the editor. Press `Esc` until **INSERT** disappears before switching panels. Function keys such as `F5` still work during editing.

[Search the workspace](#search-the-workspace) · [Result dialogs](#result-dialogs) · [Customize keys](#edit-workspace-keys)

## Find a shortcut

<div id="shortcut-filter"></div>

**All** covers demo and live workspaces. **Live** needs SQL Server. Keys depend on focus. In profile, Docker and CSV forms, clicking ◀ or ▶ focuses the field and acts like `←` or `→`.

Use the modifiers shown. `F5` runs SQL. `Ctrl+F5`, `Shift+F5` and `Alt+F5` are ignored when reported distinctly. Check **Settings → Test key**. If rapid `Esc` and a letter produce **Unbound Alt key**, pause after `Esc`. Assigned `Alt+N` and `Alt+P` still work.

### Navigation

Press `Esc` then `0`–`5` to navigate. Some terminals combine these as `Alt` plus a digit. If `Esc` dismissed a suggestion or cancelled export, leave **INSERT** first. Navigation ignores bracketed paste. `F5` and `F6` also work while editing.

| Key | Action | Context |
| --- | --- | --- |
| <kbd>1–5</kbd> | Focus a panel in navigation mode | All |
| <kbd>0</kbd> | Temporarily toggle the sidebar | Navigation |
| <kbd>M</kbd> | Open the context menu | Navigation |
| <kbd>1–5</kbd> / <kbd>p</kbd> / <kbd>r</kbd> | Choose a preset, pin the sidebar or reset the layout | F1 Layout |
| <kbd>Enter</kbd> | Show or hide an example | Help categories |
| <kbd>Ctrl+P</kbd> | Open command palette | All |
| <kbd>z</kbd> | Maximize panel or restore split view | All |
| <kbd>F1</kbd> | Adjust or reset panel layout | All |
| <kbd>Tab</kbd> | Focus next panel | All |
| <kbd>Shift+Tab</kbd> | Focus previous panel | All |
| <kbd>Esc</kbd> | Leave text input or close a dialog | All |
| <kbd>n</kbd> | New query tab | All |
| <kbd>↑ ↓</kbd> | Select a tab in Queries | All |
| <kbd>Enter</kbd> | Switch to selected query | All |
| <kbd>/</kbd> / <kbd>i</kbd> | Find a tab or inspect its target | Queries |
| <kbd>p</kbd> / <kbd>r</kbd> | Pin or unpin a tab, or rename it | Queries |
| <kbd>Shift+↑</kbd> / <kbd>Shift+↓</kbd> | Move a tab within its pin group | Queries |
| <kbd>n</kbd> / <kbd>d</kbd> | New query or duplicate on the highlighted tab's connection | Queries |
| <kbd>Ctrl+W</kbd> | Close current tab | All |
| <kbd>h</kbd> | Query history | All |
| <kbd>F2</kbd> / <kbd>F3</kbd> | Expand repeated queries / mark A then compare with B | Query history |
| <kbd>F4</kbd> / <kbd>F9</kbd> | Compare with editor / save run to SQL library | Query history |
| <kbd>F6</kbd> / <kbd>F7</kbd> / <kbd>F8</kbd> | Cycle outcome / toggle profile / toggle database | Query history |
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
| <kbd>l</kbd> / <kbd>F1</kbd> | Local Docker servers / help | Welcome or saved profile picker |
| <kbd>/</kbd> / <kbd>Esc</kbd> | Start / leave profile search | Saved profile picker |
| <kbd>r</kbd> | Recover local files and drafts without connecting | Saved profile picker or its menu |
| <kbd>F8</kbd> | Import into a new profile or duplicate an existing profile | Profile form |
| <kbd>Ctrl+S</kbd> | Parse a manually typed string. Pasted strings parse automatically | Import |
| <kbd>Esc</kbd> | Cancel the connection test and keep the draft | Testing |
| <kbd>F4</kbd> / <kbd>F5</kbd> | Toggle system databases / refresh | Database picker |
| <kbd>F1</kbd> | Help for the current field | Profile form |
| <kbd>F5</kbd> | Switch between groups and editor limits | Advanced |
| <kbd>F6</kbd> / <kbd>F7</kbd> | Collapse or expand TLS / group and color | Advanced groups |
| <kbd>F9</kbd> / <kbd>F10</kbd> | Restore TLS defaults / clear group and color | Advanced groups |
| <kbd>F9</kbd> | Restore timeout defaults and turn off read-only editor | Advanced limits |
| <kbd>Ctrl+T</kbd> | Test or retry the connection, or list databases if Database is empty | Setup |
| <kbd>F3</kbd> | Sign in to list accessible databases | Setup or profile form |
| <kbd>↑ ↓</kbd> / <kbd>Enter</kbd> / <kbd>Esc</kbd> | Move, choose or cancel. Type to filter and use <kbd>Ctrl+U</kbd> to clear | Database picker |
| <kbd>F4</kbd> | Show or hide certificate settings, group and color | Setup or profile form |
| <kbd>Enter</kbd> / <kbd>S</kbd> / <kbd>Esc</kbd> | Retry if offered, review session-only storage on Linux if offered, or go back | [Profile save error](manage-connections.md#if-a-profile-fails-to-save) |
| <kbd>F2</kbd> | Show or hide [connection failure details](troubleshooting.md#troubleshoot-a-sql-password-connection) without retrying | Setup or Profiles after a failed SQL password test |
| <kbd>F2</kbd> | Switch between the summary and all settings | Profile review |
| <kbd>y</kbd> | Save and open the verified profile | Setup review |
| <kbd>1</kbd> | Focus Connections in navigation mode | All |
| <kbd>F4</kbd> | [Inspect TLS and rotate a pin](passwords.md#rotate-a-pinned-certificate) | Connections |
| <kbd>Ctrl+K</kbd> | Inspect the certificate file | Profile form |
| <kbd>F4</kbd> / <kbd>F3</kbd> / <kbd>F2</kbd> | Edit path / compare available fields / show supplied chain | TLS inspection |
| <kbd>y</kbd> / <kbd>← →</kbd> / <kbd>Enter</kbd> | Copy file fingerprint / review shared pins / apply verified pin to draft | TLS inspection |
| <kbd>F2</kbd> | [Change password](passwords.md#change-an-expired-sql-password), [manage Entra sign-in](authentication.md#manage-a-saved-sign-in) or [check Kerberos](authentication.md#check-the-local-ticket) | Connections |
| <kbd>F4</kbd> / <kbd>F2</kbd> | Generate a password / copy the generated password | Change SQL password |
| <kbd>F5</kbd> / <kbd>F6</kbd> | Verify an uncertain change or retry failed storage / use session storage after a storage failure | Password recovery |
| <kbd>r</kbd> / <kbd>t</kbd> / <kbd>F2</kbd> | Sign in again or recheck ticket / test database access / details | Entra or Kerberos panel |
| <kbd>o</kbd> / <kbd>y</kbd> / <kbd>s</kbd> | Open sign-in page / copy active code / sign out of Radverk | Entra panel |
| <kbd>y</kbd> | Copy the command `klist` | Kerberos panel |
| <kbd>F3</kbd> | Toggle a profile favorite | Connections or saved profile picker |
| <kbd>t</kbd> / <kbd>e</kbd> | Test connection or edit the saved profile | Connections |
| <kbd>↑ ↓</kbd> | Select a profile or group | All |
| <kbd>PgUp PgDn</kbd> | Move one page in Connections | Live |
| <kbd>Home End</kbd> | First or last visible tree entry | Live |
| <kbd>← →</kbd> | Collapse, expand or move to parent / child | Live |
| <kbd>Enter</kbd> | Expand or collapse selected group | Live |
| <kbd>g</kbd> | Rename or color selected group | Live |
| <kbd>p</kbd> | Manage connection profiles | All |
| <kbd>a</kbd> | [Add a profile](authentication.md#choose-an-authentication-method) | Profiles |
| <kbd>e</kbd> | Edit the selected profile | Profiles |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Choose SQL password, [Entra](authentication.md#sign-in-with-microsoft-entra-id) or [Kerberos](authentication.md#sign-in-with-kerberos) | Authentication field |
| <kbd>Ctrl+T</kbd> / <kbd>t</kbd> | Sign in and test a draft / selected profile | Profiles |
| <kbd>d</kbd> | [Test once with diagnostics](troubleshooting.md#diagnose-one-operation) | Saved Entra or Kerberos profile |
| <kbd>o</kbd> / <kbd>y</kbd> | Open the Microsoft page / copy the active device code | Profiles during Entra sign-in |
| <kbd>Esc</kbd> | Cancel Entra sign-in | Profiles |
| <kbd>Ctrl+P</kbd> Docker | [Manage local SQL Server containers](docker.md#run-sql-server-locally-with-docker) | All |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Change image or storage | New Docker container |
| <kbd>n</kbd> / <kbd>Ctrl+S</kbd> | New container / create and start after license acceptance | Docker |
| <kbd>r</kbd> / <kbd>p</kbd> | Refresh containers / review LOCAL profile when ready | Docker |
| <kbd>u</kbd> / <kbd>a</kbd> | Measure SQL directory usage / inspect an AdventureWorks backup for the selected instance | Docker |
| <kbd>s</kbd> / <kbd>t</kbd> | Start / stop container | Docker |
| <kbd>d</kbd> | Review removal of stopped container | Docker |
| <kbd>Space</kbd> / <kbd>y</kbd> | Toggle volume deletion / confirm removal | Docker review |
| <kbd>Enter</kbd> or double-click | Connect and show objects for the selected profile | Live |
| <kbd>i</kbd> | [Compare the selected profile, lookup status, active tab and result source](manage-connections.md#start-a-query-on-another-profile) | Live |
| <kbd>n</kbd> | Open a blank query tab on the selected target | Live |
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
| <kbd>R</kbd> | Reload the selected profile’s schema after a failed saved login | Live · Navigation |
| <kbd>PgDn</kbd> | Show more columns | Live |
| <kbd>F4</kbd> | Inspect the qualified name and fields | Live |
| <kbd>i</kbd> / <kbd>y</kbd> | Insert a column or copy its qualified name | Object details |
| <kbd>j</kbd> / <kbd>l</kbd> | Draft a JOIN or follow a foreign key | Live tables |
| <kbd>k</kbd> | Show keys | Live |
| <kbd>F3</kbd> | Open favorites | Live |
| <kbd>i</kbd> | Show indexes | Live |
| <kbd>t</kbd> | Show triggers | Live |
| <kbd>Type</kbd> | Filter open metadata details | Live |
| <kbd>M</kbd> / <kbd>Ctrl+P</kbd> | Create a new table from CSV | Live |
| <kbd>Space</kbd> / <kbd>← →</kbd> | Change delimiter | New table from CSV |
| <kbd>↑ ↓</kbd> / <kbd>← →</kbd> | Select a column | CSV preview |
| <kbd>x</kbd> / <kbd>y</kbd> | Skip or restore column / copy validation errors | New CSV table preview |
| <kbd>d</kbd> | Duplicate column type and nullability | Table designer columns |
| <kbd>g</kbd> | Table designer · New or edit | Live |
| <kbd>F9</kbd> / <kbd>F4</kbd> | [Copy structure / toggle SQL preview](database-tools.md#copy-and-review-a-table-design) | Table designer columns |
| <kbd>Ctrl+Z</kbd> / <kbd>Ctrl+Y</kbd> | Undo / redo an accepted change | Table designer columns |
| <kbd>F2</kbd> | Cycle common types | Table designer column form |
| <kbd>F7</kbd> / <kbd>F8</kbd> | Toggle unique key membership / cycle index role | New table columns |
| <kbd>Ctrl+↑</kbd> / <kbd>Ctrl+↓</kbd> | Move the selected column | New table columns |
| <kbd>o</kbd> | Read definition | Live modules |
| <kbd>L</kbd> | Dependencies | Objects or definition |
| <kbd>F</kbd> | Search definitions | Live |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | Edit schema or cycle type | Definition search |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Follow a link or match / go back | Dependencies and search |
| <kbd>p</kbd> | Toggle parameters | Definition |
| <kbd>/</kbd> / <kbd>n</kbd> / <kbd>y</kbd> | Find / next / copy SQL | Definition |
| <kbd>E</kbd> | Execute procedure | [Live procedures](objects.md#execute-a-procedure) |
| <kbd>↑ ↓</kbd> / <kbd>← →</kbd> | Select parameter / cycle value, NULL and DEFAULT | Execute procedure |
| <kbd>F7</kbd> / <kbd>Del</kbd> | Empty string / unset | Execute procedure |
| <kbd>F4</kbd> / <kbd>F2</kbd> / <kbd>F3</kbd> | Include field / save new set / list saved sets | Execute procedure |
| <kbd>↑ ↓</kbd> / <kbd>Enter</kbd> | Select / recall a set, clearing omitted fields | Saved sets |
| <kbd>F2</kbd> / <kbd>Del</kbd> | Replace with checked fields / delete set | Saved sets |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Confirm / cancel replacement or deletion | Saved sets |
| <kbd>F8</kbd> | Open an editable EXEC template | Execute procedure |
| <kbd>F5</kbd> / <kbd>End</kbd> / <kbd>y</kbd> | Review / show final SQL / execute in a new tab | Execute procedure |
| <kbd>u</kbd> | Procedure performance | Objects or definition |
| <kbd>Enter</kbd> / <kbd>p</kbd> | Open Query Store / compare plans in statement details | Procedure performance |
| <kbd>Space</kbd> | Inspect operators | Query Store plan picker |
| <kbd>r</kbd> / <kbd>F6</kbd> | Refresh / cancel read | Object inspection |
| <kbd>s</kbd> | Script as… | Live |
| <kbd>c / a / d / e</kbd> | Script as · Create, alter, drop, exec | Live |

### Databases

| Key | Action | Context |
| --- | --- | --- |
| <kbd>Enter</kbd> | Select database | Live |
| <kbd>/</kbd> | Find a database | Live |
| <kbd>d</kbd> | Return to objects | Live |
| <kbd>M</kbd> / <kbd>Ctrl+P</kbd> | Create database | Live |
| <kbd>F2</kbd> | Rename database | Live |
| <kbd>/</kbd> · <kbd>F2</kbd> · <kbd>F3</kbd> · <kbd>F4</kbd> | Search · risk only · included only · clear filters | Live schema differences |
| <kbd>F2</kbd> | [Toggle diagnostics for this operation](troubleshooting.md#diagnose-one-operation) | BACPAC, DACPAC or live schema comparison dialog |
| <kbd>Del</kbd> | Drop database | Live |
| <kbd>i</kbd> | Import BACPAC | Live |
| <kbd>Shift+M</kbd> | Search database tools and check blocked actions | DBs |
| <kbd>m</kbd> / <kbd>y</kbd> | Minimize a transfer / copy the activity log | BACPAC |
| <kbd>x</kbd> | Export BACPAC | Live |
| <kbd>b</kbd> | Database backup (.bak) | Live |
| <kbd>M</kbd> / <kbd>Ctrl+P</kbd> | Restore database (.bak) | Live |
| <kbd>F3</kbd> / <kbd>F4</kbd> | [Suggest a filename / show backup history](database-tools.md#back-up-or-restore-a-database) | Backup |
| <kbd>s</kbd> | Export DACPAC | Live |
| <kbd>m</kbd> | Compare schema from DACPAC | Live |
| <kbd>l</kbd> | Compare two live database schemas | Live |
| <kbd>Space</kbd> or <kbd>p</kbd> / <kbd>F6</kbd> | Pause or resume display / stop selected capture | Live Profiler |
| <kbd>m</kbd> / <kbd>h</kbd> / <kbd>F4</kbd> | [Minimize / toggle summary / toggle SQL](performance.md#capture-and-inspect-extended-events) | Live Profiler |
| <kbd>s</kbd> / <kbd>t</kbd> | Cycle order / slow-event threshold | Profiler events |
| <kbd>F2</kbd> / <kbd>F3</kbd> | At least one second / Radverk application | Profiler filters |
| <kbd>F7</kbd> / <kbd>F8</kbd> / <kbd>F9</kbd> | Select profile / save / load | Profiler filters |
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
| <kbd>Enter</kbd> | Verify the typed destination name before confirming | PROD DACPAC publish |
| <kbd>y</kbd> | Confirm reviewed operation | Live |

### SQL editor

| Key | Action | Context |
| --- | --- | --- |
| <kbd>4</kbd> | Focus SQL editor in navigation mode | All |
| <kbd>Enter</kbd> | Start editing SQL | All |
| <kbd>Esc</kbd> | Dismiss suggestions or navigate | All |
| <kbd>F5</kbd> | Run the [selection or entire script shown in Query](editor.md#run-your-first-query) | Live |
| <kbd>F5</kbd> | Simulate execution | Demo |
| <kbd>F6</kbd> | Request cancellation in the active tab, including a [saved password wait](editor.md#waiting-for-a-saved-password) | All |
| <kbd>F7</kbd> | Format selection or entire script with the default style | All |
| <kbd>Shift+F7</kbd> | [Review SQL formatting and styles](formatting.md#review-and-format-sql) | All |
| <kbd>R</kbd> / <kbd>Tab</kbd> | Change scope / style | Formatter |
| <kbd>1</kbd>–<kbd>9</kbd> | Adjust formatting options | Formatter |
| <kbd>S</kbd> / <kbd>G</kbd> / <kbd>P</kbd> | Save style / set global default / set or clear profile default | Formatter |
| <kbd>I</kbd> / <kbd>E</kbd> | Import pasted style JSON / export to clipboard | Formatter |
| <kbd>V</kbd> / <kbd>← →</kbd> | Switch comparison view / pan | SQL review |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Apply verified formatting / cancel | Formatter |
| <kbd>F8</kbd> | Run current statement | All |
| <kbd>F9</kbd> | Show estimated execution plan | Live |
| <kbd>F10</kbd> | Run with actual plan and statistics | Live |
| <kbd>F11</kbd> | Run large result for export | Live |
| <kbd>F12</kbd> | [Transactions](transactions.md#manage-a-transaction) · Begin, Commit, Rollback | Live |
| <kbd>←</kbd> / <kbd>→</kbd> | Transactions · Newer or older submission | Live |
| <kbd>o</kbd> / <kbd>x</kbd> | Transactions · Open an unsaved copy or copy SQL | Live |
| <kbd>Ctrl+Space</kbd> | Suggest SQL, columns and snippets | All |
| <kbd>Tab</kbd> | Accept suggestion or indent | All |
| <kbd>Shift+Arrows</kbd> | Select text | All |
| <kbd>Ctrl+A</kbd> | Select all SQL | All |
| <kbd>Ctrl+C</kbd> | Copy selection | All |
| <kbd>Ctrl+Z</kbd> | Undo | All |
| <kbd>Ctrl+Y</kbd> | Redo | All |
| <kbd>F2</kbd> | Editor tools, including [soft wrap and folding](editing.md#wrap-lines-and-fold-a-sql-block) and [Lock or unlock agent edits](editor.md) | All |
| <kbd>Ctrl+F</kbd> / <kbd>Ctrl+H</kbd> | [Find or replace](editing.md#find-and-review-replacements) | Query |
| <kbd>Ctrl+Shift+F</kbd> | Search all open tabs | Where supported |
| <kbd>F2</kbd> / <kbd>F3</kbd> | Toggle details / inline preview | Suggestions |
| <kbd>PageUp</kbd> / <kbd>PageDown</kbd> | Scroll details | Suggestions |
| <kbd>Tab</kbd> | Next template placeholder | Library snippet completion |
| <kbd>F2</kbd> / <kbd>F10</kbd> | Search scope / connection or database filter | Find |
| <kbd>F4</kbd> / <kbd>F6</kbd> / <kbd>F7</kbd> | Match case / whole words / regex | Find |
| <kbd>F8</kbd> / <kbd>F9</kbd> / <kbd>F11</kbd> | Skip comments and strings / identifier type / session searches | Find |
| <kbd>Enter</kbd> / <kbd>Shift+Enter</kbd> | Next / previous match | Find |
| <kbd>Ctrl+R</kbd> / <kbd>Ctrl+T</kbd> | Replace selected match / review all | Find |
| <kbd>Space</kbd> / <kbd>F4</kbd> | Toggle one hit / its entire tab | Replacement review |
| <kbd>↑ ↓</kbd> / <kbd>← →</kbd> | Select match / read long values | Replacement review |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Apply selected changes / back | Replacement review |
| <kbd>Ctrl+L</kbd> | Go to line | All |
| <kbd>Ctrl+K</kbd> | Toggle line comments | All |
| <kbd>Ctrl+D</kbd> | Duplicate lines | All |
| <kbd>Alt+↑ / ↓</kbd> | Move lines up or down | All |
| <kbd>F4</kbd> | Go to the selected error’s source line | Messages |
| <kbd>f</kbd> | Cycle All, Errors, Warnings and Info | Messages |
| <kbd>,</kbd> / <kbd>.</kbd> | Select previous / next error | Messages |
| <kbd>y</kbd> / <kbd>Y</kbd> | Copy error / copy error with submitted SQL | Messages |
| <kbd>a</kbd> | Review the selected error for an agent | Messages |
| <kbd>Alt+N</kbd> | Next syntax error | All |
| <kbd>Alt+P</kbd> | Previous syntax error | All |
| <kbd>Ctrl+P</kbd> | Command palette · Enable, disable or delay syntax checks, or show error details | All |
| <kbd>↑ ↓</kbd> / <kbd>Enter</kbd> | Choose local error / jump to source | Local syntax |
| <kbd>F</kbd> / <kbd>Ctrl+Z</kbd> | Apply verified Quick Fix / undo in editor | Local syntax |
| <kbd>C</kbd> / <kbd>A</kbd> | Copy diagnostic / draft an agent question | Local syntax |
| <kbd>Ctrl+P</kbd> | Command palette · Toggle SQLCMD mode for this tab | Live |
| <kbd>F2</kbd> / <kbd>F3</kbd> / <kbd>F4</kbd> | [SQLCMD review](sqlcmd.md#run-a-sqlcmd-script) · Files, variables or open selected source | Live |
| <kbd>F6</kbd> / <kbd>F7</kbd> / <kbd>F8</kbd> | SQLCMD review · Compare, reveal or next batch (Shift for previous) | Live |
| <kbd>Ctrl+O</kbd> | SQLCMD review · Open expanded SQL in an unsaved tab | Live |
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
| <kbd>Ctrl+P</kbd> Compare saved plans | [Compare offline SQL Server plans](performance.md#compare-two-captured-plans) | All |
| <kbd>i</kbd> | Import a local .sqlplan for A or B | Plan picker |
| <kbd>Enter</kbd> / <kbd>← →</kbd> | Inspect local parameters and switch sides when operators match | Plan differences with captured parameters |
| <kbd>m</kbd> / <kbd>a</kbd> | Copy a Markdown summary / review sharing A and B with a Rex agent | Plan differences |
| <kbd>h</kbd> / <kbd>s</kbd> | Reveal highest cost in tree / swap plans in Differences | Plans |
| <kbd>f</kbd> / <kbd>[</kbd> / <kbd>]</kbd> / <kbd>y</kbd> | Freeze or resume / previous / next / copy JSON series | Live stats |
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
| <kbd>r</kbd> | Columns · Reset widths, order, visibility | All |
| <kbd>=</kbd> | Sum selected numeric values | All |
| <kbd>d</kbd> | Compare data across results | All |
| <kbd>Ctrl+U</kbd> | Compare Data · Clear search or export path | All |
| <kbd>Tab</kbd> / <kbd>Shift+Tab</kbd> | Validate and move between editable columns | Edit cell |
| <kbd>Ctrl+Z</kbd> / <kbd>F4</kbd> | Restore field / take related key from a selected preview row | Edit cell |
| <kbd>a</kbd> / <kbd>b</kbd> | Go to the original row on either side | Compare Data |
| <kbd>F2</kbd> | Switch between the visible view and the selection | Export |
| <kbd>s</kbd> / <kbd>S</kbd> | Sort loaded rows / append or reverse a sort key | All |
| <kbd>R</kbd> / <kbd>H</kbd> | Row detail · Raw value / hide empty fields | All |
| <kbd>/</kbd> / <kbd>F2</kbd> | Columns or related rows · Search / switch view | All |
| <kbd>m</kbd> / <kbd>o</kbd> | Columns · Mark or show only marked columns | All |
| <kbd>w</kbd> / <kbd>t</kbd> / <kbd>a</kbd> / <kbd>F3</kbd> | Columns · Width, header, fit or fit all | All |
| <kbd>s</kbd> / <kbd>l</kbd> / <kbd>u</kbd> | Columns · Save layout, load or undo | All |
| <kbd>p</kbd> | Pin or unpin column | All |
| <kbd>/</kbd> | Filter loaded rows | All |
| <kbd>- / +</kbd> | Change column width | All |
| <kbd>a</kbd> | Fit column to contents | All |
| <kbd>Enter</kbd> | Toggle row detail | All |
| <kbd>Esc</kbd> | Close detail or clear filter | All |
| <kbd>m</kbd> | Toggle messages | All |
| <kbd>D</kbd> | Copy the current SQL to a new tab after a failed saved login | Live · Navigation |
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
| <kbd>y</kbd> | Trust one build or analysis | Project review |
| <kbd>D</kbd> | Confirm explicit volume deletion | Docker removal |
| <kbd>Ctrl+B</kbd> | SQL project · Open or return | All |
| <kbd>Ctrl+O</kbd> | Open a SQL file or .sqlproj, including paths starting with `~/` | All |
| <kbd>Ctrl+S</kbd> | Save SQL file | All |
| <kbd>Ctrl+G</kbd> | Save SQL as a new file, including paths starting with `~/` | All |
| <kbd>Ctrl+Shift+S</kbd> | Save all edited files (also in Ctrl+P) | All |
| <kbd>Ctrl+U</kbd> | Clear file path | All |
| <kbd>Tab</kbd> / <kbd>Shift+Tab</kbd> | File picker · Complete path or go up | All |
| <kbd>F2</kbd> / <kbd>F3</kbd> / <kbd>F4</kbd> | File picker · Quick Open, preview or hidden files | All |
| <kbd>F6</kbd> / <kbd>F7</kbd> | File picker · Toggle pin or create folder | All |
| <kbd>F8</kbd> / <kbd>F9</kbd> | Open · Mark SQL file / Save as · Use suggested name | All |
| <kbd>Ctrl+P</kbd> | [Restore previous workspace](files.md#recover-a-workspace) · Review copies or missing files | Live |
| <kbd>t</kbd> / <kbd>k</kbd> | Recovery · Toggle copies / keep off | Live |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Recovery warning · Review / dismiss | Live |
| <kbd>o</kbd> / <kbd>b</kbd> | Recovery · Open draft / both versions | Live |
| <kbd>Enter</kbd> | Recovery · Toggle source path / SQL | Live |
| <kbd>PgUp</kbd> / <kbd>PgDn</kbd> | Scroll a long source path | Recovery |
| <kbd>s</kbd> / <kbd>a</kbd> / <kbd>d</kbd> / <kbd>c</kbd> | [Close review](files.md#review-a-close-or-exit) · Save, save all, toggle discard or finish | All |
| <kbd>k</kbd> / <kbd>F12</kbd> | Close review · Keep local draft or review transaction | Live |
| <kbd>w</kbd> / <kbd>F6</kbd> / <kbd>Esc</kbd> | Close review · Toggle waiting, cancel query or return | All |
| <kbd>F3</kbd> | Open SQL library | All |
| <kbd>/</kbd> / <kbd>n</kbd> | Search saved scripts and references / open an object template | SQL project |
| <kbd>Tab</kbd> / <kbd>Enter</kbd> | Cycle templates / open an unsaved SQL draft | New object |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | SQL project · Scripts or Diagnostics | All |
| <kbd>Tab</kbd> / <kbd>← →</kbd> | Library · Change section | All |
| <kbd>Ctrl+N</kbd> | Library · Add favorite or save copy | All |
| <kbd>Ctrl+R</kbd> | Library · Remove favorite | All |
| <kbd>Ctrl+O</kbd> | Library · Edit snippet as a file | All |
| <kbd>Ctrl+K</kbd> | Library · Quick Query shortcuts | All |
| <kbd>M</kbd> / <kbd>F2</kbd> / <kbd>F4</kbd> | Library · Actions, preview or recent files | All |
| <kbd>F9</kbd> | Library · Add optional diagnostic queries | All |
| <kbd>F2</kbd> / <kbd>F4</kbd> | Shortcut assignment · Profile scope or always review | All |
| <kbd>Space</kbd> | [Quick Queries](quick-queries.md) · Preview shortcuts in navigation mode | All |
| <kbd>/</kbd> / <kbd>O</kbd> / <kbd>F4</kbd> | Quick Queries · Search, open a copy or sort | All |
| <kbd>Tab</kbd> / <kbd>Ctrl+U</kbd> / <kbd>Enter</kbd> | Quick Query parameters · Next field, clear or review | Live |
| <kbd>Space then 1–9</kbd> | Run Quick Query in navigation mode | Live |

### Agents

These keys apply in the focused Radverk terminal. The [optional Rex plugin](rex.md#set-up-the-plugin) defines no default shortcuts. Check [client bindings](agent-troubleshooting.md#rex-intercepts-a-key) if a key opens a viewer instead.

| Key | Action | Context |
| --- | --- | --- |
| <kbd>Ctrl+E</kbd> | Open Agents or the Rex picker | All |
| <kbd>4</kbd> | Rex · Refresh local agents and check pane and PID. Enter reviews access. **n** reviews [New Codex](rex.md#start-a-dedicated-codex-pane) with block tools on Linux or Rex socket access on macOS. **y** starts the pane. **Esc** cancels. Review SQL access separately | Agents in local Rex on macOS and Linux |
| <kbd>Enter</kbd> | Sessions · Review [Rex agent access](rex.md#approve-database-access-in-rex) | Rex |
| <kbd>T</kbd> / <kbd>M</kbd> / <kbd>O</kbd> / <kbd>A</kbd> | Drafts / schema and drafts / read only / allow all | Agent access |
| <kbd>V</kbd> / <kbd>N</kbd> | Review permissions / select none | Agent access |
| <kbd>Shift+P</kbd> / <kbd>p</kbd> | Pause or resume the selected session / invite an MCP client | Sessions |
| <kbd>3</kbd> / <kbd>Enter</kbd> | Open Inbox / open a draft or inspect a proposal | Agents |
| <kbd>1–9</kbd> / <kbd>D</kbd> / <kbd>E</kbd> / <kbd>R</kbd> | Toggle reads / drafts / session editing / SQL masking | Agent access |
| <kbd>N</kbd> then <kbd>L</kbd> | Clear choices and select [Read selection](agent-tui.md#live-sql-selection) with masking on | Rex agent access |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Connect or apply / Cancel | Agent access |
| <kbd>Ctrl+P</kbd> then <kbd>Agents</kbd> | Open the [Agents panel](agent-tui.md) | All |
| <kbd>Ctrl+P</kbd> then <kbd>Manage agent access</kbd> | Open the same review as the footer indicator | Active sharing on macOS and Linux |
| <kbd>1</kbd> then <kbd>p</kbd> | Sessions · Create or cancel an invitation | Agents |
| <kbd>l</kbd> then <kbd>y</kbd> | Sessions · Share unmasked selections across tabs | MCP |
| <kbd>e</kbd> then <kbd>y</kbd> | Sessions · Allow one replacement of the current selection | Agents |
| <kbd>s</kbd> | Sessions · Preview content for the selected client | Agents |
| <kbd>Ctrl+S</kbd> | Preview · Share the displayed content | Agents |
| <kbd>r</kbd> | Sessions · Revoke all access and snapshots for this session | Agents |
| <kbd>d</kbd> | Sessions · Disconnect the selected client | Agents |
| <kbd>o</kbd> / <kbd>x</kbd> | Sessions · Open an unsaved [draft](agent-tui.md#receive-a-query-draft) / discard it. Rex requires the original target | Agents |
| <kbd>2</kbd> then <kbd>c</kbd> | Activity · Request cancellation of the selected call | Agents |
| <kbd>a</kbd> / <kbd>2</kbd> | Activity for the selected session / all sessions | Sessions |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Inspect a call / return to the list | Activity |
| <kbd>o</kbd> / <kbd>y</kbd> / <kbd>u</kbd> | Open an unsaved copy / copy SQL / undo an unchanged edit | Activity details |
| <kbd>i</kbd> | Toggle [session details](agent-tui.md#identify-a-session) to check the recipient | Sessions |
| <kbd>e</kbd> | Edit a private draft of the proposal | Proposal review |
| <kbd>Ctrl+S</kbd> / <kbd>Esc</kbd> | Keep edits for review or discard them | Proposal editor |
| <kbd>F9</kbd> / <kbd>F5</kbd> | Review an estimated plan request or execution | Proposal review |
| <kbd>y</kbd> / <kbd>Esc</kbd> | Confirm after scrolling to the end or cancel | [Proposal confirmation](agent-review.md#decide-what-to-run) |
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

### Settings

Open **Settings** from `Ctrl+P`. Use `Tab` to switch layers, `/` to search, arrows to select, `Enter` to change, `r` to reset, `i` to import, `x` to export, `Ctrl+S` to apply and `Esc` to cancel.

[Edit workspace keys](#edit-workspace-keys) to swap `F1` and `Ctrl+B`. Help and Commands show the applied bindings. Settings flags conflicts with reserved keys. Press `t` to test keys without running commands and `Esc` to exit the test.

### Jobs and notifications

[Jobs](troubleshooting.md#jobs-and-notifications) via `Ctrl+P` — `a` all, `r` running, `!` attention, `u` unread. Select with `↑ ↓`. `Enter` opens the source, `F6` requests cancellation, `m` / `Shift+M` marks one / all read. `d` previews diagnostics and `y` copies.

### About and updates

Find **About** with `Ctrl+P`. Use `↑`, `↓`, `Page Up` and `Page Down` for offline history. Only `c` or **Check stable version** requests a version check from GitHub.

## Get help in Radverk

Use `Esc` to leave text input. Press `?` for help in the current panel. Use `Tab` to switch panes or press `→` to focus the shortcut list and `←` to return to the categories.

Press `/` to search. For example, type `export` to find the shortcut for saving results. Press `Esc` twice to return.

**Offline demo** · **Try it yourself** — Focus Results and search Help for export. Look for x in the Results category.

<div class="walkthrough">
<ol>
  <li><a href="assets/tour-0.webp"><kbd>radverk</kbd> Choose Try the demo (d) if prompted</a></li>
  <li><a href="assets/help-1.webp"><kbd>?</kbd> Open Keyboard shortcuts for the focused panel</a></li>
  <li><a href="assets/help-2.webp"><kbd>/</kbd> Search across categories</a></li>
  <li><a href="assets/help-3.webp"><kbd>export</kbd> Find x for Export CSV, JSON or Excel under Results</a></li>
</ol>
</div>

The top line suggests three actions for the panel you came from. Press `Enter` on a category to show an example and its manual address. Press it again to hide the example. **Agents** and **Troubleshooting** are available offline.

## Result dialogs

These keys apply inside the named view. See [Work with results](results.md) for what each operation includes.

| View | Keys |
| --- | --- |
| Export | `F2` changes the scope. `Ctrl+U` restores the suggested path. `↑ ↓` scroll a long path and `Home` / `End` jump to either end. `F3`–`F6` change format options. `F7` selects a preset slot, `F8` saves and `F9` loads. |
| Compare Data | `F2` swaps sides, maps columns or filters the report depending on the step. `F3`–`F5` change comparison rules, `F8` saves and `F9` loads. In the report, `/` searches and `x` exports. |
| Row detail | `G` finds a field, `P` pins and `Z` expands. `N`, `Y` and `B` copy name, value or both. `J`, `C` and `I` copy a row as JSON, CSV or an INSERT template. |
| Columns | `F4` remembers the layout and `F5` forgets it. |
| Filter loaded rows | `F2` saves, `F3` loads, `F4` recalls history, `F5` undoes and `F6` copies a SQL draft. |
| Editable table | `D` duplicates a row. In the draft, `F2` toggles a bit and `F3` resets all. In review, `F6` copies a SQL template to **Row SQL**. Insert and update drafts stay open. |
| [Related rows](results.md#follow-a-relationship) | `p` or `F3` previews, `F4` counts, `F5` drafts a JOIN and `F6` copies SQL with values. `F7` / `F8` select a step, `F9` opens it and `F10` drafts a JOIN along the path. |

## Search the workspace

Press `Ctrl+P` or click **Commands**. With an empty search, look for actions for the current panel and recent choices from this session. Type part of a name to search across categories. Try `download` for export or `codex` for agent controls.

| Example | What it finds |
| --- | --- |
| `>export` | Available commands |
| `@sales` | Loaded tables, views, procedures and functions |
| `#ProductID` | Loaded columns and parameters |
| `:report` | Open SQL tabs |
| `!prod` | Connections and listed databases |
| `~customer` | Saved query filenames in the local SQL library |

Right-click a row or press `M` in navigation mode for actions in the current panel. Type to filter them. Choose with `↑ ↓` and `Enter` or click a row. To search the workspace with the same text, press `Ctrl+P` or click **All commands**. Check **Active tab** before running SQL, especially if **Selected** shows a different connection. `Esc` closes the menu.

Try `@accounts` in the demo. Select **dbo.Accounts**, press `Enter`, then press `M` and type `preview`. Press `Enter` to open the sample rows. In **Results**, press `M`, type `settings` and press `Ctrl+P` to find **Settings** without retyping the search.

Search uses local metadata and filenames. Selecting a tab switches queries. Saved queries open in the library. **Run** and **Quick Query** can change data. Check the warning and target before `Enter`.

## Edit workspace keys

Open **Settings** from `Ctrl+P`, choose a layer and press `k`. Select Layout, Project, Open file or Agents, then press `F1`, `Ctrl+B`, `Ctrl+O` or `Ctrl+E`. Review the conflict and press `Enter` to swap both commands. This preserves a key for each command. Text input, local dialog keys, execution, cancellation, writes and approvals stay protected. Press `Esc` to return, `t` to test the effective draft and `Ctrl+S` from the list to apply. Reset the Keys row with `r` or export your layer as a reusable profile. The manual uses default keys.

In the key editor you can also assign extra navigation keys to any of the ten listed commands. Select a row, press `Alt+A` through `Alt+L` and review the current owner. Press `Enter` to assign or reassign it. Repeat to add another key. Use `Backspace`, then `Enter`, to clear extras for one command. The first edit copies the inherited set into your selected layer. Resetting the Keys row restores inheritance. These aliases appear under General in Help. They never run while entering SQL or working in a dialog. Use the key tester first, as some terminals send Option characters as text.
