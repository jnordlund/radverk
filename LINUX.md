# Radverk on Linux

Install or update Radverk on x86-64 Linux without `sudo`. This command runs the latest unsigned Linux installer, including preview releases.

```sh
curl -fsSL https://jnordlund.github.io/radverk/install | sh
```

Type **`radverk`** to try the demo. If your shell can't find it, use `~/.local/bin/radverk`. Press `Esc`, then `q` to quit.

<details>
<summary>Supported distributions and offline installation</summary>

Use the same command on Omarchy, Arch, Fedora, Rocky Linux, Debian and Ubuntu. You need glibc 2.34 or newer. We tested all of these distributions except a full Omarchy desktop.

For offline installation, download `radverk-linux.sh` from the [latest release that includes it](https://github.com/jnordlund/radverk/releases) and run `sh radverk-linux.sh`. You can also [build it yourself](LINUX-DEVELOPMENT.md#build-the-linux-packages) or [use pacman or a tar archive](LINUX-DEVELOPMENT.md#install-the-packages-manually).

</details>

## Connect to SQL Server

Replace the server, database and username below with your own. Radverk asks for the password when you connect.

```sh
radverk profile add lab DEV sql.example.test,1433 Sample reader
radverk lab
```

Already have a connection string? [Import it instead](README.md#connect-to-sql-server).

## Update or uninstall

Run `radverk --version` or `radverk -V` to check your build. For example, `radverk 0.1.1-linux.3` means Linux Preview 3. Previews 1 and 2 both report `radverk 0.1.1`.

- **Update** by running the same curl command again. If you installed a different build, check `~/.local/bin/radverk` before using `| sh -s -- --replace` to replace it. Offline, run `sh radverk-linux.sh --replace`.
- **Uninstall** with `rm -f ~/.local/bin/radverk ~/.local/share/radverk/installed.sha256`. Your profiles and saved passwords stay in place.

[Save a password](LINUX-DEVELOPMENT.md#save-a-password-in-secret-service) · [Copy and paste](LINUX-DEVELOPMENT.md#copy-and-paste) · [Optional SQL tools](README.md#manual-installation-and-development)
