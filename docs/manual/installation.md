# Installation and updates

[Install on macOS](getting-started.md#macos) or [Linux](getting-started.md#linux). For independent checks, see [verify the installer](advanced-installation.md#verify-the-installer-before-running-it).

On Linux, Radverk uses `$XDG_CONFIG_HOME/radverk` when `XDG_CONFIG_HOME` is an absolute path. The default is `~/.config/radverk`. An explicit `RADVERK_CONFIG_DIR` takes precedence. [Keep or move existing settings](manage-connections.md#choose-a-settings-directory).

For builds that include `radverk.lua`, you can [connect a local agent in Rex on macOS or Linux](rex.md#set-up-the-plugin). You can also [install the agent skill](agent-skill.md) on either platform. Both steps are optional.

## Download size and minimal installation

The installer downloads a private .NET 10 runtime for your processor and [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) from Microsoft, plus XELite and System.IO.Hashing for offline event files. It checks all four downloads and tests both tools before installation. Allow about 116 MiB of extra downloads and 260 MiB of disk space. No system .NET SDK is required. On minimal systems, install the C++ runtime, zlib and the distribution's ICU and OpenSSL libraries.

| Distribution | ICU | OpenSSL |
| --- | --- | --- |
| Ubuntu and Debian | `libicu` followed by the ICU major version | `libssl3` or `libssl3t64` |
| Fedora and Rocky Linux | `libicu` | `openssl-libs` |
| Arch Linux and Arch Linux ARM | `icu` | `openssl` |

To skip the extra downloads and leave existing tools in place, run

```sh
curl -fsSL https://radverk.dev/install | sh -s -- --minimal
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

Before upgrading, close Radverk and its MCP servers. Make a private copy of the entire [settings directory](manage-connections.md#choose-a-settings-directory), including `config.toml` and `interface.json`. Keep the old executable with its matching helpers. The backup does not include credentials in the system keyring.

Radverk 0.8.1 can reject newer profiles with `Invalid Radverk config.toml`. It does not understand `[profiles.editor]` or the macOS `session_only` field, even when explicitly set to `false`. **Do not remove these fields to make the file load.** That can change the password policy or discard a read-only restriction.

1. Close Radverk and its MCP servers. Move the entire newer settings directory to a separate private location. Keep it intact, including any changes made since the upgrade.
2. Copy the pre-upgrade backup into the now vacant location. Never merge the two directories. If you have no matching backup, keep using the newer version until you can reconstruct the required settings safely.
3. Switch back to the old executable and helpers. Check `radverk --version` and `radverk profile list` before connecting. Verify the target, credential policy and permissions independently. A restored profile can refer to an outdated keyring entry. Use a restricted database login to enforce read-only access.
4. To return to the newer version, close both clients and servers, preserve any changes made during rollback separately and restore a copy of the newer directory with its matching executable and helpers.

### Update the installation

**Linux** — Run the [Linux installation command](getting-started.md#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

```sh
curl -fsSL https://radverk.dev/preview | sh
```

Check the installed version with `radverk --version` or `radverk -V`. A preview can be older than the stable release.

If the installer finds an unfamiliar or modified binary, inspect `~/.local/bin/radverk` first. To replace it deliberately, change the end of the command to `| sh -s -- --replace`. To uninstall, run `rm -f ~/.local/bin/radverk ~/.local/share/radverk/installed.sha256`.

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

Linux builds target **x86-64** and **ARM64** on Ubuntu, Debian, Fedora, Rocky Linux and Arch Linux (including Arch Linux ARM). Both builds require glibc 2.34 or newer, the GCC runtime and system CA certificates. The CLI links OpenSSL statically. The installer uses curl, gzip and GNU coreutils. Alpine and other musl systems are unsupported.

For [clipboard access](troubleshooting.md#copy-and-paste-on-linux), install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Saving passwords requires an unlocked [Secret Service keyring](passwords.md#save-a-linux-password-or-connect-over-ssh). [Local SQL Server containers](docker.md#run-sql-server-locally-with-docker) require Docker with Linux amd64 emulation on ARM64. Connecting to a remote SQL Server needs no emulation.

macOS packages require **Apple Silicon**. There are no release packages for Intel Macs or Windows.

On Omarchy, use the [Linux command](getting-started.md#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.

## About and updates

Search for **About and updates** with `Ctrl+P`. Read the running version, platform, installation hint and bundled release notes offline. Use the arrow keys, page keys or mouse wheel to browse history. Local development builds can share a version number with a release.

Press `c` or click **Check stable version** to contact the public GitHub Releases API. For a detected Homebrew installation this also reads the public tap formula. No profile, query or report is sent. The check never installs anything. A newer stable version can precede the formula. Check `brew info jnordlund/radverk/radverk` before upgrading. If the running file was replaced, restart and verify `radverk --version`. On Linux keep your choice of minimal installation or `--with-tools`.
