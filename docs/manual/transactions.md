# Transactions and execution safety

Before running SQL, [check the active target and selection](editor.md#run-your-first-query). Use a test database for practice. Cancelling a run can leave earlier statements committed.

## Manage a transaction

On a live connection, use `F12` to begin a transaction in the active tab. Run statements in that same tab. Use `F12` again to choose **Commit** to keep changes or **Rollback** to discard them. Review the target and transaction state before confirming. Cancelling a statement with `F6` does not roll back earlier work.

In **F12 TX**, check the target, tabs with open transactions and elapsed time since Radverk first observed the transaction. The long transaction warning starts at five minutes. Set `RADVERK_TX_WARN_SECONDS` before launch to change the delay or use `0` to disable it.

- Choose `b`, `c` or `r` and review the exact SQL before confirming with `y`. Commit checks for one committable level on the server. Rollback discards all levels.
- Use `←` and `→` to browse the last 50 submissions in this transaction. Each summary shows local time, duration, outcome and any reported affected counts. Use `o` for a new unsaved tab or `x` to copy SQL. Control commands, agent proposals, SQLCMD expansions and bound queries omit reusable SQL. Statements over 64 KiB have a preview only.
- **Outcome unknown** means the server may have received the command. The session is unavailable and Radverk will not retry. Check the actual state in another session before taking further action. The local transaction log is cleared on confirmed closure and never saved to disk.

[Review open transactions before closing tabs](files.md#review-a-close-or-exit) · [Check messages](editor.md#review-run-messages)
