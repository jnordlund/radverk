# Radverk

Radverk is a **SQL Server client for the terminal** on macOS and Linux.

Double-click a table to see its rows alongside the SQL that fetched them. Follow a foreign key from an order to its customer without writing a join.

[Try Radverk in your browser](https://radverk.dev/) · [User manual](https://radverk.dev/docs/) · [Keyboard shortcuts](https://radverk.dev/docs/shortcuts/)

## Get started

**macOS** · Apple Silicon

```sh
brew install jnordlund/radverk/radverk
radverk
```

**Linux** · x86-64 or ARM64, glibc 2.34+

```sh
curl -fsSL https://radverk.dev/install | sh
~/.local/bin/radverk
```

On first launch, press `d` to explore sample data or `c` to [connect to SQL Server](https://radverk.dev/docs/connections/).

To [import a BACPAC](docs/manual/database-tools.md#import-or-export-a-bacpac), press `d` then `i` in **Objects**. **Activity** shows step times and SQL Server waits when available. Press `F6` to cancel.

![Radverk opens a row in dbo.Users and displays its formatted JSON profile.](assets/radverk-demo.gif)

[Installation guide](docs/manual/getting-started.md) · [CLI and MCP for AI agents](https://radverk.dev/docs/agents/) · [Review database design with metadata](docs/manual/agents.md#review-database-design) · [Contributing](CONTRIBUTING.md)

To explore an unfamiliar database, run [`radverk overview --profile billing --database Billing --json`](docs/manual/agent-cli.md#review-a-database-without-a-search-term) or call [`overview` over MCP](docs/manual/agent-mcp.md#review-a-database). Both use metadata access to report visible counts, table rankings and keys or indexes worth reviewing.

Use [`radverk describe`](docs/manual/agent-cli.md#describe-several-objects-or-select-fields) to inspect up to 16 objects on one profile and select just the fields you need with `--fields`.

The [Radverk skill](docs/manual/agent-skill.md#recover-missing-schema-metadata) helps agents check missing schema relationships with up to two follow-up requests on the same target.

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
