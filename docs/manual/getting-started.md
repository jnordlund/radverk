# Getting started

Use a terminal at least 80 columns wide and 24 rows tall.

## macOS

On an Apple Silicon Mac with [Homebrew](https://brew.sh/), run

```sh
brew install jnordlund/radverk/radverk
```

Homebrew includes the SQL formatting and BACPAC/DACPAC tools and downloads their .NET runtime.

## Linux

On x86-64 or ARM64 Linux with glibc 2.34 or newer, run

```sh
curl -fsSL https://radverk.dev/install | sh
```

The installer detects `x86_64` or `aarch64` and installs the matching stable release in `~/.local/bin` without `sudo`. It includes SQL formatting and BACPAC/DACPAC tools. The tools require tar, ICU, OpenSSL and either unzip or Python 3.

If you installed a preview, run the same command to switch to stable. Your profiles are preserved.

On Linux, Radverk uses `$XDG_CONFIG_HOME/radverk` when `XDG_CONFIG_HOME` is an absolute path. The default is `~/.config/radverk`. An explicit `RADVERK_CONFIG_DIR` takes precedence. [Keep or move existing settings](connections.md#choose-a-settings-directory).

For builds that include `radverk.lua`, you can [connect a local agent in Rex on macOS or Linux](agent-tui.md#set-up-the-plugin). You can also [install the agent skill](agent-skill.md) on either platform. Both steps are optional.

## Start the demo

Run `radverk` (or `~/.local/bin/radverk` on Linux). With no saved profiles, **Connect to SQL Server** is highlighted. Press `↓` twice, then `Enter` to try the demo. You can also press `c` to connect, `i` to import a connection string or `d` to start the demo directly. Press `l` to manage local SQL Server containers in Docker or `F1` for help.

To connect, fill in the fields marked `*`. You can type a database name or press `F3` to [choose one after entering your login details](connections.md#connect-to-sql-server). Press `F4` for certificate settings, group and color. For an ADO.NET string, use `i` or press `F8` in the new profile form. Pasting the string fills the fields immediately without connecting. Check the target, press `Ctrl+T` to test, then `y` to **Save and open**.

With saved profiles, `radverk` shows **Open a saved profile**. Press `/` to search, then type a name, server, group, database or environment. Press `Esc` to leave search. Use `↑` and `↓` or click a row to check the environment, server and database. Press `F2` to [preview saved tabs and their databases](connections.md#open-a-saved-profile), then `Esc` to return. Right-click a row or press `F4` for profile actions. Press `Enter` or click **Open** to connect. Highlighting a row never starts sign-in. You can also add a profile (`a`), import one (`i`) or try the demo (`d`). To open `lab` directly, run `radverk lab`.

In the demo, click **Connect** or press `c` in navigation mode to choose a saved profile or set up a new one. Save or close edited tabs, finish running tasks and disconnect agents first. Radverk restores the selected profile’s workspace or starts a blank query. Demo tabs and history stay behind.

Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

When you see **SIMULATED**, try the [five-panel tour](index.md). To work with real data, [create a profile](connections.md) and [run a query](editor.md).

## Arrange the workspace

In the demo, press `Esc` to leave text input, then `2` to focus Objects. Select a table with the arrow keys. Press `0` twice to hide the sidebar and return to the same selection. While editing SQL, digits always enter text.

Open **F1 Layout**. Click a preset or press its number.

| Key | Preset | Behaviour |
| --- | --- | --- |
| `1` | Auto | Below 100 columns, give Query and Results the full width until you focus a sidebar panel. |
| `2` | Classic | Keep all five panels visible. |
| `3` | Editor | Give more height to Query. |
| `4` | Results | Give more height to Results. |
| `5` | Compact | Show the sidebar on demand at any width. |

Press `p` for **Pin sidebar** to keep it visible even in Compact. Close the dialog with `Esc`. The `0` shortcut temporarily overrides visibility and leaves the pin intact. Press `1`, `2` or `3` to bring a sidebar panel into focus.

Drag a border or choose a divider in **F1 Layout** with `↑` and `↓`, then resize with `←` and `→`. A saved workspace remembers the preset, pin and adjusted proportions on normal exit. The demo keeps them for the current session. Choosing a preset resets the Query height. Press `r` inside the dialog to reset the entire layout.

## Switch between query tabs

The demo opens with three SQL files. In **[3] Queries**, the dot marks the open tab. Move the highlight to `queue.sql`, then press `Enter`. Check the filename in **[4] Query** before maximizing the editor. Switching tabs leaves the other files open.

<div class="walkthrough">
<ol>
  <li><a href="assets/tabs-1.webp"><kbd>3</kbd> Focus Queries</a></li>
  <li><a href="assets/tabs-2.webp"><kbd>↓</kbd> Select queue.sql</a></li>
  <li><a href="assets/tabs-3.webp"><kbd>Enter</kbd> Check that queue.sql now appears in the Query header</a></li>
  <li><a href="assets/tabs-4.webp"><kbd>4</kbd> Focus the SQL editor</a></li>
  <li><a href="assets/tabs-5.webp"><kbd>z</kbd> Maximize Query</a></li>
</ol>
</div>

Press `z` again to restore the panels. Press `Esc` then `q` to quit.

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

On a Linux machine with the same processor architecture as the destination, [download and verify the installer](#verify-the-installer-before-running-it) while online. Skip the final `sh "$installer" --with-tools` line. Copy the verified file to the destination and run `sh radverk-linux.sh` for x86-64 or `sh radverk-linux-aarch64.sh` for ARM64.

Add `--replace` to update an existing installation. If you have internet access, add `--with-tools` before `--replace` to download the .NET runtime and tools.

### macOS archive

Download the archive ending in `-aarch64-apple-darwin.tar.gz` and its `.sha256` file into an empty directory. In that directory, run

```sh
shasum -a 256 -c radverk-*-aarch64-apple-darwin.tar.gz.sha256 &&
  tar -xzf radverk-*-aarch64-apple-darwin.tar.gz &&
  ./radverk --version
```

Check that the printed version matches the release. Run `./radverk` and choose **Try the demo** if prompted. Queries and table previews work without any additional tools.

## Verify the installer before running it

GitHub Actions signs a Sigstore attestation covering the Linux release files. Before deployment the [Pages workflow](https://github.com/jnordlund/radverk/blob/main/.github/workflows/linux-pages.yml) checks the checksum and build provenance of each installer against the workflow, tag and source commit. The one-line command trusts the script served by GitHub Pages and checks the installer's SHA-256 locally.

To verify the build independently, use a recent [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) in an empty directory. The following commands select the latest stable release and check its workflow, tag and source commit. To check a specific release or preview, set `tag` to its exact tag instead.

```sh
(
  set -e
  case "$(uname -sm)" in
    'Linux x86_64') installer=radverk-linux.sh ;;
    'Linux aarch64') installer=radverk-linux-aarch64.sh ;;
    *) echo 'Unsupported platform' >&2; exit 1 ;;
  esac
  repo=jnordlund/radverk
  tag=$(gh release view --repo "$repo" --json tagName --jq .tagName)
  commit=$(gh api "repos/$repo/commits/refs%2Ftags%2F$tag" --jq .sha)
  gh release download "$tag" --repo "$repo" --pattern "$installer"
  gh attestation verify "$installer" --repo "$repo" \
    --signer-workflow "$repo/.github/workflows/linux-package.yml" \
    --source-ref "refs/tags/$tag" --source-digest "$commit" --deny-self-hosted-runners
  sh "$installer" --with-tools
)
```

Omit `--with-tools` for the CLI alone. The installer pins a separate checksum for each tool download.

## Build the optional tools

Homebrew and the standard Linux installer include both tools. For a manual installation, install the [.NET 10 SDK](https://dotnet.microsoft.com/download/dotnet/10.0) and check out the source for your installed release. If you unpacked the macOS archive, use `./radverk` in the first command.

```sh
version=$(radverk --version) &&
  git clone --branch "v${version#radverk }" --depth 1 https://github.com/jnordlund/radverk.git radverk-source &&
  cd radverk-source
```

### SQL formatting and syntax checks

Build the [SQL helper](https://github.com/jnordlund/radverk/tree/main/tools/sql) for [live syntax checks, formatting and running the current statement](editor.md). It also [checks agent SQL](agent-permissions.md#how-radverk-checks-custom-sql) before `query` and `explain`. Rebuild it from the same checkout when you update Radverk.

```sh
dotnet restore tools/sql --locked-mode
dotnet publish tools/sql -c Release --no-restore -o "$HOME/.local/share/radverk/sql"
```

### BACPAC and DACPAC

Build the [DacFx helper](https://github.com/jnordlund/radverk/tree/main/tools/bacpac) for [database packages and schema comparisons](database-tools.md). With a SQL login, the matching helper enforces [certificate pins](database-tools.md#certificate-pins) for BACPAC transfers, DACPAC extraction and publishing, and schema comparisons.

```sh
dotnet restore tools/bacpac --locked-mode
dotnet publish tools/bacpac -c Release --no-restore -o "$HOME/.local/share/radverk/bacpac"
```

## Update or uninstall

### Before upgrading or rolling back

Before upgrading, close Radverk and its MCP servers. Make a private copy of the entire [settings directory](connections.md#choose-a-settings-directory), including `config.toml` and `interface.json`. Keep the old executable with its matching helpers. The backup does not include credentials in the system keyring.

Radverk 0.8.1 can reject newer profiles with `Invalid Radverk config.toml`. It does not understand `[profiles.editor]` or the macOS `session_only` field, even when explicitly set to `false`. **Do not remove these fields to make the file load.** That can change the password policy or discard a read-only restriction.

1. Close Radverk and its MCP servers. Move the entire newer settings directory to a separate private location. Keep it intact, including any changes made since the upgrade.
2. Copy the pre-upgrade backup into the now vacant location. Never merge the two directories. If you have no matching backup, keep using the newer version until you can reconstruct the required settings safely.
3. Switch back to the old executable and helpers. Check `radverk --version` and `radverk profile list` before connecting. Verify the target, credential policy and permissions independently. A restored profile can refer to an outdated keyring entry. Use a restricted database login to enforce read-only access.
4. To return to the newer version, close both clients and servers, preserve any changes made during rollback separately and restore a copy of the newer directory with its matching executable and helpers.

### Update the installation

**Linux** — Run the [Linux installation command](#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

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

For [clipboard access](troubleshooting.md#copy-and-paste-on-linux), install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Saving passwords requires an unlocked [Secret Service keyring](connections.md#save-a-linux-password-or-connect-over-ssh). [Local SQL Server containers](connections.md#run-sql-server-locally-with-docker) require Docker with Linux amd64 emulation on ARM64. Connecting to a remote SQL Server needs no emulation.

macOS packages require **Apple Silicon**. There are no release packages for Intel Macs or Windows.

On Omarchy, use the [Linux command](#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.

## Interface settings

Press `Ctrl+P`, search for **Settings** and press `Enter`. Use `/` to search, then `Enter` to finish. Use `Tab` to select **Global**, **Profile** (the active query tab’s saved profile) or **Session**. A session override applies to every tab until exit. The effective value shows its source. Session wins over Profile, then Global, then the built-in default. Explicit `RADVERK_TX_WARN_SECONDS` and `RADVERK_NOTIFY_SECONDS` environment values take precedence.

Select the transaction warning or query notification delay. Press `Enter` to cycle values, including **Off**. Press `r` to inherit again. `Ctrl+S` applies the draft. `Esc` discards it. Global and profile choices live in `interface.json` beside the profile configuration.

Use `x` to export the selected draft layer to a new JSON file. Use `i` to replace the selected layer in the draft and review before applying. Exports contain only interface preferences. They omit profile IDs, credentials, permissions, SQL and history. Unknown fields and future versions are rejected.

Under **Appearance**, choose square or rounded frames, mint or blue panel focus and normal or high contrast. High contrast strengthens text and borders while retaining environment labels and warning colors. These choices follow the same layer and preview rules as the theme. Select **Appearance · theme** and press `Enter` to preview Light or Dark across the workspace, including dialogs. Check the effective layer if another choice takes precedence. Press `Esc` to discard the preview. Select **Keys · Layout / Project** to swap `F1` and `Ctrl+B` as a pair. This keeps both actions reachable. Use `t` to inspect a key before applying the draft.

## About and updates

Search for **About and updates** with `Ctrl+P`. Read the running version, platform, installation hint and bundled release notes offline. Use the arrow keys, page keys or mouse wheel to browse history. Local development builds can share a version number with a release.

Press `c` or click **Check stable version** to contact the public GitHub Releases API. For a detected Homebrew installation this also reads the public tap formula. No profile, query or report is sent. The check never installs anything. A newer stable version can precede the formula. Check `brew info jnordlund/radverk/radverk` before upgrading. If the running file was replaced, restart and verify `radverk --version`. On Linux keep your choice of minimal installation or `--with-tools`.
