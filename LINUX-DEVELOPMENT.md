# Linux development and testing

For the one-command installer, see [Radverk on Linux](LINUX.md).

## Build the Linux packages

Use an x86-64 Debian 12 build environment with stable Rust, Python 3, `build-essential`, `binutils`, `pkg-config` and `libssl-dev`. Run from the checkout

```sh
python3 scripts/package-linux.py --tag v0.1.1-linux.3
```

Use the exact tag you plan to publish. The base version must match Cargo. Both `--version` and `-V` print the tag without the leading `v`. Omit `--tag` for a local build with the plain Cargo version.

The [builder](scripts/package-linux.py) writes the standalone installer, a checked archive with license notices, a SHA-256 file and a matching `PKGBUILD` to `target/linux/`. The installer embeds the archive and checks its SHA-256 digest and executable version before installation. The builder pipes the installer to `sh` in a temporary home and compares the installed binary with the original. It links OpenSSL statically so the host can use a different major version. **Rebuild the packages for OpenSSL security updates.** Normal Cargo builds still use the system OpenSSL libraries.

To try the curl command with your own build, run this from the checkout

```sh
curl -fsSL "file://$PWD/target/linux/radverk-linux.sh" | sh
```

To produce the pacman package, copy the archive, its checksum and the `PKGBUILD` into a clean directory on an x86-64 Arch system with `base-devel`. Run as a regular user

```sh
makepkg --clean
sha256sum radverk-bin-*.pkg.tar.zst > "$(basename radverk-bin-*.pkg.tar.zst).sha256"
```

## Publish a Linux release

Create a draft GitHub release from the commit you built. Use the same tag you passed to the builder, attach `target/linux/radverk-linux.sh` and wait for the upload to finish before publishing. Mark test builds as prereleases. Publish via the GitHub UI or an authenticated maintainer's CLI so the release event triggers GitHub Actions. The [Pages workflow](.github/workflows/linux-pages.yml) checks the installed version against the release tag before deployment.

The workflow selects the most recently published release containing `radverk-linux.sh`, including prereleases. It pins the tag and GitHub's SHA-256 digest in the [download script](scripts/install-latest.sh.in), checks the installation in a temporary home and deploys [the install URL](https://jnordlund.github.io/radverk/install). A missing digest or failed test blocks deployment. The digest checks the download and does not provide a release signature.

The `github-pages` environment allows the `linux-support` and `main` branches and `v*` tags. Changes to the Pages workflow, generator, template or tests on either branch run verification. Deployment runs on release and checks the public download against the verified script. To refresh Pages separately, include `[refresh-pages]` in the commit message for a Pages change. Use a separate commit for the next release because Pages identifies deployments by commit SHA. Run `python3 scripts/test-linux-pages.py` for offline tests.

## Install the packages manually

