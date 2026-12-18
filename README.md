# Radverk

Radverk is a terminal workspace for Microsoft SQL Server on macOS. Browse a schema, preview a table with its SQL visible, and inspect a row without leaving the keyboard. You can also use the mouse to select cells, resize panels and open related rows.

## Install on Apple Silicon

Install [Radverk 0.1.1](https://github.com/jnordlund/radverk/releases/tag/v0.1.1) from the [Homebrew tap](https://github.com/jnordlund/homebrew-radverk) with one command.

```sh
brew install jnordlund/radverk/radverk
```

Already installed? Run `brew update` followed by `brew upgrade jnordlund/radverk/radverk`. Check with `radverk --version`.

Homebrew installs SQL formatting, current-statement execution and BACPAC/DACPAC support with the CLI. It downloads pinned [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) and [.NET 10 runtime](https://dotnet.microsoft.com/download/dotnet/10.0) packages directly from Microsoft, checks their SHA-256 hashes and keeps them inside Radverk's own installation directory. No separate .NET installation is needed.

For a manual installation, download the archive and matching checksum from the release page and follow the [helper setup](#sql-and-database-tools) below.

## Try it without a database

Run `radverk` in a terminal at least 80 columns wide and 24 rows tall. The demo uses sample data.

1. Double-click a table in **Objects** to see its SQL and a preview of up to 100 rows.
2. Drag across cells in **Results**. Press `y` to copy the selection, or press `Enter` on a cell to inspect the full row.
3. Click in **Query**, select some SQL and press `F5`. Check **Messages** for the text submitted. The demo simulates execution with fixed data, so changing a predicate won't change the rows.
4. Press `Esc` to return to navigation, then `q` to quit.

## Connect to SQL Server

Start with a read-only SQL login on a test database. In the demo, press `Esc`, then `1` and `p` to manage profiles. **Profile changes and connection tests are real even in the demo.** Alternatively, replace the example host, database and login below.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
radverk profile test lab
radverk lab
```

Radverk prompts for the password without echoing it. Use `radverk profile import lab DEV` to paste an ADO.NET connection string at a hidden prompt instead. Choose one setup method per profile.

- **Storage** — Settings live in `~/.config/radverk/config.toml`. Passwords go in macOS Keychain. Use `radverk profile list` to see profiles and `radverk profile remove lab` to delete a profile and its Keychain entry.
- **TLS** — Use a trusted certificate matching the server name. For a local instance you control, `TrustServerCertificate=True` in an imported string or `--trust-server-certificate` on `profile add` skips identity verification while keeping encryption. Only LOCAL and DEV profiles on loopback addresses allow this exception.
- **Local rebuilds** — If macOS asks for Keychain access again after a rebuild, you can use [the local signing script](scripts/build-local.sh) with an Apple Development identity. Run `./scripts/build-local.sh` and use `./target/local/radverk` consistently for both profile commands and interactive sessions.

### Run a first query

In **Connections**, select the profile and press `Enter` to load its schema. Press `d` to choose a database for new tabs. Check the active tab's target before running SQL. Existing tabs keep their own targets.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

Press `F5` to run the selection or the whole script. With a live profile, **SQL can change data** within your login's permissions. A PROD profile asks you to review the target and SQL before every custom run, including `SELECT`. The built-in table preview runs directly. Running that same SQL from the editor requires confirmation in PROD.

Results from the editor are read-only in the grid. To edit a cell, reopen the table from **Objects**. Eligible previews let you review the row key, old value, new value and SQL before confirming. Use database permissions to enforce read-only access.

## Keyboard guide

Press `Esc` before using navigation shortcuts. Click **Commands** or press `Ctrl+P` to find actions by name. The available commands follow the focused panel.

| Where | Keys | Action |
| --- | --- | --- |
| Navigation | `1`–`5` | Focus Connections, Objects, Queries, Query or Results |
| Navigation | `?` · `z` · `q` | Open help, maximize or restore a panel, quit |
| Objects | `/` · `v` · `k` | Search, preview a table or view, inspect keys |
| Query | `Ctrl+O` · `Ctrl+S` | Open or save a UTF-8 SQL file |
| Query | `F5` · `F6` · `F12` | Run, request cancellation, review transactions |
| Results | `[` · `]` · `m` | Previous result, next result, messages |
| Results | `s` · `/` · `p` | Sort, filter loaded rows, pin a column |
| Results | `Enter` · `=` · `x` | Inspect a row, sum selected numbers, export |
| Navigation | `h` | Search history and reopen a query without running it |

**Cancelling a query does not undo earlier writes.** If the session disconnects, check the outcome before retrying. Radverk never resubmits a failed query automatically.

### Export and restore

Press `x` in Results and enter a path such as `~/report.csv`, `~/report.json` or `~/report.xlsx`. Export uses the visible columns and filtered rows in their current order. A table preview exports only the current page.

A normal run retains up to 10,000 rows per result. `F11` **executes SQL again** after review and raises that limit to 100,000 for one run. Both modes share a 64 MiB limit per run. Check for **Partial** before relying on an export.

Save SQL files before quitting. Reopening a profile restores tabs, file paths, targets and layout without running SQL. Unsaved text and result rows are excluded. History stays in memory by default. `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive literals.

## SQL and database tools

With the 0.1.1 Homebrew package, press `F7` to format SQL or open **DBs → Import BACPAC** and choose a file and a new database name. The SQL login needs permission to create the database.

The commands below are for 0.1.0, source builds and manual archive installations. From the checkout, use the .NET 10 SDK to install either tool independently. Homebrew's private tools take priority over these per-user copies. Basic queries and previews work with the Rust client alone.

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

## Build and test

To build from source, use a current stable Rust toolchain and Xcode Command Line Tools.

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
- **SQL Server** — The [integration runner](scripts/test-mssql.py) uses OpenSSL, Docker Desktop's local `desktop-linux` context and a locally available `mcr.microsoft.com/mssql/server:2022-latest` image with amd64 support. It creates a disposable server on loopback, runs synthetic tests and removes the container. Only if you accept Microsoft's SQL Server Developer license terms, run `ACCEPT_EULA=Y python3 scripts/test-mssql.py`.

## Build an Apple Silicon candidate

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

## License

Radverk is distributed under the [MIT License](LICENSE). The [bundled license texts](licenses) supplement the dependency notices generated during packaging.
