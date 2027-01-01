# Installation and updates

[Install on macOS](getting-started.md#macos) or [Linux](getting-started.md#linux). For independent checks, see [verify the installer](advanced-installation.md#verify-the-installer-before-running-it).

[Find or move your settings](manage-connections.md#choose-a-settings-directory) before switching installations.

Optional setup for agents includes [Rex Blocks](rex.md#set-up-the-plugin) and the [Radverk skill](agent-skill.md).

## Download size and minimal installation

Allow about 116 MiB of downloads and 260 MiB on disk for formatting, [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) and event tools. The installer verifies the downloads and includes a private .NET 10 runtime. No system SDK is needed. Minimal Linux systems also need the C++ runtime, zlib, ICU and OpenSSL.

| Distribution | ICU | OpenSSL |
| --- | --- | --- |
| Ubuntu and Debian | `libicu` followed by the ICU major version | `libssl3` or `libssl3t64` |
| Fedora and Rocky Linux | `libicu` | `openssl-libs` |
| Arch Linux and Arch Linux ARM | `icu` | `openssl` |

To skip the extra downloads and leave existing tools in place, run

```sh
sh -c 'script=$(curl -fsSL https://radverk.dev/install) && sh -c "$script" -- --minimal'
```

## Install offline

Download the files for your platform from the [latest release](https://github.com/jnordlund/radverk/releases/latest).

### Linux installer

On a Linux machine with the same processor architecture as the destination, [download and verify the installer](advanced-installation.md#verify-the-installer-before-running-it) while online. Skip the final `sh "$installer" --with-tools` line. Copy the verified file to the destination and run `sh radverk-linux.sh` for x86-64 or `sh radverk-linux-aarch64.sh` for ARM64.

Add `--replace` to update an existing installation. If you have internet access, add `--with-tools` before `--replace` to download the .NET runtime and tools.

### macOS archive

Download the archive ending in `-aarch64-apple-darwin.tar.gz` and its `.sha256` file into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-*-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-*-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Check that the printed version matches the release. Run `./radverk` and choose **Try the demo** if prompted. Queries and table previews work without any additional tools.

## Update or uninstall

### Before upgrading or rolling back

**Back up first.** Close Radverk and its MCP servers. Copy the entire [settings directory](manage-connections.md#choose-a-settings-directory) to a private location. Keep the matching executable and helpers. Keyring passwords are separate.

To roll back safely, close Radverk and MCP servers again. Preserve the current directory separately and restore the complete backup into its empty location with the matching tools. Never merge settings or remove fields to fix a load error. You could lose password or read-only restrictions. Without a matching backup, stay on the current installation.

Check `radverk --version` and `radverk profile list` before reconnecting. Verify targets, credentials and permissions. Enforce read-only access with a restricted SQL login.

### Update the installation

**Linux** — Run the [Linux installation command](getting-started.md#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

```sh
sh -c 'script=$(curl -fsSL https://radverk.dev/preview) && sh -c "$script"'
```

The preview installer stops if the preview is older than your managed installation. Older versions may be unable to open newer profiles. To downgrade deliberately, [back up your settings](#before-upgrading-or-rolling-back) and change `sh -c "$script"` to `sh -c "$script" -- --allow-downgrade` inside the single quotes. Check `radverk --version` and `radverk profile list` before connecting.

The web installer waits for other updates to finish. It reports success after installing the executable, requested tools and checksum receipt. If you see a permission error, check that you can write to `~/.local/bin`, `~/.local/share/radverk` and, for tools, `~/.local/libexec`.

If the installer finds an unfamiliar or modified binary, inspect `~/.local/bin/radverk` first. To replace it deliberately, change `sh -c "$script"` to `sh -c "$script" -- --replace` inside the single quotes. To uninstall, run `rm -f ~/.local/bin/radverk ~/.local/share/radverk/installed.sha256`.

To also remove the private runtime and tools installed by Radverk, run

```sh
tools="$HOME/.local/libexec/radverk"
if [ -f "$tools/.radverk-managed" ]; then rm -rf -- "$tools"; fi
```

**macOS** — Update with Homebrew.

```sh
brew update
brew upgrade jnordlund/radverk/radverk
radverk --version
```

To uninstall, run `brew uninstall jnordlund/radverk/radverk`.

Both uninstall methods keep your profiles and saved passwords. To delete a profile and its saved password, run `radverk profile remove lab` before uninstalling.

## Compatibility and requirements

Linux builds target **x86-64** and **ARM64** on Ubuntu, Debian, Fedora, Rocky Linux and Arch Linux (including Arch Linux ARM). Both builds require glibc 2.34 or newer, the GCC runtime and system CA certificates. The CLI links OpenSSL statically. The installer uses curl, gzip, GNU coreutils and `flock` from util-linux. Alpine and other musl systems are unsupported.

For [clipboard access](troubleshooting.md#copy-and-paste-on-linux), install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Saving passwords requires an unlocked [Secret Service keyring](passwords.md#save-a-linux-password-or-connect-over-ssh). [Local SQL Server containers](docker.md#run-sql-server-locally-with-docker) require Docker with Linux amd64 emulation on ARM64. Connecting to a remote SQL Server needs no emulation.

macOS packages require **Apple Silicon**. There are no release packages for Intel Macs or Windows.

On Omarchy, use the [Linux command](getting-started.md#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.

## About and updates

Search for **About and updates** with `Ctrl+P`. Read the running version, platform, installation hint and bundled release notes offline. Use the arrow keys, page keys or mouse wheel to browse history. Local development builds can share a version number with a release.

Press `c` or click **Check stable version** to contact the public GitHub Releases API. For a detected Homebrew installation this also reads the public tap formula. No profile, query or report is sent. The check never installs anything. A newer stable version can precede the formula. Check `brew info jnordlund/radverk/radverk` before upgrading. If the running file was replaced, restart and verify `radverk --version`. On Linux keep your choice of minimal installation or `--with-tools`.
