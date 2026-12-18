# Linux feasibility

This branch supports session passwords on Linux, including over SSH. No desktop keyring is required. There is no Linux release package yet.

## Use a Linux profile

Build with `cargo build --locked` using the [dependencies below](#reproduce-the-baseline). Replace the example server, database and login with your own.

```sh
./target/debug/radverk profile add lab DEV sql.example.test,1433 Sample reader
./target/debug/radverk profile test lab
./target/debug/radverk lab
```

- The CLI saves connection settings only. With `profile import`, you can omit the password from the ADO.NET string. Any supplied password is discarded.
- Testing and opening a profile each start a new process. Verify the server and login at the hidden prompt before entering the password. Empty input cancels the command.
- Inside Radverk, select a profile in **Connections** and press `Enter`. The first connection to another profile opens a masked password prompt. Press `Esc` to cancel or `Ctrl+U` to clear the field. If prompted while running SQL, repeat the command after entering the password.
- Press `1`, select the profile and press `u` to correct a password and refresh. This leaves existing SQL sessions and workspace IDs intact. Use **Profiles** to edit the connection itself.
- Tabs, database switches and package helpers can reuse the password for the same profile ID, server, port, user and certificate verification setting. Quitting discards session passwords. Persistent desktop storage is planned separately.

The session flow has been tested with synthetic credentials and a local listener that rejects connections. Successful authentication against SQL Server is still unverified.

## Initial portability checks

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

## Remaining Linux work

1. **Add persistent desktop credentials.** Implement the Linux [vault](src/storage.rs) with [Secret Service over D-Bus](https://specifications.freedesktop.org/secret-service/latest/). Evaluate the [Rust client](https://docs.rs/secret-service/latest/secret_service/) with an isolated keyring. Test create, read, rotation, rollback on settings failure, deletion, locked keyrings and missing services. Explain unavailable storage in the CLI and profile dialogs. Keep session-only login available without a desktop.
2. **Make copying optional.** Replace the unconditional `pbcopy` in [transfer.rs](src/transfer.rs) with a platform choice. Send the existing stream to [`wl-copy`](https://github.com/bugaevc/wl-clipboard) on Wayland or [`xclip -selection clipboard`](https://github.com/astrand/xclip) on X11. With neither available, show a clear message and keep file export usable.
3. **Verify before packaging.** Add Ubuntu to [CI](.github/workflows/ci.yml). Adapt the [SQL runner](scripts/test-mssql.py) for a local Docker Engine socket and Linux timing tools. It currently assumes the `desktop-linux` context and BSD `time -l`. Verify TLS rejection, queries, cancellation, session isolation and BACPAC/DACPAC operations against a disposable SQL Server.
4. **Ship a Linux archive first.** Target `x86_64-unknown-linux-gnu` with a documented glibc and OpenSSL baseline. Test on a clean machine, include license notices and a checksum, and keep .NET tools optional. The existing [archive verifier](scripts/install_archive.py) is specific to signed Apple Silicon builds.
