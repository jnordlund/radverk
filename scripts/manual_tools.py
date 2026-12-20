"""Exercise the manual helper installation with a disposable home and SQL Server."""
import os
from pathlib import Path
import shutil
import subprocess

from database_sql import check_databases, check_dacpac
from installed_sql import expect_value, installed_terminal, profile


def install_tools(path, home):
    # Build from source without reusing obj/bin or overwriting a user's tools.
    root = Path(__file__).resolve().parents[1]
    env = dict(os.environ, HOME=str(home), DOTNET_CLI_HOME=str(home),
               DOTNET_GENERATE_ASPNET_CERTIFICATE="false", DOTNET_CLI_TELEMETRY_OPTOUT="1")
    env.setdefault("NUGET_PACKAGES", str(Path.home() / ".nuget/packages"))
    for tool in ("sql", "bacpac"):
        project = Path("tools") / tool
        shutil.copytree(root / project, path / project, ignore=shutil.ignore_patterns("bin", "obj"))
        destination = home / ".local/share/radverk" / tool
        subprocess.run(["dotnet", "restore", project, "--locked-mode"], cwd=path,
                       env=env, check=True, timeout=300)
        subprocess.run(["dotnet", "publish", project, "-c", "Release", "--no-restore",
                        "-o", destination], cwd=path, env=env, check=True, timeout=180)
        if not os.access(destination / f"radverk-{tool}", os.X_OK):
            raise RuntimeError(f"Missing executable for {tool}")
    print("PASS  Published both tools to the temporary home", flush=True)


def check_manual_tools(path, port, password, sqlcmd):
    binary = path / "cargo/bin/radverk"
    settings = path / "editor-settings"
    home = path / "home"
    # Security.framework resolves the user's Keychains relative to HOME.
    # Keep only that directory shared. The test owns a fresh profile UUID.
    (home / "Library").mkdir(parents=True)
    (home / "Library/Keychains").symlink_to(Path.home() / "Library/Keychains", target_is_directory=True)
    with profile(binary, settings, port, password), installed_terminal(binary, settings, home=home) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.send("4\r\x01")
        t.paste("select  912 as Chosen;\nselect 913 as Tail;")
        t.expect("INSERT", "912", "913")
        t.send("\x1b")
        for button in ("F7 Format", "F8 Run current"):
            t.expect(button, absent=("INSERT", "Install or update the SQL helper"))
            t.click(button)
            t.expect("Install or update the SQL helper. See README.", "select  912 as Chosen;",
                     "select 913 as Tail;", absent=("Run selection F5",))
            t.send("4")
        t.send("2d")
        t.expect("Databases", "radverk_alt", "i Import BACPAC", timeout=30)
        t.send("/radverk_test\r")
        t.expect("x Export BACPAC", absent=("Find database",))
        t.send("x")
        t.expect("Export BACPAC", "Save to")
        t.paste("missing.bacpac")
        t.send("\r")
        t.expect("Confirm BACPAC export", "Source   radverk_test", "y  Export")
        t.send("y")
        t.expect("Cannot start the BACPAC helper.", "Reinstall Radverk or see README.", "Enter  Close")
        if (settings / "missing.bacpac").exists():
            raise RuntimeError("Failed export left a file")
        t.send("\r")
        t.expect("i Import BACPAC", absent=("Enter  Close",))
        print("PASS  Missing SQL and BACPAC tools show setup guidance", flush=True)

        install_tools(path, home)
        t.send("d4")
        t.expect("F7 Format", "select  912 as Chosen;")
        t.send("\x1b[18~")
        t.expect("SQL formatted", "SELECT 912 AS Chosen;", "SELECT 913 AS Tail;", timeout=30)
        t.click("912")
        t.send("\x1b[19~")
        t.expect("Done", "Read-only grid", "1 row", absent=("1/2", "2/2"), timeout=30)
        expect_value(t, 912)
        t.click("Messages")
        t.expect("1 result set", "· Selection")
        print("PASS  F7 formatted both statements and F8 ran only the current one", flush=True)

    check_databases(path, port, password, sqlcmd, home=home)
    check_dacpac(path, port, password, sqlcmd, home=home)
