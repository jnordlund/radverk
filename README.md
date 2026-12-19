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

On x86-64 Linux with glibc 2.34 or newer, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
```

This installs the latest stable Linux release in `~/.local/bin` without `sudo`. It includes SQL formatting and BACPAC/DACPAC tools. The tools require tar, ICU and either unzip or Python 3.

If you installed a preview, run the same command to switch to stable. Your profiles are preserved.

### Start the demo

Run `radverk`. If your Linux shell can't find it, run `~/.local/bin/radverk`.

Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

## User manual

Start with the [interactive tour](https://jnordlund.github.io/radverk/docs/). Press `Esc` to leave text input, `1`–`5` to focus a panel, `?` for shortcuts or `Ctrl+P` to search commands.

- [Install, verify, update or uninstall](https://jnordlund.github.io/radverk/docs/getting-started/) and [troubleshoot](https://jnordlund.github.io/radverk/docs/troubleshooting/).
- [Use your Kerberos ticket](https://jnordlund.github.io/radverk/docs/connections/#sign-in-with-kerberos) on macOS or Linux. Press `1`, then `p`, choose **Kerberos** under **Authentication** and test with `Ctrl+T`. The CLI accepts `radverk profile add lab DEV sql.example.test Sample --kerberos`. Use a trusted server because the driver requests delegation.
- [Sign in to Azure SQL with Microsoft Entra ID](https://jnordlund.github.io/radverk/docs/connections/#sign-in-with-microsoft-entra-id). Press `1`, then `p`. Add or edit a profile, select **Entra MFA** or **Azure CLI** under **Authentication** and press `Ctrl+T` to test.
- [Run SQL Server locally with Docker](https://jnordlund.github.io/radverk/docs/connections/#run-sql-server-locally-with-docker). Press `Ctrl+P`, search for Docker, then use `n` to create a server and `p` to review its LOCAL profile once ready.
- [Connect to SQL Server](https://jnordlund.github.io/radverk/docs/connections/), [change an expired SQL password](https://jnordlund.github.io/radverk/docs/connections/#change-an-expired-sql-password) and [browse objects](https://jnordlund.github.io/radverk/docs/objects/).
- [Run SQL](https://jnordlund.github.io/radverk/docs/editor/), [work with results](https://jnordlund.github.io/radverk/docs/results/) and [set up Quick Queries](https://jnordlund.github.io/radverk/docs/quick-queries/).
- [Investigate performance](https://jnordlund.github.io/radverk/docs/performance/) and [manage databases and SQL projects](https://jnordlund.github.io/radverk/docs/database-tools/).

Check `radverk --version` against the [changelog](CHANGELOG.md) and [published releases](https://github.com/jnordlund/radverk/releases). Save your SQL before quitting. Restored tabs exclude unsaved text and result rows.

## Agentic use

With Radverk 0.4.0 or later, an AI agent can trace foreign keys, investigate a failed delivery or propose SQL for your review. Use the [JSON CLI](https://jnordlund.github.io/radverk/docs/agent-cli/) or [connect your agent](https://jnordlund.github.io/radverk/docs/agent-mcp/) to the local MCP server over stdio. You can also [install the Radverk skill](https://jnordlund.github.io/radverk/docs/agent-skill/).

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

Custom reads require a separate grant and a dedicated, restricted SQL login. In the TUI, press **Ctrl+P** and choose **Agents** to pair a client and [review proposed SQL](https://jnordlund.github.io/radverk/docs/agent-review/) before deciding whether to run it. Revoke future agent access with `radverk profile access billing off`.

## Build the manual

Edit the English Markdown files in `docs/manual`. With Python 3.11 or newer, run

```sh
python3 -m venv target/docs-env
target/docs-env/bin/python -m pip install -r requirements-docs.txt
target/docs-env/bin/zensical build --clean --strict
target/docs-env/bin/zensical serve
```

The [Pages workflow](.github/workflows/linux-pages.yml) ships the built manual at `/radverk/docs/` together with the verified Linux installer scripts. Keep demos synthetic. Each walkthrough is an ordered list of links to terminal frames with the key and action for each step.

## Manual installation and development

<details>
<summary>Install offline or add optional tools</summary>

**Linux** — Download `radverk-linux.sh` from [release v0.4.0](https://github.com/jnordlund/radverk/releases/tag/v0.4.0). Run `sh radverk-linux.sh` to install the CLI offline or `sh radverk-linux.sh --with-tools` to download the tools as well. Append `--replace` to update an existing copy.

**macOS** — Download `radverk-0.4.0-aarch64-apple-darwin.tar.gz` and its `.sha256` file from [release v0.4.0](https://github.com/jnordlund/radverk/releases/tag/v0.4.0) into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-0.4.0-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-0.4.0-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Expect `radverk 0.4.0`. Run `./radverk` to open the demo. Queries and table previews work without any additional tools.

**Optional tools** — Skip this step if you used Homebrew or the standard Linux online installer. To build either tool yourself, install the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) and use the tag for your installed release. Use `v0.4.0` for Radverk 0.4.0 on either platform.

```sh
tag=v0.4.0
git clone --branch "$tag" --depth 1 https://github.com/jnordlund/radverk.git radverk-source
cd radverk-source
```

**[SQL tools](tools/sql)** use Microsoft ScriptDom locally. The helper checks syntax as you type. `F7` formats SQL. `F8` selects and executes the statement at the cursor.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

**[BACPAC and DACPAC operations](tools/bacpac)** use Microsoft DacFx. Open **DBs** to import or export a BACPAC, extract a schema, compare a trusted DACPAC with a database or review a DACPAC deployment. A cancelled import may leave a partially created database. Check it before retrying.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```

