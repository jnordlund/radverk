"""Exercise the local Docker dialog in a dedicated Rex session with synthetic data."""
from pathlib import Path
import os
import secrets
import socket
import subprocess
import sys
import tempfile

from rex_terminal import HEADLESS, REX, Terminal, rex_env, rex_session

ROOT = Path(__file__).resolve().parents[1]
IMAGE = "mcr.microsoft.com/mssql/server:2022-latest"
LABEL = "io.radverk.sql-server"


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, stderr=subprocess.PIPE, timeout=180).strip()


def inspect(container, template):
    return docker("container", "inspect", "--format", template, container)


def exercise(t, name, other, owned, purge):
    password = "Aa7!" + secrets.token_hex(18)
    t.resize(80, 24)
    t.expect("Try the demo")
    t.send("d")
    t.expect("SIMULATED")
    t.send("\x10docker\r")
    t.expect("n New", absent=(other,))
    t.click("n New")
    t.expect("sa password")
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = str(listener.getsockname()[1])
        t.send(name + "\t\x15" + port + "\t")
        # Never pass the password in argv, including Rex's argv.
        if HEADLESS:
            t.paste(password)
        else:
            subprocess.run([REX, "send", "-b", t.block], input=f"\x1b[200~{password}\x1b[201~",
                           env=rex_env(), text=True, check=True, timeout=10)
        t.expect("••••••••", absent=(password,))
        if purge:
            t.click("Image")
            t.expect("2025-latest")
        t.expect("Named volume")
        t.click("Storage")
        t.expect("Container only")
        t.click("Storage")
        t.expect("Named volume")
        t.click("Ctrl+S Create")
        t.expect("Accept the Microsoft")
        t.click("License")
        t.expect("[x] I accept")
        t.send("\x13")
        t.expect("Cannot bind", timeout=15)
    t.click("Ctrl+S Create")
    t.expect("p LOCAL profile", name, "Ready", absent=(password, other), timeout=160)
    t.click("u Disk")
    t.expect("MiB", "Disk usage refreshed", timeout=20)
    t.click("a AdventureWorks")
    t.expect("Select a LOCAL or DEV profile", "p LOCAL profile")
    cid = inspect(name, "{{.Id}}")
    volume = "radverk-" + inspect(cid, '{{index .Config.Labels "' + LABEL + '"}}')
    owned.append((cid, volume))
    assert docker("port", cid, "1433/tcp") == "127.0.0.1:" + port
    assert inspect(cid, '{{range .Mounts}}{{.Name}}{{end}}') == volume
    assert password not in docker("logs", cid)
    t.click("p LOCAL profile")
    t.expect("New connection profile", "LOCAL", "127.0.0.1", port, "master", "Ctrl+T Test",
             "••••••••", absent=(password,))
    t.click("Ctrl+T Test")
    t.expect("Connected. Login and database verified.", timeout=30)
    t.send("\x13")
    t.expect("Save connection profile", absent=(password,))
    for label in ["New connection profile", "Connection profiles", "SIMULATED"]:
        t.send("\x1b")
        t.expect(label)
    sql = ["exec", cid, "/bin/sh", "-c",
           'export SQLCMDPASSWORD="$MSSQL_SA_PASSWORD"; '
           'exec /opt/mssql-tools18/bin/sqlcmd -U sa -C -S localhost -b -Q "$1"', "test"]
    docker(*sql, "CREATE TABLE master.dbo.Probe (id int); INSERT master.dbo.Probe VALUES (38)")
    t.send("\x10docker\r")
    t.expect("p LOCAL profile", name, absent=(other,))
    t.click(name)
    t.click("t Stop")
    t.expect("d Remove", "exited", timeout=45)
    t.click("d Remove")
    t.expect("Remove SQL Server container?", "[ ] Permanently", volume)
    t.click("Permanently")
    t.expect("[x] Permanently")
    t.click("Esc Cancel")
    t.expect("s Start")
    assert inspect(cid, "{{.State.Status}}") == "exited"
    t.send("s")
    t.expect("p LOCAL profile", "Ready", timeout=140)
    docker(*sql, "IF NOT EXISTS (SELECT * FROM master.dbo.Probe WHERE id = 38) THROW 50000, 'Missing row', 1")
    t.send("t")
    t.expect("d Remove", timeout=45)
    t.send("d")
    t.expect("[ ] Permanently")
    if purge:
        t.send(" ")
        t.expect("[x] Permanently")
        t.send("y")
        t.expect("D Remove and erase volume")
    t.send("D" if purge else "y")
    t.expect("Removed container", "n New", absent=(name, other), timeout=30)
    assert cid not in docker("ps", "-aq", "--no-trunc").splitlines()
    assert (volume in docker("volume", "ls", "-q").splitlines()) != purge
    t.send("\x1b")
    t.expect("SIMULATED")
    t.send("q")
    assert t.child.wait(timeout=10) == 0


def main():
    if os.getenv("ACCEPT_EULA") != "Y":
        sys.exit("Set ACCEPT_EULA=Y only if you accept the SQL Server Developer license.")
    host = os.getenv("DOCKER_HOST") if not os.getenv("DOCKER_CONTEXT") else None
    host = host or docker("context", "inspect", "--format", "{{.Endpoints.docker.Host}}")
    if not host.startswith("unix:///"):
        sys.exit("Use a local Docker context.")
    os.environ.pop("DOCKER_CONTEXT", None)
    os.environ["DOCKER_HOST"] = host
    if docker("ps", "-aq", "--filter", "label=" + LABEL):
        sys.exit("Use a test daemon without existing Radverk containers.")
    binary = Path(sys.argv[1]).resolve(strict=True)
    name = "radverk-test-" + secrets.token_hex(6)
    other = "unrelated-" + secrets.token_hex(6)
    unrelated = docker("create", "--platform", "linux/amd64", "--name", other,
                       "--label", "io.radverk.e2e=fixture",
                       "--entrypoint", "/bin/true", IMAGE)
    owned = []
    try:
        for purge in [False, True]:
            with tempfile.TemporaryDirectory(dir=ROOT / "target") as root:
                with rex_session(name, "--cwd", root, "--shell=none", "--", "/usr/bin/env", "-u", "DOCKER_CONTEXT", "DOCKER_HOST=" + host,
                                 "RADVERK_CONFIG_DIR=" + root, str(binary)) as (block, child):
                    exercise(Terminal(block, child), name, other, owned, purge)
            assert inspect(unrelated, "{{.State.Status}}") == "created"
            print("PASS  Local SQL Server lifecycle with", "deleted" if purge else "retained", "volume")
    finally:
        for cid in docker("ps", "-aq", "--no-trunc", "--filter", "name=^/" + name + "$",
                          "--filter", "label=" + LABEL).splitlines():
            owned.append((cid, "radverk-" + inspect(cid, '{{index .Config.Labels "' + LABEL + '"}}')))
        for cid, volume in set(owned):
            if cid in docker("ps", "-aq", "--no-trunc").splitlines():
                docker("rm", "-f", cid)
            if volume in docker("volume", "ls", "-q", "--filter", "label=" + LABEL + "=" + volume[8:]).splitlines():
                docker("volume", "rm", volume)
        docker("rm", unrelated)


if __name__ == "__main__":
    main()
