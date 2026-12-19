# Connections

## Connect to SQL Server

Use **SQL Server authentication** with a username and password. Start with a read-only login on a test database. Radverk requires TLS. macOS stores passwords in Keychain. Linux uses session passwords by default. Windows integrated authentication and Microsoft Entra ID are unsupported.

**Have a connection string?** Run this command and paste your ADO.NET connection string at the hidden prompt.

```sh
radverk profile import lab DEV
```

**Have a server name and login instead?** Replace the server, database and username below. On macOS, Radverk prompts for the password when saving. On Linux, it prompts when you test or open the profile. To save the password in your Linux desktop keyring, append `--secret-service` to `profile add` or `profile import`.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
```

Either command creates a profile called `lab`. Test the connection and open it with

```sh
radverk profile test lab
radverk lab
```

In **Connections**, select your profile and press `Enter` to browse its tables. To switch databases, press `d` and choose one for **new tabs**. Existing tabs keep their original database.

## Run SQL Server locally with Docker

**Source build only.** Press `Ctrl+P`, search for **Docker** and choose **Local SQL Server containers**. You can also click **Docker** in Help. This manages real local containers even in the demo. Use a local Docker Engine Unix socket with Linux amd64 support. On Apple Silicon the server needs amd64 emulation.

1. Choose **New** (`n`). Enter a unique container name, an unused host port and a strong, unique test password for `sa`. Only `127.0.0.1` is published.
2. Use `Tab` to move and `Space` or a click to switch between the Microsoft SQL Server 2022 and 2025 Developer images. **Container only** loses data on removal. **Named volume** keeps it by default. Review and accept the [Microsoft license](https://go.microsoft.com/fwlink/?linkid=857698) before pressing `Ctrl+S` to create and start the server. Docker may download the image.
3. When **Ready** appears, press `p` to review a LOCAL profile for `master`. It uses TLS and trusts the loopback server's certificate. Press `Ctrl+T` to test, then `Ctrl+S` to review and `y` to save. The demo stays simulated. Open the saved profile with `radverk <profile-name>`.

Radverk masks the password and passes it through the Docker client's environment. Anyone with Docker access can inspect the container environment. Radverk never reads the password back from Docker. Re-enter it if you reopen the panel before saving the profile.

Select a managed container with the arrows, mouse or wheel. Press `r` to refresh, `t` to stop or `s` to start. If login fails, check Docker memory, amd64 support and the password policy. Stop the container before pressing `d` to remove it. In the review, `Space` toggles permanent deletion of a named volume. Press `y` to confirm or `Esc` or `Enter` to cancel. A retained volume remains in Docker under the displayed name. Manage it separately in Docker. Removing a container leaves saved profiles unchanged.

## Check the active database

Before running SQL, read the environment and database in **Query**. Each tab keeps its own target. Select a different database in **Objects** and open a new tab to use it. On PROD, review every custom query before confirming. The fixed table preview runs immediately.

## Manage profiles, passwords and query history

Press `Esc`, then `1` and `p` to manage profiles in **Connections**, or run `radverk profile list` in your terminal. Use `LOCAL`, `DEV`, `STAGE` or `PROD` to label each environment.

Radverk stores settings in `~/.config/radverk/config.toml`. Passwords stay in macOS Keychain, Linux Secret Service or session memory. History stays in memory by default. Starting with `radverk lab --local-history` saves submitted SQL for that profile **in plain text**, including any sensitive values.

## Save a Linux password or connect over SSH

Linux prompts for a password when opening or testing a connection. With session storage, importing a connection string discards any password it contains. Press `1`, select a profile and press `u` to supply a password for the current process.

- **Save a password** in an unlocked Secret Service keyring such as GNOME Keyring. Use `radverk profile edit lab --secret-service` or choose **Secret Service** under **Password storage** in the profile editor.
- **Bypass the keyring once** with `radverk lab --session-only` or `radverk profile test lab --session-only`. This works over SSH and leaves the saved password intact.
- **Stop saving** with `radverk profile edit lab --session-only`. This removes the keyring entry. Unlock the keyring before changing or deleting a saved login.

Save open SQL before editing credentials or switching storage. These changes reset the profile's workspace.

## Organize connections

**Source build only.** This feature is newer than the macOS 0.1.1 and Linux 0.1.2 releases.

In **Connections** (`1`), press `p` to open **Profiles**. Select a profile and press `e`. Set **Group** to a name such as `Team` or a path such as `Team/Orders`. Change the path to move the profile, or clear it with `Ctrl+U` to return it to the top level. Leave the password blank when only moving a profile. Press `Ctrl+S` to review and `y` to save.

- In the connection tree, use `↑` and `↓` to browse, `PgUp` and `PgDn` to page through the list, or `Home` and `End` to jump to the first or last visible entry. Click a group or press `Enter` to toggle it. `←` collapses a group or moves to its parent. `→` expands it or selects its first child. A group never connects to SQL Server. The workspace remembers collapsed groups.
- Select a group and press `g` or click **Edit group** to rename or move the entire branch and set its color. Use a free destination path. Review with `Ctrl+S` and confirm with `y`. Existing tabs keep their databases and sessions.
- Enter a six-digit color such as `18BFAA`, or clear it to inherit. A profile's own diamond color takes precedence over the nearest group color. The environment label keeps its warning color.
