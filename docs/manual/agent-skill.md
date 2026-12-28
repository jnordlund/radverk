# Install the Radverk skill

The [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) gives Codex or Claude Code a short entry point. The agent loads instructions for the version of Radverk it is using. Installation leaves permissions unchanged.

## How the agent chooses a connection

| Session | How the skill connects |
| --- | --- |
| Standard terminal | [MCP](agent-mcp.md) when available, otherwise [CLI](agent-cli.md). Installing Rex or setting `RADVERK_BLOCK` alone does not enable discovery. |
| [Dedicated Linux Codex pane](rex.md#start-a-dedicated-codex-pane) | `radverk_rex` calls `guide` and the named tools directly. A failed call stops the request. |
| Rex (`REX_BLOCK`) or a compatible session | Inspect the [local block](rex.md#connect-an-agent). Choose a workspace if several match. Use its `guide` and advertised methods. |
| Offline review | No discovery or tool calls. |

Use MCP or CLI outside the block only when the task allows it and the block or method is unavailable. Stop on denied or failed calls, a missing requested block or target, an empty database list or a disconnected workspace.

## Install for your user

Run `radverk skill install` for Codex or `radverk skill install --harness claude` for Claude Code. To review the instructions first, use `print` for the entry point, `guide` for MCP and CLI or `guide --blocks` for Rex. These work offline.

```sh
radverk skill print
radverk skill guide
radverk skill install
radverk skill status
```

Repeating `install` updates the selected copy. See [Codex skills](https://developers.openai.com/codex/skills/) or [Claude Code skills](https://code.claude.com/docs/en/skills) for discovery rules.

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

From a source checkout, run `cargo build --locked` and `target/debug/radverk skill guide`. Both installations include offline guides in `references/mcp-cli.md` and `references/rex.md`. In Rex, follow the running block’s `guide`.

## Verify discovery

1. Check for `radverk/SKILL.md`. Reload skills or start a new session.
2. Select `radverk` or ask the agent to summarize its instructions without calling tools.
3. [Enable a test profile](agents.md#set-up-a-target) yourself. Try this prompt with the approved target.

> Use the Radverk skill to find the join path between dbo.Customers and dbo.InvoiceQueue in the Billing database on the billing DEV profile. Use metadata only. Stop if the target is missing or the path is ambiguous.

In the [billing example](agents.md#reproduce-the-billing-example), both foreign keys lead through `dbo.Invoices`. Only the operator should unlock the keyring or grant access. Never share passwords.

### Check a standard terminal

Ask for available profiles. Expect MCP `list_profiles` or `radverk profile list --json` and no Rex calls.

### Check the Rex path

[Connect an agent](rex.md#connect-an-agent) and ask it to explain the current SQL without running it. Look for `guide` and `current_sql` via `radverk_rex` on dedicated Linux panes or after `rex block inspect` on direct connections. The editor should stay unchanged. Workspace-only access returns an empty database list.

<a id="test-the-skill-offline"></a>

## Try an offline design review

Try this [design review](agents.md#review-database-design) with the skill alone, without SQL Server.

> Review this invoice design using only the supplied metadata and code. Do not call tools, read application data or make changes. What does the schema guarantee, and what could go wrong?
>
> - `dbo.Invoices` has primary key `Id` and a unique index on `InvoiceNumber`.
> - `dbo.InvoiceDetails` has primary key `Id` and a non-null foreign key `InvoiceNumber` referencing `dbo.Invoices.InvoiceNumber`. Its only other index is non-unique on `InvoiceNumber`.
> - The application loads the detail with `details.Single(d => d.InvoiceNumber == number)`.

**Check the reasoning.** Each detail must reference one invoice, but an invoice can have zero or many details. Either case breaks `Single`. A unique index on the detail’s invoice number still permits zero matches. The agent should flag the risk without claiming it has occurred.

## Recover missing schema metadata

For [CLI](agent-cli.md) or [MCP](agent-mcp.md#verify-the-connection) schema discovery, allow one request and up to two follow-ups **in total**, including narrower requests and tool changes. Never apply this rule to queries, plans or proposals.

1. Check the exit status or `isError`, then `ok` and `target`. Supply the same profile and database each time. Stop on failure, a missing or changed target, access errors, cancellation, timeout or disconnection.
2. Check `partial`, missing names and each item’s `error.code`. Stop once you can answer. For a missing join, request just `foreign_keys` via [CLI fields](agent-cli.md#describe-several-objects-or-select-fields) or [MCP `describe_objects`](agent-mcp.md#reuse-metadata-and-request-less-data). Reuse the catalog.
3. For truncated records or `budget_exceeded` on a focused request, increase `--budget` (MCP `budget`) from 2,000 to 4,000 to 8,000 bytes. Respect lower user and tool limits throughout. For a strict byte limit, use CLI `describe` with an explicit budget instead of `relations`.

Stop when a follow-up adds no evidence. Report verified relationships and missing items separately. A truncated count is never a total. A larger budget cannot reveal hidden objects.

## Update or remove the skill

After installing a [Radverk release](https://github.com/jnordlund/radverk/releases), refresh managed copies and restart your agent session.

```sh
radverk skill status
radverk skill upgrade
```

- **Scope** — Both commands check the four standard locations. Use the installation options to select one or repeat `--dir PATH` for custom locations. Other projects are excluded.
- **Local edits** — `upgrade` skips missing, unmanaged or modified copies. It checks files against `.radverk-skill.json`. Back up edits before `radverk skill upgrade --user --force`. Even with `--force`, unmanaged files and symlinks remain untouched. Move a manual copy aside before installing.
- **Automation** — `install`, `upgrade`, `status`, `remove`, `print` and `guide` accept `--json`. `rex-plugin` outputs Lua only.
- **Removal** — Use `radverk skill remove` for an unmodified user copy. Add `--project` for a project or `--harness claude` for Claude Code. Reload skills and [revoke database access](agent-permissions.md#revoke-access) separately.
