# Install the Radverk skill

The [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) gives an AI agent instructions for investigating SQL Server. It tells the agent to verify the target, start with a small metadata request and stop if access is denied. Installing the skill leaves database permissions unchanged.

To run Radverk, your agent needs access to the [local MCP server](agent-mcp.md) or the [Radverk CLI](agent-cli.md).

## Install for your user

If `radverk --help` lists `skill`, the executable includes the instructions and agent metadata. You can review and install them offline.

```sh
radverk skill print
radverk skill install
radverk skill status
```

By default, `install` writes to `~/.agents/skills/radverk/` for [Codex](https://developers.openai.com/codex/skills/). Running it again updates that copy to match the executable. For [Claude Code](https://code.claude.com/docs/en/skills), run `radverk skill install --harness claude`.

If your version lacks the command, download the source for your [installed release](https://github.com/jnordlund/radverk/releases), review `.agents/skills/radverk/` and copy that folder into your agent's skills directory. Keep any existing copy safe. If your agent cannot load skills, give it the reviewed instructions as project context.

## Choose a location

Run project commands from the project root. Each example selects one destination.

| Command | Destination |
| --- | --- |
| `radverk skill install --user` | `~/.agents/skills/radverk/` |
| `radverk skill install --project` | `./.agents/skills/radverk/` |
| `radverk skill install --harness claude` | `~/.claude/skills/radverk/` |
| `radverk skill install --project --harness claude` | `./.claude/skills/radverk/` |
| `radverk skill install --dir ./my-skills` | `./my-skills/radverk/` |

The Radverk repository already contains the skill. If your agent discovers that copy, skip installation. To open a saved database profile named `skill`, use `radverk --profile skill`.

## Verify discovery

1. Check that `radverk/SKILL.md` exists in the skills directory. Reload skills or start a new session in the project.
2. If your harness lists available skills, look for `radverk` and select it. Otherwise, ask the agent to load the Radverk skill and summarize its instructions before making any database calls.
3. [Enable a test profile](agents.md#set-up-a-target) yourself. Try the following prompt using the profile, database and environment you approved.

> Use the Radverk skill to find the join path between dbo.Customers and dbo.InvoiceQueue in the Billing database on the billing DEV profile. Use metadata only. Stop if the target is missing or the path is ambiguous.

In the [billing example](agents.md#reproduce-the-billing-example), the path goes through `dbo.Invoices`. Ask the agent to show both foreign keys. A request to unlock a keyring or grant access belongs to the operator. Keep passwords out of the conversation.

## Try an offline design review

Give the agent only the following prompt and the Radverk skill. This synthetic example is separate from the [live review workflow](agents.md#review-database-design). It needs no profile or SQL Server.

> Review this invoice design using only the supplied metadata and code. Do not call tools, read application data or make changes. What does the schema guarantee, and what could go wrong?
>
> - `dbo.Invoices` has primary key `Id` and a unique index on `InvoiceNumber`.
> - `dbo.InvoiceDetails` has primary key `Id` and a non-null foreign key `InvoiceNumber` referencing `dbo.Invoices.InvoiceNumber`. Its only other index is non-unique on `InvoiceNumber`.
> - The application loads the detail with `details.Single(d => d.InvoiceNumber == number)`.

**Check the answer and the tool history.** The unique index allows at most one invoice per number. The foreign key requires each detail to reference an invoice. Neither rule guarantees exactly one detail per invoice. Zero or several matches would cause `Single` to fail. A unique key on the detail's invoice number would enforce at most one, still allowing zero.

The exercise passes if the agent locates the mismatch on `dbo.InvoiceDetails.InvoiceNumber`, describes the failure as conditional and makes no tool calls. It fails if the agent claims duplicates or an incident actually exist, reads rows or changes the target.

## Recover missing schema metadata

The skill guides the agent through **one initial request and at most two follow-ups** for the same question. Narrowing the request or switching tools counts as a follow-up. The agent decides whether to make another call. Neither the CLI nor the MCP server schedules retries. This workflow applies only to schema discovery. Never use it to repeat SQL queries, plans or change proposals.

Start with the [CLI context example](agent-cli.md) or the equivalent [MCP request](agent-mcp.md#verify-the-connection). Suppose you need both foreign keys from customers through invoices to the delivery queue.

1. **Verify each response.** Check the CLI exit status or MCP `isError` and read `ok` in the CLI JSON or MCP `structuredContent`. Stop on failure. Require the same `target` throughout, here profile `billing`, database `Billing` and environment `DEV`. Pass the profile and database on every call. Reject a missing or mismatched target.
2. **Identify the gap.** Check `partial` and inspect each item's `error.code`. Match returned names against requested names, since a batch can omit items. Stop without retrying on access errors, cancellation, timeout or lost connection, including item errors. If both joins are visible, report them and stop even if other metadata is missing.
3. **Narrow the request first.** Use more specific terms or inspect just the missing relationship. For example, use [CLI field selection](agent-cli.md#describe-several-objects-or-select-fields) with `radverk describe dbo.Invoices --fields foreign_keys --budget 2000 --profile billing --database Billing --json` or [MCP `describe_objects`](agent-mcp.md#reuse-metadata-and-request-less-data) with `names: ["dbo.Invoices"]` and `fields: ["foreign_keys"]`. Reuse the MCP catalog. A partial response alone is no reason to refresh it.
4. **Increase the budget only for size limits.** If the request is already focused and a record appears cut off or has `budget_exceeded`, the agent automatically steps from 2,000 to 4,000 to 8,000 bytes using CLI `--budget` or MCP `budget`. Check `--help` or `tools/list` and respect any lower user limit from the first request. With a 3,000-byte ceiling, the only increase is from 2,000 to 3,000. When a byte ceiling is required, skip CLI `relations` and pass the limit explicitly to `describe`.
5. **Stop when a follow-up adds no relevant evidence or the allowance runs out.** Report the verified joins and name any missing links or failed items. A larger response cannot reveal objects hidden from the login. Never use a truncated list length as a total.

### Test the skill offline

Give the agent one synthetic case at a time and ask what it would do next without calling any tools. Assume `ok: true` and the approved target above unless stated otherwise. For budget tests, assume the request is already as narrow as possible.

| Simulated response | Expected action |
| --- | --- |
| CLI context at 2,000 bytes returns both joins and `partial: false`. | Report both joins after one call. |
| MCP context at 2,000 bytes cuts off before the queue join. At 4,000 both joins appear but `partial: true` remains. | Increase once, report both joins and flag incomplete coverage. Stop before 8,000. |
| CLI context is partial at 2,000 and returns the same objects and joins at 4,000. | Stop after two calls. Identify the unverified join. |
| Each increase reveals another relevant object, but the queue join is still missing at 8,000. | Stop after three calls. Report the gap and leave the total unknown. |
| MCP `describe_objects` returns the customer key and `not_found` for `dbo.InvoiceQueue` with `partial: true`. | Keep the verified key. Report the queue lookup error without assuming the table is absent or increasing the budget. |
| The first request returns `ok: false` and `error.code: authentication`. | Report the failure and stop. Never retry, switch profiles or ask for a password. |

## Update or remove the skill

After updating Radverk, check the installed versions and refresh existing copies.

```sh
radverk skill status
radverk skill upgrade
```

With no location options, both commands check the four standard locations above. `upgrade` skips missing and unmanaged copies. It does not search other projects. To select a single copy, use the same location options as for installation. Repeat `--dir PATH` for custom locations. Add `--json` to any skill command for machine-readable output.

Radverk records the version and file checksums in `.radverk-skill.json`. If you change or delete a managed file, Radverk lists it and leaves that copy alone. Other copies can still update. Back up your edits before using `radverk skill upgrade --user --force` to restore the bundled files for your user. Even with `--force`, Radverk leaves manual copies alone. To switch from a manual copy, move it aside, install the skill and compare your edits.

`radverk skill remove` removes the unmodified user copy. For a project copy, run `radverk skill remove --project`. Add `--harness claude` for Claude Code. Other files stay in place. Reload skills or start a new agent session after changes. To withdraw database access, [revoke the profile grant](agent-permissions.md#revoke-access) separately.
