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

## Update or remove the skill

After updating Radverk, check the installed versions and refresh existing copies.

```sh
radverk skill status
radverk skill upgrade
```

With no location options, both commands check the four standard locations above. `upgrade` skips missing and unmanaged copies. It does not search other projects. To select a single copy, use the same location options as for installation. Repeat `--dir PATH` for custom locations. Add `--json` to any skill command for machine-readable output.

Radverk records the version and file checksums in `.radverk-skill.json`. If you change or delete a managed file, Radverk lists it and leaves that copy alone. Other copies can still update. Back up your edits before using `radverk skill upgrade --user --force` to restore the bundled files for your user. Even with `--force`, Radverk leaves manual copies alone. To switch from a manual copy, move it aside, install the skill and compare your edits.

`radverk skill remove` removes the unmodified user copy. For a project copy, run `radverk skill remove --project`. Add `--harness claude` for Claude Code. Other files stay in place. Reload skills or start a new agent session after changes. To withdraw database access, [revoke the profile grant](agent-permissions.md#revoke-access) separately.
