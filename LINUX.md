# Radverk on Linux

You only need **`radverk-linux.sh`**. Open a terminal in the folder containing the file and run

```sh
sh radverk-linux.sh
```

Type **`radverk`** to try the demo. If your shell can't find it, use `~/.local/bin/radverk`. Press `Esc`, then `q` to quit.

The installer works offline without `sudo`. It's an unsigned test build, so only run a copy you trust.

<details>
<summary>Where do I get the installer? Does it work on my distribution?</summary>

The installer comes with local test builds in `target/linux/`. It hasn't been published to GitHub Releases or the AUR yet. [Build it yourself](LINUX-DEVELOPMENT.md#build-the-linux-packages) or [use pacman or a tar archive](LINUX-DEVELOPMENT.md#install-the-packages-manually).

Use the same file on x86-64 Linux with glibc 2.34 or newer. We tested it on Arch, Fedora, Rocky Linux, Debian and Ubuntu. Use the same command on Omarchy. A full Omarchy desktop test is still pending.

</details>

## Connect to SQL Server

Replace the server, database and username below with your own. Radverk asks for the password when you connect.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
radverk lab
```

Already have a connection string? [Import it instead](README.md#connect-to-sql-server).

## Update or uninstall

- **Update** with the new file using `sh radverk-linux.sh --replace`.
- **Uninstall** with `rm ~/.local/bin/radverk`. Your profiles and saved passwords stay in place.

[Save a password](LINUX-DEVELOPMENT.md#save-a-password-in-secret-service) · [Copy and paste](LINUX-DEVELOPMENT.md#copy-and-paste) · [Optional SQL tools](README.md#manual-installation-and-development)
