# Troubleshooting

## Diagnose one operation

Diagnostics start off. When a supported operation fails, opt in to see **Stage** (where it failed), **Code** (a recognized error or status) and **Next** (what to check). If Radverk cannot classify a failure, you may see only the usual message or a helper exit code.

### Test a saved connection

Press `1`, then `p` and select a saved Microsoft Entra ID or Kerberos profile. Click **Test with diagnostics** or press `d`. This starts a **new connection test**, even in the demo. Press `t` for a normal test. Neither choice changes the saved profile.

<div class="walkthrough">
<ol>
  <li><a href="assets/diagnostics-0.webp"><kbd>t</kbd> Test with an empty Kerberos ticket cache</a></li>
  <li><a href="assets/diagnostics-1.webp"><kbd>d</kbd> Check which step failed and what to do next</a></li>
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

<div class="walkthrough">
<ol>
  <li><a href="assets/palette-1.webp"><kbd>Ctrl+P</kbd> Open the command palette</a></li>
  <li><a href="assets/palette-2.webp"><kbd>layout</kbd> Find layout actions</a></li>
  <li><a href="assets/palette-3.webp"><kbd>Enter</kbd> Choose Adjust panel layout</a></li>
  <li><a href="assets/palette-4.webp"><kbd>↓</kbd> Select Query height</a></li>
  <li><a href="assets/palette-5.webp"><kbd>→</kbd> Give the editor one more row</a></li>
</ol>
</div>

Press `Esc` to return to the workspace. Use `r` inside the layout dialog to restore the default sizes.

## A feature is missing

Check [your version](index.md#which-version-am-i-using). If **SIMULATED** appears, [open a profile](connections.md). Demo results use fixed sample data. For an empty or partial result on a live connection, check **Messages** with `5` then `m`, the active tab's database and any [filters](results.md).

## My tab says Missing or Loading

**Save your SQL before quitting.** Radverk restores tabs, file paths, database targets and layout when you reopen a profile. Unsaved text and result rows are excluded.

Files on an unresponsive network drive show **Loading** during workspace restoration. You can switch tabs and open local files while you wait. When the drive responds, untouched tabs load automatically. If you edited a waiting tab, Radverk keeps your changes as a **Draft** and asks for a path when you save. An unmounted drive normally produces **Missing** tabs. Remount the drive and reopen the workspace to retry.

## Linux asks for my password again

See [session passwords and SSH](connections.md#save-a-linux-password-or-connect-over-ssh) for keyring and session options.

## Copy and paste on Linux

Install `wl-clipboard` on Wayland or `xclip` or `xsel` on X11. Press `y` in **Results** to copy a cell or selection. In **Query**, select SQL and press `Ctrl+C`. Paste with your terminal's paste shortcut. Without a display or clipboard helper, press `x` in **Results** to export a file.

## Entra MFA sign-in fails

Open **Connections** (`1`), press `p`, select the profile and press `e`. Check [Entra MFA settings](connections.md#entra-mfa) and press `Ctrl+T` to try again.

- **Missing or invalid client ID** — Enter the public application GUID in **Client ID**. A saved value overrides `RADVERK_ENTRA_CLIENT_ID`. The tenant ID is a separate GUID.
- **Sign-in denied** — Check that your organization allows device sign-in and that the registration permits public client flows and has delegated Azure SQL consent in the [correct cloud](connections.md#azure-sql-endpoints-and-clouds).
- **Account or tenant differs** — Sign in with the account named in the profile and check the directory ID. Use a private browser window if the browser keeps selecting another account.
- **Code or token expired** — Press `t` on the saved profile to get a new code. Use an interactive terminal for `radverk profile test`. Keep codes and tokens out of logs and support requests.
- **Device sign-in failed** — Synchronize your system clock. Radverk allows one minute of clock skew when validating the ID token. Check HTTPS access to the Microsoft login host for your cloud, including `/<tenant-id>/discovery/v2.0/keys` for the tenant in your profile. SQL certificate settings do not affect these checks.

## Resolve a certificate error

For a LAN or VM server with a self-signed certificate or an internal issuer, [pin the server certificate](connections.md#pin-a-server-certificate). Use `radverk profile list` to check the path and SHA-256 fingerprint.

- **Cannot read server certificate** — Check the absolute path and file permissions for the user running Radverk. Restore the original public certificate if it was moved.
- **File changed or server certificate mismatch** — Verify the server address, port and new fingerprint with the administrator. Check for certificate rotation or a different server behind a load balancer. Update the profile only after verifying the replacement. Supplying the issuing CA instead of the server certificate also causes a mismatch.
- **Expired or not yet valid** — Check the system clock and the certificate dates. Obtain a valid replacement from the administrator.
- **DacFx certificate errors** — Install the [matching helper](database-tools.md#certificate-pins) and test the SQL login profile. For a live comparison, check both profiles. If the server certificate changed, [verify and update the pin](connections.md#rotate-a-pinned-certificate). Keep **Skip verification** off.

## Connect to a local SQL Server with a self-signed certificate

Use a trusted certificate matching the server name whenever possible. For a local server you control with SQL password authentication, you can add `TrustServerCertificate=True` to the imported connection string or pass `--trust-server-certificate` to `radverk profile add`. This keeps encryption but skips server identity verification. Radverk only permits it for `LOCAL` or `DEV` profiles on loopback addresses such as `127.0.0.1`.

## SQL formatting or BACPAC tools are missing

On Linux, run the [online installer](getting-started.md#linux) without `--minimal` to add both tools. On macOS, [upgrade with Homebrew](getting-started.md#update-or-uninstall). For source builds and manual installs, see the [optional tool setup](https://github.com/jnordlund/radverk#manual-installation-and-development).

## Agent tools or profiles are missing

See [Agent troubleshooting](agent-troubleshooting.md) for client setup, saved credentials, profile grants, pairing and uncertain proposal outcomes.

## Still stuck?

[Open an issue](https://github.com/jnordlund/radverk/issues) with your version, operating system, terminal, steps and expected result. Reproduce with synthetic data. Remove credentials, private hostnames and query results before sharing logs.
