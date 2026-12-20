# Radverk

*The SQL Server terminal workspace for humans and AI agents.*

Explore databases, investigate issues and optimize queries together or independently. Native MCP support, a machine-readable CLI and granular permissions let agents work autonomously within the boundaries you define.

Inspired by Lazygit and SQL Server Management Studio (SSMS), Radverk puts tables, queries and results side by side in your terminal on macOS and Linux.

[**Read the manual**](https://jnordlund.github.io/radverk/docs/) · [Agentic use](https://jnordlund.github.io/radverk/docs/agents/) · [Keyboard shortcuts](https://jnordlund.github.io/radverk/docs/shortcuts/) · [Releases](https://github.com/jnordlund/radverk/releases)

![Radverk demo. Press 2 to focus Objects, v to preview dbo.Users, Down to select another row and Enter to inspect it.](assets/radverk-demo.gif)

## Install and try the demo

Use a terminal at least 80 columns wide and 24 rows tall.

### macOS

On an Apple Silicon Mac with [Homebrew](https://brew.sh/), run

```sh
brew install jnordlund/radverk/radverk
```

Homebrew includes the SQL formatting and BACPAC/DACPAC tools and downloads their .NET runtime.

### Linux

On x86-64 or ARM64 Linux with glibc 2.34 or newer, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
```

The installer detects `x86_64` or `aarch64` and installs the matching stable release in `~/.local/bin` without `sudo`. It includes SQL formatting and BACPAC/DACPAC tools. The tools require tar, ICU, OpenSSL and either unzip or Python 3.

If you installed a preview, run the same command to switch to stable. Your profiles are preserved.

### Connect or try the demo

Run `radverk` (or `~/.local/bin/radverk` on Linux). With no saved profiles, choose **Connect to SQL Server** (`Enter`), **Import a connection string** (`i`) or **Try the demo** (`d`).

To connect, fill in the fields marked `*`. For an ADO.NET string, paste it into the hidden field and press `Ctrl+S` to parse it. Check the target, press `Ctrl+T` to test, then `y` to **Save and open**.

With saved profiles, `radverk` shows **Open a saved profile**. Use `↑` and `↓` or click a row to check the environment, server and database. Press `Enter` or click **Open** to connect. Highlighting a row never starts sign-in. You can also add a profile (`a`), import one (`i`) or try the demo (`d`). To open `lab` directly, run `radverk lab`.

In the demo, click **Connect** or press `c` in navigation mode to choose a saved profile or set up a new one. Save or close edited tabs, finish running tasks and disconnect agents first. Radverk restores the selected profile’s workspace or starts a blank query. Demo tabs and history stay behind.

Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

## User manual

Start with the [interactive tour](https://jnordlund.github.io/radverk/docs/). Press `Esc` to leave text input, `1`–`5` to focus a panel, `?` for shortcuts or `Ctrl+P` to search commands.

- [Install, verify, update or uninstall](https://jnordlund.github.io/radverk/docs/getting-started/) and [troubleshoot](https://jnordlund.github.io/radverk/docs/troubleshooting/).
- [Use your Kerberos ticket](https://jnordlund.github.io/radverk/docs/connections/#sign-in-with-kerberos) on macOS or Linux. Press `1`, then `p`, choose **Kerberos** under **Authentication** and test with `Ctrl+T`. The CLI accepts `radverk profile add lab DEV sql.example.test Sample --kerberos`. Use a trusted server because the driver requests delegation.
- [Sign in to Azure SQL with Microsoft Entra ID](https://jnordlund.github.io/radverk/docs/connections/#sign-in-with-microsoft-entra-id). Press `1`, then `p`. Add or edit a profile and choose **Entra MFA** or **Azure CLI** under **Authentication**. For Entra MFA, save your public application’s **Client ID** once in the profile or use `--client-id GUID` with `--entra-mfa TENANT_ID`. Press `Ctrl+T` to test and follow the device sign-in prompt. Radverk handles device sign-in directly.
- [Diagnose one failure](https://jnordlund.github.io/radverk/docs/troubleshooting/#diagnose-one-operation). In **Profiles**, press `d` on a saved Entra or Kerberos profile, or run `radverk profile test lab --diagnostics` in a terminal. In a BACPAC, DACPAC or live schema comparison dialog, press `F2` before starting. Diagnostics are off by default.
- [Run SQL Server locally with Docker](https://jnordlund.github.io/radverk/docs/connections/#run-sql-server-locally-with-docker). Press `Ctrl+P`, search for Docker, then use `n` to create a server and `p` to review its LOCAL profile once ready.
- [Connect to SQL Server](https://jnordlund.github.io/radverk/docs/connections/), [change an expired SQL password](https://jnordlund.github.io/radverk/docs/connections/#change-an-expired-sql-password) and [browse objects](https://jnordlund.github.io/radverk/docs/objects/).
- [Run SQL](https://jnordlund.github.io/radverk/docs/editor/), [work with results](https://jnordlund.github.io/radverk/docs/results/) and [set up Quick Queries](https://jnordlund.github.io/radverk/docs/quick-queries/).
- [Investigate performance](https://jnordlund.github.io/radverk/docs/performance/) and [manage databases and SQL projects](https://jnordlund.github.io/radverk/docs/database-tools/).

**[Native backup and restore](docs/manual/database-tools.md#back-up-or-restore-a-database)** use a server-side `.bak` file. Open **DBs** and press `b` to back up or `o` to restore. After requesting cancellation with `F6`, check the server for an incomplete file or a database left in `RESTORING` before retrying.

Check `radverk --version` against the [changelog](CHANGELOG.md) and [published releases](https://github.com/jnordlund/radverk/releases). Save your SQL before quitting. Restored tabs exclude unsaved text and result rows.

## Agentic use

An AI agent can trace foreign keys, investigate a failed delivery or propose SQL for your review. Use the [JSON CLI](https://jnordlund.github.io/radverk/docs/agent-cli/) or [connect your agent](https://jnordlund.github.io/radverk/docs/agent-mcp/) to the local MCP server over stdio. You can also [install the Radverk skill](https://jnordlund.github.io/radverk/docs/agent-skill/).

**Start with metadata.** Profiles are private by default. [Set up a test profile](https://jnordlund.github.io/radverk/docs/agents/#set-up-a-target) with a saved SQL login. Replace `billing` with its name and grant access yourself.

```sh
radverk profile access billing metadata
radverk profile list --json
```

Check the profile, environment and database in the listing. This next command connects to that SQL Server and finds related tables without reading customer rows.

```sh
radverk context "customer invoice" --profile billing --budget 2000 --json
```

Look for join predicates in `data.joins` and check `partial` before drawing conclusions. Try these prompts with your agent.

- **Metadata** — “On `billing`, how do invoices relate to customers? Show the foreign keys.”
- **Schema comparison** — “Compare the `dev` and `stage` profiles. What would need to change in `stage` to match `dev`?”
- **[Read access](https://jnordlund.github.io/radverk/docs/agent-permissions/)** — “On `billing`, investigate invoice 501. Report the delivery attempts and last error.”
- **[Paired MCP client](https://jnordlund.github.io/radverk/docs/agent-tui/)** — “Review the slow query I shared and propose an index for me to inspect in Radverk.”

For common SQL mistakes, `query` and `explain` return [fixed guidance and optional SQL error and line numbers](docs/manual/agent-cli.md#check-a-failed-query-or-estimate) in both CLI and MCP responses. Raw server messages and row values stay out of errors.

Custom reads require a separate grant and a dedicated, restricted SQL login. In the TUI, press **Ctrl+P** and choose **Agents** to pair a client and [review proposed SQL](https://jnordlund.github.io/radverk/docs/agent-review/) before deciding whether to run it. Revoke future agent access with `radverk profile access billing off`.

## Manual installation and development

<details>
<summary>Install offline or add optional tools</summary>

**Linux** — From the [latest release](https://github.com/jnordlund/radverk/releases/latest), download `radverk-linux.sh` for x86-64 or `radverk-linux-aarch64.sh` for ARM64. [Verify its Sigstore attestation](https://jnordlund.github.io/radverk/docs/getting-started/#verify-the-installer-before-running-it). Run `sh radverk-linux.sh` or `sh radverk-linux-aarch64.sh` to install the CLI offline. Append `--with-tools` to download the native .NET runtime and tools, and `--replace` to update an existing copy.

**macOS** — From the [latest release](https://github.com/jnordlund/radverk/releases/latest), download the archive ending in `-aarch64-apple-darwin.tar.gz` and its `.sha256` file into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-*-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-*-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Check that the printed version matches the release. Run `./radverk` and choose **Try the demo** if prompted. Queries and table previews work without any additional tools.

**Optional tools** — Skip this step if you used Homebrew or the standard Linux online installer. To build either tool yourself, install the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) and check out the source for your installed release. If you unpacked the macOS archive, use `./radverk` in the first command.

```sh
version=$(radverk --version) &&
  git clone --branch "v${version#radverk }" --depth 1 https://github.com/jnordlund/radverk.git radverk-source &&
  cd radverk-source
```

**[SQL tools](tools/sql)** use Microsoft ScriptDom locally. The helper checks syntax as you type. `F7` formats SQL. `F8` selects and executes the statement at the cursor.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

**[BACPAC and DACPAC operations](tools/bacpac)** use Microsoft DacFx. Open **DBs** to import or export a BACPAC, extract a schema, compare a trusted DACPAC with a database or review a DACPAC deployment. A cancelled import may leave a partially created database. Check it before retrying.

SQL profiles with a [pinned certificate](docs/manual/connections.md#pin-a-server-certificate) support DACPAC and live schema comparisons with the matching helper. [Other DacFx operations](docs/manual/database-tools.md#certificate-pins) cannot enforce a pin. After rotation, run `radverk profile repin NAME /path/to/new.pem SHA256` with the independently verified 64-digit hexadecimal fingerprint, then `radverk profile test NAME` and review agent grants.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```

</details>

See [Contributing to Radverk](CONTRIBUTING.md) to build from source, run tests, build the manual or verify release candidates for [Linux](CONTRIBUTING.md#build-and-verify-a-linux-release-candidate) and [Apple Silicon](CONTRIBUTING.md#build-and-verify-an-apple-silicon-release-candidate).

## License

Radverk is distributed under the [MIT License](LICENSE). The [bundled license texts](licenses) supplement the dependency notices generated during packaging.
