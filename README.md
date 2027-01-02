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
sh -c 'script=$(curl -fsSL https://radverk.dev/install) && sh -c "$script"' &&
  ~/.local/bin/radverk
```

On first launch, press `d` to explore sample data or `c` to [connect to SQL Server](https://radverk.dev/docs/connections/).

![Radverk opens a row in dbo.Users and displays its formatted JSON profile.](assets/radverk-demo.gif)

[Installation guide](https://radverk.dev/docs/getting-started/) · [CLI and MCP for AI agents](https://radverk.dev/docs/agents/) · [Radverk skill](https://radverk.dev/docs/agent-skill/) · [Review database design with metadata](https://radverk.dev/docs/agents/#review-database-design) · [Contributing](CONTRIBUTING.md)

## Optional Rex Blocks on macOS and Linux

Pair a Radverk pane with a local Codex or Claude Code process through Rex Server 1.1.0-preview.4. Rex Blocks requires Radverk 0.8.0 or later on Apple Silicon and 0.8.1 or later on Linux. With 0.8.1 or later, run `radverk skill rex-plugin` to print the matching Lua plugin. [Enable the plugin and try the demo](docs/manual/agent-tui.md#set-up-the-plugin), then press **Ctrl+E** to manage sharing.

On Linux, choose **New Codex** to use the built-in `radverk_rex` MCP server while keeping the shell sandbox enabled. Choose what the agent may read or edit for each target. Editor changes stay unsaved and never run automatically. Review shared results carefully because grid cells are unmasked. The TUI, CLI and MCP work without Rex on macOS and Linux.

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [Report a security issue](SECURITY.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
