# Files, tabs and recovery

A query tab has its own target, editor and results. Check the target when opening files or switching connections.

## Organize query tabs

Press `Esc` and then `3` to browse **Queries**. The arrows move the highlight. Click a tab or press `Enter` to activate it. Press `i` to inspect the highlighted tab's target and file, or `/` to search by tab name, filename, server or database.

Try this in the demo. Highlight a tab, press `r`, type `Sales` and press `Enter`. Press `p` to pin it above ordinary tabs. Drag a tab or use `Shift+↑` and `Shift+↓` to reorder tabs within the same pin group. Renaming changes only the display name. Submit an empty name to restore the original label. Names and pins last for the current session.

**●** marks the active tab, **◆** a pin, **\*** unsaved text, **◌** a pending job, **!** an error and **TX** an open transaction. **AI** identifies the revision supplied by an agent. **AI×** marks a tab locked against agent edits.

To keep editing locally while an agent works in other tabs, close suggestions and press `F2`, then choose **Lock agent edits for this tab**. You can also use `Ctrl+P` in the editor or with the active tab highlighted in **Queries**. If you highlighted a different tab, press `Enter` to switch to it first. The lock blocks direct replacements through Rex and MCP and cancels outstanding edit IDs. Existing read access stays active. Drafts still open separately. Use **Unlock agent edits for this tab** to resume under existing permissions. The agent must read again. The lock lasts until you unlock or close the tab and is not restored on restart.

Right-click a tab or press `M` for more actions. Use `n` to start a blank query on that tab's connection or `d` to duplicate its SQL. **Change connection** asks you to review the destination and opens an unsaved copy there. The original session, results and transaction stay together. None of these actions runs SQL.

