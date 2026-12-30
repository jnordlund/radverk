# Contributing to Radverk

## Build from source and run tests

Use stable Rust with Xcode Command Line Tools on macOS. On Linux, install a C toolchain, pkg-config and OpenSSL development files. On Ubuntu, the packages are `build-essential`, `pkg-config` and `libssl-dev`.

```sh
git clone https://github.com/jnordlund/radverk.git
cd radverk
cargo install --locked --path .
```

Make sure Cargo's binary directory (usually `~/.cargo/bin`) is on your `PATH`. To try the demo without installing, run `cargo run --release --locked` from the checkout.

### Run tests and lint checks

From the repository root, run the [CI checks](.github/workflows/ci.yml). The Python scripts require Python 3.9 or later.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Run these commands in sequence in a single checkout. Concurrent Cargo commands can wait on the same build directory lock. During iteration, select one test target, for example `cargo test --locked --test skill --quiet`. Use the full checks above before submitting. For a memory-constrained machine, set `CARGO_BUILD_JOBS=2` to limit parallel compiler processes.

Development and test builds keep file and line numbers for backtraces. For a debugger session with local variables and type information, use `CARGO_PROFILE_DEV_DEBUG=full cargo build --locked` or `CARGO_PROFILE_TEST_DEBUG=full cargo test --locked`. Changing debug information rebuilds dependencies. Release builds use the standard Cargo release profile.

With a matching SQL helper installed, run `cargo test --locked --bin radverk scriptdom -- --ignored` to check diagnostics, formatting and statement selection offline. To compare the median latency of seven one-shot invocations with seven requests to a warmed-up helper for each operation, run `cargo test --locked --bin radverk scriptdom_one_shot_parity_and_latency -- --ignored --nocapture`. The timing excludes the editor’s 400 ms pause.

On Linux, install `dbus-run-session` and `gnome-keyring-daemon` for the isolated keyring tests.

