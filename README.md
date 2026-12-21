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

![Radverk opens a row in dbo.Users and displays its formatted JSON profile.](assets/radverk-demo.gif)

## Agent skill

If `radverk --help` lists `skill`, run `radverk skill install` to install or update the [bundled skill](docs/manual/agent-skill.md) for your user. Add `--harness claude` for Claude Code or `--project` for the current project. After updating Radverk, run `radverk skill upgrade` to refresh existing copies.

[Installation guide](docs/manual/getting-started.md) · [CLI and MCP for AI agents](https://radverk.dev/docs/agents/) · [Contributing](CONTRIBUTING.md)

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
