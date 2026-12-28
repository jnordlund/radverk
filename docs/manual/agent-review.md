# Review a proposed change

[Pair a local MCP client](agent-tui.md) and open a tab on the proposed database. This exercise uses a disposable **DEV** profile named `billing` with the **Billing** database. Start by asking for an explanation of the change and its risks.

> On the billing profile, propose an index for looking up invoices by customer. Send the SQL to Radverk for review and wait for my decision.

## Inspect a proposal

Use `propose_change` with an enabled profile and a unique ID, for example with these arguments in a disposable billing database.

```json
{
  "profile": "billing",
  "database": "Billing",
  "id": "invoice-lookup-01",
  "explanation": "Index customer IDs for invoice lookup.",
  "sql": "CREATE INDEX IX_Invoices_Customer ON dbo.Invoices(CustomerId)"
}
```

Submission requires at least metadata access. The TUI checks the profile fingerprint and the grant. It holds up to 128 proposals in one workspace session. SQL is limited to 64 KiB and the explanation to 1,024 UTF-8 bytes. Both must use LF or CRLF line endings. Radverk rejects a lone carriage return, which SQL Server treats as the end of a `--` comment, as well as control, direction and other invisible characters. Pending proposals expire after 15 minutes.

Press **Ctrl+E** to open **Local agents**, then **3** for **Inbox**. The pending count includes both proposals and drafts. Select a proposal with **Enter**. Check the origin, explanation, profile, environment, server, database and SQL. Treat all agent text as untrusted. Opening a proposal sends no SQL. For a plan or execution, use an active tab on the exact proposed target.

### Reject a proposal without running it

This walkthrough uses the proposal above. Press **x** in the review to reject it. The agent receives the status `rejected`.

**Agent required · SQL Server** · **Try it yourself** — Reject the proposal on DEV and check that the client receives `rejected`.

<div class="walkthrough">
<ol>
  <li><a href="assets/agent-review-1.webp"><kbd>Ctrl+E</kbd> Check the session and the Inbox count</a></li>
  <li><a href="assets/agent-review-2.webp"><kbd>3</kbd> Find invoice-lookup-01 in Inbox and check DEV · billing / Billing</a></li>
  <li><a href="assets/agent-review-3.webp"><kbd>Enter</kbd> Inspect the origin, explanation and proposed index</a></li>
  <li><a href="assets/agent-review-4.webp"><kbd>x</kbd> Reject the proposal and verify that no SQL was sent</a></li>
</ol>
</div>

[Review two proposals in the browser simulator](https://radverk.dev/keyboard/?demo=agents).

## Decide what to run

| Key | Action |
| --- | --- |
| **x** | Reject the proposal |
| **e** | Edit a private draft. **Ctrl+S** keeps the draft for a new review. **Esc** discards the edits. |
| **F9** | Review an estimated plan request. Scroll to the end and confirm with **y** to request SHOWPLAN where permitted. The proposal stays pending. |
| **F5** | Review the entire draft for execution. Scroll to the end and press **y** to approve, or **Esc** to cancel the review. |

**Approval can commit changes.** Only the TUI can approve. It checks the reviewed SQL, revision, tab, destination and current grant before submitting to a fresh session with the operator's profile. On a PROD profile, expect **Confirm SQL · PROD · Agent proposal** for execution. Keep this exercise on DEV. SQLCMD expansion is disabled. Review embedded database references and the permissions of that SQL login. The result remains in Radverk. Use **F6** in the running tab to request cancellation of a human-approved execution. Disconnecting the agent does not undo that decision.

## Check the outcome

Call `proposal_status` with the same `id`. The client receives the ID and status only. Status can be `pending`, `rejected`, `expired`, `running`, `completed`, `failed` or `unknown`. Changes, results and error text stay local unless separately shared. A failed or interrupted script may have committed earlier statements. Verify the database before considering another attempt.

The TUI reserves an ID before dispatch by creating a private `agent-run-*` receipt beside the configuration, containing a digest of the submission. Keep these receipts to prevent duplicate execution across restarts. Repeating the identical proposal with the same origin returns its status. A conflicting submission is refused. After a restart a matching receipt yields `unknown`. Never resubmit under a fresh ID to resolve uncertainty.

## Inbox

Press **Ctrl+E** then **3**, or click **Inbox** in the footer. New items leave the editor focus unchanged. The pending count combines drafts and proposals.

- **Draft** — Check the sender and target. Press **Enter** or **o** to open an unsaved tab. Nothing runs. Press **x** on a draft to discard it.
- **Proposal** — Press **Enter** to inspect the SQL and target. Editing the proposed text keeps it in review. Estimation and execution require separate decisions. Pending proposals expire after 15 minutes.
