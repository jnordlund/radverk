# Linux feasibility

Radverk already builds and runs the demo on x86-64 Linux. Keep one Rust application and the existing .NET helpers. The first milestone for real queries is a way to supply SQL passwords on Linux. No Linux release is available yet.

## What works today

Tested revision `de5b980` on Ubuntu 26.04.1 LTS, x86-64, with Rust 1.100.1, GCC 15 and OpenSSL 3.5.5. The source and lockfiles were unchanged.

| Check | Result |
| --- | --- |
| Formatting, Clippy and Rust tests | 157 passed, 40 ignored by default, no failures or lint errors |
| Demo in a Linux pseudoterminal | Entered SQL with Unicode paste, discarded edits and restored the original terminal settings |
| Rex 1.0.2-snapshot.3365, isolated server | Mouse selection, resizing, row inspector, keyboard input and terminal restoration passed with and without the SQL helper |
| .NET SDK 10.0.405 | Both helpers restored from their lockfiles and published. The ScriptDom integration test passed separately. F7 and F8 worked in the demo. The DacFx self-test initialized the provider offline |
| Synthetic profile | `profile list` worked. `profile test` returned `Radverk requires macOS Keychain.` before connecting |

These checks do not cover a live SQL connection, certificate validation, package transfers or a desktop clipboard. The demo always returns synthetic rows.

## Reproduce the baseline

Use stable Rust with rustfmt and Clippy. On Ubuntu, install `build-essential`, `pkg-config` and `libssl-dev`. The Linux build of `mssql-tds` links OpenSSL. Run from the checkout in a terminal at least 80 columns wide and 24 rows tall.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

With Rex installed, run `python3 scripts/test-terminal.py --installed-demo target/debug/radverk`. Use a Rex server where the test can resize its own terminal. On the shared server the terminal stayed at 80×24 after a request for 120×34, even with just a shell running.

For optional tools, use the two `dotnet restore` and `dotnet publish` pairs in the [manual setup](README.md#manual-installation-and-development) from this same checkout. Then run

```sh
cargo test --locked --bin radverk -- --ignored --exact sql_tools::tests::scriptdom_boundaries_and_formatting
"$HOME/.local/share/radverk/bacpac/radverk-bacpac" --self-test
```

## Proposed first Linux version

1. **Support SQL logins over SSH and on desktops.** Start with an explicit session-only password option. Prompt once before entering raw terminal mode and reuse the secret in memory for that profile's workers. Bind it to [`Profile::account()`](src/storage.rs), which includes the profile ID, host, port and user. Cover metadata, query tabs, connection tests and the [DacFx helper](src/db/provision.rs). Keep passwords out of arguments, environment variables, logs and configuration. Keep existing TLS requirements.
2. **Add persistent desktop credentials.** Implement the Linux [vault](src/storage.rs) with [Secret Service over D-Bus](https://specifications.freedesktop.org/secret-service/latest/). Evaluate the [Rust client](https://docs.rs/secret-service/latest/secret_service/) with an isolated keyring. Test create, read, rotation, rollback on settings failure, deletion, locked keyrings and missing services. Explain unavailable storage in the CLI and profile dialogs. Keep session-only login available without a desktop.
3. **Make copying optional.** Replace the unconditional `pbcopy` in [transfer.rs](src/transfer.rs) with a platform choice. Send the existing stream to [`wl-copy`](https://github.com/bugaevc/wl-clipboard) on Wayland or [`xclip -selection clipboard`](https://github.com/astrand/xclip) on X11. With neither available, show a clear message and keep file export usable.
4. **Verify before packaging.** Add Ubuntu to [CI](.github/workflows/ci.yml). Adapt the [SQL runner](scripts/test-mssql.py) for a local Docker Engine socket and Linux timing tools. It currently assumes the `desktop-linux` context and BSD `time -l`. Verify TLS rejection, queries, cancellation, session isolation and BACPAC/DACPAC operations against a disposable SQL Server.
5. **Ship a Linux archive first.** Target `x86_64-unknown-linux-gnu` with a documented glibc and OpenSSL baseline. Test on a clean machine, include license notices and a checksum, and keep .NET tools optional. The existing [archive verifier](scripts/install_archive.py) is specific to signed Apple Silicon builds.