</details>

<details>
<summary>Build from source and run tests</summary>

Use stable Rust with Xcode Command Line Tools on macOS. On Linux, install a C toolchain, pkg-config and OpenSSL development files. On Ubuntu, the packages are `build-essential`, `pkg-config` and `libssl-dev`.

```sh
git clone https://github.com/jnordlund/radverk.git
cd radverk
cargo install --locked --path .
```

Make sure Cargo's binary directory (usually `~/.cargo/bin`) is on your `PATH`. To try the demo without installing, run `cargo run --release --locked` from the checkout.

From the repository root, run the common [CI checks](.github/workflows/ci.yml). The Python scripts require Python 3.9 or later.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

With a matching SQL helper installed, run `cargo test --locked --bin radverk scriptdom -- --ignored` to check diagnostics, formatting and statement selection offline.

On Linux, install `dbus-run-session`, `gnome-keyring-daemon` and `secret-tool` for the isolated keyring test.

```sh
cargo test --locked --test secret_service -- --ignored
python3 scripts/test-linux-installer.py
python3 scripts/test-linux-pages.py
python3 scripts/test-linux-draft.py
```

On macOS, also run

```sh
python3 scripts/test-notices.py
python3 scripts/test-install-archive.py
python3 scripts/test-install.py
```

- **Linux package** — On x86-64 Debian 12 with `binutils`, the .NET 10 SDK and the Linux build dependencies, run `python3 scripts/package-linux.py`. Add `--test-tools` to download and test the private runtime and both tools. The standalone installer, archive, their SHA-256 files and the Arch `PKGBUILD` are written to `target/linux/`. The Arch recipe installs the CLI only.
- **Local macOS package** — `python3 scripts/test-install.py --archive` writes a test archive and its SHA-256 file under `target/`. Use the .NET 10 SDK for `--archive` and `--homebrew`. Both modes compile the two managed Radverk assemblies from locked dependencies. CI's default CLI check validates the executable and license files without building the tools.
- **Terminal** — With Rex installed, `python3 scripts/test-terminal.py` exercises the demo, mouse interactions and terminal restoration in isolated sessions.
- **Workspace** — On macOS with Rex, run `python3 -B scripts/test-workspace.py`. The test mounts a temporary read-only WebDAV share on loopback, checks a disconnected volume, then pauses its own server with the volume still mounted. It checks local file access, unsaved edits and recovery, and verifies that no database connection was opened.
- **SQL Server** — The [integration runner](scripts/test-mssql.py) uses OpenSSL and a locally available `mcr.microsoft.com/mssql/server:2022-latest` image with amd64 support. Use Docker Desktop's `desktop-linux` context on macOS or a local Docker Engine Unix socket on Linux. It creates a disposable server on loopback, runs synthetic tests and removes the container.
- **Agent integration** — [GitHub Actions](.github/workflows/agent-integration.yml) runs the CLI, MCP and TUI suites on pull requests, pushes to `main` and manual dispatch. Each suite uses a fresh SQL Server 2022 Developer container and private Linux keyring. See the [local commands and prerequisites](https://jnordlund.github.io/radverk/docs/agents/#reproduce-the-billing-example).

For repeatable SQL regression tests on macOS, run the driver and app tests first, then the Rex suite. The second command also needs Rex and Swift. Both suites create their own temporary SQL Server and use synthetic data. Rex uses a separate test clipboard. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py &&
  ACCEPT_EULA=Y python3 scripts/test-rex.py
```

Wait for both commands to finish before starting another SQL suite. Each suite verifies committed rows and the contents of the alternate database from a separate connection before removing its container. If a run times out, keep the `TIMING` lines and the failing step. Rex times include terminal input and screen updates.

If macOS asks for Keychain access again after a rebuild, use [the local signing script](scripts/build-local.sh) with an Apple Development identity. Run `./scripts/build-local.sh` and use `./target/local/radverk` consistently for profile commands and interactive sessions.

</details>

<details>
<summary>Build and verify a Linux release candidate</summary>

To try a build without creating a release, run [Package Linux](.github/workflows/linux-package.yml) from the Actions tab. Choose a trusted revision and optionally enter a tag matching Cargo, such as `v0.4.0`, to test the version shown by the binary. The workflow tests both the offline and full installations in Debian 12 and saves the files as the `radverk-linux-x86_64` artifact for 14 days.

To prepare a release, push a new tag matching the version in `Cargo.toml`. Use `vX.Y.Z-linux.N` for preview number N or `vX.Y.Z` for a stable release. A separate job attests the five Linux files on tag pushes. The draft job verifies the provenance of each file against the workflow, tag and commit before attaching files to a GitHub release draft. It preserves any macOS assets and refuses to replace conflicting files or change a published release. If an upload is interrupted, rerun the failed draft job to reuse the original build.

Review the draft, its channel, checksums and release notes before publishing it on GitHub. Publication triggers the [Pages workflow](.github/workflows/linux-pages.yml) for `/preview` and `/install`.

</details>

<details>
<summary>Build and verify an Apple Silicon release candidate</summary>

Use a trusted Git revision, a native ARM64 Rust toolchain, the .NET 10 SDK and Xcode. From the checkout, run

```sh
python3 scripts/release_macos.py HEAD
```

The script builds the committed source in a temporary directory, using the macOS SDK from `/Applications/Xcode.app`. Pass `--xcode /path/to/Xcode.app` to select another installation. Local changes to the application are excluded. The default build is ad hoc signed for local testing only.

The output directory `target/candidates/<commit>/local/` contains the archive, its SHA-256 file, a generated `radverk.rb` for the tap and a `build.json` record with toolchain versions and file hashes. Publish only the formula generated alongside the final signed archive. Run `shasum -a 256 -c *.sha256` in that directory to check the archive. Move any existing candidate out of the way before rebuilding the same revision and signing mode.

To prepare a distribution candidate, pass `--developer-id SHA1` with the exact fingerprint of a valid Developer ID Application identity from `security find-identity -v -p codesigning`. This uses the signing key and requests a secure timestamp. The script checks the selected certificate, [Apple's Developer ID requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/), hardened runtime and timestamp on the unpacked executable. It saves a successful build under `developer-id/` alongside the local directory. Notarization and publication are separate steps.

### Check a candidate with Homebrew and Rex

On an Apple Silicon Mac with Homebrew and Rex, run the following command from the checkout. Replace the path with a trusted build record. Keep the local archive next to it.

```sh
python3 -u scripts/test-install.py --candidate path/to/build.json
```

This rehearses installation using a loopback download and a temporary tap. The test uses a disposable Homebrew prefix, cache, profile and Rex session. It checks the downloaded archive against the record, verifies the installed executable and license files, runs `brew test`, exercises the demo, then uninstalls Radverk and checks that the synthetic profile survived. Homebrew downloads the pinned Microsoft resources and can download Ruby dependencies for its tests. The installed demo checks F7 and F8 with an empty home directory.

After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --scripts` on macOS with Docker Desktop and Rex to test object scripting and the table designer against a disposable database.

To test Kerberos without a domain, run `cargo build --locked` and `python3 -B scripts/test-kerberos.py target/debug/radverk` with Rex and the system Kerberos tools. The test uses an empty cache for its own processes. See the [domain test](https://jnordlund.github.io/radverk/docs/connections/#verify-the-domain-identity) for a live login.

To test Entra sign-in offline, run `cargo build --locked` and `python3 -B scripts/test-entra.py target/debug/radverk` with Rex. This uses simulated providers. See the [Azure SQL smoke test](https://jnordlund.github.io/radverk/docs/connections/#verify-both-methods-on-a-test-database) for live verification.

To test local containers, run `cargo build --locked` and, after accepting the SQL Server Developer license, `ACCEPT_EULA=Y python3 -B scripts/test-docker.py target/debug/radverk`. Use Rex and a local test daemon with no Radverk containers. The [lifecycle test](scripts/test-docker.py) exercises both images, checks SQL logins and data after restart, cancels removal and verifies both volume choices. It removes its fixtures, including the retained test volume.

To test an SDK-style SQL project on macOS, use Rex, Docker Desktop, the .NET 10 SDK and NuGet access for Microsoft.Build.Sql 2.4.0. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --project`. The test repairs a view, analyzes the project and publishes to a disposable database after review.

To test DACPAC export, comparison, publishing and live schema comparisons on macOS, use Docker Desktop, Rex and the .NET 10 SDK. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --dacpac`. This builds the client and helper and checks that comparisons leave the synthetic databases unchanged. It also creates and updates a disposable target, repeats the deployment and checks cancellation, stale reviews and blocked destructive changes.

To exercise BACPAC export and import against a disposable local SQL Server, use Docker Desktop, Rex, the .NET 10 SDK for test fixture creation and an installed 0.4.0 build. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 scripts/test-mssql.py --databases --binary "$(brew --prefix jnordlund/radverk/radverk)/bin/radverk"`. The test uses a temporary profile and synthetic data.

For the distribution check, start on a clean Mac with no prior Radverk installation. Bring the trusted Developer ID build record and these test scripts. Append `--tap OWNER/NAME` with the intended GitHub tap. This mode fetches the archive over HTTPS through the tap and requires no local build or archive. Only use a trusted tap. The test grants trust to its Radverk formula in the temporary Homebrew installation. Save the command output, including warnings, and note any macOS prompts separately.

### Check a Homebrew upgrade

Use two trusted build records with different archive and executable hashes. To rehearse locally, place each archive beside its own record and run

```sh
python3 -u scripts/test-install.py --previous-candidate old/build.json --candidate new/build.json
```

The local tap uses a formula revision for two builds of the same version. A higher version works too. The test installs the older build, creates a synthetic profile once, runs `brew upgrade`, checks the new executable and profile after cleanup, then runs the Rex demo and uninstalls.

For the distribution test on a clean Apple Silicon Mac, use two Developer ID records and append `--tap OWNER/NAME --previous-tap-revision OLD_SHA`. Use the full 40-character Git commit of the trusted tap that served the older archive. The current tap tip must serve the newer build with a higher version or formula revision. Both HTTPS downloads must still be available. Save the output with both tap commits, download and installed binary SHA-256 hashes, and warnings. A local rehearsal only tests the temporary tap.

</details>

<details>
<summary>Test the manual SQL and BACPAC setup on a clean Mac</summary>

Use the standalone 0.4.0 executable and the test runner from the [matching source](https://github.com/jnordlund/radverk/tree/v0.4.0). Install Rex, the .NET 10 SDK and the SQL Server test prerequisites listed under **Build from source and run tests**. After accepting the SQL Server Developer license, replace the path below and run

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --manual-tools --binary /path/to/radverk
```

The test checks the missing-tool messages, builds both tools in a temporary home and exercises F7, F8, BACPAC export and import, and DACPAC schema comparison against a disposable SQL Server. The private test home links to your macOS Keychains directory for the temporary profile and can reuse the NuGet package cache. The test removes its profile and temporary files on exit. Record whether the Mac itself was clean.

</details>

## License

Radverk is distributed under the [MIT License](LICENSE). The [bundled license texts](licenses) supplement the dependency notices generated during packaging.