```sh
cargo test --locked --test secret_service -- --ignored
cargo test --locked --lib storage::secret_service:: -- --ignored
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

### Packaging and integration tests

- **Linux package** — On x86-64 or ARM64 Debian 12 with `binutils`, the .NET 10 SDK and the Linux build dependencies, run `python3 scripts/package-linux.py`. Add `--test-tools` to download and test the private runtime and both tools. The standalone installer, archive, their SHA-256 files and the Arch recipe are written to `target/linux/`. To build a CLI-only package on Arch, run `makepkg -p PKGBUILD` on x86-64 or `makepkg -p PKGBUILD-aarch64` on ARM64 next to the matching archive.
- **Local macOS package** — `python3 scripts/test-install.py --archive` writes a test archive and its SHA-256 file under `target/`. Use the .NET 10 SDK for `--archive` and `--homebrew`. Both modes compile the two managed Radverk assemblies from locked dependencies. CI's default CLI check validates the executable and license files without building the tools.
- **Rex Blocks** — On macOS and Linux, run `python3 -B scripts/test-rex-link.py target/debug/radverk` with the Python dependencies pinned in CI. It uses a simulated server and synthetic processes. On Linux it also checks the dedicated Rex MCP tools, target restrictions and cancellation over stdio. The [two-pane demo](docs/manual/agent-tui.md#connect-an-agent) covers live acceptance separately. Check the packaged Lua file against the same revision and verify both installed guides with and without the CLI on PATH.
- **Terminal input** — After `cargo build --locked`, run `python3 scripts/test-input.py target/debug/radverk` with `pexpect` and `pyte` on macOS or Linux. It compares saved bytes after consecutive pastes, split escape sequences and editing keys.
- **Terminal** — `python3 scripts/test-terminal.py` exercises the demo, mouse interactions and terminal restoration. Linux uses a PTY with `pexpect` and `pyte`. macOS uses Rex.
- **Workspace** — On macOS with Rex, run `python3 -B scripts/test-workspace.py`. The test mounts a temporary read-only WebDAV share on loopback, checks a disconnected volume, then pauses its own server with the volume still mounted. It checks local file access, unsaved edits and recovery, and verifies that no database connection was opened.
- **SQL Server** — The [integration runner](scripts/test-mssql.py) uses OpenSSL and a locally available `mcr.microsoft.com/mssql/server:2022-latest` image with amd64 support. Use Docker Desktop's `desktop-linux` context on macOS or a local Docker Engine Unix socket on Linux. It creates a disposable server on loopback, runs synthetic tests and removes the container.

### End-to-end coverage

Include an automated regression scenario with each new feature or bug fix. Use synthetic data, exercise the user action and check its outcome. When a change writes data, verify the result independently. Update this table when coverage changes.

[End-to-end tests](.github/workflows/agent-integration.yml) run the first two groups on pull requests and pushes to `main`. The nightly run at 02:27 UTC and **Run workflow** run all six groups. The Ubuntu 24.04 x86-64 groups run in parallel after three parallel release builds stage the CLI, unit test executables and integration test executables. Each group downloads the binaries from the same workflow run and uses its own runner and fixtures. Linux CI runs ScriptDom checks with the release test executables. The macOS group builds independently. Before a release, run the full workflow on the candidate commit and check every group.

| Group | Automated checks | Job limit per group |
| --- | --- | --- |
| `terminal` | PTY protocol, demo, SGR clicks, double-clicks, drags and wheel, resize and terminal restoration, editor, plan comparison, history, shortcuts, workspace and layout restoration, offline Kerberos, simulated Entra device login and Azure CLI. The workflow also runs the offline ScriptDom tests. | 60 min |
| `sql` | SQL Server driver, TLS, profiles and Secret Service, agent access after a password upgrade and a renewed grant, locked keyrings, CLI and MCP batch description parity, SQLCMD, paging, relations, cell and row changes, CSV import, Query Store, live statistics, BACPAC/DACPAC and [agent CLI, MCP and TUI pairing](https://radverk.dev/docs/agents/#reproduce-the-billing-example). | 60 min |
| `interactive` | SQL editor, F7/F8, PROD confirmation, cancellation, plans and actual execution, Query Store, CSV/Excel, isolated clipboard, object scripts, table designer, CSV to table, Extended Events and XEL, installed CLI, certificate names and Docker lifecycle. Repeat the core driver and editor suite on SQL Server 2025, including regular expressions, JSON aggregates, object scripts, native vectors, table design and CSV import. | 60 min |
| `database` | Create, rename and drop, backup and restore, BACPAC import/export, DACPAC extract/compare/publish, live schema comparison and trusted synthetic `.sqlproj` build, analysis and publication. | 60 min |
| `stress` | 2,000 tables, 1 GiB BACPAC and native backup/restore, in-flight cancellations and successful transfers with row verification. | 90 min |
| `macos` | The same offline ScriptDom formatting, statement selection, diagnostics and worker protocol checks on macOS 15. The workflow also runs the full 60-second Keychain timeout with a delayed synthetic reply. | 60 min |

For orientation, the [first hosted run](https://github.com/jnordlund/radverk/actions/runs/50572065715) spent 2 min 30 s in the six SQL suites. The catalog took 46 s, native backup and restore 55 s, and the large BACPAC 3 min 39 s. These measurements include fixture setup and teardown. Allow extra time for the initial build and image pull.

The Linux build job has a separate 30-minute limit. For a local rerun, install the dependencies listed in the workflow. For groups that use ScriptDom, repeat the workflow’s locked restore and publish steps from the same commit as the tests. An older helper can fail SQL validation or formatting checks. Leave `RADVERK_E2E_PREBUILT` unset so the scripts build from the current checkout.

Run `/usr/bin/python3 scripts/test-e2e.py terminal` or select another group. CI splits `sql` across three isolated runners. Run `sql-2022` for the core, profile and agent checks, `sql-2025` for the newer server and profile checks, or `sql-packages` for BACPAC/DACPAC on 2022. The local `sql` group still runs all eight suites. SQL groups require `ACCEPT_EULA=Y` after license acceptance, a local test Docker daemon and the corresponding Developer image. The combined `sql`, `interactive` and `stress` groups use both 2022 and 2025. After accepting the corresponding Developer license, use `ACCEPT_EULA=Y python3 scripts/test-mssql.py --server-2025` to repeat the core SQL suite on 2025. Use `--scripts-2025` for the additional interactive checks. Use a disposable machine without other Radverk containers. Each SQL suite owns its server. Linux profile tests run on a private D-Bus session with a temporary home and keyring.

Each suite prints its elapsed time and exit status. On failure, download the group's seven-day artifact for source locations and masked terminal layouts. Text appears as `#`, including SQL, account names, device codes and pairing invitations. Raw terminal output and subprocess logs stay out of the report. To inspect a failure locally, run the individual script and arguments shown on its `START` line. Keep raw output private.

