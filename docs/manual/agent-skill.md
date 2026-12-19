# Install the Radverk skill

The [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) teaches Codex to check the target, start with a small metadata request and stop on denied access. It can use [MCP](agent-mcp.md#codex) or the [CLI](agent-cli.md). Installing the skill leaves database permissions unchanged.

## Add it to one project

If you are working inside the Radverk repository, the skill is already in `.agents/skills/radverk`. For another project, get the Radverk source that matches your binary and review the skill before copying it.

Run the following from the root of your project. Replace the first path with the location of your Radverk checkout. The command leaves an existing installation untouched.

```sh
source_dir=/path/to/radverk/.agents/skills/radverk
destination=.agents/skills/radverk
test -f "$source_dir/SKILL.md" &&
  mkdir -p .agents/skills &&
  mkdir "$destination" &&
  cp -R "$source_dir/." "$destination/"
```

Check that the directory contains `SKILL.md` and `agents/openai.yaml`. For a personal installation across projects, use `$HOME/.agents/skills/radverk` instead. See [where Codex loads skills](https://developers.openai.com/codex/skills/).

## Verify discovery

1. [Enable a test profile](agents.md#set-up-a-target) yourself. Check that `radverk --version` reports 0.4.0 or later in the environment where the agent runs.
2. Open Codex CLI in the project. Type `$` and select `radverk`. If it is missing, check the directory above and restart Codex.
3. Try a question with the exact profile, database and environment you approved.

> Use $radverk to find the join path between dbo.Customers and dbo.InvoiceQueue in the Billing database on the billing DEV profile. Use metadata only. Stop if the target is missing or the path is ambiguous.

In the [billing example](agents.md#reproduce-the-billing-example), the path goes through `dbo.Invoices`. Ask the agent to show both foreign keys. A request to unlock a keyring or grant access belongs to the operator. Keep passwords out of the conversation.

## Update or remove the skill

Compare the installed directory with the one in your new checkout. Preserve any local edits before replacing the files. To remove the skill, remove only the copy you installed. To withdraw database access, [revoke the profile grant](agent-permissions.md#revoke-access) separately.
