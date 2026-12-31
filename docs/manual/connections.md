# Your first SQL Server connection

<a id="connections"></a>

Have a saved connection? [Open a profile](manage-connections.md#open-a-saved-profile). Otherwise choose a test server or [start SQL Server in Docker](docker.md).

[Authentication methods](authentication.md) · [Passwords and certificates](passwords.md) · [Manage profiles](manage-connections.md)

## Connect to SQL Server

Use **SQL Server authentication** with a username and password. Start with a read-only login on a test database. Radverk requires TLS. macOS uses Keychain by default. Linux uses session passwords by default. You can also use [Kerberos](authentication.md#sign-in-with-kerberos) on macOS and Linux and [Microsoft Entra ID](authentication.md#sign-in-with-microsoft-entra-id) for Azure SQL.

Run `radverk` with no saved profiles. Use `↑` and `↓` to highlight an option and `Enter` to open it. **Connect to SQL Server** is highlighted first. Press `↓` then `Enter`, or just `i`, to import an ADO.NET string.

**SQL Server required** · **Try it yourself** — Use a test login. Verify that the database in Query matches the one you picked before previewing a table.

<div class="walkthrough">
<ol>
  <li><a href="assets/setup-welcome.png"><kbd>radverk</kbd> Check the highlighted Connect to SQL Server option</a></li>
  <li><a href="assets/setup-form.png"><kbd>Enter</kbd> Click ◀ or ▶ to choose the environment, then enter the server and login details</a></li>
  <li><a href="assets/setup-databases.png"><kbd>F3</kbd> Type sa to filter the list, then press Enter to choose Sample</a></li>
  <li><a href="assets/setup-verified.png"><kbd>Ctrl+T</kbd> Check the verified target, TLS and password storage before saving</a></li>
  <li><a href="assets/setup-objects.png"><kbd>y</kbd> Save and open the profile in a new workspace</a></li>
  <li><a href="assets/setup-recovery.webp"><kbd>Click</kbd> Choose Auto-copy SQL above the footer. Press k to keep copies off, then Esc</a></li>
  <li><a href="assets/setup-preview.png"><kbd>2×</kbd> Double-click dbo.Customers to preview the table in the test database</a></li>
</ol>
</div>

- Give the profile a short name such as `lab` or leave **Name** empty and press `Tab` after entering the server and database to get a suggestion. Use `Tab`, `↑` or `↓` to move between fields. An asterisk marks each required field. Leave **Port** blank for the default TCP port or a named instance.
- Click ◀ or press `←` for the previous value. Click ▶ or press `→` or `Space` for the next. Clicking an arrow focuses the field. For example, from **DEV** in **Environment**, click ◀ for **LOCAL** or ▶ for **STAGE**. This also works when importing an ADO.NET connection string.
- You can paste names such as `fixture=reader` into **SQL user** and `radverk=eq` into **Database**. Use **Import** for a connection string. If a name looks like a connection option, type it directly.
- Switching **Authentication** keeps separate drafts for the SQL user and Entra account. Returning to SQL restores your password storage choice. Each switch clears the password and restores certificate verification.
- Enter **Database** directly or press `F3` (**Databases**) after filling in your login details. With an empty database field, `Ctrl+T` also opens the list. Radverk signs in to `master` and lists databases the account can access. If the account cannot use `master` or the database is missing from the list, type its name directly.
- When editing an unchanged database, the picker prefers the most recent visible database from the saved workspace. System databases start hidden. Search includes them, so typing `mast` finds `master`. Press `F4` to toggle system databases or `F5` to refresh the list.
- Type to filter, move with the arrow keys or mouse wheel, and press `Enter` or click a row. `Ctrl+U` clears the filter. `Esc` cancels the lookup or returns to the unchanged draft. Choosing a row fills **Database**. Test that database separately with `Ctrl+T`.
- Press `F4` (**Advanced**) for **Group**, **Color** and certificate settings. Press `F4` again to collapse them and keep the values. The form expands when an imported or saved profile uses these settings, and after a certificate verification error. A warning stays visible if verification is off.
- Press `F8` on a new profile to import. Press `Esc` before parsing to return to the draft. Paste a single ADO.NET connection string to fill the form automatically. If typing it into the hidden field, press `Ctrl+S` to parse. Check the suggested name, destination and certificate settings. Import never tests, saves or grants access.
- Each new password character adds a dot, including pasted characters. `Backspace` removes one and `Ctrl+U` clears the field. An existing password never fills this field. Select **Session only** in **Password storage** to keep the password in memory until exit on macOS or Linux. The next launch prompts for it. Agents cannot use a session password.
- If import flags `MultipleActiveResultSets`, `Application Name` or `Connect Timeout`, remove the named option from the source string. Clear the hidden field with `Ctrl+U`, then paste the revised string. Unknown options are rejected without displaying their names or values.
- Press `Ctrl+T` for **Test connection**. Local validation keeps this label. After a failed attempt, press `F2` or click **Details** to see the stage and any available SQL Server codes. You can move between fields and reopen the details without reconnecting. Editing the draft or starting another test clears the previous result. Use `F2` or `Esc` to hide the details.
- Check the highlighted field and the [failure message](troubleshooting.md#troubleshoot-a-sql-password-connection). Press `Ctrl+U` to clear just that field, enter the correction and retry with `Ctrl+T`. The other values stay filled.
- After a successful test, press `Esc` to edit or `y` to **Save and open**. Check **LIVE SQL** and the target in **Query**. Demo tabs and sample results stay out of the new workspace.

The first time you open a profile, choose whether to save [SQL recovery copies](files.md#recover-a-workspace). They contain local plain text, including any secrets in the script. You can change the choice later in **Ctrl+P → Restore previous workspace**.

## Your first query

After **Save and open**, check the target in **Query**. Press `4`, then `Enter` in the blank tab. Type the following and press `F5`.

```sql
SELECT DB_NAME() AS current_database, SYSDATETIME() AS server_time;
```

Check that **current_database** matches the database you chose. If it differs, stop and [check the selected profile and active tab](manage-connections.md#start-a-query-on-another-profile). Continue with [running SQL](editor.md#run-your-first-query) or [browsing a table](objects.md#inspect-a-live-database).

## Connect to a named SQL Server instance

For SQL password or Kerberos authentication, enter `HOST\INSTANCE` in **Server** and leave **Port** blank. When editing a profile, use `Ctrl+U` to clear an existing port. Quote the server argument in your shell to preserve the backslash.

```sh
radverk profile add express DEV --host 'sql.example.test\SQLEXPRESS' --database Sample --user reader
radverk profile edit express DEV --host 'sql.example.test\REPORTS' --database Sample --user reader
```

ADO.NET import accepts both `Server=sql.example.test\SQLEXPRESS` and `Server=tcp:sql.example.test\SQLEXPRESS`. Use either an instance name or a port. A bare host defaults to TCP 1433. Radverk supports [instance names](https://learn.microsoft.com/en-us/sql/sql-server/install/instance-configuration) of up to 16 ASCII characters. Start with a letter, then use letters, digits, `$` or underscores. The last character cannot be an underscore.

Enable TCP/IP on the instance and make sure [SQL Server Browser](https://learn.microsoft.com/en-us/sql/database-engine/configure-windows/sql-server-browser-service-database-engine-and-ssas) advertises it. The client must reach Browser on UDP 1434 and the instance on its advertised TCP port. If discovery is blocked or the instance is hidden, ask for a fixed port and use `--host HOST --port PORT` in the CLI. By default, TLS verifies the host portion of the name. For Kerberos, use the full DNS name and register the SPN for the actual TCP port. Changing the instance requires fresh login credentials and new agent grants.


<a class="moved" id="open-a-saved-profile" href="manage-connections.md#open-a-saved-profile">Continue to Open a saved profile</a>

<a class="moved" id="start-a-query-on-another-profile" href="manage-connections.md#start-a-query-on-another-profile">Continue to Start a query on another profile</a>

<a class="moved" id="create-a-profile-from-the-command-line" href="manage-connections.md#create-a-profile-from-the-command-line">Continue to Create a profile from the command line</a>

<a class="moved" id="advanced-settings-and-review" href="manage-connections.md#advanced-settings-and-review">Continue to Advanced settings and review</a>

<a class="moved" id="if-a-profile-fails-to-save" href="manage-connections.md#if-a-profile-fails-to-save">Continue to If a profile fails to save</a>

<a class="moved" id="check-the-active-database" href="manage-connections.md#check-the-active-database">Continue to Check the active database</a>

<a class="moved" id="manage-profiles-passwords-and-query-history" href="manage-connections.md#manage-profiles-passwords-and-query-history">Continue to Manage profiles, passwords and query history</a>

<a class="moved" id="choose-a-settings-directory" href="manage-connections.md#choose-a-settings-directory">Continue to Choose a settings directory</a>

<a class="moved" id="organize-connections" href="manage-connections.md#organize-connections">Continue to Organize connections</a>

<a class="moved" id="save-a-linux-password-or-connect-over-ssh" href="passwords.md#save-a-linux-password-or-connect-over-ssh">Continue to Save a Linux password or connect over SSH</a>

<a class="moved" id="change-an-expired-sql-password" href="passwords.md#change-an-expired-sql-password">Continue to Change an expired SQL password</a>

<a class="moved" id="development-servers" href="passwords.md#development-servers">Continue to Development servers</a>

<a class="moved" id="pin-a-server-certificate" href="passwords.md#pin-a-server-certificate">Continue to Pin a server certificate</a>

<a class="moved" id="rotate-a-pinned-certificate" href="passwords.md#rotate-a-pinned-certificate">Continue to Rotate a pinned certificate</a>

<a class="moved" id="choose-an-authentication-method" href="authentication.md#choose-an-authentication-method">Continue to Choose an authentication method</a>

<a class="moved" id="sign-in-with-kerberos" href="authentication.md#sign-in-with-kerberos">Continue to Sign in with Kerberos</a>

<a class="moved" id="before-connecting" href="authentication.md#before-connecting">Continue to Before connecting</a>

<a class="moved" id="create-or-edit-a-profile" href="authentication.md#create-or-edit-a-profile">Continue to Create or edit a profile</a>

<a class="moved" id="check-the-local-ticket" href="authentication.md#check-the-local-ticket">Continue to Check the local ticket</a>

<a class="moved" id="verify-the-domain-identity" href="authentication.md#verify-the-domain-identity">Continue to Verify the domain identity</a>

<a class="moved" id="sign-in-with-microsoft-entra-id" href="authentication.md#sign-in-with-microsoft-entra-id">Continue to Sign in with Microsoft Entra ID</a>

<a class="moved" id="manage-a-saved-sign-in" href="authentication.md#manage-a-saved-sign-in">Continue to Manage a saved sign-in</a>

<a class="moved" id="azure-sql-endpoints-and-clouds" href="authentication.md#azure-sql-endpoints-and-clouds">Continue to Azure SQL endpoints and clouds</a>

<a class="moved" id="private-link-and-custom-dns" href="authentication.md#private-link-and-custom-dns">Continue to Private Link and custom DNS</a>

<a class="moved" id="entra-mfa" href="authentication.md#entra-mfa">Continue to Entra MFA</a>

<a class="moved" id="azure-cli" href="authentication.md#azure-cli">Continue to Azure CLI</a>

<a class="moved" id="verify-both-methods-on-a-test-database" href="authentication.md#verify-both-methods-on-a-test-database">Continue to Verify both methods on a test database</a>

<a class="moved" id="run-sql-server-locally-with-docker" href="docker.md#run-sql-server-locally-with-docker">Continue to Run SQL Server locally with Docker</a>
