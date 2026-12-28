# Install the Radverk skill

The [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) gives Codex or Claude Code a short entry point. The agent loads instructions for the version of Radverk it is using. Installation leaves permissions unchanged.

## How the agent chooses a connection

In a [dedicated Linux Codex pane](rex.md#start-a-dedicated-codex-pane), the skill uses `radverk_rex` first. It calls `guide` and then the named block tools. It skips shell discovery and pairing and stops on a failed call.

In a regular terminal or an MCP client, the agent uses [Radverk MCP](agent-mcp.md) when available and otherwise the [Radverk CLI](agent-cli.md). It skips Rex discovery entirely. Having Rex installed or a saved `RADVERK_BLOCK` label alone does not change this.

Inside Rex, `REX_BLOCK` identifies the current pane. Another host can explicitly provide a compatible session API. Only in these sessions does the agent prefer blocks.

1. Find the [Radverk block](rex.md#connect-an-agent) in the current session and inspect its methods. Ask which workspace to use if several match. When the block offers `guide`, the connected agent gets instructions directly from the running Radverk process.
2. Use supported methods for editor access, results, schema, read-only queries and estimated plans. For example, “Explain the current query” uses `current_sql` without listing profiles. “How do these tables relate?” starts with `list_databases` and uses `find_join_path` on an approved target.
3. If no block exists or a method is missing, use MCP or CLI only when the task allows it. A missing requested block, denied call, missing target, empty database list or disconnected workspace stops the request.

For an offline review of supplied material, the agent skips discovery entirely.

## Install for your user

Check `radverk skill --help` for the available commands. In builds with `guide`, `print` shows the short entry point and `guide` shows the MCP and CLI instructions. In a compatible session, `radverk skill guide --blocks` shows the separate block instructions. Both guides work offline without reading profiles. Older builds may include all instructions in `print`.

```sh
radverk skill print
radverk skill guide
radverk skill install
radverk skill status
```

By default, `install` writes to `~/.agents/skills/radverk/` for [Codex](https://developers.openai.com/codex/skills/). Running it again updates that copy to match the executable. For [Claude Code](https://code.claude.com/docs/en/skills), run `radverk skill install --harness claude`.

If your version lacks the `skill` command, download the source for your [installed release](https://github.com/jnordlund/radverk/releases), review `.agents/skills/radverk/` and copy that folder into your agent's skills directory. Keep any existing copy safe. If your agent cannot load skills, give it the reviewed instructions as project context.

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

For a source build, run `target/debug/radverk skill guide` from the repository root after `cargo build --locked`. Both Codex and Claude installations include `SKILL.md`, `agents/openai.yaml`, `references/mcp-cli.md` and `references/rex.md`. The references work without `radverk` on PATH. The running block's `guide` takes precedence. Use the bundled Rex reference only when an older block lacks that method. Stop if an advertised call fails.

## Verify discovery

1. Check that `radverk/SKILL.md` exists in the skills directory. Reload skills or start a new session in the project.
2. If your harness lists available skills, look for `radverk` and select it. Otherwise, ask the agent to load the Radverk skill and summarize its instructions before making any database calls.
3. [Enable a test profile](agents.md#set-up-a-target) yourself. Try the following prompt using the profile, database and environment you approved.

> Use the Radverk skill to find the join path between dbo.Customers and dbo.InvoiceQueue in the Billing database on the billing DEV profile. Use metadata only. Stop if the target is missing or the path is ambiguous.

In the [billing example](agents.md#reproduce-the-billing-example), the path goes through `dbo.Invoices`. Ask the agent to show both foreign keys. A request to unlock a keyring or grant access belongs to the operator. Keep passwords out of the conversation.

### Check a standard terminal

Ask the agent to list the profiles it can use. Look for MCP `list_profiles` or `radverk profile list --json`. The agent should make no Rex calls, even if the executable is on PATH.

### Check the Rex path

[Connect a Rex agent](rex.md#connect-an-agent) and ask it to explain the current SQL without running it. In a dedicated Linux Codex pane, check for `radverk_rex` calls to `guide` and `current_sql`. For direct connections check for `rex block inspect`, `guide` when available and `current_sql`. The agent should leave the editor unchanged and skip MCP and CLI profile discovery. If you grant only workspace access, ask it to list databases. It should report an empty list and stop.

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

For CLI and MCP schema discovery, the skill guides the agent through **one initial request and at most two follow-ups** for the same question. Narrowing the request or switching tools counts as a follow-up. The agent decides whether to make another call. Neither the CLI nor the MCP server schedules retries. This workflow applies only to schema discovery. Never use it to repeat SQL queries, plans or change proposals.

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

The next guide request picks up changes in the running Radverk version. Upgrading from a full-length skill or changing the entry point or agent metadata requires refreshing managed copies. After updating Radverk, run the following commands.

```sh
radverk skill status
radverk skill upgrade
```

With no location options, both commands check the four standard locations above. `upgrade` skips missing and unmanaged copies. It does not search other projects. To select a single copy, use the same location options as for installation. Repeat `--dir PATH` for custom locations. Use `--json` with `install`, `upgrade`, `status`, `remove`, `print` or `guide` for machine-readable output. The `rex-plugin` command writes Lua and does not accept `--json`.

When upgrading an older two-file copy, Radverk adds both guides. If either destination already contains an unmanaged file, move it aside and compare it with the bundled version. Even `--force` leaves those files and symbolic links alone.

Radverk records the version and file checksums in `.radverk-skill.json`. If you change or delete a managed file, Radverk lists it and leaves that copy alone. Other copies can still update. Back up your edits before using `radverk skill upgrade --user --force` to restore the bundled files for your user. Even with `--force`, Radverk leaves manual copies alone. To switch from a manual copy, move it aside, install the skill and compare your edits.

`radverk skill remove` removes the unmodified user copy. For a project copy, run `radverk skill remove --project`. Add `--harness claude` for Claude Code. Other files stay in place. Reload skills or start a new agent session after changes. To withdraw database access, [revoke the profile grant](agent-permissions.md#revoke-access) separately.
