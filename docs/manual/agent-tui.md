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

**First share** — Select SQL in edit mode. In **Ctrl+E → 1 Sessions**, choose the recipient, press `s` then `1` and review the masked preview. `Ctrl+S` shares it. `Esc` cancels.

[Block methods and limits](rex-reference.md) · [Troubleshooting](agent-troubleshooting.md)

Check the [session identity](#identify-a-session) before sharing. Discovery alone grants no access. Activity records the actual transport even after disconnection.

## Pair through MCP

[Connect an MCP client](agent-mcp.md) first. Optional pairing enables sharing, proposals and monitoring without granting database access. Each MCP process can pair with one TUI. A workspace supports eight local sessions.

1. Open a workspace, such as `radverk --profile billing`. Choose **Ctrl+P → Agents → 1 Sessions**.
2. Press **p** for a single-use invitation valid for two minutes. **p** again or **Esc** cancels an unused code.
3. Have the idle client call `pair_tui` with the displayed `code` and an `origin` label (up to 40 printable ASCII characters). Both processes must share the same machine, OS user and temporary directory. Keep codes out of logs, chats and configuration.
4. Verify the session number and client-supplied label. Closing the panel preserves connections. Use a fresh code for each client.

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

**Review with PgUp and PgDn.** Identifiers, plans, messages and result cells can expose secrets even with masking. Only **4** includes cells. The grid may show a different query. History uses the database at submission and may include other tabs and `--local-history`. Large statements can be omitted.

**Ctrl+S** shares the preview (up to 64 KiB) via Rex `context` or MCP `get_shared_context`. The recipient can reread it for five minutes or until replaced or revoked. **Esc** cancels. Database permissions remain separate.

In **Sessions**, **r** revokes live and snapshot reads. **d** disconnects, expires pending proposals and requests cancellation of active MCP calls. Pair again to resume. Neither action recalls delivered content or changes separate CLI and MCP grants.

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

Live access starts off and permits one recipient at a time. Moving focus preserves the selection.

- **Rex** — In **Agent access**, press **N → L → Enter** for masked `selection` on this target only. Review **R** before allowing exact text, including comments and literals.
- **MCP** — In **Sessions**, verify the recipient and press **l → y**. Check **LIVE selection** in the footer. Use this request to read the selection.

```json
{"name":"get_live_selection","arguments":{}}
```

**MCP live SQL is unmasked across tabs**, including offscreen text in `data.text`. The snapshot timer does not apply. Revoke with **r**, disconnect with **d** or close the session before selecting sensitive text.

Clearing the selection returns `""` without an edit ID. For `selection_too_large` or `context_too_large`, select less. The limit is 64 KiB of UTF-8. Rex also limits the encoded response to 64 KiB.

## Edit the current selection once

1. Select the SQL, or use **Ctrl+A** in edit mode. In **Agents → Sessions**, choose the recipient and press **e**. Verify the recipient before **y**. **Esc** cancels.
2. **EDIT once** or **LIVE + EDIT** grants unmasked access to this selection for up to five minutes, even with live sharing off. Switch focus to the agent pane.
3. Rex uses `selection` then `replace`. MCP uses `get_live_selection` then `replace_selection` with `data.edit_id` and the new SQL. Only the latest read after approval is valid. Rereading never extends the deadline. Keep IDs and SQL out of logs.
4. Review the unsaved replacement in the same tab. Nothing runs automatically. **Ctrl+Z** undoes the change. Separate live permissions remain active.

Click **EDIT once** to cancel and review the displayed recipient, or choose **Ctrl+E → 1 Sessions → Enter** on that session. Local input (including paste and clicks), resizing, changing tabs, target, document, revision or range, revocation and disconnection invalidate approval. Stale IDs return `edit_unavailable`.

Selection and replacement each allow 64 KiB. Supply visible SQL. MCP replacement times out after five seconds. Cancellation or timeout while awaiting a reply disconnects the pairing.

**Lost reply?** Check the editor first. Never replay a request. Pair again if necessary, reselect, approve and request a fresh read.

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

Press **N → E** in **Agent access**. Check masking and confirm with **Enter**. **EDIT SQL** allows repeated unsaved changes in active, unlocked tabs on the approved profile and database.

- Try “Write a query for City from Places” in a blank demo tab, then “Add Region and sort by City.” Undo each with **Ctrl+Z**. Review before running or saving.
- Use **Lock agent edits for this tab** in `F2` or `Ctrl+P` to keep reads but block replacements. Unlocking requires a fresh read. Clear **E** and confirm to stop edits across the target.
- Each `replace` takes `sql` and a single-use `edit_id` on stdin from `current_sql` (including blank tabs) or `selection`. A new read, local input, tab or revision change, revocation or five minutes invalidates it. Check the editor after a timeout.
- **Allow all keeps masking on.** If the read masked text, any `?` in the replacement triggers `masked_input` and invalidates the ID. Select only visible SQL and read again. Review **R** before unmasking.

## Receive a query draft

A paired client can call `send_query_draft` with up to 64 KiB of SQL, even with live sharing off.

```json
{"name":"send_query_draft","arguments":{"sql":"SELECT Id, City FROM dbo.Users ORDER BY City, Id;"}}
```

Each session can have one draft (`pending: true`). In **Ctrl+E → 1 Sessions**, select the sender. **x** discards it. **o** opens an unsaved tab without running SQL, recording history or inheriting a transaction.

- **Rex** — Check **Open draft**. Return to the profile and database approved at arrival. Permissions elsewhere cannot move it. Removing draft access, replacing the profile, revoking or disconnecting drops it.
- **MCP** — Choose the target tab before opening. Drafts arrive unbound.

After a SQL database switch, choose a tab on the original profile database. Verify the SQL and target before execution. Use [proposals](agent-review.md) for tracked decisions.

## Monitor activity

| Key | Action |
| --- | --- |
| **2** / **End** | Show the last 128 calls / jump to the latest. The list omits SQL, credentials and result values. |
| **a** in Sessions | Filter to one recipient. |
| **c** | Request cancellation. Wait for the outcome. The call may already have completed. |
| **Enter** | Inspect Rex query SQL, estimates, row counts or edit differences. Details can contain unmasked values. Up to 64 KiB per fragment stays in session memory. External MCP reports no SQL. |
| **y** / **o** | Copy SQL or replacement text / open it unsaved on the active target. Verify the destination. |
| **u** | Undo in the original idle tab if the document and revision still match. Otherwise inspect the difference. Nothing executes or saves. |
| **3** | [Review proposals](agent-review.md). |

[Resolve pairing and sharing problems](agent-troubleshooting.md).

## Pause one session

In **Ctrl+E → 1 Sessions**, press **Shift+P** or click **P Pause** on the recipient. Lowercase **p** creates an invitation. Pausing retains permissions but blocks workspace requests, cancels pending Rex calls and clears snapshots and edit approvals. Independent MCP database access and other sessions continue.

Press **Shift+P** again to resume. If the Rex process or pane changed, disconnect and review the new recipient. Use **r** to revoke or **d** to disconnect. **3** opens the [Inbox](agent-review.md#inbox).

### Identify a session

Press `i` or click **Session details** to compare session number, start time, PID and Rex block. MCP names are client-supplied, even when labeled Rex. Press `i` again to restore sharing status.

### Inspect returned metadata

Press **Enter** on a completed local Rex metadata call to inspect names and relationships. **Partial metadata** indicates a response or display limit. Names stay in memory and cannot open as SQL. External MCP omits these details.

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