**Manual release checks** still cover physical mouse ergonomics and native clipboard behavior in Rex and other emulators, macOS Keychain and WebDAV stalls, domain tickets and live Entra tenants. Repeat SQL login, verified TLS, profile changes, execution, PROD review and helper checks on each target platform before claiming support. Linux CI alone does not establish macOS or Windows SQL compatibility.

### SQL regression tests in Rex

For repeatable SQL regression tests on macOS, run the driver and app tests first, then the Rex suite. The second command also needs Rex and Swift. Both suites create their own temporary SQL Server and use synthetic data. Rex uses a separate test clipboard. Run these commands only if you accept Microsoft's SQL Server Developer license terms.

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py &&
  ACCEPT_EULA=Y python3 scripts/test-rex.py
```

Wait for both commands to finish before starting another SQL suite. Each suite verifies committed rows and the contents of the alternate database from a separate connection before removing its container. If a run times out, keep the `TIMING` lines and the failing step. Rex times include terminal input and screen updates.

If macOS asks for Keychain access again after a rebuild, use [the local signing script](scripts/build-local.sh) with an Apple Development identity. Run `./scripts/build-local.sh` and use `./target/local/radverk` consistently for profile commands and interactive sessions.

### Cancel a large native backup and restore

Use the [SQL Server prerequisites](#packaging-and-integration-tests), the terminal and keyring dependencies above and several GiB of free Docker disk space. After accepting the SQL Server Developer license, run

```sh
ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --large-backup
```

The [test](scripts/large_backup.py) creates a roughly 1 GiB database. A separate SQL session waits for progress on each transfer before the terminal driver sends `F6`. Missing that window fails the test. The test reports any partial destinations, checks the source rows and backup file, then verifies a fresh backup and restore using new destinations. Use `--backup` separately for review, early cancellation and conflict checks.

### Measure a large BACPAC transfer on Linux

Use the [SQL Server prerequisites](#packaging-and-integration-tests), .NET 10 SDK and Python packages `pexpect` and `pyte`. Allow several GiB of free space for the two databases, the package and temporary files. After accepting the SQL Server Developer license, run

```sh
ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --large-bacpac
```

The [test](scripts/large_bacpac.py) exports 256 tables with 4,096 rows each, then imports the same file into a new database. Each row has an integer key and 1,024 random bytes for a total of 1 GiB of payload. Before each complete transfer, the test cancels a separate transfer after table activity starts. A separate SQL session compares every key and payload.

Timing starts at confirmation in the 80×24 terminal and ends when the result appears. The test checks that the elapsed time updates at least once every three seconds, that new events arrive while the view is paused and that `End` resumes following. After each transfer it checks `Home`, `PgDn` and `End` against the latest 500 events.

One run on 2026-12-19 with Radverk 0.4.1 (`8f5fc16`, release build) and DacFx 170.6.60 produced a **1,080,802,478-byte BACPAC**. All 1,048,576 keys and payloads matched after import.

| Operation | Duration | Activity events | Longest observed gap between timer updates | Scrolling during and after | Outcome |
| --- | ---: | ---: | ---: | --- | --- |
| Export | 66.58 s | 545 | 1.02 s | Passed | Success |
| Import | 40.65 s | 795 | 1.02 s | Passed | Success |

The client and SQL Server 2022 Developer (16.0.4335.5, 4 GiB server memory limit) shared a Linux x86-64 host with four logical CPUs. This run used the SQL Server image in an isolated loopback network namespace via Bubblewrap because Docker was unavailable. Timings and package size vary with the machine and generated data.

## Change a TUI dialog

Register the variant once in [`dialogs!`](src/dialog.rs) and implement `Modal` for its generated `kind` in the feature's UI module. [New table from CSV](src/ui/csv_create.rs) shows a staged workflow. [History](src/ui/history.rs) shows a list with a confirmation step. The macro generates the dialog and screen enums and exhaustively routes each operation.

- Set `State` to the panel's stored data. Use `Screen = ()` only for a single view. Return the stage or the fields that distinguish controls from `SCREEN`. The [transition check](src/dialog/transition.rs) also tracks busy state and approval scroll position. A change drops the previous click targets, drag and double-click state.
- Keep feature controls in a local `Command` enum. Route `KEY`, `PASTE` and any custom `WHEEL` behavior through the panel. Use the same `Action` for a key and a button. [Local handlers](src/dialog/dispatch.rs) can keep, close, submit or explicitly hand off to the workspace. Use `Actions::Workspace` when the handler needs the whole app. An open dialog consumes ignored actions.
- Declare `JOBS` even for idle panels. Pair the busy check with a nonblocking poll. Use `Local` for panel state, `Workspace` for jobs that can change the app, and `AfterSources` or `AfterTabs` when a job depends on that phase of the [app lifecycle](src/app/lifecycle.rs).
- Set `APPROVAL` to `None`, the active `ReviewBody` via `Review`, or a custom `Page`. Only set `can_approve` when `DRAW` actually shows the required content. [`Dialog::finish_frame`](src/dialog/approval.rs) consumes the flag. Keep the final checks for changed SQL, session and destination in the submit path.

Extend the [offline tests](src/dialog/approval/tests.rs) to check stale clicks across actions and worker completions. Try confirmation before the first draw, after scrolling or resizing, and after repainting.

## Build the manual

Edit the English Markdown files in `docs/manual`. With Python 3.11 or newer, run

```sh
python3 -m venv target/docs-env
target/docs-env/bin/python -m pip install -r requirements-docs.txt
target/docs-env/bin/zensical build --clean --strict
target/docs-env/bin/zensical serve
```

The [Pages workflow](.github/workflows/linux-pages.yml) publishes `website/` at [radverk.dev](https://radverk.dev/), the generated manual at `/docs/` and the verified Linux installer scripts at `/install` and `/preview`. Keep those paths reserved for the build. Changes to the site or manual on `main` trigger deployment. Keep demos synthetic. Each walkthrough is an ordered list of links to terminal frames with the key and action for each step.

## Build and verify a Linux release candidate

To try a build without creating a release, run [Package Linux](.github/workflows/linux-package.yml) from the Actions tab. Choose a trusted revision and optionally enter a tag matching Cargo, such as `v0.5.0`, to test the version shown by the binary. The workflow builds natively on x86-64 and ARM64 in pinned Debian 12 containers. It verifies the ELF loader, shared libraries and glibc requirements, then tests offline and full installs, including both .NET tools. The `radverk-linux-x86_64` and `radverk-linux-aarch64` artifacts are retained for 14 days.

To repeat the [channel installation test](scripts/test-linux-package.py), unpack both artifacts for the same version into one empty directory. On each architecture run `python3 scripts/test-linux-package.py /path/to/directory`. Use Python 3.9+ with `pexpect`, `pyte`, Xvfb, `xvfb-run`, xauth, xclip, `secret-tool`, the Linux keyring test dependencies and the [installer prerequisites](https://radverk.dev/docs/getting-started/#compatibility-and-requirements). This uses the local installers and downloads the pinned Microsoft dependencies. Both minimal and full installations must support both managed skills and two MCP clients paired with the TUI without Rex. The test also checks copying from the demo on a private X display, profile preservation when Secret Service is unavailable and a minimal update that keeps the profile, keyring entry and tools. The update reinstalls the same build to exercise the receipt and replacement logic.

On 2026-12-19, the ARM64 candidate built from `2c8ed78` with the [#68](https://github.com/jnordlund/radverk/issues/68) packaging changes passed minimal and full installations, replacement and synthetic profile checks in native ARM64 Docker containers on Ubuntu 22.04, Debian 12, Fedora 45, Rocky Linux 9 and Arch Linux ARM. Both SQL formatting and the DacFx self-test passed. The full channel test also passed on Debian 12 ARM64, including the demo, clipboard and keyring.

Separate ARM64 runs under QEMU on all five distributions exercised the demo and profile commands with a private X11 display and Secret Service keyring on the host. Switching from a local `0.4.1-linux.1` build to `0.4.1` and back changed the executable and preserved the profile byte for byte. These checks used locally generated channel scripts and unpublished installers. On Arch Linux ARM, `makepkg -p PKGBUILD-aarch64` produced a working CLI package. Installation, file checks and removal with `pacman` passed in the temporary filesystem.

Before tagging, check whether GitHub Pages has already deployed the candidate commit. Pages uses the commit SHA as the deployment ID. If the website or manual changed, commit those changes first, then make a separate version and changelog commit for the release. Run the full end-to-end workflow on that final commit.

To prepare a release, push a new tag matching the version in `Cargo.toml`. Use `vX.Y.Z-linux.N` for preview number N or `vX.Y.Z` for a stable release. After both runners pass the installation test, a separate job attests all ten Linux files on tag pushes. The draft job verifies the provenance of each file against the workflow, tag and commit before attaching files to a GitHub release draft. It preserves any macOS assets and refuses to replace conflicting files or change a published release. If an upload is interrupted, rerun the failed draft job to reuse the original build.

Review the draft, its channel, checksums and release notes before publishing it on GitHub. Publication triggers the [Pages workflow](.github/workflows/linux-pages.yml) for `/preview` and `/install`.

## Build and verify an Apple Silicon release candidate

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

For the distribution check, start on a clean Mac with no prior Radverk installation. Bring the trusted Developer ID build record and these test scripts. Append `--tap OWNER/NAME` with the intended GitHub tap. This mode fetches the archive over HTTPS through the tap and requires no local build or archive. Only use a trusted tap. The test grants trust to its Radverk formula in the temporary Homebrew installation. Save the command output, including warnings, and note any macOS prompts separately.

### Check a Homebrew upgrade

Use two trusted build records with different archive and executable hashes. To rehearse locally, place each archive beside its own record and run

```sh
python3 -u scripts/test-install.py --previous-candidate old/build.json --candidate new/build.json
```

The local tap uses a formula revision for two builds of the same version. A higher version works too. The test installs the older build, creates a synthetic profile once, runs `brew upgrade`, checks the new executable and profile after cleanup, then runs the Rex demo and uninstalls.

For the distribution test on a clean Apple Silicon Mac, use two Developer ID records and append `--tap OWNER/NAME --previous-tap-revision OLD_SHA`. Use the full 40-character Git commit of the trusted tap that served the older archive. The current tap tip must serve the newer build with a higher version or formula revision. Both HTTPS downloads must still be available. Save the output with both tap commits, download and installed binary SHA-256 hashes, and warnings. A local rehearsal only tests the temporary tap.

#### Distributed upgrade verified on 2026-12-19

For [#5](https://github.com/jnordlund/radverk/issues/5), the public tap served both signed Apple Silicon archives from GitHub Releases. The check used Homebrew 7.0.21 with a fresh prefix, tap, cache and home directory on an existing macOS 27.0.1 installation. A fresh macOS installation remains untested.

| Release | Tap revision | Archive SHA-256 | Installed executable SHA-256 |
| --- | --- | --- | --- |
| 0.4.0 | [096b6c6](https://github.com/jnordlund/homebrew-radverk/commit/096b6c6101aafffa066f5755de9772b013f5bd7e) | `1261dc59ceeb54d47ff902ba7fd4a8a433ab9a80bde9e420789a94970dae300e` | `aa184fe9e26a2ed2909e5b6379cbcdfb9fec39785e53640c88ce8eadc53114a4` |
| 0.4.1 | [86ff492](https://github.com/jnordlund/homebrew-radverk/commit/86ff4922f637c3d743c6b0be7837518a0463bef0) | `98a8d236548a27cc88055108f9240f00ec8ee0df9e476018a59c252544a71f57` | `83d8accb569e565c44bda7a715527eb9594c34dcfa21a3461e5e1109a2736358` |

Both signatures and `brew test` passed. After `brew upgrade` and `brew cleanup`, only 0.4.1 remained. It reported the expected version and listed the synthetic profile created with 0.4.0. The profile stayed byte-for-byte identical through uninstall. Homebrew warned about the temporary prefix. This check used the published hashes and signatures and did not run the Rex demo.

### Test SQL Server features and authentication

After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --scripts` on macOS with Docker Desktop and Rex to test object scripting, the table designer and CSV creation against a disposable database. Use `--scripts-2025` with the local `mcr.microsoft.com/mssql/server:2025-latest` image to run the same checks plus native vector queries, preview and export.

