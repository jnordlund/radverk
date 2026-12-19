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

## Download size and minimal installation

The installer downloads a private .NET 10 runtime and [SqlPackage](https://www.nuget.org/packages/Microsoft.SqlPackage/170.6.60) from Microsoft, plus XELite and System.IO.Hashing for offline event files. It checks all four downloads and tests both tools before installation. Allow about 116 MiB of extra downloads and 260 MiB of disk space. No system .NET SDK is required. Minimal systems may need the ICU runtime package (`libicu70` on Ubuntu 22.04, `libicu72` on Debian 12, `libicu` on Fedora 45 and Rocky Linux 9, or `icu` on Arch).

To skip the extra downloads and leave existing tools in place, run

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh -s -- --minimal
```

For [offline installation](https://github.com/jnordlund/radverk#manual-installation-and-development), download the standalone script.

## Verify the installer before running it

Starting with Preview 7, GitHub Actions signs a Sigstore attestation for the Linux release files. The [Pages workflow](https://github.com/jnordlund/radverk/blob/main/.github/workflows/linux-pages.yml) verifies the installer before deployment. The one-line command trusts the script served by GitHub Pages and checks the installer's SHA-256 locally.

To verify the build independently, use a recent [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify) in an empty directory. This example checks the repository, workflow and tag for Linux 0.3.0. The release notes also pin the exact source commit.

```sh
tag=v0.3.0
gh release download "$tag" --repo jnordlund/radverk --pattern radverk-linux.sh &&
gh attestation verify radverk-linux.sh --repo jnordlund/radverk \
  --signer-workflow jnordlund/radverk/.github/workflows/linux-package.yml \
  --source-ref "refs/tags/$tag" --deny-self-hosted-runners &&
sh radverk-linux.sh --with-tools
```

Omit `--with-tools` for the CLI alone. The extra .NET runtime and SqlPackage downloads use separate checksums pinned in the installer.

## Update or uninstall

**Linux** — Run the [Linux installation command](#linux) to update or switch to stable. To opt into previews, run the following command. Both channels use the same installation and profiles.

```sh
curl -fsSL https://jnordlund.github.io/radverk/preview | sh
```

Check your build with `radverk --version` or `radverk -V`. For example, `radverk 0.1.2` is the first stable Linux release and `radverk 0.1.2-linux.7` is Preview 7. Previews 1 and 2 both report `radverk 0.1.1`.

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

[Radverk 0.3.0](https://github.com/jnordlund/radverk/releases/tag/v0.3.0) is available for **Apple Silicon (arm64)** and **x86-64 Linux**. The Linux build requires x86-64, glibc 2.34 or newer, the GCC runtime and system CA certificates. The installer uses curl, gzip and coreutils. There are no release packages for Intel Macs or Windows.

| Test environment | What we verified |
| --- | --- |
| Arch Linux, Fedora 45, Rocky Linux 9.9, Debian 12 and Ubuntu 22.04 on x86-64 | Installation, updates, the interactive demo and SQL Server logins in isolated environments |
| Omarchy 4.6.1 on x86-64, Hyprland and Foot in a VM | Radverk 0.1.2 candidate demo, Wayland clipboard including Super+V, and GNOME Keyring |
| Ubuntu 26.04.1 on x86-64 | SQL Server 2022 Developer logins, queries, transactions, cancellation, BACPAC transfers and DACPAC comparison |
| macOS 27.2.1, Apple Silicon, Rex 1.0.1 | Keyboard and mouse controls, SQL logins, queries, formatting, BACPAC import and export, and DACPAC schema comparison against SQL Server 2022 Developer |
| macOS 27.2.1, Apple Silicon, Homebrew 7.0.21 | Installation from the public tap, upgrade from 0.1.0 and removal with the saved profile intact |
| macOS 15.8.3, Apple Silicon, [GitHub Actions](https://github.com/jnordlund/radverk/actions/runs/50218542909) | Build, automated tests, command-line installation and package checks |

On Omarchy, use the [Linux command](#linux). In Foot, press `y` to copy a result cell or selection and `Super+V` to paste into the SQL editor.

We tested the interactive interface in Rex. Homebrew and manual installation tests used isolated directories on an existing Mac. First launch on a fresh macOS installation remains unverified.