The x86-64 archive and the Arch package contain the same terminal application. It needs glibc 2.34 or later, the GCC runtime and system CA certificates for trusted connections. The optional [SQL and database package helpers](README.md#manual-installation-and-development) are installed separately. Alpine Linux with musl and ARM64 are outside this build's targets.

### Arch Linux and Omarchy

Use the local pacman package on x86-64 [Omarchy](https://omarchy.org/manual/) or Arch Linux. In the directory containing the package and its checksum, run

```sh
sha256sum -c radverk-bin-0.1.1linux3-1-x86_64.pkg.tar.zst.sha256
sudo pacman -U ./radverk-bin-0.1.1linux3-1-x86_64.pkg.tar.zst
radverk
```

For Wayland copy support, install `wl-clipboard` if it is missing. To uninstall, run `sudo pacman -R radverk-bin`. Local builds are unsigned. Only install artifacts you built or trust.

### Other distributions

For a per-user installation on Fedora, Rocky Linux, Debian, Ubuntu or another compatible system, run

```sh
sha256sum -c radverk-0.1.1-linux.3-x86_64-unknown-linux-gnu.tar.gz
mkdir -p "$HOME/.local/bin"
tar -xzf radverk-0.1.1-linux.3-x86_64-unknown-linux-gnu.tar.gz -C "$HOME/.local/bin" radverk
"$HOME/.local/bin/radverk" --version
```

The standalone installer passed fresh install and update tests with a saved profile in isolated Arch Linux, Fedora 45, Rocky Linux 9.9 Minimal, Debian 12 and Ubuntu 22.04 environments. It uses gzip and coreutils, so it also works without tar. Run `python3 scripts/test-linux-installer.py` to check interrupted downloads, failed upgrades, duplicate installs and symlink handling.

The archive passed CLI, profile creation and removal, and interactive demo tests with Unicode input in isolated Arch Linux, Fedora 45, Rocky Linux 9.9, Debian 12 and Ubuntu 22.04 environments. The Arch package also passed installation, removal, reinstallation, Wayland copy under Sway and credential storage with GNOME Keyring. A full Omarchy desktop session with Hyprland remains unverified.

The packaged binary also passed the [live SQL profile checks](#verify-sql-server-on-linux) with each distribution's loader and runtime libraries. These checks used one isolated SQL Server 2022 instance, a temporary CA and private keyrings.

## Use a Linux profile

For a source build, run `cargo build --locked` using the [dependencies below](#reproduce-the-baseline) and use `./target/debug/radverk` in place of `radverk`. Replace the example server, database and login with your own.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
radverk profile test lab
radverk lab
```

- By default the CLI saves connection settings only. With `profile import`, you can omit the password from the ADO.NET string. Any supplied password is discarded.
- Testing and opening a profile each start a new process. Verify the server and login at the hidden prompt before entering the password. Empty input cancels the command.
- Inside Radverk, select a profile in **Connections** and press `Enter`. The first connection to another profile opens a masked password prompt. Press `Esc` to cancel or `Ctrl+U` to clear the field. If prompted while running SQL, repeat the command after entering the password.
- Press `1`, select the profile and press `u` to correct a password and refresh. This leaves existing SQL sessions and workspace IDs intact. Use **Profiles** to edit the connection itself.
- Tabs, database switches and package helpers can reuse the password for the same profile ID, server, port, user and certificate verification setting. Quitting discards session passwords.

Both session passwords and Secret Service logins have been [verified against SQL Server on Linux](#verify-sql-server-on-linux).

## Save a password in Secret Service

Use an unlocked, persistent default keyring on your desktop session bus. Radverk uses the [Rust Secret Service client](https://docs.rs/secret-service/latest/secret_service/) directly over D-Bus. GNOME Keyring was tested on Ubuntu.

For a **new profile**, append `--secret-service` and enter the password at the hidden prompt. You can also use `profile import lab DEV --secret-service` with an ADO.NET string containing a password.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader --secret-service
radverk profile list
radverk profile test lab
```

For an **existing profile**, run `radverk profile edit lab --secret-service` to save or replace the password. In the UI, press `1` then `p`, edit the profile, enter the password and set **Password storage** to **Secret Service** with Space. Review with `Ctrl+S`. Changing credentials creates a new workspace for the profile. Save open SQL first.

- **Temporary override** — Use `radverk lab --session-only` or `radverk profile test lab --session-only` if the keyring is unavailable. In Connections, `u` also overrides the password for this process. These options leave the saved password intact.
- **Stop saving** — `radverk profile edit lab --session-only` deletes the keyring entry and starts a new workspace. `profile remove lab` removes both the profile and its saved password. Unlock the keyring before changing or deleting a saved login.
- **Storage** — The configuration records `secret_service = true`. The keyring item is labeled **Radverk SQL login**. Its searchable attributes include the profile ID, host, port, user and certificate verification setting. The password goes in the item's secret.

To test persistence, rotation, rollback, locking and deletion with synthetic data, install `dbus-run-session`, `gnome-keyring-daemon` and `secret-tool`. The test uses a temporary home and private D-Bus sessions.

```sh
cargo test --locked --test secret_service -- --ignored
```

## Copy and paste

Press `y` in **Results** to copy a cell or a selection. Multiple cells use tabs between columns and newlines between rows. In **Query**, select SQL and press `Ctrl+C`. To paste into Radverk, use your terminal's paste shortcut.

| Desktop | Ubuntu package | Command Radverk uses |
| --- | --- | --- |
| Wayland | `wl-clipboard` | `wl-copy` |
| X11 | `xclip` or `xsel` | `xclip` first, then `xsel` if missing |

Radverk checks `WAYLAND_DISPLAY` first. If it is unset or empty, or `wl-copy` is missing, Radverk checks `DISPLAY` for X11. Once a helper starts, Radverk sends the selection only to that helper. A stalled copy times out after 10 seconds.

Without a display or an installed helper, copying shows a message. You can still press `x` in **Results** to export a file.

Tested with the demo in isolated Sway and Xvfb sessions. All three helpers copied a cell, a rectangular selection and multiline SQL with Unicode. The SQL remained available after closing the terminal.

## Verify SQL Server on Linux

The [integration runner](scripts/test-mssql.py) uses a local Docker Engine Unix socket, OpenSSL, Python 3 and GNU `/usr/bin/time`. Each command starts a temporary SQL Server 2022 Developer container on loopback with fresh certificates and synthetic data. The runner uses only temporary test profiles.

Use an x86-64 Linux host. The profile test also needs `python3-pexpect`, `dbus-run-session` and `gnome-keyring-daemon`. The package test builds a private copy of the helper with the .NET 10 SDK. Run the following commands only after accepting the SQL Server Developer license.

```sh
docker pull mcr.microsoft.com/mssql/server:2022-latest
ACCEPT_EULA=Y python3 scripts/test-mssql.py
ACCEPT_EULA=Y python3 scripts/test-mssql.py --profiles
ACCEPT_EULA=Y python3 scripts/test-mssql.py --catalog
ACCEPT_EULA=Y python3 scripts/test-mssql.py --packages
```

Verified on Ubuntu 26.04.1 x86-64 with SQL Server 2022 Developer 16.0.4335.5. This host had no Docker daemon. The tests ran the engine and `sqlcmd` from Microsoft's image in a private Linux namespace with only loopback networking. Docker CLI context selection was checked separately. Running the complete suite through Docker Engine remains to be verified.

| Check | Result |
| --- | --- |
| Driver and app | 25 driver tests and 7 app tests passed, including TLS rejection, million-row streams, cancellation, transactions, CSV, edits and session isolation. A separate connection verified committed rows and the alternate database. |
| Login | The CLI rejected an unknown issuer and a wrong password. A process-local test CA enabled strict TLS login with session and Secret Service passwords. A failed session override preserved the saved password. An interactive query returned the expected login, database and computed value. |
| Catalog | Three refreshes passed with 2,000 tables and 40,000 columns, including search and completion. |
| Packages | BACPAC export and import preserved Unicode rows. The DACPAC contained no table data and matched the live schema. The helper used encrypted loopback with certificate verification disabled for this fixture. |

Radverk's Microsoft driver confirmed cancellation before the first row and during streaming. In both Tiberius comparison tests, cancellation was unconfirmed and the test discarded the connection as designed. The streaming test verified that the lock was released.

[Linux CI](.github/workflows/ci.yml) runs formatting, Clippy, the default Rust tests and a private Secret Service test. Live SQL tests require explicit license acceptance and run separately.

## Initial portability checks

Tested revision `de5b980` on Ubuntu 26.04.1 LTS, x86-64, with Rust 1.100.1, GCC 15 and OpenSSL 3.5.5. The source and lockfiles were unchanged.

| Check | Result |
| --- | --- |
| Formatting, Clippy and Rust tests | 157 passed, 40 ignored by default, no failures or lint errors |
| Demo in a Linux pseudoterminal | Entered SQL with Unicode paste, discarded edits and restored the original terminal settings |
| Rex 1.0.2-snapshot.3365, isolated server | Mouse selection, resizing, row inspector, keyboard input and terminal restoration passed with and without the SQL helper |
| .NET SDK 10.0.405 | Both helpers restored from their lockfiles and published. The ScriptDom integration test passed separately. F7 and F8 worked in the demo. The DacFx self-test initialized the provider offline |
| Synthetic profile | `profile list` worked. `profile test` returned `Radverk requires macOS Keychain.` before connecting |

These initial checks predate the live SQL and clipboard tests above. The demo always returns synthetic rows.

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

Test in a full Omarchy session, run the SQL suites through a local Docker Engine and confirm the Ubuntu CI job on GitHub Actions. Linux release signing is still pending.