To test Kerberos without a domain, run `cargo build --locked` and `python3 -B scripts/test-kerberos.py target/debug/radverk` with Rex and the system Kerberos tools. The test uses an empty cache for its own processes. See the [domain test](https://radverk.dev/docs/connections/#verify-the-domain-identity) for a live login.

To test Entra sign-in offline, run `cargo build --locked` and `python3 -B scripts/test-entra.py target/debug/radverk` with Rex and OpenSSL (with `req -addext` support). The test runs a local HTTPS provider with temporary certificates and a simulated Azure CLI. See the [Azure SQL smoke test](https://radverk.dev/docs/connections/#verify-both-methods-on-a-test-database) for live verification.

To test local containers, run `cargo build --locked` and, after accepting the SQL Server Developer license, `ACCEPT_EULA=Y python3 -B scripts/test-docker.py target/debug/radverk`. Use Rex and a local test daemon with no Radverk containers. The [lifecycle test](scripts/test-docker.py) exercises both images, checks SQL logins and data after restart, cancels removal and verifies both volume choices. It removes its fixtures, including the retained test volume.

To test an SDK-style SQL project on macOS, use Rex, Docker Desktop, the .NET 10 SDK and NuGet access for Microsoft.Build.Sql 2.4.0. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --project`. The test repairs a view, analyzes the project and publishes to a disposable database after review.

To test DACPAC export, comparison, publishing and live schema comparisons on macOS, use Docker Desktop, Rex and the .NET 10 SDK. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 -B scripts/test-mssql.py --dacpac`. This builds the client and helper and checks that comparisons leave the synthetic databases unchanged. It also creates and updates a disposable target, repeats the deployment and checks cancellation, stale reviews and blocked destructive changes.

To exercise BACPAC export and import against a disposable local SQL Server, use Docker Desktop, Rex, the .NET 10 SDK for test fixture creation and an installed 0.5.0 build. After accepting the SQL Server Developer license, run `ACCEPT_EULA=Y python3 scripts/test-mssql.py --databases --binary "$(brew --prefix jnordlund/radverk/radverk)/bin/radverk"`. The test uses a temporary profile and synthetic data.

## Test the manual SQL and BACPAC setup on a clean Mac

Use the standalone 0.5.0 executable and the test runner from the [matching source](https://github.com/jnordlund/radverk/tree/v0.5.0). Install Rex, the .NET 10 SDK and the SQL Server test prerequisites listed under [Build from source and run tests](#build-from-source-and-run-tests). After accepting the SQL Server Developer license, replace the path below and run

```sh
ACCEPT_EULA=Y python3 scripts/test-mssql.py --manual-tools --binary /path/to/radverk
```

The test checks the missing-tool messages, builds both tools in a temporary home and exercises F7, F8, BACPAC export and import, and DACPAC schema comparison against a disposable SQL Server. The private test home links to your macOS Keychains directory for the temporary profile and can reuse the NuGet package cache. The test removes its profile and temporary files on exit. Record whether the Mac itself was clean.
