# Authentication

For a SQL login, start with [Your first connection](connections.md). For integrated sign-in, choose [Kerberos](#sign-in-with-kerberos) or [Microsoft Entra ID](#sign-in-with-microsoft-entra-id).

## Choose an authentication method

From navigation mode, press `1` then `p` to open **Profiles**. In the new profile form, `Shift+Tab` moves from **Name** to **Authentication**. Watch which fields appear as you cycle through the options.

**Offline demo** · **Try it yourself** — Open a new profile and cycle through the sign-in methods. Stop at Kerberos and cancel with Esc.

<div class="walkthrough">
<ol>
  <li><a href="assets/auth-1.webp"><kbd>1</kbd> Focus Connections</a></li>
  <li><a href="assets/auth-2.webp"><kbd>p</kbd> Open Connection profiles</a></li>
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
- Use the fully qualified server DNS name with a TCP port or [named instance](connections.md#connect-to-a-named-sql-server-instance). Use a trusted certificate matching the name or [pin the server certificate](passwords.md#pin-a-server-certificate). If the driver reports an SPN error, check DNS, the realm and the clock. Ask your administrator to check the [service principal name](https://learn.microsoft.com/en-us/sql/database-engine/configure-windows/register-a-service-principal-name-for-kerberos-connections) for the canonical host and port, for example `MSSQLSvc/sql.example.test:1433`, and the account's database permissions.

### Create or edit a profile

Press `1`, then `p` and choose **Add** or **Edit**. Click **Authentication** or use `Space` until **Kerberos** appears. Enter the server and database, press `Ctrl+T` to test and `Ctrl+S` to review. Confirm with `y`. Save open SQL before switching methods. Switching from SQL login removes its saved password and starts a new workspace.

```sh
radverk profile add lab DEV --host sql.example.test --database Sample --kerberos
radverk profile test lab
radverk lab
```

Use `profile edit` with the same arguments to edit the profile. The profile stores the method, never a Kerberos principal or ticket. Each new connection uses the current cache. Existing sessions keep their original identity. Restart Radverk after changing principals. There is no automatic SQL password fallback. External DacFx operations that require SQL passwords are unavailable with this method.

### Check the local ticket

Select the profile in **Connections** and press `F2`. Radverk checks the local ticket cache and GSSAPI without contacting SQL Server. Check the expected SPN and compare the current principal with the cache identity observed when editor connections opened. This observation alone cannot verify the server-side identity. Existing sessions keep their original login. When the ticket lifetime is available, fewer than 15 minutes remaining appears in amber.

Press `y` to copy the command `klist`. After renewing your ticket outside Radverk, use `r` to check again. Press `t` for a separate database test and `F2` for diagnostic details.

### Verify the domain identity

1. Use a dedicated test database with a synthetic table and read-only domain access. Replace the sample server and database above. Verify the expected principal with `klist`, test the profile and open it.
2. Browse the test table. In a new query tab, run the following and check the expected domain login, database and `KERBEROS` authentication scheme.

    ```sql
    SELECT ORIGINAL_LOGIN() AS original_login,
           DB_NAME() AS database_name,
           CONNECTIONPROPERTY('auth_scheme') AS auth_scheme;
    ```

3. If you have two approved test accounts, leave the first tab open. Use an isolated cache for the entire test and switch its active principal outside Radverk. In **Connections**, press `F2`, then `r`. Check **At SQL login**, **Local cache** and the **Account changed** warning. Radverk must leave both tickets alone. Run the same check explicitly in the original tab and a new tab. Verify the original login stays the same and the new tab uses the second account. Both must report `KERBEROS`.
4. Quit Radverk. Run the following in a POSIX shell to test a missing ticket in a separate process. Expect a ticket error before SQL runs, without a password prompt. The command leaves the normal cache untouched.

    ```sh
    empty_dir=$(mktemp -d) || exit 1
    KRB5CCNAME="FILE:$empty_dir/missing" radverk profile test lab
    rmdir "$empty_dir"
    ```

4. Retest with `radverk profile test lab` in the original environment. If the ticket expired, renew it first. Remove the test profile with `radverk profile remove lab`.

## Sign in with Microsoft Entra ID

Use a fully qualified DNS name and either a trusted certificate matching that name or a [pinned server certificate](passwords.md#pin-a-server-certificate). Entra profiles reject IP addresses, named SQL Server instances and disabled certificate verification. Your organization must grant the selected account access to the target database. Use the actual database name, even if your account has no access to `master`.

In **Connections** (`1`), press `p` and choose **Add** or **Edit**. Click **Authentication** or focus it and press `Space`. Choose a method, enter your account (`name@domain`) and tenant ID (GUID), and fill in **Client ID** for [Entra MFA](#entra-mfa) unless you use the environment variable below. Press `Ctrl+T` to test. Press `Ctrl+S` to review and `y` to save. Save open SQL first. Changing authentication replaces the workspace and switching away from a SQL login removes its saved password.

### Manage a saved sign-in

Select the profile in **Connections** and press `F2`. Check the expected account, tenant and cloud. Press `r` to sign in again and compare the provider account when available. Azure CLI uses its current session. Radverk never switches the active account or subscription.

For MFA, open the displayed Microsoft page on a trusted device. `o` requests a browser on the machine running Radverk, which may be remote over SSH. `y` copies the temporary code. Keep it private. Check the countdown, request a new code with `r` or cancel with `Esc`. If a code expires, press `r` in the same dialog and use only the replacement code. The previous results stay in the tab. Neither code appears in the Doctor report.

Once signed in, press `t` for a separate database test or `F2` for details. Use `s` to clear this profile’s Radverk sign-in. Existing SQL sessions and Azure CLI stay signed in. Explicitly sign in again before opening another connection in this process. No editor query is replayed.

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

Open the displayed Microsoft sign-in page in a trusted browser on any device. Only enter the code for the sign-in you just started. Verify the app, account and tenant. In **Profiles**, press `o` to open the page on the terminal host or `y` to copy the active code. Use **Esc Cancel** in Profiles or `Ctrl+C` during terminal sign-in. If the code expires, [start a new sign-in](troubleshooting.md#entra-mfa-sign-in-fails).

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
