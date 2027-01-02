# Getting started

In five minutes you can install Radverk, open a table and inspect a row. The offline demo works without SQL Server. Use a terminal at least **80 × 24**.

Already installed? [Start the demo](#start-the-demo) or [connect to a test database](connections.md). For an existing installation, see [updates and rollback](installation.md#update-or-uninstall).

## macOS

On an Apple Silicon Mac with [Homebrew](https://brew.sh/), run

```sh
brew install jnordlund/radverk/radverk
```

Homebrew includes the SQL formatting and BACPAC/DACPAC tools and downloads their .NET runtime.

## Linux

On x86-64 or ARM64 Linux with glibc 2.34 or newer, run

```sh
sh -c 'script=$(curl -fsSL https://radverk.dev/install) && sh -c "$script"'
```

The command runs the installer only after curl finishes successfully. The [Linux installer](installation.md#compatibility-and-requirements) detects your processor and installs stable Radverk in `~/.local/bin` without `sudo`. It preserves profiles when switching from preview. For bundled SQL tools, install tar, ICU, OpenSSL and either unzip or Python 3.

## Start the demo

Run `radverk` (Linux fallback `~/.local/bin/radverk`). Press `d` on the welcome screen to start the demo. Follow the [guided tour](index.md) or press `2`, `v`, `↓` and `Enter` to inspect Johan Berg, **Id 2**, in **dbo.Users**. Press `Enter` again to return.

The demo simulates only the built-in queries in `active.sql`, `queue.sql`, `wide.sql` and table previews opened with `v` in **Objects**. [Try editing a query](editor.md#try-editing-in-the-demo) to see what happens with other SQL. Connection tests and profile changes are real. To connect, finish tasks, save edits, disconnect agents and press `c` in navigation mode. To quit, leave dialogs and editing with `Esc`, then press `q`.

On the welcome screen, press `c` to connect, `i` to import a connection string, `l` to manage local SQL Server containers in Docker or `F1` for help.

[Run your first live query](connections.md#your-first-query) · [Installation options](installation.md) · [Build the SQL tools](advanced-installation.md)

[Customize the interface](interface.md) · [Open a saved profile](manage-connections.md#open-a-saved-profile)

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

**Offline demo** · **Try it yourself** — Start with active.sql. Switch to queue.sql and maximize Query. Press z again to restore the panels.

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

<a class="moved" id="download-size-and-minimal-installation" href="installation.md#download-size-and-minimal-installation">Continue to Download size and minimal installation</a>

<a class="moved" id="install-offline" href="installation.md#install-offline">Continue to Install offline</a>

<a class="moved" id="linux-installer" href="installation.md#linux-installer">Continue to Linux installer</a>

<a class="moved" id="macos-archive" href="installation.md#macos-archive">Continue to macOS archive</a>

<a class="moved" id="update-or-uninstall" href="installation.md#update-or-uninstall">Continue to Update or uninstall</a>

<a class="moved" id="before-upgrading-or-rolling-back" href="installation.md#before-upgrading-or-rolling-back">Continue to Before upgrading or rolling back</a>

<a class="moved" id="update-the-installation" href="installation.md#update-the-installation">Continue to Update the installation</a>

<a class="moved" id="compatibility-and-requirements" href="installation.md#compatibility-and-requirements">Continue to Compatibility and requirements</a>

<a class="moved" id="about-and-updates" href="installation.md#about-and-updates">Continue to About and updates</a>

<a class="moved" id="verify-the-installer-before-running-it" href="advanced-installation.md#verify-the-installer-before-running-it">Continue to Verify the installer before running it</a>

<a class="moved" id="build-the-optional-tools" href="advanced-installation.md#build-the-optional-tools">Continue to Build the optional tools</a>

<a class="moved" id="sql-formatting-and-syntax-checks" href="advanced-installation.md#sql-formatting-and-syntax-checks">Continue to SQL formatting and syntax checks</a>

<a class="moved" id="bacpac-and-dacpac" href="advanced-installation.md#bacpac-and-dacpac">Continue to BACPAC and DACPAC</a>

<a class="moved" id="interface-settings" href="interface.md#interface-settings">Continue to Interface settings</a>
