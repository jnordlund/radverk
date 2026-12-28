# Local SQL Server in Docker

Use a separate development instance with sample data. You need Docker and permission to run local containers.

## Run SQL Server locally with Docker

Press `Ctrl+P`, search for **Docker** and choose **Local SQL Server containers**. You can also click **Docker** in Help. This manages real local containers even in the demo. Use a local Docker Engine Unix socket with Linux amd64 support. On ARM64 Linux and Apple Silicon the server needs amd64 emulation. Radverk itself runs natively.

1. Choose **New** (`n`). Enter a unique container name, an unused host port and a strong, unique test password for `sa`. Only `127.0.0.1` is published.
2. Use `Tab` or `↑` and `↓` to move between fields. Click ◀ or ▶ to change **Image** (SQL Server 2022 or 2025 Developer) or **Storage**. You can also use `←`, `→` or `Space`. **Container only** loses data on removal. **Named volume** is selected by default and keeps data on removal unless you explicitly erase it. Review the [Microsoft license](https://go.microsoft.com/fwlink/?linkid=857698). To accept it, press `Space` on **License** or click the checkbox before pressing `Ctrl+S` to create and start the server. Docker may download the image.
3. When **Ready** appears, press `p` to review a LOCAL profile for `master`. It uses TLS and trusts the loopback server's certificate. Press `Ctrl+T` to test, then `Ctrl+S` to review and `y` to save. In the demo, close **Profiles** and press `c` to open the saved profile, or run `radverk <profile-name>` directly.

With a running instance selected, press **u Disk** to measure the space used under `/var/opt/mssql`, including any backups there. This is a snapshot for that container, excluding the Docker image and other directories. Measure again after a restore.

**Optional AdventureWorks install.** Use a trusted full AdventureWorks, LT or DW backup compatible with your SQL Server version. Place it inside the container at a new path readable by SQL Server. For example, copy a local backup with `docker cp AdventureWorks2025.bak dev-db:/var/opt/mssql/data/AdventureWorks2025.bak` after checking that the destination is unused. Radverk does not download the sample.

1. Select the matching LOCAL or DEV connection at `127.0.0.1` and the published port. Use a login with restore permissions.
2. Open Docker, select the ready instance and press **a AdventureWorks**. Enter the absolute path inside the container. Use **Tab** to change the new database name if needed.
3. Press **Enter** to inspect the header. Check the container, backup and target, then press **y** to restore or **Esc** to cancel. Radverk checks the container again and never replaces an existing database. A matching backup name cannot establish trust. Check for partial files or databases after a failed restore.

Radverk masks the password and passes it through the Docker client's environment. Anyone with Docker access can inspect the container environment. Radverk never reads the password back from Docker. Re-enter it if you reopen the panel before saving the profile.

Select a managed container with the arrows, mouse or wheel. Press `r` to refresh, `t` to stop or `s` to start. Radverk checks readiness with the `sa` password from creation. If you changed that password in SQL Server, the list shows **Ready · new password**. Press `p` and enter the current password in the profile. If login fails, check Docker memory, amd64 support and the password policy. Stop the container before pressing `d` to remove it. In the review, `Space` toggles permanent deletion of a named volume. Press `y` to remove the container and keep its named volume. If you selected permanent volume deletion, only uppercase `D` confirms it. Use `Esc` or `Enter` to cancel. A retained volume remains in Docker under the displayed name. Manage it separately in Docker. Removing a container leaves saved profiles unchanged.
