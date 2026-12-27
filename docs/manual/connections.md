# Connections

## Connect to SQL Server

Use **SQL Server authentication** with a username and password. Start with a read-only login on a test database. Radverk requires TLS. macOS stores passwords in Keychain. Linux uses session passwords by default. You can also use [Kerberos](#sign-in-with-kerberos) on macOS and Linux and [Microsoft Entra ID](#sign-in-with-microsoft-entra-id) for Azure SQL.

Run `radverk` with no saved profiles. Use `↑` and `↓` to highlight an option and `Enter` to open it. **Connect to SQL Server** is highlighted first. Press `↓` then `Enter`, or just `i`, to import an ADO.NET string.

<div class="walkthrough">
<ol>
  <li><a href="assets/setup-welcome.png"><kbd>radverk</kbd> Start with Connect to SQL Server highlighted</a></li>
  <li><a href="assets/setup-form.png"><kbd>Enter</kbd> Click ◀ or ▶ to choose the environment, then enter the server and login details</a></li>
  <li><a href="assets/setup-databases.png"><kbd>F3</kbd> Filter the database list and press <kbd>Enter</kbd> to choose Sample</a></li>
  <li><a href="assets/setup-verified.png"><kbd>Ctrl+T</kbd> Test the login and check the server, database and TLS settings</a></li>
  <li><a href="assets/setup-objects.png"><kbd>y</kbd> Save and open the profile in a new workspace</a></li>
  <li><a href="assets/setup-preview.png"><kbd>Double-click</kbd> Preview dbo.Customers in the test database</a></li>
</ol>
</div>

- Give the profile a short name such as `lab`. Use `Tab`, `↑` or `↓` to move between fields. An asterisk marks each required field. Leave **Port** blank for the default TCP port or a named instance.
- Click ◀ or press `←` for the previous value. Click ▶ or press `→` or `Space` for the next. Clicking an arrow focuses the field. For example, from **DEV** in **Environment**, click ◀ for **LOCAL** or ▶ for **STAGE**. This also works when importing an ADO.NET connection string.
- Enter **Database** directly or press `F3` (**Databases**) after filling in your login details. With an empty database field, `Ctrl+T` also opens the list. Radverk signs in to `master` and lists databases the account can access. If the account cannot use `master` or the database is missing from the list, type its name directly.
- Type to filter, move with the arrow keys or mouse wheel, and press `Enter` or click a row. `Ctrl+U` clears the filter. `Esc` cancels the lookup or returns to the unchanged draft. Choosing a row fills **Database**. Test that database separately with `Ctrl+T`.
- Press `F4` (**Advanced**) for **Group**, **Color** and certificate settings. Press `F4` again to collapse them and keep the values. The form expands when an imported or saved profile uses these settings, and after a certificate verification error. A warning stays visible if verification is off.
- For import, paste into **ADO.NET string** and press `Ctrl+S` to parse it. Check the destination and certificate settings before testing.
- If import flags `MultipleActiveResultSets`, `Application Name` or `Connect Timeout`, remove the named option from the source string. Clear the hidden field with `Ctrl+U`, paste the revised string and press `Ctrl+S` again. Unknown options are rejected without displaying their names or values.
- Press `Ctrl+T` for **Test connection**. Local validation keeps this label. After a failed attempt, press `F2` or click **Details** to see the stage and any available SQL Server codes. This does not reconnect. Use `F2` or `Esc` to hide the details.
- Check the highlighted field and the [failure message](troubleshooting.md#troubleshoot-a-sql-password-connection). Press `Ctrl+U` to clear just that field, enter the correction and retry with `Ctrl+T`. The other values stay filled.
- After a successful test, press `Esc` to edit or `y` to **Save and open**. Check **LIVE SQL** and the target in **Query**. Demo tabs and sample results stay out of the new workspace.

### If a profile fails to save

**Profile not saved** shows the cause and what happened to your settings. Press `Esc` to return to the draft with the password masked. After correcting the problem, press `Enter` (**Retry**) when offered to repeat the approved save.

On Linux, if Secret Service cannot save a new password, press `S` (**Session only**) to review saving the settings with the password held in memory until exit. Press `y` to confirm or `Esc` to go back. Replacing a profile that already uses Secret Service requires access to the previous entry.

If the profile was saved but the previous password could not be removed, check the old entry in the credential store. If the outcome is uncertain, check the saved profile and credential store before changing it again. Radverk disables retry in both cases.

## Development servers

Radverk verifies certificates by default. For a development server with a self-signed certificate, prefer [pinning its certificate](#pin-a-server-certificate).

With SQL password authentication, a **DEV** profile can connect by DNS name or IP address even when you explicitly skip verification. Press `F4` for **Advanced**. In **Trust certificate**, press `Space` or click to select **Skip verification**. Leave **Pin certificate** empty. Test with `Ctrl+T` and check the server and **Server certificate NOT verified** warning before saving. TLS still encrypts traffic, but an impostor could receive your credentials. Use this exception only on a trusted development network.

The same choice is available through `TrustServerCertificate=True` in ADO.NET imports or `--trust-server-certificate` in `profile add` and `profile edit`. **LOCAL** limits this exception to `localhost` or a loopback IP. **STAGE**, **PROD**, Kerberos and Entra require verification.

## Open a saved profile

Run `radverk` again. The picker lists saved profiles without connecting or asking for credentials.

1. Click a row or use `↑` and `↓`. For longer lists, use the mouse wheel, `Page Up`, `Page Down`, `Home` or `End`. Check the environment, server and database before opening a profile.
2. Click **Open** or press `Enter`. Sign in as you would with `radverk lab` or `radverk --profile lab`. Radverk restores that profile’s saved workspace when available. Restored SQL files open without running.
3. Check **LIVE SQL** and the active tab’s target. Objects load automatically for the opened profile. If the restored object tree pointed to another profile, Radverk loads the opened profile’s default database. Restored tabs retain their own targets.

On macOS, **Objects** and a new query tab can each need the saved SQL password. Each waits up to 60 seconds for Keychain. While [Waiting for Keychain](editor.md#waiting-for-keychain-on-macos) is visible, you can still switch tabs or press `F6` to cancel the query. Cancelling the query leaves the object list free to finish loading.

Two sessions using the same profile can save identical workspaces even when they exit together. A session waits briefly for an overlapping save to finish before checking for changes. If both save different changes, Radverk keeps the first save and reports a conflict in the second session.

Use `radverk lab -d Sample --file report.sql` to open a file on a specific database. Without `-d`, the file uses the profile’s default database. While the file loads, Radverk selects an empty query on that database. If the file cannot be opened, the error appears in the footer and `F5` reports **No SQL to run**. You can open another file with `Ctrl+O` or switch back to a restored tab.

Choose **Add** (`a`) or **Import** (`i`) to set up another profile. Press `Esc` in the form to go back. From the list, `d` or `Esc` opens the offline demo and `q` quits.

In the demo, save or close edited tabs, finish running tasks and disconnect agents. Click **Connect** or press `Esc` then `c` to reopen the picker. Demo tabs, results and query history stay out of the live workspace. **Profiles** (`1` then `p`) manages settings and tests connections while the editor stays simulated.

## Create a profile from the command line

**Have a connection string?** Run this command and paste your ADO.NET connection string at the hidden prompt.

```sh
radverk profile import lab DEV
```

**Have a server name and login instead?** Replace the server, database and username below. On macOS, Radverk prompts for the password when saving. On Linux, it prompts when you test or open the profile. To save the password in your Linux desktop keyring, append `--secret-service` to `profile add` or `profile import`.

```sh
radverk profile add lab DEV --host sql.example.test --port 1433 --database Sample --user reader
```

Both methods create a profile called `lab`. Test the connection and open it with

```sh
radverk profile test lab
radverk lab
```

To change a profile, supply the full connection settings again. For example, to use a different database and put the profile in a group, run

```sh
radverk profile edit lab DEV --host sql.example.test --database Reporting --user reader --group "Analytics Team"
```

Keep the profile name and environment (`LOCAL`, `DEV`, `STAGE` or `PROD`) first. Named options can follow in any order. The default TCP port is 1433. Include any certificate and authentication options you still need. Run `radverk profile edit --help` to see them. On Linux, `radverk profile edit lab --session-only` and `radverk profile edit lab --secret-service` change password storage without repeating connection fields.

The old positional form `NAME ENV HOST[,PORT] DATABASE USER [GROUP]` is deprecated. It still works for one transition release and prints a warning on standard error. Use either positional or named connection fields in a command.

In **Connections**, select your profile and press `Enter` to browse its tables. To switch databases, press `d` and choose one for **new tabs**. Existing tabs keep their original database.

If a saved Microsoft Entra ID or Kerberos profile fails, press `1`, then `p`, select it and press `d` for [one test with diagnostics](troubleshooting.md#diagnose-one-operation). The CLI equivalent is `radverk profile test lab --diagnostics`. Use `t` for a normal test.

## Pin a server certificate

By default, Radverk checks the server name and certificate chain against system trust. For a self-signed SQL Server or an internal CA, you can instead pin the exact server certificate to a single profile. This keeps TLS mandatory and leaves system trust unchanged. SQL passwords, Kerberos and Entra ID all support pinning.

1. Get the server's public **leaf certificate** from the administrator over a trusted channel. Use a single PEM or DER file, up to 256 KiB. Keep the private key on the server.
2. Confirm the SHA-256 fingerprint independently **before testing**. For PEM, run `openssl x509 -in /path/to/server.pem -noout -fingerprint -sha256`. For DER, add `-inform DER`.
3. In **Profiles**, add or edit a profile. Click **Pin certificate** or reach it with `Tab` and enter the absolute file path. Leave **Skip verification** off. Use `Ctrl+S` to review the path and fingerprint, then `y` to save. Press `t` to test the saved profile.

For the CLI, append `--server-certificate` and the path to `profile add`, `profile edit` or `profile import`. For example, with a current Kerberos ticket, run

```sh
radverk profile add lab DEV --host sql.example.test --database Sample --kerberos --server-certificate /path/to/server.pem
radverk profile list
radverk profile test lab
```

For SQL login imports, you can instead include `ServerCertificate=/path/to/server.pem` in the ADO.NET string. Specify the certificate only once. Never import trust settings from an unverified source.

Radverk saves the path and SHA-256 fingerprint. Each new connection checks the file and its validity dates, then requires the server to present the exact certificate. This replaces the usual issuer and hostname checks. A CA certificate cannot authorize other certificates. The driver treats pinning and `HostNameInCertificate` as mutually exclusive. Radverk does not expose a hostname override. Kerberos still needs the correct DNS name for the SPN. Entra still requires a fully qualified DNS name and [explicit approval for custom hosts](#private-link-and-custom-dns). Prefer system trust for servers that rotate certificates automatically.

**DacFx.** With a SQL login and the matching helper, the same pin applies to [BACPAC transfers, DACPAC extraction and publishing, and schema comparisons](database-tools.md#certificate-pins).

### Rotate a pinned certificate

Obtain the replacement leaf and its SHA-256 fingerprint through independent trusted channels. Replacing the file alone leaves the old pin in force. To rotate an existing pin without retyping the connection settings, supply the expected fingerprint as 64 hexadecimal digits, without colons.

```sh
radverk profile repin lab /path/to/replacement.pem "$EXPECTED_SHA256"
radverk profile test lab
```

The path can stay the same. A mismatch, expired replacement or unchanged fingerprint leaves the profile untouched. In **Profiles**, you can instead clear **Pin certificate** with `Ctrl+U`, enter the path again and review the new fingerprint before saving. Omitting the pin on a full CLI `profile edit` restores system verification.

Rotation starts a new workspace and keeps the login method, password storage choice and other connection settings. Enter the SQL password again when prompted and review agent grants for the new identity. Reconnect any existing sessions that should use the new certificate.

For automatic rotation, ask your administrator to configure the internal CA in the operating system trust store. Use the DNS name on the server certificate and system verification. Radverk's SQL driver and the helper's SqlClient support exact leaf matching. Neither exposes a profile-specific CA trust store with chain and hostname validation.

## Connect to a named SQL Server instance

For SQL password or Kerberos authentication, enter `HOST\INSTANCE` in **Server** and leave **Port** blank. When editing a profile, use `Ctrl+U` to clear an existing port. Quote the server argument in your shell to preserve the backslash.

```sh
radverk profile add express DEV --host 'sql.example.test\SQLEXPRESS' --database Sample --user reader
radverk profile edit express DEV --host 'sql.example.test\REPORTS' --database Sample --user reader
```

ADO.NET import accepts both `Server=sql.example.test\SQLEXPRESS` and `Server=tcp:sql.example.test\SQLEXPRESS`. Use either an instance name or a port. A bare host defaults to TCP 1433. Radverk supports [instance names](https://learn.microsoft.com/en-us/sql/sql-server/install/instance-configuration) of up to 16 ASCII characters. Start with a letter, then use letters, digits, `$` or underscores. The last character cannot be an underscore.

Enable TCP/IP on the instance and make sure [SQL Server Browser](https://learn.microsoft.com/en-us/sql/database-engine/configure-windows/sql-server-browser-service-database-engine-and-ssas) advertises it. The client must reach Browser on UDP 1434 and the instance on its advertised TCP port. If discovery is blocked or the instance is hidden, ask for a fixed port and use `--host HOST --port PORT` in the CLI. By default, TLS verifies the host portion of the name. For Kerberos, use the full DNS name and register the SPN for the actual TCP port. Changing the instance requires fresh login credentials and new agent grants.

## Change an expired SQL password

Open or test a SQL login profile with its current password. If SQL Server reports an expired password (18487) or requires a change at the next sign-in (18488), Radverk opens **Change SQL password**.

1. Check the profile, server and login. A password change affects that login everywhere it is used.
2. Enter the new password twice. Use `Tab` to move between fields or `Ctrl+U` to clear the current field. Both fields are masked.
3. Choose **Change password and sign in** or press `Enter` in the confirmation field. Press `Esc` before submitting to cancel.

In an interactive terminal, `radverk profile test lab` prompts for the new password twice and asks for confirmation. Non-interactive clients report the error without changing the password.

After SQL Server accepts the change, Radverk updates the password where it was stored. For a saved login in macOS Keychain or Linux Secret Service, Radverk saves the new password for the profile's current environment before removing any older entry that lacked an environment.

A Linux `--session-only` override leaves the keyring untouched. If you tested a draft with an explicit password, save the profile to keep the updated credential. Radverk never reruns a query after a password change.

If the connection drops during the change, verify the login before trying another change. If the server accepted the change but local storage failed, use the new password to update the profile.

## Choose an authentication method

From navigation mode, press `1` then `p` to open **Profiles**. In the new profile form, `Shift+Tab` moves from **Name** to **Authentication**. Watch which fields appear as you cycle through the options.

<div class="walkthrough">
<ol>
  <li><a href="assets/auth-1.webp"><kbd>1</kbd> Focus Connections</a></li>
  <li><a href="assets/auth-2.webp"><kbd>p</kbd> Manage profiles</a></li>
  <li><a href="assets/auth-3.webp"><kbd>a</kbd> Start a new profile</a></li>
  <li><a href="assets/auth-4.webp"><kbd>Shift+Tab</kbd> Select Authentication</a></li>
  <li><a href="assets/auth-5.webp"><kbd>→</kbd> Entra MFA shows the account, tenant and client ID fields</a></li>
  <li><a href="assets/auth-6.webp"><kbd>Space</kbd> Azure CLI uses an existing session</a></li>
  <li><a href="assets/auth-7.webp"><kbd>Space</kbd> Kerberos uses your current ticket</a></li>
</ol>
</div>

Stop at the method you need. Press `Esc` to discard the draft. The example uses an empty profile list and stops before testing or saving. **Testing a profile makes a real connection**, even in the demo.

## Sign in with Kerberos

Use integrated authentication with the domain identity in your current Kerberos ticket cache. Radverk never asks for a SQL username or password in this mode. The driver requests credential delegation. Connect only to trusted servers and follow your organization's delegation policy.

### Before connecting

- On macOS, use the system Kerberos tools and GSSAPI. On Linux, install the MIT Kerberos client tools and GSSAPI library (for example `krb5-user` and `libgssapi-krb5-2` on Debian or Ubuntu).
- Check `klist` in the same terminal. Verify the default principal and ticket lifetime. If needed, use your organization's sign-in process or `kinit`. Radverk checks the cache before each new connection with `klist -t` on macOS or [`klist -s`](https://web.mit.edu/kerberos/krb5-latest/doc/user/user_commands/klist.html) on Linux. It does not renew or destroy tickets.
- Use the fully qualified server DNS name with a TCP port or [named instance](#connect-to-a-named-sql-server-instance). Use a trusted certificate matching the name or [pin the server certificate](#pin-a-server-certificate). If the driver reports an SPN error, check DNS, the realm and the clock. Ask your administrator to check the [service principal name](https://learn.microsoft.com/en-us/sql/database-engine/configure-windows/register-a-service-principal-name-for-kerberos-connections) for the canonical host and port, for example `MSSQLSvc/sql.example.test:1433`, and the account's database permissions.

### Create or edit a profile

Press `1`, then `p` and choose **Add** or **Edit**. Click **Authentication** or use `Space` until **Kerberos** appears. Enter the server and database, press `Ctrl+T` to test and `Ctrl+S` to review. Confirm with `y`. Save open SQL before switching methods. Switching from SQL login removes its saved password and starts a new workspace.

```sh
radverk profile add lab DEV --host sql.example.test --database Sample --kerberos
radverk profile test lab
radverk lab
```

Use `profile edit` with the same arguments to edit the profile. The profile stores the method, never a Kerberos principal or ticket. Each new connection uses the current cache. Existing sessions keep their original identity. Restart Radverk after changing principals. There is no automatic SQL password fallback. External DacFx operations that require SQL passwords are unavailable with this method.

### Verify the domain identity

1. Use a dedicated test database with a synthetic table and read-only domain access. Replace the sample server and database above. Verify the expected principal with `klist`, test the profile and open it.
2. Browse the test table. In a new query tab, run the following and check the expected domain login, database and `KERBEROS` authentication scheme.

    ```sql
    SELECT ORIGINAL_LOGIN() AS original_login,
           DB_NAME() AS database_name,
           CONNECTIONPROPERTY('auth_scheme') AS auth_scheme;
    ```

3. Quit Radverk. Run the following in a POSIX shell to test a missing ticket in a separate process. Expect a ticket error before SQL runs, without a password prompt. The command leaves the normal cache untouched.

    ```sh
    empty_dir=$(mktemp -d) || exit 1
    KRB5CCNAME="FILE:$empty_dir/missing" radverk profile test lab
    rmdir "$empty_dir"
    ```

4. Retest with `radverk profile test lab` in the original environment. If the ticket expired, renew it first. Remove the test profile with `radverk profile remove lab`.

## Sign in with Microsoft Entra ID

Use a fully qualified DNS name and either a trusted certificate matching that name or a [pinned server certificate](#pin-a-server-certificate). Entra profiles reject IP addresses, named SQL Server instances and disabled certificate verification. Your organization must grant the selected account access to the target database. Use the actual database name, even if your account has no access to `master`.

In **Connections** (`1`), press `p` and choose **Add** or **Edit**. Click **Authentication** or focus it and press `Space`. Choose a method, enter your account (`name@domain`) and tenant ID (GUID), and fill in **Client ID** for [Entra MFA](#entra-mfa) unless you use the environment variable below. Press `Ctrl+T` to test. Press `Ctrl+S` to review and `y` to save. Save open SQL first. Changing authentication replaces the workspace and switching away from a SQL login removes its saved password.

### Azure SQL endpoints and clouds

For Azure SQL Database, use `sample.database.windows.net`. For [Azure SQL Managed Instance](https://learn.microsoft.com/en-us/azure/azure-sql/managed-instance/connectivity-architecture-overview), use the DNS name supplied by Azure. A VNet-local endpoint such as `orders.zone.database.windows.net` uses TCP 1433. For an enabled public endpoint, specify `orders.public.zone.database.windows.net,3342` on the command line or enter `3342` in **Port**.

Radverk selects the cloud from the DNS suffix. Both sign-in methods use the corresponding SQL resource. Device sign-in requests its `.default` scope and requires an app registration in the [same cloud](https://learn.microsoft.com/en-us/entra/identity-platform/authentication-national-cloud).

| DNS suffix | Azure CLI cloud | SQL resource |
| --- | --- | --- |
| `.database.windows.net` | `AzureCloud` | `https://database.windows.net/` |
| `.database.usgovcloudapi.net` | `AzureUSGovernment` | `https://database.usgovcloudapi.net/` |
| `.database.chinacloudapi.cn` | `AzureChinaCloud` | `https://database.chinacloudapi.cn/` |

### Private Link and custom DNS

For Private Link, prefer the normal Azure SQL server name and configure private DNS so it resolves to the private endpoint. Check network access and certificate coverage before using an alias.

**Approve only hosts your organization trusts to receive a bearer token.** A valid certificate proves control of a DNS name. The token grants access to the cloud's SQL resource and could be reused by an untrusted server. For a custom name outside the listed suffixes, confirm ownership with your administrator and map the exact host to its cloud in the environment where you launch Radverk.

```sh
export RADVERK_ENTRA_HOSTS='sql.corp.example=AzureCloud,reports.corp.example=AzureUSGovernment'
```

Separate entries with commas. Wildcards and duplicate mappings cannot authorize a host. You can save the profile without a mapping, but sign-in requires one. The mapping cannot override a recognized Azure suffix. Radverk keeps cached tokens separate by profile, host, port, cloud, tenant, account, sign-in method, saved client ID and certificate pin.

### Entra MFA

Use an organization-approved public client registration with public client flows enabled and delegated [Azure SQL Database access](https://learn.microsoft.com/en-us/azure/app-service/tutorial-connect-app-access-sql-database-as-user-dotnet) (`user_impersonation`). Your tenant must allow device codes. MFA follows your organization's policies.

Enter the **Application (client) ID** from that registration in **Client ID**. This public GUID can be saved with the profile. Never enter a client secret. Radverk handles [device sign-in](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code) directly over HTTPS.

To create the same profile from the terminal, replace the sample account and both GUIDs.

```sh
radverk profile add lab-mfa DEV --host sample.database.windows.net --database Sample --user dev@example.test \
  --entra-mfa 11111111-2222-4333-8444-555555555555 \
  --client-id 22222222-2222-4333-8444-555555555555
radverk profile test lab-mfa
```

The saved client ID takes precedence. If you leave **Client ID** blank or omit `--client-id` on add or edit, Radverk reads `RADVERK_ENTRA_CLIENT_ID` at sign-in. Existing profiles can keep using this variable. To stop setting it, edit the profile and save the GUID.

Open the displayed Microsoft sign-in page in a trusted browser on any device. Only enter the code for the sign-in you just started. Verify the app, account and tenant. Use **Esc Cancel** in Profiles or `Ctrl+C` during terminal sign-in. If the code expires, [start a new sign-in](troubleshooting.md#entra-mfa-sign-in-fails).

### Azure CLI

Install [Azure CLI](https://learn.microsoft.com/en-us/cli/azure/account#az-account-get-access-token) 2.54 or later on PATH. Use a user session with an active subscription in the intended tenant. Check `az cloud show` and `az account show`. If needed, select the correct [Azure CLI cloud](https://learn.microsoft.com/en-us/cli/azure/azure-cli-endpoints) before signing in, for example `az cloud set --name AzureUSGovernment` followed by `az login`. For a terminal without a local browser, use [az login --use-device-code](https://learn.microsoft.com/en-us/cli/azure/authenticate-azure-cli-interactively). Radverk checks the active cloud, account and tenant before and after requesting an Azure SQL token for that subscription. It never switches subscriptions.

```sh
radverk profile add lab-cli DEV --host sample.database.windows.net --database Sample --user dev@example.test --azure-cli 11111111-2222-4333-8444-555555555555
```

Use `profile edit` with the same arguments to change either profile. Radverk stores the method, account, tenant and optional public client ID in settings. Tokens stay in process memory. Azure CLI manages its own login cache. For new connections, Radverk discards tokens within two minutes of expiry. Azure CLI can acquire another token for the selected identity. For Entra MFA, open Profiles and press `t` on the saved profile to sign in again. Retry the operation or open a fresh query tab. An authentication failure never replays SQL or falls back to another login. External DacFx operations that require SQL passwords do not support Entra profiles.

### Verify both methods on a test database

1. Use a dedicated Entra-enabled test database with a synthetic table and read-only access. Create the two profiles above for the same user. Run `radverk profile list` and verify the accounts, tenants and servers.
2. Run `radverk profile test lab-mfa`, then `radverk lab-mfa`. Each process requests its own sign-in. Complete the device challenge. Browse the test table and run `SELECT DB_NAME(), ORIGINAL_LOGIN(), USER_NAME();` in a new tab. Compare the database and identities with the expected mappings.
3. Repeat with `lab-cli` using the active Azure CLI session. Verify the same database and identity. Test cancellation on a new MFA sign-in. Test a mismatched account using a separate profile. No query should run in either case.
4. Remove the test profiles with `radverk profile remove lab-mfa` and `radverk profile remove lab-cli`. Do not include codes, tokens or real account details in test reports.

## Run SQL Server locally with Docker

Press `Ctrl+P`, search for **Docker** and choose **Local SQL Server containers**. You can also click **Docker** in Help. This manages real local containers even in the demo. Use a local Docker Engine Unix socket with Linux amd64 support. On ARM64 Linux and Apple Silicon the server needs amd64 emulation. Radverk itself runs natively.

1. Choose **New** (`n`). Enter a unique container name, an unused host port and a strong, unique test password for `sa`. Only `127.0.0.1` is published.
2. Use `Tab` or `↑` and `↓` to move between fields. Click ◀ or ▶ to change **Image** (SQL Server 2022 or 2025 Developer) or **Storage**. You can also use `←`, `→` or `Space`. **Container only** loses data on removal. **Named volume** keeps it by default. Review the [Microsoft license](https://go.microsoft.com/fwlink/?linkid=857698). To accept it, press `Space` on **License** or click the checkbox before pressing `Ctrl+S` to create and start the server. Docker may download the image.
3. When **Ready** appears, press `p` to review a LOCAL profile for `master`. It uses TLS and trusts the loopback server's certificate. Press `Ctrl+T` to test, then `Ctrl+S` to review and `y` to save. In the demo, close **Profiles** and press `c` to open the saved profile, or run `radverk <profile-name>` directly.

Radverk masks the password and passes it through the Docker client's environment. Anyone with Docker access can inspect the container environment. Radverk never reads the password back from Docker. Re-enter it if you reopen the panel before saving the profile.

Select a managed container with the arrows, mouse or wheel. Press `r` to refresh, `t` to stop or `s` to start. Radverk checks readiness with the `sa` password from creation. If you changed that password in SQL Server, the list shows **Ready · new password**. Press `p` and enter the current password in the profile. If login fails, check Docker memory, amd64 support and the password policy. Stop the container before pressing `d` to remove it. In the review, `Space` toggles permanent deletion of a named volume. Press `y` to confirm or `Esc` or `Enter` to cancel. A retained volume remains in Docker under the displayed name. Manage it separately in Docker. Removing a container leaves saved profiles unchanged.

## Check the active database

Before running SQL, read the environment and database in **Query**. Each tab keeps its own target. Select a different database in **Objects** and open a new tab to use it. On PROD, review every custom query before confirming. The fixed table preview runs immediately.

## Manage profiles, passwords and query history

Press `Esc`, then `1` and `p` to manage profiles in **Connections**, or run `radverk profile list` in your terminal. Use `LOCAL`, `DEV`, `STAGE` or `PROD` to label each environment.

Radverk stores profiles in `config.toml`. Passwords stay in macOS Keychain, Linux Secret Service or session memory. History stays in memory by default. Starting with `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive values.

### Choose a settings directory

Radverk uses the first applicable directory for profiles, workspaces, the SQL library and agent settings.

1. On any platform, `RADVERK_CONFIG_DIR` selects the exact directory. It must be an absolute path.
2. On Linux, an absolute `XDG_CONFIG_HOME` selects `$XDG_CONFIG_HOME/radverk`. Empty and relative values are ignored.
3. Otherwise Radverk uses `~/.config/radverk`.

If your profiles disappear after an upgrade, check the old location with `RADVERK_CONFIG_DIR="$HOME/.config/radverk" radverk profile list`. To keep using it, export that variable in your shell and set it for any MCP clients that launch Radverk.

To switch to the Linux XDG location, close Radverk and its MCP servers, back up the old directory and move the entire `~/.config/radverk` directory to `$XDG_CONFIG_HOME/radverk`. Check that the destination does not already exist. Unset `RADVERK_CONFIG_DIR` and run `radverk profile list` to verify the move. Radverk never moves or merges settings automatically.

## Save a Linux password or connect over SSH

Linux prompts for a password when opening or testing a connection. With session storage, importing a connection string discards any password it contains. Press `1`, select a profile and press `u` to supply a password for the current process.

- **Save a password** in an unlocked Secret Service keyring such as GNOME Keyring. Use `radverk profile edit lab --secret-service` or choose **Secret Service** under **Password storage** in the profile editor.
- **Bypass the keyring once** with `radverk lab --session-only` or `radverk profile test lab --session-only`. This works over SSH and leaves the saved password intact.
- **Stop saving** with `radverk profile edit lab --session-only`. This removes the keyring entry. Unlock the keyring before changing or deleting a saved login.

Save open SQL before editing credentials or switching storage. These changes reset the profile's workspace.

## Organize connections

In **Connections** (`1`), press `p` to open **Profiles**. Select a profile and press `e`. Open **Advanced** with `F4` if needed. Set **Group** to a name such as `Team` or a path such as `Team/Orders`. Change the path to move the profile, or clear it with `Ctrl+U` to return it to the top level. Leave the password blank when only moving a profile. Press `Ctrl+S` to review and `y` to save.

- In the connection tree, use `↑` and `↓` to browse, `PgUp` and `PgDn` to page through the list, or `Home` and `End` to jump to the first or last visible entry. Click a group or press `Enter` to toggle it. `←` collapses a group or moves to its parent. `→` expands it or selects its first child. A group never connects to SQL Server. The workspace remembers collapsed groups.
- Select a group and press `g` or click **Edit group** to rename or move the entire branch and set its color. Use a free destination path. Review with `Ctrl+S` and confirm with `y`. Existing tabs keep their databases and sessions.
- Enter a six-digit color such as `18BFAA`, or clear it to inherit. A profile's own diamond color takes precedence over the nearest group color. The environment label keeps its warning color.
