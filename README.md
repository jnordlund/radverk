# Radverk

Radverk is a **SQL Server client for the terminal** on macOS and Linux.

Write SQL and explore your database alongside an AI agent. Agent access is off by default. For each connection, you can limit the agent to metadata or allow read-only queries. When the agent proposes a change, you review the SQL and decide whether to run it.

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

![Radverk opens a row in dbo.Users and displays its formatted JSON profile.](assets/radverk-demo.gif)

[Installation guide](https://radverk.dev/docs/getting-started/) · [CLI and MCP for AI agents](https://radverk.dev/docs/agents/) · [Radverk skill](https://radverk.dev/docs/agent-skill/) · [Review database design with metadata](https://radverk.dev/docs/agents/#review-database-design) · [Contributing](CONTRIBUTING.md)

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
