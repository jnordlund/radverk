# Radverk

Radverk is a **SQL Server client for the terminal** on macOS and Linux.

Open a table to see its rows alongside the SQL that fetched them. Follow foreign keys from an order to its customer without writing a join. An AI agent can trace those relationships through MCP or the CLI using only the schema.

## Get started

**macOS** · Apple Silicon

```sh
brew install jnordlund/radverk/radverk
radverk
```

**Linux** · x86-64 or ARM64, glibc 2.34+

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
~/.local/bin/radverk
```

On first launch, use `↑` and `↓` to highlight an option and `Enter` to open it. You can also press `c` to [connect to SQL Server](https://jnordlund.github.io/radverk/docs/connections/), `i` to import a connection string or `d` to try the demo with sample data.

With saved profiles, `radverk` waits for you to choose one. Use `↑` and `↓` or click a row, check the target, then press `Enter` or click **Open**. Press `a` to add a profile, `i` to import one or `d` to try the demo. In the demo, press `c` in navigation mode to return to the picker.

- In profile, Docker and CSV forms, `Space` advances choices marked ◀ ▶, such as **Environment**, **Image** and **Delimiter**. Use `←` or `→` to go in either direction.
- `Tab`, `←` and `→` switch sections in the SQL library, SQL project and help. They also change the server filter operator or sort direction.
- `Tab`, `↑` and `↓` switch fields in restore, BACPAC import and DACPAC forms. In the CSV preview, all four arrows select columns.

![Radverk previews dbo.Users, opens the fourth row and shows its formatted JSON profile.](assets/radverk-demo.gif)

[User manual](https://jnordlund.github.io/radverk/docs/) · [Keyboard shortcuts](https://jnordlund.github.io/radverk/docs/shortcuts/) · [Set up an AI agent](https://jnordlund.github.io/radverk/docs/agents/) · [Troubleshooting](https://jnordlund.github.io/radverk/docs/troubleshooting/)

## Manual installation and development

[Install offline](docs/manual/getting-started.md#install-offline) · [Build the optional SQL and BACPAC tools](docs/manual/getting-started.md#build-the-optional-tools) · [Linux settings](docs/manual/connections.md#choose-a-settings-directory) · [Certificate pins for database tools](docs/manual/database-tools.md#certificate-pins) · [Contributing](CONTRIBUTING.md)

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
