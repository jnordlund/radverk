# Getting started

Use a terminal at least 80 columns wide and 24 rows tall.

## macOS

On an Apple Silicon Mac with [Homebrew](https://brew.sh/), run

```sh
brew install jnordlund/radverk/radverk
```

Homebrew includes the SQL formatting and BACPAC/DACPAC tools and downloads their .NET runtime.

## Linux

On x86-64 Linux with glibc 2.34 or newer, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
```

This installs the latest stable Linux release in `~/.local/bin` without `sudo`. It includes SQL formatting and BACPAC/DACPAC tools. The tools require tar, ICU and either unzip or Python 3.

If you installed a preview, run the same command to switch to stable. Your profiles are preserved.

## Start the demo

Run `radverk`. If your Linux shell can't find it, run `~/.local/bin/radverk`.

Double-click a table in **Objects** to open a tab with its SQL and up to 100 rows. Click a cell and press `Enter` to inspect the row, or drag across cells and press `y` to copy them. Press `Esc`, then `q` to quit.

The demo uses sample rows even if you change the SQL. Profile changes and connection tests are real.

When you see **SIMULATED**, try the [five-panel tour](index.md). To work with real data, [create a profile](connections.md) and [run a query](editor.md).

## Switch between query tabs

The demo opens with three SQL files. Select `queue.sql` in **Queries** and give the editor the full terminal. Switching tabs leaves the other files open.

<div class="walkthrough">
<ol>
  <li><a href="assets/tabs-1.webp"><kbd>3</kbd> Focus Queries</a></li>
  <li><a href="assets/tabs-2.webp"><kbd>↓</kbd> Select queue.sql</a></li>
  <li><a href="assets/tabs-3.webp"><kbd>Enter</kbd> Switch to the Queue tab</a></li>
  <li><a href="assets/tabs-4.webp"><kbd>4</kbd> Focus the SQL editor</a></li>
  <li><a href="assets/tabs-5.webp"><kbd>z</kbd> Maximize Query</a></li>
</ol>
</div>

Press `z` again to restore the panels. Press `Esc` then `q` to quit.

## Download size and minimal installation

The installer downloads a private .NET 10 runtime and [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) from Microsoft, plus XELite and System.IO.Hashing for offline event files. It checks all four downloads and tests both tools before installation. Allow about 116 MiB of extra downloads and 260 MiB of disk space. No system .NET SDK is required. Minimal systems may need the ICU runtime package (`libicu70` on Ubuntu 22.04, `libicu72` on Debian 12, `libicu` on Fedora 45 and Rocky Linux 9, or `icu` on Arch).

To skip the extra downloads and leave existing tools in place, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh -s -- --minimal
```

For [offline installation](https://github.com/jnordlund/radverk#manual-installation-and-development), download the standalone script.

## Verify the installer before running it

GitHub Actions signs a Sigstore attestation for the Linux release files. The [Pages workflow](https://github.com/jnordlund/radverk/blob/main/.github/workflows/linux-pages.yml) verifies the installer before deployment. The one-line command trusts the script served by GitHub Pages and checks the installer's SHA-256 locally.

To verify the build independently, use a recent [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) in an empty directory. This example checks the repository, workflow and tag for Linux 0.4.1. The release notes also pin the exact source commit.

```sh
tag=v0.4.1
gh release download "$tag" --repo jnordlund/radverk --pattern radverk-linux.sh &&
gh attestation verify radverk-linux.sh --repo jnordlund/radverk \
  --signer-workflow jnordlund/radverk/.github/workflows/linux-package.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners &&
sh radverk-linux.sh --with-tools
```

Omit `--with-tools` for the CLI alone. The installer pins a separate checksum for each tool download.

## Update or uninstall

**Linux** — Run the [Linux installation command](#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

```sh
curl -fsSL https://jnordlund.github.io/radverk/preview | sh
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

[Radverk 0.4.1](https://github.com/jnordlund/radverk/releases/tag/v0.4.1) is available for **Apple Silicon (arm64)** and **x86-64 Linux**. The Linux build requires x86-64, glibc 2.34 or newer, the GCC runtime and system CA certificates. The installer uses curl, gzip and coreutils. There are no release packages for Intel Macs or Windows.

On Omarchy, use the [Linux command](#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.
