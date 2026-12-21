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
curl -fsSL https://radverk.dev/install | sh
~/.local/bin/radverk
```

On first launch, use `↑` and `↓` to highlight an option and `Enter` to open it. You can also press `c` to [connect to SQL Server](https://radverk.dev/docs/connections/), `i` to import a connection string or `d` to try the demo with sample data.

Enter a database name or press `F3` after filling in your login details to choose an accessible database. Use `F4` for certificates, group and color. Press `Ctrl+T` to test the selected database and `y` to save and open it. After a failed test, press `F2` for details, correct the highlighted field and retry with `Ctrl+T`. For SQL password profiles, DEV can explicitly skip certificate verification on a remote server. TLS stays on, but the server’s identity is unchecked. See [connection settings and certificate options](docs/manual/connections.md#development-servers).

If a save fails, `Esc` returns to the draft. Use `Enter` to retry when offered. On Linux, `S` lets you review session-only password storage if Secret Service is unavailable.

With saved profiles, `radverk` waits for you to choose one. Use `↑` and `↓` or click a row, check the target, then press `Enter` or click **Open**. Radverk loads objects for that profile automatically and restores SQL tabs without running them. Press `a` to add a profile, `i` to import one or `d` to try the demo. In the demo, press `c` in navigation mode to return to the picker.

- Open a SQL file with `Ctrl+O`, save with `Ctrl+S` or choose a new path with `Ctrl+G`. Use `~/` for your home folder, for example `~/queries/report.sql`. [The editor](docs/manual/editor.md#open-and-save-sql-files) preserves LF and CRLF line endings in files, pasted SQL and snippets inserted from the library, even when they mix both styles.
- In **Objects**, press `s` for [Script as](https://radverk.dev/docs/objects/). Review the generated SQL before pressing `F5`. For an optional procedure argument, use `DEFAULT` or omit the argument to keep its default. An uninitialized variable passes NULL.
- If another Radverk session is saving the same file, keep your edits with `Ctrl+G`. If two exports compete for the same file, review the destination again before replacing it.
- In **Results**, `s` sorts loaded rows. Use `o` in a live preview or `ORDER BY` in a query for SQL Server ordering. A **hidden match** means a row matched the filter only in a hidden column.
- If SQL Server treats two CSV headers as the same name, edit a column in the preview and review the import again.
- When open SQL files share a name, **Queries** shows the folders that distinguish them. Press `3` in navigation mode to select a tab and `z` to expand the list.
- In profile, Docker and CSV forms, click ◀ or press `←` for the previous value. Click ▶ or press `→` or `Space` for the next. Clicking an arrow also focuses that field.
- `Tab`, `←` and `→` switch sections in the SQL library, SQL project and help. They also change the server filter operator or sort direction, as do the ◀ and ▶ buttons.
- `Tab`, `↑` and `↓` switch fields in restore, BACPAC import and DACPAC forms. In the CSV preview, all four arrows select columns.

![Radverk previews dbo.Users, opens the fourth row and shows its formatted JSON profile.](assets/radverk-demo.gif)

[Try Radverk in your browser](https://radverk.dev/) · [User manual](https://radverk.dev/docs/) · [Keyboard shortcuts](https://radverk.dev/docs/shortcuts/) · [Set up an AI agent](https://radverk.dev/docs/agents/) · [Troubleshooting](https://radverk.dev/docs/troubleshooting/)

## Command line

Run `radverk --help` to list commands. Use `radverk profile add --help` or `radverk query --help` for details. To create and test a [saved profile](docs/manual/connections.md#create-a-profile-from-the-command-line), replace these sample values and enter the password only when prompted.

```sh
radverk profile add lab DEV --host sql.example.test --port 1433 --database Sample --user reader
radverk profile test lab
radverk lab
```

To open a script on a specific database, run `radverk lab -d Sample --file report.sql`. If the file cannot be opened, the active query stays empty on `Sample`. Restored tabs keep their original targets.

Use the same named options with `radverk profile edit`. The positional connection fields still work for one transition release and print a warning.

## Manual installation and development

For CLI and MCP reads, use a [dedicated SQL login with restricted permissions](docs/manual/agent-permissions.md#enable-reads-deliberately). Grant `metadata` or `read` in a terminal and type the profile name to confirm. [Upgrade older saved passwords](docs/manual/agent-permissions.md#upgrade-a-saved-password) before agent use. The local PROD label helps prevent mistakes. [Isolate agents](docs/manual/agent-permissions.md#isolate-the-agent) that can run shell commands.

If you build from source, keep the optional SQL helper in sync with Radverk. An outdated helper can block `query` and `explain`.

[Install offline](docs/manual/getting-started.md#install-offline) · [Build the optional SQL and BACPAC tools](docs/manual/getting-started.md#build-the-optional-tools) · [Linux settings](docs/manual/connections.md#choose-a-settings-directory) · [Certificate pins for database tools](docs/manual/database-tools.md#certificate-pins) · [Contributing](CONTRIBUTING.md)

[Releases](https://github.com/jnordlund/radverk/releases) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE) · [Third-party licenses](licenses)
