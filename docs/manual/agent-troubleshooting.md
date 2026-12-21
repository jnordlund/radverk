# Agent troubleshooting

Start in the same environment as the agent. These checks show the binary and the targets available to agent commands. They do not run a query against SQL Server.

```sh
command -v radverk
radverk profile list --json
```

## The client cannot find Radverk or its tools

- **Missing command.** Check [installation and PATH](troubleshooting.md#the-terminal-cannot-find-radverk). Verify that `radverk --help` lists `mcp` and `context`.
- **Missing MCP tools.** Verify the executable path and the single argument `mcp` in the [client configuration](agent-mcp.md). Restart the server in your client and try `list_profiles`. Running `radverk mcp` by hand waits for protocol messages on stdin.
- **Missing skill.** Check that your agent can [find and load the skill](agent-skill.md#verify-discovery) in the current project. The skill and MCP server are installed independently.

## The list is empty or a request is denied

| Symptom | What to check |
| --- | --- |
| `ok: true` and `data: []` from profile listing | New profiles are private. As the operator, check `radverk profile access billing` with the intended name. Confirm the same OS user, home and configuration directory in both environments. |
| `forbidden` | Check the exact database and [access level](agent-permissions.md). A renamed profile or changed target can invalidate a grant. Metadata alone does not permit `query` or `explain`. |
| `authentication` | If Radverk could not read the password without a prompt, the failure was local. Check that the agent's session can access the unlocked credential store, even if `profile test` worked. For older profiles, read [Upgrade a saved password](agent-permissions.md#upgrade-a-saved-password) before editing. If SQL Server rejected the login, verify the SQL credentials and [change an expired password interactively](connections.md#change-an-expired-sql-password). |
| `connection_failed` | Have the operator test the same profile with `radverk profile test billing`. Check the SQL Server name, port, database, login and TLS certificate. |
| `permission_denied` | Check the SQL login's permissions on the requested objects. An estimated plan also needs SHOWPLAN. A Radverk grant cannot add SQL Server permissions. |
| `comparison_failed` | Verify the [matching DacFx helper](troubleshooting.md#sql-formatting-or-bacpac-tools-are-missing), both logins and database-level VIEW DEFINITION on both databases. |

For a remote SQL Server, use a server name covered by its certificate and a certificate chain trusted by the client. A reachable TCP port alone does not verify the server. The [development exception](connections.md#development-servers) allows remote DEV servers and limits LOCAL to loopback. Changing certificate settings can invalidate an existing agent grant.

## A result is incomplete or out of date

- For `partial: true`, check the [response scope and limits](agent-cli.md#parse-the-response). Look at each item in a batch. A prefix count is not a total.
- For `ambiguous`, qualify the object with its schema. If multiple join paths exist, inspect the relationships instead of picking one arbitrarily.
- For `not_found`, verify the target and object visibility. Hidden objects can look absent. A visible object can still have an unavailable definition.
- For `stale_metadata`, verify the target and request [fresh metadata](agent-mcp.md#reuse-metadata-and-request-less-data) with `refresh: true`. After a timeout, cancellation or disconnect, verify the outcome before considering another operation.

## Pairing or sharing fails

For `pairing_failed`, check that the MCP process and Radverk run as the same user on the same host with access to the same temporary directory. Wait for in-flight calls to finish, then [create a new invitation](agent-tui.md). Invitations expire after two minutes and work once.

For `not_shared`, check the selected session. The agent sees a share only after you confirm the preview with **Ctrl+S**. Shares expire after five minutes. Revocation and disconnection also prevent future reads.

## A proposal has an uncertain outcome

Look up the original ID with `proposal_status`. If the result is `unknown`, inspect the target database and [review the outcome](agent-review.md#check-the-outcome) before taking further action. Reusing the SQL under a new ID can run a change twice. Keep the local execution receipts.