**Compare with** shows differing lines by line number, up to 1,000 output lines. Use **Save as** or **Save to library** to keep a copy. **Close others**, **Close tabs to the right** and **Close all saved tabs** skip pinned tabs. The last command selects clean file-backed tabs. [Review a close](#review-a-close-or-exit) if work needs attention.

## Open and save SQL files

Radverk recognizes a leading UTF-8 byte order mark (BOM) when opening a SQL file. The editor excludes the mark from selections, statement boundaries, error positions and submitted SQL. Save and Save As preserve the original mark. A change to the mark on disk still triggers the file conflict check.

Press `Ctrl+O`, type a path such as `~/queries/report.sql` and press `Enter`. Leave spaces unquoted. The host at the top is the computer running Radverk, including over SSH or in Rex. Relative paths start in the displayed folder. Radverk remembers the last folder per profile, along with recent file paths and pins for this host. Sessions can save identical lists on exit. If another session saved different locations, Radverk keeps its changes and reports the conflict.

Opening the same file again on the same target refreshes the existing tab if the file changed on disk. The tab keeps its connection and results. Radverk never runs the refreshed SQL. If you have unsaved edits, Radverk keeps them and `Ctrl+S` lets you review the disk changes. If a save overlaps the file read, reopen the file after the save finishes.

To browse, type part of a name, then click a row or use `↑` and `↓`. Press `Enter` to open the selection. Use `Tab` to complete a path, click a folder in the path above the list or press `Shift+Tab` to go up. End a typed folder path with `/`. Press `F4` to show hidden files or `F7` to create a folder.

- Press `F6` to pin or unpin the selected file or folder. With no selection, it toggles the current folder. **★** marks pins and **●** marks open files.
- Choose **Quick Open** in `Ctrl+P` or press `F2` in the picker. Search pinned, recent and open paths by name or by part of a path. Press `F2` again to browse the folder.
- Press `F3` to hide or show the preview. It samples up to 256 KiB and displays the opening lines, byte size, line count, encoding check and modification time. A **+** indicates a partial count. For a SQL project the preview counts Build entries in the sample.
- To try multi-select, highlight a SQL file and press `F8`. Mark a second file and press `Enter`. Each marked file opens in a tab. Mark up to 32 files and press `F8` again to remove a mark.

Use `Ctrl+S` to save and `Ctrl+G` for **Save as**. Press `F9` to start with the suggested filename. Radverk adds `.sql` when you omit the extension. `Ctrl+Shift+S` saves edited files and asks for a path for each unnamed tab in turn. Press `Esc` to skip the remaining prompts. If your terminal sends the same key for both save shortcuts, use **Save all edited files** in `Ctrl+P`.

If **Save all** saves some files but others fail, the footer lists the tab numbers that need attention. Switch to each listed tab and press `Ctrl+S`. For an unnamed tab, correct the suggested path or press `Ctrl+U` to replace it. For an existing file, fix the cause of the error before retrying. If the destination already exists or changed on disk, review the conflict before replacing it.

If you save again while a write is in progress, Radverk keeps the latest version you asked to save. Later edits stay unsaved. A failed write stops the queued save. Resolve the error or conflict before saving again. You can open **Save as** during a write. If the write is still in progress when you submit the path, press `Enter` again after it finishes.

When you paste a path, Radverk keeps spaces and Unicode characters. A tab, line break or other control character triggers **Paste rejected**. Edit the path or press `Ctrl+U` to clear it and paste again.

If the destination exists or an external edit conflicts with your save, compare **− Disk** with **+ Editor**. Press `n` alone to save under the suggested free name, `Ctrl+G` to choose another path or `Esc` to keep editing. Neither `Ctrl+N` nor `Alt+N` saves a copy. Press `y` only if you intend to replace the disk version. Radverk checks it again before writing. If a background save fails, return to that tab and use `Ctrl+S` to review it.

Long lines wrap in the save conflict, recovery, close and query history comparisons. **↳** continues the preceding line. The **−** and **+** signs stay visible on every row. Underlining marks the changed part of a paired line. Use `PgUp` and `PgDn` or the mouse wheel to inspect further changes before deciding. For example, check the final `WHERE` clause when two updates begin alike.

If two open files have the same name, **Queries** and the editor show enough of each path to tell them apart, such as `finance/report.sql` and `support/report.sql`. Press `3` in navigation mode and use `↑` or `↓`, then `Enter`, or click a tab. Press `z` in **Queries** to see more of a long path.

In a narrow **Queries** panel, long filenames keep their endings, like `monthly_re…north.sql` and `monthly_re…south.sql`. A prefix such as `#2` identifies the tab by position when shortened names still match, a path is shortened or the same file is open on multiple connections. Closing a tab or using **Save As** updates the labels automatically.

Radverk preserves LF and CRLF line endings when you save, run or copy SQL, even when both occur in one file. When you paste SQL or insert a saved snippet from **F3 → Snippets**, Radverk keeps the incoming line endings so multiline strings retain their values. Press `Ctrl+Z` to undo the insertion in one step.

`Enter` uses the first line ending in the file when you opened it. New files and files without a line break use LF.

## Recover a workspace

When you reopen a profile, Radverk restores its layout, tabs, active tab, targets and file references. It restores the cursor and scroll position where possible. Restoring opens no transactions or agent connections, restores no results and never runs the SQL.

To recover local work without signing in, select a saved profile and press `r` or click **Recover**. From the terminal, run `radverk --recover --profile lab`. Radverk opens **Workspace recovery** without connecting. You can review drafts, press `Esc` to return to the restored tabs, and edit and save files locally. Running SQL or refreshing objects still requires the profile’s usual authentication.

Choose **Restore previous workspace** in `Ctrl+P` on a live profile. Press `w` to reopen previous files alongside your current tabs. For a missing file, select its row and use `l` to locate it, `r` to retry or `s` to skip the file and keep a blank tab.

**Automatic SQL copies are off by default.** The first time you use a profile, click **Auto-copy SQL** above the footer or open **Restore previous workspace** with `Ctrl+P`. Press `t` to enable copies or `k` to keep them off. Radverk remembers this choice for the active tab’s profile. Press `t` in the same panel to change it later.

While enabled, Radverk checks for unsaved SQL every 30 seconds. You can keep working while it copies large scripts. If you edit a script during copying, Radverk retries once. If that copy is interrupted too, the previous completed copy stays available until a later copy succeeds. Copies contain plain text, including any secrets in the script. They are stored under `recovery` in the configuration directory with access restricted to your user. Other windows using the profile check the setting every 30 seconds and when you open **Workspace recovery**.

Saving a tab with no further edits or undoing all changes removes its automatic copy. When you discard changes, Radverk removes the tab’s automatic copy before closing it. Drafts you explicitly kept remain available for review. Use **Keep local draft** during close to keep a copy even with automatic copies off.

Disabling copies removes each open window’s automatic copies for that profile when it sees the change. Normal exit removes this session’s automatic copies. After a terminal interruption, you can review any remaining copies.

If Radverk can save the workspace when your terminal closes, it marks tabs with unsaved edits without recording their SQL in the workspace. On reopening, the warning identifies empty untitled tabs, files reopened from disk and unavailable files. Edits before the first copy or after the last copy can be lost. With copies off, unsaved edits have no automatic backup.

Press `Enter` to review available copies or settings, or `Esc` to dismiss the warning. Check the time, target and file of each copy. Press `o` for an unsaved draft or `b` to open both the draft and the current disk file. Saving the draft requires a path. To remove a stored copy, press `d`, check the selection and press `d` again. On startup, Radverk removes inactive copies older than seven days for loaded profiles.

For drafts from files, check the filename and nearby folders in the list. Press `Enter` or click **Full path** to see the entire source path. Scroll with `PgUp`, `PgDn` or the mouse wheel. Press `Enter` again to return to the SQL preview.

## Review a close or exit

Press `Ctrl+W` to close the active tab or `Esc` then `q` to quit. When there is work to review, select each tab with the arrows or mouse. Use `PgUp` and `PgDn` to inspect changes. **Esc** returns to the workspace and cancels any pending exit. Saves and cancellation requests you already sent still take effect.

- Press `s` to save, `a` to save all affected files, `d` to mark or unmark a discard, or `k` to keep a local draft on a live profile. If asked for a path, finish saving and start the close again.
- Press `c` to finish your choices. Radverk checks drafts marked **Kept** before closing. If another window deleted a draft, the tab stays open. Press `k` to keep a fresh copy or `s` to save the file. Review the choices for all tabs before finishing again.
- **y** discards all remaining unsaved changes in the review. Check the list first.
- Press `w` to wait for active jobs. Press `F6` or click **Cancel query** to request cancellation of the selected query. Once the last job finishes or confirms cancellation, Radverk closes the tab or exits automatically if all choices are resolved. Press `w` again before cancellation to stop waiting and keep the review open.
- For each **TX**, review the recent SQL submissions and available row counts. This summary can be truncated and cannot confirm which statements completed inside a batch. Press `F12` to choose **Commit** or **Rollback** for that tab, confirm separately, then start the close again.
- Agent requests pause during review. Press `e` to leave the review and [inspect pending drafts](agent-tui.md). Open a draft and save it from its tab. Quitting disconnects the agents and leaves their terminals running.
