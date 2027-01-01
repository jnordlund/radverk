# Passwords and certificates

For SQL password logins, choose **Password storage** in the connection form.

| Storage | Availability | When you reopen Radverk | Agent database calls |
| --- | --- | --- | --- |
| Keychain | macOS default | Uses the saved password, macOS may ask for approval | Requires access without a prompt |
| Session only | Linux default, also on macOS | Enter the password again | Unavailable |
| Secret Service | Linux with an unlocked keyring | Uses the saved password | Requires access without a prompt |

Saving a password leaves [agent access](agent-permissions.md) off by default. [Review the profile](manage-connections.md#advanced-settings-and-review) before changing storage.

## Save a Linux password or connect over SSH

Linux prompts for a password when opening or testing a connection. With session storage, `radverk profile import` saves the connection settings and discards any supplied password. The interactive **Import** form requires the password in the string. It keeps it in memory for testing and, with **Session only**, for use until exit.

To retry a failed login, press `1`, select the SQL profile and click **Session password** or press `u`. You can also choose **Re-enter session password** from the panel menu. Enter the password and press `Enter` to refresh Objects. The password stays in memory until exit. This leaves both the keyring and the SQL Server password unchanged.

- **Save a password** in an unlocked Secret Service keyring such as GNOME Keyring. Use `radverk profile edit lab --secret-service` or choose **Secret Service** under **Password storage** in the profile editor.
- **Bypass the keyring once** with `radverk lab --session-only` or `radverk profile test lab --session-only`. This works over SSH and leaves the saved password intact.
- **Stop saving** with `radverk profile edit lab --session-only`. This removes the keyring entry. Unlock the keyring before changing or deleting a saved login.

Save open SQL before editing credentials or switching storage. These changes reset the profile's workspace.

## Change an expired SQL password

To change a password before it expires, select the SQL login in **Connections** and press `F2` or choose **Change password** from its context menu. Radverk also opens **Change SQL password** when SQL Server reports an expired password (18487) or requires a change at the next sign-in (18488).

1. Check the profile, server, login, TLS and storage. A change affects that login everywhere. Update other profiles listed for the same server and login separately.
2. Enter the new password twice. `Tab` switches fields and `Ctrl+U` clears one. A dot appears for each new character and the form shows when the entries match. Alternatively, `F4` generates a password and fills both fields. Use `F2` to copy a generated password to your password manager before submitting. Clipboard history may retain it.
3. Choose **Change password and sign in** or press `Enter` in the confirmation field. Press `Esc` before submitting to cancel.

In an interactive terminal, `radverk profile test lab` prompts for the new password twice and asks for confirmation. Non-interactive clients report the error without changing the password.

After SQL Server accepts the change, Radverk updates the password in its original storage. Keychain and Secret Service entries are scoped to the current profile environment.

A Linux `--session-only` override leaves the keyring untouched. If you tested a draft with an explicit password, save the profile to keep the updated credential. Radverk never reruns a query after a password change.

If the connection drops and the outcome is uncertain, press `F5` to verify the new login. If the login succeeded but local storage failed, unlock the keyring and press `F5` to retry storage only, or `F6` to use the password for this session and update the saved login separately. Neither recovery action sends another password change.

## Development servers

Radverk verifies certificates by default. For a development server with a self-signed certificate, prefer [pinning its certificate](#pin-a-server-certificate).

With SQL password authentication, a **DEV** profile can connect by DNS name or IP address even when you explicitly skip verification. Press `F4` for **Advanced**. In **Trust certificate**, press `Space` or click to select **Skip verification**. Leave **Pin certificate** empty. Test with `Ctrl+T` and check the server and **Server certificate NOT verified** warning before saving. TLS still encrypts traffic, but an impostor could receive your credentials. Use this exception only on a trusted development network.

The same choice is available through `TrustServerCertificate=True` in ADO.NET imports or `--trust-server-certificate` in `profile add` and `profile edit`. **LOCAL** limits this exception to `localhost` or a loopback IP. **STAGE**, **PROD**, Kerberos and Entra require verification.

## Pin a server certificate

By default, Radverk checks the server name and certificate chain against system trust. For a self-signed SQL Server or an internal CA, you can instead pin the exact server certificate to a single profile. This keeps TLS mandatory and leaves system trust unchanged. SQL passwords, Kerberos and Entra ID all support pinning.

1. Get the server's public **leaf certificate** from the administrator over a trusted channel. Use a single PEM or DER file, up to 256 KiB. Keep the private key on the server.
2. Obtain the expected SHA-256 fingerprint independently, for example by calling the administrator. To check the file yourself, run `openssl x509 -in /path/to/server.pem -noout -fingerprint -sha256`. For DER, add `-inform DER`. Hashing the file alone cannot establish its origin.
3. In **Profiles**, add or edit a profile. Open **Advanced** with `F4`, leave **Skip verification** off and enter the absolute path in **Pin certificate**. Press `Ctrl+K` to inspect the file. The same check applies after importing a path.
4. Check the target, subject, issuer, DNS names and expiry. A warning appears with 30 days or less remaining. `F2` shows the supplied chain, which contains only the server leaf. `y` copies the file fingerprint.
5. Paste the **independently obtained** 64 hexadecimal digits into **Expected**. Colons and whitespace are allowed when pasting. Red digits differ from the file. Use `Ctrl+U` to clear the comparison. Press `Enter` to use a match in the draft. This step neither connects nor saves.
6. Press `Ctrl+T` to test. Use `Ctrl+S` to review and `y` to save. Radverk checks the file again before saving.

For the CLI, append `--server-certificate` and the path to `profile add`, `profile edit` or `profile import`. For example, with a current Kerberos ticket, run

```sh
radverk profile add lab DEV --host sql.example.test --database Sample --kerberos --server-certificate /path/to/server.pem
radverk profile list
radverk profile test lab
```

For SQL login imports, you can instead include `ServerCertificate=/path/to/server.pem` in the ADO.NET string. Specify the certificate only once. Never import trust settings from an unverified source.

Radverk saves the path and SHA-256 fingerprint. Each new connection checks the file and its validity dates, then requires the server to present the exact certificate. This replaces the usual issuer and hostname checks. A CA certificate cannot authorize other certificates. The driver treats pinning and `HostNameInCertificate` as mutually exclusive. Radverk does not expose a hostname override. Kerberos still needs the correct DNS name for the SPN. Entra still requires a fully qualified DNS name and [explicit approval for custom hosts](authentication.md#private-link-and-custom-dns). Prefer system trust for servers that rotate certificates automatically.

**DacFx.** With a SQL login and the matching helper, the same pin applies to [BACPAC transfers, DACPAC extraction and publishing, and schema comparisons](database-tools.md#certificate-pins).

### Rotate a pinned certificate

Obtain the replacement leaf and its SHA-256 fingerprint through independent trusted channels. Replacing the file alone leaves the old pin in force. To rotate an existing pin without retyping the connection settings, supply the expected fingerprint as 64 hexadecimal digits, without colons.

```sh
radverk profile repin lab /path/to/replacement.pem "$EXPECTED_SHA256"
radverk profile test lab
```

The path can stay the same. A mismatch, expired replacement or unchanged fingerprint leaves the CLI profile untouched. Omitting the pin on a full CLI `profile edit` restores system verification.

In **Connections**, select the profile and press `F4` or right-click and choose **View certificate**. Compare **Saved** with **File**. Changed digits appear in amber. For a different file, use **Edit path** (`F4`), clear with `Ctrl+U`, enter the new path and press `Ctrl+K`. Use `F3` to switch between the old and new fields when the original file is still available at a different path and matches the saved pin.

After a TLS test failure, choose **Manage certificate** (`Ctrl+K`) to inspect the local file or supply a replacement. Radverk checks a saved pin before the login attempt and again at connection time. After verifying the replacement, choose **Ctrl+T Test** to test the draft separately. Verification alone does not connect or save. Agent grants do not transfer to the new identity.

Use `←` and `→` to review other profiles sharing the path or saved fingerprint and their agent access. Verify the replacement against the independent fingerprint as above and save each profile separately.

Rotation starts a new workspace and keeps the login method, password storage choice and other connection settings. Enter the SQL password again when prompted and review agent grants for the new identity. Reconnect any existing sessions that should use the new certificate.

For automatic rotation, ask your administrator to configure the internal CA in the operating system trust store. Use the DNS name on the server certificate and system verification. Radverk's SQL driver and the helper's SqlClient support exact leaf matching. Neither exposes a profile-specific CA trust store with chain and hostname validation.
