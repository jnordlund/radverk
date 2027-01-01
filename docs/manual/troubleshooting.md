# Troubleshooting

## Diagnose one operation

Diagnostics start off. When a supported operation fails, opt in to see **Stage** (where it failed), **Code** (a recognized error or status) and **Next** (what to check). If Radverk cannot classify a failure, you may see only the usual message or a helper exit code.

### Test a saved connection

Press `1`, then `p` and select a saved Microsoft Entra ID or Kerberos profile. Click **Test with diagnostics** or press `d`. This starts a **new connection test**, even in the demo. Press `t` for a normal test. Neither choice changes the saved profile.

**Kerberos profile required** · **Try it yourself** — Use a test profile with an expired ticket. Compare a normal test with the stage and next action under diagnostics.

<div class="walkthrough">
<ol>
  <li><a href="assets/diagnostics-0.webp"><kbd>t</kbd> Test with an empty Kerberos ticket cache</a></li>
  <li><a href="assets/diagnostics-1.webp"><kbd>d</kbd> Read Stage, Code and Next for the new Kerberos test</a></li>
</ol>
</div>

In an interactive terminal, replace `lab` with the profile name and run

```sh
radverk profile test lab --diagnostics
```

All three standard streams must be attached to a terminal. A Kerberos cache failure points you to `klist`. For an Entra error such as [AADSTS53003](https://learn.microsoft.com/en-us/entra/identity-platform/reference-error-codes), ask your administrator to check Conditional Access.

### Check a package or schema comparison

Before a [package or schema operation](database-tools.md), press `F2` (**Diagnostics**) and check for `[x]`. Read details above **Activity** or in live comparison. DACPAC review carries the choice through publication unless changed in the report. Closing clears it.

**Check the server before retrying an import or publish.** Changes may already exist. Diagnostics never repeat the operation. They omit provider text, credentials, codes, connection strings and rows and stay outside agent tools and audit logs. Review screenshots for sensitive details elsewhere.

## The terminal cannot find radverk

On Linux try `~/.local/bin/radverk --version` and add `~/.local/bin` to your shell's `PATH`. On macOS check `brew list --versions radverk`. Follow the [installation instructions](getting-started.md) for your system.

## A shortcut types a character or does nothing

Close any open dialog or suggestion list with `Esc`. Leave text input before using `1`–`5` to focus a panel. Press `?` for commands available in this context. On a keyboard with media controls, try holding `Fn` with a function key. You can also click **Commands**.

## Find a command by name

If your keyboard intercepts `F1`, open **Commands** with `Ctrl+P` or a click. Search for `layout` to resize the editor.

**Offline demo** · **Try it yourself** — Open Commands and change Query height by one row. Press r to reset the layout.

<div class="walkthrough">
<ol>
  <li><a href="assets/palette-1.webp"><kbd>Ctrl+P</kbd> Open the command palette</a></li>
  <li><a href="assets/palette-2.webp"><kbd>layout</kbd> Find layout actions</a></li>
  <li><a href="assets/palette-3.webp"><kbd>Enter</kbd> Choose Adjust panel layout to open Panel layout</a></li>
  <li><a href="assets/palette-4.webp"><kbd>↓</kbd> Select Query height</a></li>
  <li><a href="assets/palette-5.webp"><kbd>→</kbd> Give the editor one more row</a></li>
</ol>
</div>

Press `Esc` to return to the workspace. Use `r` inside the layout dialog to restore the default sizes, Auto and an unpinned sidebar. See [workspace search](shortcuts.md#search-the-workspace) for search prefixes and the context menu.

## A feature is missing

Check [your version](index.md#which-version-am-i-using). If **SIMULATED** appears, [open a profile](connections.md). Demo results use fixed sample data. For an empty or partial result on a live connection, check **Messages** with `5` then `m`, the active tab's database and any [filters](results.md).

## Settings failed to load

For a `config.toml` error, open the file in your [settings directory](manage-connections.md#choose-a-settings-directory) and check the reported line and column. For a missing field, check the indicated section. Correct the file and run `radverk profile list` to verify it. Radverk leaves the file unchanged.

**Permission denied. Cannot read interface settings.** Check read access to `interface.json` in the same directory. Your SQL file can still open.

## My tab says Missing or Loading

**Save your SQL before quitting.** Radverk restores tabs, file paths, database targets and layout when you reopen a profile. The workspace excludes unsaved text and result rows. For unsaved SQL, see [optional local recovery copies](files.md#recover-a-workspace).

Files on an unresponsive network drive show **Loading** during workspace restoration. You can switch tabs and open local files while you wait. When the drive responds, untouched tabs load automatically. If you edited a waiting tab, Radverk keeps your changes as a **Draft** and asks for a path when you save. An unmounted drive normally produces **Missing** tabs. Remount the drive, choose **Restore previous workspace** in `Ctrl+P`, highlight the missing file and press `r` to retry. Use `l` to locate a moved file or `s` to skip it.

## Linux asks for my password again

See [session passwords and SSH](passwords.md#save-a-linux-password-or-connect-over-ssh) for keyring and session options.

## Copy and paste on Linux

Install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Press `y` in **Results** to copy a cell or selection. In **Query**, select SQL and press `Ctrl+C`. Paste with your terminal's paste shortcut. Without a display or clipboard helper, press `x` in **Results** to export a file.

When both displays are configured, Radverk prefers Wayland. If the Wayland socket is missing or refuses connections, Radverk uses X11. Once a clipboard helper starts, Radverk never retries the copy on another display.

## Entra MFA sign-in fails

In **Connections**, press `F2` to [check identity](authentication.md#manage-a-saved-sign-in), then `t` to test database access. To edit, press `p`, select the profile, press `e` and review [Entra settings](authentication.md#entra-mfa). Retry with `Ctrl+T`. For integrated authentication check the [Kerberos ticket](authentication.md#check-the-local-ticket).

| Symptom | Action |
| --- | --- |
| Invalid client ID | Enter the public application GUID, distinct from the tenant ID. A saved value overrides `RADVERK_ENTRA_CLIENT_ID`. |
| Sign-in denied | Check device sign-in policy, public client flows and delegated Azure SQL consent in the [correct cloud](authentication.md#azure-sql-endpoints-and-clouds). |
| Account or tenant mismatch | Verify the directory and account. Try a private window. |
| Expired code | Press `t` for a new code. Run `radverk profile test` interactively. Keep codes and tokens private. |
| Device sign-in failed | Sync the clock (one minute tolerance). Check HTTPS access to the cloud login host and `/<tenant-id>/discovery/v2.0/keys`. SQL certificate settings are separate. |

## A profile could not be saved

Check directory write access, unlock Keychain or Secret Service and close competing editors. Reopen Profiles after concurrent edits. [Review recovery and Linux session-only storage](manage-connections.md#if-a-profile-fails-to-save).

## Troubleshoot a SQL password connection

For an interrupted [password change](passwords.md#change-an-expired-sql-password), check Server, Login and Storage before retrying. For a [saved password wait](editor.md#waiting-for-a-saved-password), resolve the macOS prompt or unlock the Linux keyring. Its 60-second limit is independent of [connection and query timeouts](manage-connections.md#advanced-settings-and-review).

- **Query waiting** — `F6` cancels in that tab. Late replies cannot start a cancelled query. Use `D` to copy stopped SQL to a new tab. Verify the target before rerunning.
- **Schema unavailable** — Select the profile and press `R` to reload schema only.
- **Rex cannot read credentials** — Agents cannot prompt. Resolve the system prompt yourself, then retry.
- **Connection test** — After two seconds, check whether it is waiting for credentials or connecting. `Esc` keeps the draft. A late reply cannot start that login or approve a save. Retry with `Ctrl+T`.

After failure, `F2` in setup or Profiles shows the stage and up to four error numbers. The form still displays profile details.

| Stage | What to check |
| --- | --- |
| DNS | Check the spelling of **Server** and whether this network can resolve the name. |
| TCP refused | Check **Server**, **Port** and whether SQL Server is listening there. |
| Timeout | Check network access and firewall rules. A timeout alone does not identify the cause. |
| TLS | Check the server name and issuer. For a pin, verify the certificate and fingerprint. A handshake can also fail for other reasons. |
| Login, 18456 | Check **SQL user**, **Password** and whether the login is allowed to sign in. |
| Database, 4060 or 916 | Check **Database** and whether the login can open it. This takes priority if 18456 also appears. |

For 4060, clear **Database** with `Ctrl+U` and enter the correct name or choose one with `F3`. Type it directly if `master` is inaccessible. Retry with `Ctrl+T`. Ask the administrator to review unexplained rejections.

## Resolve a certificate error

For a LAN or VM server with a self-signed certificate or an internal issuer, [pin the server certificate](passwords.md#pin-a-server-certificate). Use `radverk profile list` to check the path and SHA-256 fingerprint.

- **Cannot read server certificate** — Check the absolute path and file permissions for the user running Radverk. Restore the original public certificate if it was moved.
- **File changed or server certificate mismatch** — Verify the server address, port and new fingerprint with the administrator. Check for certificate rotation or a different server behind a load balancer. Update the profile only after verifying the replacement. Supplying the issuing CA instead of the server certificate also causes a mismatch.
- **Expired or not yet valid** — Check the system clock and the certificate dates. Obtain a valid replacement from the administrator.
- **DacFx certificate errors** — Install the [matching helper](database-tools.md#certificate-pins) and test the SQL login profile. For a live comparison, check both profiles. If the server certificate changed, [verify and update the pin](passwords.md#rotate-a-pinned-certificate). Keep **Skip verification** off.

## Connect to a local SQL Server with a self-signed certificate

Prefer a trusted certificate or [pin the server certificate](passwords.md#pin-a-server-certificate). For SQL password profiles, the [development exception](passwords.md#development-servers) is available on loopback for `LOCAL` and also on remote servers for `DEV`.

## SQL formatting or BACPAC tools are missing

On Linux, run the [online installer](getting-started.md#linux) without `--minimal` to add both tools. On macOS, [upgrade with Homebrew](installation.md#update-or-uninstall). For source builds and manual installs, see the [optional tool setup](advanced-installation.md#build-the-optional-tools).

## Agent tools or profiles are missing

See [Agent troubleshooting](agent-troubleshooting.md) for client setup, saved credentials, profile grants, pairing and uncertain proposal outcomes.

## Still stuck?

[Open an issue](https://github.com/jnordlund/radverk/issues) with your version, operating system, terminal, steps and expected result. Reproduce with synthetic data. Remove credentials, private hostnames and query results before sharing logs.

## Jobs and notifications

Choose **Ctrl+P → Jobs and notifications** or click **Run**, **!** or **New** (compact **R**, **!**, **N**). The latest 50 query completions stay in memory.

- Filter with `a` (all), `r` (running), `!` (attention) or `u` (unread). Select with arrows and press `Enter` or click to open the source.
- `m` marks one read, `Shift+M` all. Errors and pending reviews remain visible.
- **F6 Stop** targets the selected run, even in another tab or agent session. Reselect if filtering removes it. Check the final outcome under **All** and inspect partial changes before retrying.
- For desktop alerts, set **Queries · notify after** above zero and enable **Queries · system alerts** in Session settings. Apply with `Ctrl+S`. Alerts require focus reporting and macOS notifications or Linux `/usr/bin/notify-send`. They omit query details, fire at most once per ten seconds and reset on launch.

Press `d` for **Doctor**, `s` for system details and `t` for tool checks. Review before copying with `y`. Reports omit paths, SQL, results, profiles, credentials and errors. Nothing is submitted.

```sh
radverk doctor
radverk doctor --json
```

Check for multiple installations on PATH. Restart after replacing the executable. On macOS, the offline signing check uses an Apple anchor. It cannot verify notarization, revocation or a specific publisher. Local builds may appear unverified.

A detected helper or clipboard tool may still need configuration. These checks do not run the tools, open a keyring, log in or test a server. Use `radverk --profile doctor` for a profile named `doctor`.
