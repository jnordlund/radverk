# Pair and share with an agent

<a id="pair-a-local-agent-with-the-tui"></a>

Choose the smallest permission that covers the task. For a first test, share a masked selection from the offline demo.

| Task | Start here |
| --- | --- |
| Explore a schema | [Enable metadata](agent-permissions.md#choose-a-level) |
| Use Codex or Claude Code in Rex | [Set up Rex Blocks](rex.md) |
| Use a client outside Rex | [Pair through MCP](#pair-through-mcp) |
| Explain one selection | [Preview and share a snapshot](#share-selected-context) |
| Follow the selection as it changes | [Live selection](#live-sql-selection) |
| Replace one selection | [Edit once](#edit-the-current-selection-once) |
| Make repeated changes in Rex | [Session editing](#edit-sql-for-a-rex-session) |
| Review proposed SQL | [Open Inbox](agent-review.md) |

**After pairing**, select SQL in edit mode. Open `Ctrl+E` → **1 Sessions**, select the recipient, then press `s` and `1`. Read the masked preview. Press `Ctrl+S` to share or `Esc` to cancel. Press `r` in Sessions to revoke future reads.

[Block methods and limits](rex-reference.md) · [Troubleshooting](agent-troubleshooting.md)

Check **Sessions** before granting access. **MCP** precedes the name supplied by a paired client, even when the client calls itself Rex or Codex. A local **Rex** session identifies the process and pane. **Activity** retains the actual transport for each call after disconnect. A process visible in the picker has no access until you confirm.

## Pair through MCP

First [connect an MCP client](agent-mcp.md). Pairing is optional. It lets you review proposed SQL, share selected text and monitor the paired MCP process. It grants no database permissions. Each MCP process can pair with one TUI. A TUI can host up to eight local sessions.

1. Open a workspace, for example `radverk --profile billing`. In the TUI press **Ctrl+P**, search for **Agents** and press **Enter**.
2. On **1 Sessions**, press **p** to create a single-use invitation. The code expires after two minutes. Press **p** again or close the panel with **Esc** to cancel an unused invitation.
3. Have the intended local MCP client call `pair_tui` with the displayed `code` and an `origin` label of up to 40 printable ASCII characters. Keep the code out of logs, shared transcripts and configuration. The client must run under the same OS user on the same machine.
4. Check the session number and label. The client chooses its own label. Use a fresh code for each additional client. Closing the panel keeps paired sessions connected.

The local channel uses a private Unix socket. If pairing fails, check that the invitation is current, the workspace is still open and the two processes can access the same temporary directory. Pair only when the MCP server is idle.

## Share selected context

Select SQL in the active editor or focus an object for that tab's database. Reopen **Agents**, highlight the intended session with the arrow keys and press **s**. Nothing is selected initially.

| Key | Content |
| --- | --- |
| **1** | Only the SQL selection. Radverk never substitutes the whole editor for an empty selection. |
| **2** | The focused schema object and its fields |
| **3** | A summary of plan operators and numeric metrics from a finished estimate or profile |
| **4** | The current result cell or a rectangle of up to 100 visible cells from a finished grid, in display order. Values are unmasked. SQL NULL is JSON `null`. Other values are strings. |
| **5** | The active tab’s profile name, environment, database and transaction flag. Server address, login and credentials are omitted. |
| **6** | Database names already loaded in Databases for the active tab’s profile |
| **7** | Local syntax diagnostics, preview or update errors and the last finished run’s messages in this tab. The generated connection header and the appended SQL script are excluded. Message text is unmasked. |
| **8** | Up to five recent history entries for this tab’s profile and database, newest first. Includes local start time, duration when available, outcome and masked SQL. |
| **9** | Names of loaded profiles, excluding retired entries. No host, port, login or credentials. |
| **r** | Toggle masking for literals, quoted names and comments in both the SQL selection and history. Changing either SQL choice resets masking. |

History uses the database at submission time. It can include other tabs on that target and previously loaded entries when using `--local-history`. Large statements may be marked as omitted. Messages can contain values, SQL fragments or file names. An edited query may differ from the last run.

Inspect the exact preview with **PgUp** and **PgDn**. SQL and plans can contain sensitive information. Masking can miss secrets, especially in identifiers. Check the preview even with masking enabled. **Esc** cancels. **Ctrl+S** makes the displayed text available for five minutes through Rex `context` or MCP `get_shared_context` on that session. The limit is 64 KiB. Only option **4** includes result cells. Check their contents separately from the editor text. The grid may still show an earlier run. The agent can read the same share again until it expires or you replace it.

For approved targets, use `list_databases` in Rex or [`list_profiles`](agent-mcp.md) in MCP. A snapshot never grants database access.

In **Sessions**, use **r** to revoke both live and snapshot reads or **d** to disconnect. Neither action can recall content already delivered. Disconnection expires pending proposals and requests cancellation of active MCP calls. That MCP process must pair again before it can continue. Separate CLI calls and other MCP processes remain subject to their own grants.

### Walk through a masked share

The example has one query in a maximized editor and one paired client. Start in edit mode. **Ctrl+A** selects the entire query in this tab. Before sharing, check the intended recipient and the masked customer ID.

**Agent required** · **Try it yourself** — Use a paired test client. Share a masked selection, revoke it and check that a fresh read returns not_shared.

<div class="walkthrough">
<ol>
  <li><a href="assets/agent-share-1.webp"><kbd>Ctrl+A</kbd> Select the only query in this example tab</a></li>
  <li><a href="assets/agent-share-2.webp"><kbd>Ctrl+E</kbd> Check #1 MCP · SQL helper in Sessions</a></li>
  <li><a href="assets/agent-share-3.webp"><kbd>s</kbd> Open Share context before adding any text</a></li>
  <li><a href="assets/agent-share-4.webp"><kbd>1</kbd> Include the selection and check that a question mark replaces 42</a></li>
  <li><a href="assets/agent-share-5.webp"><kbd>Ctrl+S</kbd> Share the preview with session #1 for five minutes</a></li>
  <li><a href="assets/agent-share-6.webp"><kbd>r</kbd> Revoke future reads in Sessions</a></li>
</ol>
</div>

## Live SQL selection

Live sharing starts off. Only one session at a time can read live selections. Moving focus to another pane preserves the selection. The agent requests it when needed.

**Rex.** In **Agent access**, press **N**, then **L** and **Enter**. This gives the selected session access to `selection` on the approved target. It grants no whole-editor read, edit, draft or database access. Masking starts on. To share exact text including literals, comments and original line endings, review **R** before confirming. With masking off, check every selection for secrets. Press **r** in **Sessions** to revoke access.

**MCP.** In **Sessions**, check the number and label, then press **l** and **y**. The footer shows **LIVE selection** and the recipient. Click it to open Agents. The client calls the tool with empty arguments.

```json
{"name":"get_live_selection","arguments":{}}
```

The MCP response contains the exact selection in `data.text`, including lines outside the viewport. Switching tabs changes which editor is read. With either method, clearing the selection returns `""` without an edit ID. For `selection_too_large` or `context_too_large`, select less text. The selection limit is 64 KiB in UTF-8. Rex workspace reads also limit the encoded response to 64 KiB.

**MCP live SQL is unmasked**, including comments, literals and any secrets you select. Snapshot masking and the five-minute snapshot expiry apply only to snapshots. Live access lasts until you revoke it with **r**, disconnect with **d**, or close the session. Revoke before selecting sensitive text in any tab.

## Edit the current selection once

Select just the SQL to replace, or press **Ctrl+A** in edit mode for the entire query. Open **Agents → Sessions**, highlight the intended recipient and press **e**. Check the recipient, then press **y** to allow one edit. **Esc** cancels. The footer shows **EDIT once** or **LIVE + EDIT**. This gives the recipient unmasked access to this selection for up to five minutes even if live sharing is off.

Clicking **EDIT once** cancels the pending edit and opens the indicated session for review, even when another agent can send drafts. Use **Ctrl+E → 1 Sessions**, select the displayed session number and press **Enter** to review Rex access with the keyboard. Local input cancels the one-time edit. Reviewing permissions does not restore it.

For Rex, use `selection` followed by `replace`. For MCP, ask the client to read the selection again with `get_live_selection`. The response now includes `data.edit_id`. The client passes this ID and replacement SQL to `replace_selection`. The edit appears in the same tab immediately. Radverk never saves or runs the replacement. Check the entire query before running it. **Ctrl+Z** undoes the replacement in one step.

- Local keyboard, paste, mouse input or a resize cancels the outstanding permission. Switching focus to the other Rex pane is fine.
- Only the latest selection read after approval supplies a valid ID. Reading again invalidates the previous ID and leaves the five-minute deadline unchanged. Keep IDs and SQL out of logs.
- Changing the tab, target, document, revision or range invalidates the edit. Revoking or disconnecting also cancels it. A stale or reused ID returns `edit_unavailable`. Any separate live read permission remains active after the edit.
- The selection and replacement are each limited to 64 KiB. Replacement text must contain visible SQL. A pending edit cannot create another tab, save a file or run SQL.
- An MCP replacement has a five-second deadline. A cancellation or timeout while waiting for the reply disconnects that pairing. Pair again before requesting a fresh edit.
- If the reply is lost, stop. The edit may already have arrived. Inspect the editor and use **Ctrl+Z** if necessary. Never replay the request. If a correction is still needed, select the intended text, approve a new edit and ask for a fresh read.

### Check the recipient before an edit

In this simulated workspace, session **#1** can send drafts. Only **#2** should edit the selection. Both agents have the same name, so check the session number and pane before approving. The last step cancels the edit so you can inspect the recipient.

**Agent required** · **Try it yourself** — Use two local Rex test sessions. Click EDIT once and check that the review opens for the intended recipient.

<div class="walkthrough">
<ol>
  <li><a href="assets/once-1.webp"><kbd>Ctrl+E</kbd> In Sessions, select #2 and check that Drafts belongs to #1</a></li>
  <li><a href="assets/once-2.webp"><kbd>e</kbd> Read the one-time permission and check the recipient and pane</a></li>
  <li><a href="assets/once-3.webp"><kbd>y</kbd> Check that EDIT once points to #2 in the footer</a></li>
  <li><a href="assets/once-4.webp"><kbd>Click EDIT once</kbd> Cancel the pending edit and inspect Agent access for #2</a></li>
</ol>
</div>

### Try a correction in the offline demo

1. In edit mode, enter `SELECT FROM dbo.Users;`. Press **F5** to add it to simulated history. With the SQL helper installed, wait for the local syntax warning at line 1, column 8.
2. Open **Agents → Sessions**, choose your client, press **s**, then **7** and **8**. Check the preview and share with **Ctrl+S**. Ask the client to read the snapshot and explain the error.
3. Return to the editor and select the statement. In **Sessions** press **e**, then **y**. Ask “Read my selection and replace it in place with a query for Id and City. Leave it unexecuted.”
4. Check the new SQL. Press **Ctrl+Z** to restore the previous text. The history still shows only what you submitted.

## Edit SQL for a Rex session

In **Agent access**, press **N** to clear the preset and **E** to enable editing and SQL access. Check that masking is on. **Allow all** also enables other available permissions. Press **Enter** once. The footer shows **EDIT SQL**. The agent can change unsaved SQL in an active, unlocked tab on this approved profile and database. To prevent replacements in just one tab, choose **Lock agent edits for this tab** in `F2` or `Ctrl+P`. Reads remain available under the existing permissions. Unlocking requires a fresh read before replacement. Click the indicator and clear **E** to stop editing while keeping reads. Press **Enter** to apply.

Try this in a blank demo tab. Ask “Write a query for City from Places directly in this editor.” Then ask “Add Region and sort by City.” Both changes appear in the same editor without an intermediate draft or confirmation. In edit mode, **Ctrl+Z** undoes one change at a time. Review the SQL before saving or running it.

For each change the agent reads `current_sql` for the whole editor, including an empty tab, or `selection` for a nonempty selection. The agent sends the returned `edit_id` and replacement `sql` to `replace` on stdin. The ID is valid once for that session, tab, revision and range. A new editor read, local input, changing tabs, revocation or five minutes of elapsed time invalidates it. When a call times out, inspect the editor before doing anything else.

**Masking stays on with Allow all.** A read can replace literals, quoted names and comments with `?`. If that happened, Radverk rejects a replacement containing a question mark with `masked_input` and invalidates the ID. This includes a question mark intended as literal text. Radverk cannot reconstruct the hidden values. Select just the column to change and request a fresh `selection` read. Review **R** before sharing unmasked SQL.

## Receive a query draft

A paired client can call `send_query_draft` with up to 64 KiB of SQL, even with live sharing off.

```json
{"name":"send_query_draft","arguments":{"sql":"SELECT Id, City FROM dbo.Users ORDER BY City, Id;"}}
```

`pending: true` means the draft is waiting. Each session has room for one draft. Open **Ctrl+E → 1 Sessions**, select the sender and press **o** to open a new unsaved tab or **x** to discard the draft. Opening a draft never runs it, saves it, adds it to query history or inherits an open transaction.

- **Rex** binds the draft to the active tab's approved profile and database when it arrives. Check the target beside **Open draft**. If you switch targets, the draft stays pending even if the agent has access to both. Return to a tab on the original target and press **o**. Removing draft access on that target, replacing the profile, revoking the session or disconnecting drops the pending draft.
- **MCP** drafts have no assigned target. Choose the intended tab before pressing **o**.

If the active tab switched databases through SQL, choose a tab on the original profile database first. Check the target and SQL before running anything. For a tracked decision on a specific target use [proposals](agent-review.md).

## Monitor activity

Press **2** to view the 128 most recent tool calls with the session number, target when authorized, local start time, duration and outcome. Press **End** to select the latest call. Press **c** to request cancellation, or select a row and click **Request cancellation**. Wait for the final outcome. A cancellation request can race with completion. A lost session can leave the outcome unknown. The activity list omits SQL, credentials and result values.

Select a session and press **a** to show just that recipient's calls. Press **Enter** on a call to inspect it. Successful in-process Rex queries and estimates can show the submitted SQL and returned row count. Applied edits show the changed text before and after the edit. Details can contain unmasked values. Radverk retains up to 64 KiB per fragment in session memory only. External MCP telemetry supplies no SQL.

Press **y** to copy SQL or the replacement text, or **o** to put it in a new unsaved tab on the active target. Verify the destination yourself. Press **u** to undo an applied edit in its original tab while that document and revision are still current and idle. After any intervening edit, use the displayed difference to review your own work. Undo never runs SQL or saves a file.

Use **3** to [review proposals](agent-review.md) from paired clients. If an invitation fails or a share is unavailable, see [Agent troubleshooting](agent-troubleshooting.md).

## Pause one session

Press **Ctrl+E**, then **1**. Select the recipient and press **Shift+P** or click **P Pause**. Lowercase **p** still creates an MCP invitation. A paused session retains its permissions. Radverk blocks new workspace requests, cancels pending Rex calls and clears snapshots and outstanding edit approvals. Other sessions continue. Copies already delivered cannot be recalled.

Use **Shift+P** again to resume. Rex must still identify the same process in the original pane. If it changed, disconnect and review the new recipient separately. For MCP, the pause covers the paired workspace connection. Independent MCP database permissions remain separate.

Use **r** to revoke access while keeping the connection, or **d** to disconnect. Press **3** for the [Inbox](agent-review.md#inbox).

### Identify a session

In **Sessions**, select a row and press `i` or click **Session details**. Compare the session number, start time, process ID and Rex block before granting access to similarly named agents. Press `i` again to restore the sharing status. MCP labels are supplied by the client and have no verified Rex identity. Viewing details grants no access.

### Inspect returned metadata

Open **Activity**, select a completed local Rex metadata request and press Enter. Review the object and column names or both ends of a relationship. **Partial metadata** means the response or the local display was limited. Names stay in session memory and cannot be opened as executable SQL. External MCP telemetry does not include these details.

<a class="moved" id="try-the-two-pane-prototype-in-rex" href="rex.md#try-the-two-pane-prototype-in-rex">Continue to Try the two-pane prototype in Rex</a>

<a class="moved" id="check-compatibility" href="rex.md#check-compatibility">Continue to Check compatibility</a>

<a class="moved" id="set-up-the-plugin" href="rex.md#set-up-the-plugin">Continue to Set up the plugin</a>

<a class="moved" id="update-or-remove-the-plugin" href="rex.md#update-or-remove-the-plugin">Continue to Update or remove the plugin</a>

<a class="moved" id="connect-an-agent" href="rex.md#connect-an-agent">Continue to Connect an agent</a>

<a class="moved" id="start-a-dedicated-codex-pane" href="rex.md#start-a-dedicated-codex-pane">Continue to Start a dedicated Codex pane</a>

<a class="moved" id="approve-database-access-in-rex" href="rex.md#approve-database-access-in-rex">Continue to Approve database access in Rex</a>

<a class="moved" id="stop-a-rex-request" href="rex.md#stop-a-rex-request">Continue to Stop a Rex request</a>

<a class="moved" id="call-the-block" href="rex-reference.md#call-the-block">Continue to Call the block</a>

<a class="moved" id="read-the-grid-or-submit-a-query" href="rex-reference.md#read-the-grid-or-submit-a-query">Continue to Read the grid or submit a query</a>

<a class="moved" id="privacy-and-limits" href="rex-reference.md#privacy-and-limits">Continue to Privacy and limits</a>

<a class="moved" id="use-a-signed-build-with-keychain" href="rex-reference.md#use-a-signed-build-with-keychain">Continue to Use a signed build with Keychain</a>
