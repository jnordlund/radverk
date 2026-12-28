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

In the [database tool](database-tools.md) dialog, press `F2` or click **Diagnostics** before starting an import, export, extraction, comparison or publish review. Look for `[x]`. For a DACPAC deployment the choice carries through review and publish. You can also change it in the deployment report before confirming. Normal approval and cancellation rules still apply.

Read the details above **Activity** or in the live comparison dialog. Closing the operation clears the choice. **Check the target before retrying a failed import or publish.** Changes may already have been applied. Radverk never repeats the operation to obtain diagnostics.

Diagnostics exclude raw provider text, credentials, device codes, connection strings and rows. Other parts of your terminal can still show profile details or a sign-in challenge. Review any screenshot before sharing. Agent commands, MCP and the agent audit log never receive these diagnostics.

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

## My tab says Missing or Loading

**Save your SQL before quitting.** Radverk restores tabs, file paths, database targets and layout when you reopen a profile. The workspace excludes unsaved text and result rows. For unsaved SQL, see [optional local recovery copies](files.md#recover-a-workspace).

Files on an unresponsive network drive show **Loading** during workspace restoration. You can switch tabs and open local files while you wait. When the drive responds, untouched tabs load automatically. If you edited a waiting tab, Radverk keeps your changes as a **Draft** and asks for a path when you save. An unmounted drive normally produces **Missing** tabs. Remount the drive, choose **Restore previous workspace** in `Ctrl+P`, highlight the missing file and press `r` to retry. Use `l` to locate a moved file or `s` to skip it.

## Linux asks for my password again

See [session passwords and SSH](passwords.md#save-a-linux-password-or-connect-over-ssh) for keyring and session options.

## Copy and paste on Linux

Install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Press `y` in **Results** to copy a cell or selection. In **Query**, select SQL and press `Ctrl+C`. Paste with your terminal's paste shortcut. Without a display or clipboard helper, press `x` in **Results** to export a file.

## Entra MFA sign-in fails

For a saved profile, press `F2` in **Connections** to [check the identity and request a new code](authentication.md#manage-a-saved-sign-in). If sign-in succeeds, use `t` to check database access separately. For integrated authentication, [check the local Kerberos ticket](authentication.md#check-the-local-ticket) before testing SQL access.

Open **Connections** (`1`), press `p`, select the profile and press `e`. Check [Entra MFA settings](authentication.md#entra-mfa) and press `Ctrl+T` to try again.

- **Missing or invalid client ID** — Enter the public application GUID in **Client ID**. A saved value overrides `RADVERK_ENTRA_CLIENT_ID`. The tenant ID is a separate GUID.
- **Sign-in denied** — Check that your organization allows device sign-in and that the registration permits public client flows and has delegated Azure SQL consent in the [correct cloud](authentication.md#azure-sql-endpoints-and-clouds).
- **Account or tenant differs** — Sign in with the account named in the profile and check the directory ID. Use a private browser window if the browser keeps selecting another account.
- **Code or token expired** — Press `t` on the saved profile to get a new code. Use an interactive terminal for `radverk profile test`. Keep codes and tokens out of logs and support requests.
- **Device sign-in failed** — Synchronize your system clock. Radverk allows one minute of clock skew when validating the ID token. Check HTTPS access to the Microsoft login host for your cloud, including `/<tenant-id>/discovery/v2.0/keys` for the tenant in your profile. SQL certificate settings do not affect these checks.

## A profile could not be saved

Check write access to the settings directory and close other settings editors. On macOS, unlock Keychain and allow Radverk to save the password. On Linux, check the desktop keyring and D-Bus session or [review session-only storage](manage-connections.md#if-a-profile-fails-to-save). If another process changed the profile, reopen **Profiles** and review the current settings.

## Troubleshoot a SQL password connection

If a [password change](passwords.md#change-an-expired-sql-password) stopped partway through, check the **Server**, **Login** and **Storage** steps before retrying. Use the recovery action shown for the failed step.

If **Objects** or **Results** shows a [saved password wait](editor.md#waiting-for-a-saved-password), check the macOS Keychain prompt or unlock your Linux desktop keyring. The 60-second limit is independent of the connection and query timeouts.

- To cancel a waiting query, press `F6` in that tab. Answering a system prompt after cancellation or timeout cannot start that query.
- To recover a failed schema lookup, select the affected profile and click **Reload schema** or press `R` in navigation mode. This never repeats your SQL.
- To recover a stopped query, choose **Copy SQL to new tab** or press `D` in navigation mode. Check the target and script before running it again.
- A Rex agent cannot open a Keychain prompt. If it reports that the saved password is unavailable while Radverk is using Keychain, finish or dismiss the system prompt and retry the agent request.

After two seconds the test expands to show elapsed time and whether it is waiting for credentials or connecting. A failure immediately shows the stage when available. Press `Esc` or click **Cancel** to keep your draft, then `Ctrl+T` to retry. A system password dialog may remain open. Its late reply cannot start the cancelled login or approve a save. Adjust the connection and query timeouts separately in [Advanced settings](manage-connections.md#advanced-settings-and-review).

After a failed test in setup or **Profiles**, press `F2` for the stage and up to four SQL Server error numbers when available. The details exclude the raw driver message and connection string. The form still shows your profile settings.

| Stage | What to check |
| --- | --- |
| DNS | Check the spelling of **Server** and whether this network can resolve the name. |
| TCP refused | Check **Server**, **Port** and whether SQL Server is listening there. |
| Timeout | Check network access and firewall rules. A timeout alone does not identify the cause. |
| TLS | Check the server name and issuer. For a pin, verify the certificate and fingerprint. A handshake can also fail for other reasons. |
| Login, 18456 | Check **SQL user**, **Password** and whether the login is allowed to sign in. |
| Database, 4060 or 916 | Check **Database** and whether the login can open it. This takes priority if 18456 also appears. |

For example, if you entered the wrong database, press `F2` to check for 4060. In **Database**, press `Ctrl+U`, enter the correct name and press `Ctrl+T`. You can also press `F3` to choose an accessible database. If the login cannot access `master`, type the target database directly. You can keep the masked password in the draft. If the driver supplies no specific cause, check the target and ask the server administrator to review the failed login.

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

Click **Run**, **!** or **New** on the status bar (compact labels **R**, **!** and **N**) to see running jobs, items needing attention or unread notices. The counters stay visible with the sidebar hidden. Open **Jobs and notifications** in `Ctrl+P` for the whole list. In the list use `a` for all, `r` for running, `!` for attention and `u` for unread. Use the arrow keys to select a job. Press `Enter` or click its row to open the source. Closed tabs cannot redirect you to another query.

Press `m` to mark just the selected notice read or `Shift+M` to mark all read. Errors and pending reviews stay visible. The latest 50 query completions are kept in memory.

Use **F6 Stop** on the selected row when available. It targets that run, including a query in a different tab or an agent query. A cancellation request is not confirmation. Check the final status under **All** and inspect possible partial changes before retrying. If a row leaves the filter, select a job again before acting.

For optional desktop alerts, set **Queries · notify after** to a positive threshold and enable **Queries · system alerts** in the Session layer of Settings. Apply with `Ctrl+S`. Alerts are off on each launch and excluded from settings files. The terminal must report loss of focus. Radverk requests at most one generic completion alert per ten seconds via macOS notifications or `/usr/bin/notify-send` on Linux. No query or connection details are included. If desktop delivery is unavailable, check Jobs.

Press `d` for **Doctor**. Use `s` to include or remove system details and `t` for tool checks. Review the exact report before pressing `y` to copy. The report uses fixed labels, version and platform information and local presence checks. It excludes paths, SQL, query results, profiles, credentials and error text. Nothing is submitted. The same checks work outside the interface.

```sh
radverk doctor
radverk doctor --json
```

The system section shows the installation method and counts distinct Radverk files in absolute PATH directories. Multiple copies may explain an unexpected version. On macOS, Doctor uses Security.framework to check the current executable against an Apple signing anchor offline. A local or ad hoc build may be unverified. This check does not establish notarization, revocation status or the identity of a particular publisher. After replacing the executable, restart before checking.

A detected helper or clipboard tool may still need configuration. These checks do not run the tools, open a keyring, log in or test a server. Use `radverk --profile doctor` for a profile named `doctor`.
