# Install the Radverk skill

The [Radverk skill](https://github.com/jnordlund/radverk/tree/main/.agents/skills/radverk) gives an AI agent instructions for investigating SQL Server. It tells the agent to verify the target, start with a small metadata request and stop if access is denied. Installing the skill leaves database permissions unchanged.

To run Radverk, your agent needs access to the [local MCP server](agent-mcp.md) or the [Radverk CLI](agent-cli.md).

## Add it to one project

The Radverk repository includes the skill at `.agents/skills/radverk/SKILL.md`. Check where your agent harness looks for project skills. If it searches `.agents/skills/` and you are working in the Radverk repository, skip to [Verify discovery](#verify-discovery).

To use the skill in another project, get the Radverk source that matches your installed version and review the skill. Set `source_dir` to the skill in your Radverk checkout and `skills_dir` to the directory your harness searches. Run these commands from your project root. They leave an existing installation untouched.

```sh
source_dir=/path/to/radverk/.agents/skills/radverk
skills_dir=.agents/skills
destination="$skills_dir/radverk"
test -f "$source_dir/SKILL.md" &&
  mkdir -p "$skills_dir" &&
  mkdir "$destination" &&
  cp -R "$source_dir/." "$destination/"
```

For a personal installation across projects, set `skills_dir` to the user-level skills directory supported by your harness. If it cannot load skills, give the agent the reviewed instructions from [SKILL.md](https://github.com/jnordlund/radverk/blob/main/.agents/skills/radverk/SKILL.md) as project context.

## Verify discovery

1. Check that `radverk/SKILL.md` exists in the skills directory. Reload skills or start a new session in the project.
2. If your harness lists available skills, look for `radverk` and select it. Otherwise, ask the agent to load the Radverk skill and summarize its instructions before making any database calls.
3. [Enable a test profile](agents.md#set-up-a-target) yourself. Check that `radverk --version` reports 0.4.0 or later where the agent runs. Try the following prompt using the profile, database and environment you approved.

> Use the Radverk skill to find the join path between dbo.Customers and dbo.InvoiceQueue in the Billing database on the billing DEV profile. Use metadata only. Stop if the target is missing or the path is ambiguous.

In the [billing example](agents.md#reproduce-the-billing-example), the path goes through `dbo.Invoices`. Ask the agent to show both foreign keys. A request to unlock a keyring or grant access belongs to the operator. Keep passwords out of the conversation.

## Update or remove the skill

Compare the installed directory with the one in your new checkout. Preserve any local edits before replacing the files. To remove the skill, remove only the copy you installed. To withdraw database access, [revoke the profile grant](agent-permissions.md#revoke-access) separately.
