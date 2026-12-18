# Radverk

Radverk is a terminal workspace for Microsoft SQL Server on macOS and Linux (preview), inspired by Lazygit and SQL Server Management Studio (SSMS). Browse tables, run queries and inspect results side by side using your keyboard or mouse.

![Radverk demo showing a SQL query, synthetic user records and details for the selected row](assets/radverk-demo.png)

## Install and try the demo

On **x86-64 Linux**, install the [unsigned Linux preview](LINUX.md) without `sudo`.

```sh
curl -fsSL https://github.com/jnordlund/radverk/releases/download/v0.1.1-linux.1/radverk-linux.sh | sh
```

On an **Apple Silicon Mac** with [Homebrew](https://brew.sh/), run these commands in a terminal at least 80 columns wide and 24 rows tall.

```sh
brew install jnordlund/radverk/radverk
radverk
```

The Homebrew installation includes SQL formatting and BACPAC/DACPAC tools. Homebrew downloads the required Microsoft components automatically. No separate .NET installation is needed.

**Try it without a database.** Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

## Connect to SQL Server

Use **SQL Server authentication** with a username and password. Start with a read-only login on a test database. Radverk requires TLS. macOS stores passwords in Keychain. Linux uses session passwords by default. Windows integrated authentication and Microsoft Entra ID are unsupported.

**Have a connection string?** Run this command and paste your ADO.NET connection string at the hidden prompt.

```sh
radverk profile import lab DEV
```

**Have a server name and login instead?** Replace the server, database and username below. On macOS, Radverk prompts for the password when saving. On Linux, it prompts when you test or open the profile. To save the password in your Linux desktop keyring, append `--secret-service` to `profile add` or `profile import`.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
```

Either command creates a profile called `lab`. Test the connection and open it with

```sh
radverk profile test lab
radverk lab
```

In **Connections**, select your profile and press `Enter` to browse its tables. To switch databases, press `d` and choose one for **new tabs**. Existing tabs keep their original database.

## Run your first query

Press `Esc`, then `n` to open a new tab. Click in **Query**, paste this SQL and press `F5`. Check **Results** for the database name and server time.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

| In Query | Action |
| --- | --- |
| `F5` | Run the selected SQL, or the whole script if nothing is selected |
| `F6` | Request cancellation. Earlier writes may still take effect |
| `F7` | Format the selection or the whole script |
| `F8` | Run just the statement at the cursor |
| `Ctrl+Space` | Suggest tables, columns and SQL snippets |
| `Ctrl+O` / `Ctrl+S` | Open or save a SQL file |

**Check the active tab before running SQL.** Your login determines what you can change. On a `PROD` profile, Radverk asks you to confirm every custom query, including `SELECT`. The built-in table preview runs immediately.

## Import or export a BACPAC

With a live connection, focus **Objects** and press `d` to open **DBs**.

- **Import** — Press `i`, enter a local file path such as `~/Downloads/Sample.bacpac`, then press `Tab` and enter a new database name. Your login needs permission to create databases.
- **Export** — Select the database, press `x` and enter a new file path such as `~/Sample.bacpac`.

Press `Enter` to review the details. Check the server, database and file before confirming with `y`. If you cancel an import, check for a partially created database before retrying.

## Work with results

- **Find a table** — Press `/` in **Objects** to search. Press `v` to preview the selected table or view.
- **Edit a cell** — Open a table preview from **Objects** and press `e` on an eligible cell. Review the row and proposed change before confirming. Results from your own SQL are read-only in the grid.
- **Export rows** — In **Results**, press `x` and enter `~/report.csv`, `~/report.json` or `~/report.xlsx`. The file includes visible columns and filtered rows in their current order. A preview exports only the current page.

Check for **Partial** before relying on an export. A query normally loads up to 10,000 rows per result. `F11` **runs the SQL again** after review and raises the limit to 100,000 rows for that run. Both modes have a 64 MiB limit per run.

## Find commands and shortcuts

Click **Commands** or press `Ctrl+P` to search actions for the current panel. Press `Esc` to leave text input before using navigation shortcuts.

| In navigation mode | Action |
| --- | --- |
| `1` – `5` | Focus Connections, Objects, Queries, Query or Results |
| `?` | Show keyboard shortcuts |
| `z` | Maximize the current panel or restore the layout |
| `h` | Reopen a query from history without running it |
| `q` | Quit |

**Save your SQL before quitting.** Radverk restores tabs, file paths, database targets and layout when you reopen a profile. Unsaved text and result rows are excluded.

## Update or uninstall

On Linux, follow the [update and uninstall instructions](LINUX.md#update-or-uninstall). On macOS, use Homebrew.

```sh
brew update
brew upgrade jnordlund/radverk/radverk
radverk --version
```

Run `brew uninstall jnordlund/radverk/radverk` to remove Radverk and keep your profiles. To delete a profile and its saved password, run `radverk profile remove lab` before uninstalling.

## Compatibility and requirements

[Radverk 0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1) is available for **Apple Silicon (arm64)**. The [Linux preview](LINUX.md) supports x86-64 with glibc 2.34 or newer. Run `radverk --version` to check your installation. There are no release packages for Intel Macs or Windows.

| Test environment | What we verified |
| --- | --- |
| macOS 27.2.1, Apple Silicon, Rex 1.0.1 | Keyboard and mouse controls, SQL logins, queries, formatting, BACPAC import and export, and DACPAC schema comparison against SQL Server 2022 Developer |
| macOS 27.2.1, Apple Silicon, Homebrew 7.0.21 | Installation from the public tap, upgrade from 0.1.0 and removal with the saved profile intact |
| macOS 15.8.3, Apple Silicon, [GitHub Actions](https://github.com/jnordlund/radverk/actions/runs/50218542909) | Build, automated tests, command-line installation and package checks |

We tested the interactive interface in Rex. Homebrew and manual installation tests used isolated directories on an existing Mac. First launch on a fresh macOS installation remains unverified.

## Help

<details>
<summary>Manage profiles, passwords and query history</summary>

Press `Esc`, then `1` and `p` to manage profiles in **Connections**, or run `radverk profile list` in your terminal. Use `LOCAL`, `DEV`, `STAGE` or `PROD` to label each environment.

Radverk stores settings in `~/.config/radverk/config.toml`. Passwords stay in macOS Keychain, Linux Secret Service or session memory. See [Linux password storage](LINUX-DEVELOPMENT.md#save-a-password-in-secret-service) for setup and SSH overrides. History stays in memory by default. Starting with `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive values.

</details>

<details>
<summary>Connect to a local SQL Server with a self-signed certificate</summary>

Use a trusted certificate matching the server name whenever possible. For a local server you control, you can add `TrustServerCertificate=True` to the imported connection string or pass `--trust-server-certificate` to `radverk profile add`. This keeps encryption but skips server identity verification. Radverk only permits it for `LOCAL` or `DEV` profiles on loopback addresses such as `127.0.0.1`.

</details>

<details>
<summary>SQL formatting or BACPAC tools are missing</summary>

Run `radverk --version`. The [Homebrew package](https://github.com/jnordlund/homebrew-radverk) includes both tools starting with [0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1). If you have 0.1.0, [upgrade with Homebrew](#update-or-uninstall). If you installed from source or a release archive, see the manual setup below.

</details>

## Manual installation and development

<details>
<summary>Install from a release archive and add optional tools</summary>

Download `radverk-0.1.1-aarch64-apple-darwin.tar.gz` and its `.sha256` file from [release v0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1) into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-0.1.1-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-0.1.1-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Expect `radverk 0.1.1`. Run `./radverk` to open the demo. Queries and table previews work without any additional tools.

For a manual or source install, build either optional tool with the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0). Run the commands below from the matching source tree. Homebrew users can skip this step. The formula downloads [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) and a private .NET 10 runtime.

```sh
git clone --branch v0.1.1 --depth 1 https://github.com/jnordlund/radverk.git radverk-source
cd radverk-source
```

**[SQL formatting and statement selection](tools/sql)** use Microsoft ScriptDom locally. `F7` formats SQL. `F8` selects and executes the statement at the cursor.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

**[BACPAC and DACPAC operations](tools/bacpac)** use Microsoft DacFx. Open **DBs** to import or export a BACPAC, extract a schema or compare a trusted DACPAC with a database. A cancelled import may leave a partially created database. Check it before retrying.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```

</details>

<details>
<summary>Build from source and run tests</summary>

Use current stable Rust with Xcode Command Line Tools on macOS or the [Linux build dependencies](LINUX-DEVELOPMENT.md#reproduce-the-baseline).

```sh
git clone https://github.com/jnordlund/radverk.git
cd radverk
cargo install --locked --path .
```

Make sure Cargo's binary directory (usually `~/.cargo/bin`) is on your `PATH`. To try the demo without installing, run `cargo run --release --locked` from the checkout.

Run the same checks as [macOS CI](.github/workflows/ci.yml) from the repository root with Python 3.9 or later.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/test-notices.py
python3 scripts/test-install-archive.py
python3 scripts/test-install.py
```

- **Local package** — `python3 scripts/test-install.py --archive` writes a test archive and its SHA-256 file under `target/`. Use the .NET 10 SDK for `--archive` and `--homebrew`. Both modes compile the two managed Radverk assemblies from locked dependencies. CI's default CLI check validates the executable and license files without building the tools.
- **Terminal** — With Rex installed, `python3 scripts/test-terminal.py` exercises the demo, mouse interactions and terminal restoration in isolated sessions.
- **SQL Server** — The [integration runner](scripts/test-mssql.py) uses OpenSSL and a locally available `mcr.microsoft.com/mssql/server:2022-latest` image with amd64 support. Use Docker Desktop's `desktop-linux` context on macOS or a [local Docker Engine socket on Linux](LINUX-DEVELOPMENT.md#verify-sql-server-on-linux). It creates a disposable server on loopback, runs synthetic tests and removes the container.

For repeatable SQL regression tests on macOS, run the driver and app tests first, then the Rex suite. The second command also needs Rex and Swift. Both suites create their own temporary SQL Server and use synthetic data. Rex uses a separate test clipboard. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py &&
  ACCEPT_EULA=Y python3 scripts/test-rex.py
```

Wait for both commands to finish before starting another SQL suite. Each suite verifies committed rows and the contents of the alternate database from a separate connection before removing its container. If a run times out, keep the `TIMING` lines and the failing step. Rex times include terminal input and screen updates.

If macOS asks for Keychain access again after a rebuild, use [the local signing script](scripts/build-local.sh) with an Apple Development identity. Run `./scripts/build-local.sh` and use `./target/local/radverk` consistently for profile commands and interactive sessions.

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

To exercise BACPAC export and import against a disposable local SQL Server, use Docker Desktop, Rex, the .NET 10 SDK for test fixture creation and an installed 0.1.1 build. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 scripts/test-mssql.py --databases --binary "$(brew --prefix jnordlund/radverk/radverk)/bin/radverk"`. The test uses a temporary profile and synthetic data.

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

Use the standalone 0.1.1 executable and run the test from the [source revision with the test runner](https://github.com/jnordlund/radverk/tree/0dcc86549de6eb7677545744b8fb9f997489c634). The runner was added after the v0.1.1 tag. Install Rex, the .NET 10 SDK and the SQL Server test prerequisites listed under **Build from source and run tests**. After accepting the SQL Server Developer license, replace the path below and run

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --manual-tools --binary /path/to/radverk
```

The test checks the missing-tool messages, builds both tools in a temporary home and exercises F7, F8, BACPAC export and import, and DACPAC schema comparison against a disposable SQL Server. The private test home links to your macOS Keychains directory for the temporary profile and can reuse the NuGet package cache. The test removes its profile and temporary files on exit. Record whether the Mac itself was clean.

</details>

## License

Radverk is distributed under the [MIT License](LICENSE). The [bundled license texts](licenses) supplement the dependency notices generated during packaging.
