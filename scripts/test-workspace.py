"""Restore synthetic SQL files from an actual read-only macOS WebDAV mount."""
from contextlib import contextmanager, nullcontext
import argparse
import json
import os
from pathlib import Path
import secrets
import select
import signal
import socket
import subprocess
import tempfile
import time
import uuid

from cargo_build import build_release
from rex_terminal import HEADLESS, Terminal, rex_session

ROOT = Path(__file__).resolve().parents[1]
HOST = "127.0.0.1"
BINARY = ROOT / "target/release/radverk"


@contextmanager
def webdav(root, files):
    # Run the system Apache with a private config and only synthetic documents.
    with socket.socket() as sock:
        sock.bind((HOST, 0))
        port = sock.getsockname()[1]
    conf = root / "httpd.conf"
    modules = ("mpm_event", "unixd", "authz_core", "dav", "dav_fs", "log_config")
    conf.write_text("".join(f"LoadModule {m}_module /usr/libexec/apache2/mod_{m}.so\n" for m in modules)
                    + f"""
ServerRoot "{root}"
DefaultRuntimeDir "{root}"
ServerName {HOST}
Listen {HOST}:{port}
PidFile httpd.pid
ErrorLog /dev/stderr
CustomLog requests.log "%m %U %>s %B"
DavLockDB locks
DocumentRoot "{files}"
<Directory />
    Require all denied
</Directory>
<Directory "{files}">
    Options None
    Dav On
    Require method GET OPTIONS PROPFIND
</Directory>
""")
    with subprocess.Popen(["/usr/sbin/httpd", "-X", "-f", conf], cwd=root) as server:
        try:
            for _ in range(100):
                if server.poll() is not None:
                    raise RuntimeError("Temporary WebDAV server failed to start")
                try:
                    with socket.create_connection((HOST, port), timeout=1):
                        break
                except ConnectionRefusedError:
                    time.sleep(0.03)
            else:
                raise RuntimeError("Temporary WebDAV server did not respond")
            yield f"http://{HOST}:{port}/", server
        finally:
            server.terminate()


@contextmanager
def mounted(url, volume):
    try:
        subprocess.run(["/sbin/mount_webdav", "-S", "-o", "rdonly,nobrowse",
                        url, volume], check=True, timeout=25)
        if not volume.is_mount() or not os.statvfs(volume).f_flag & os.ST_RDONLY:
            raise RuntimeError("Expected a read-only WebDAV mount")
        yield
    finally:
        if volume.is_mount():
            subprocess.run(["/sbin/umount", volume], check=True, timeout=15)


def workspace(settings, directory, port):
    settings.mkdir()
    profile = str(uuid.uuid4())
    (settings / "config.toml").write_text(f"""[[profiles]]
id = "{profile}"
name = "restore"
environment = "DEV"
group = ""
host = "{HOST}"
port = {port}
database = "Blue"
user = "fixture"
{'secret_service = true' if HEADLESS else ''}
""")
    path = settings / "workspaces" / f"{profile}.json"
    path.parent.mkdir()
    targets = [{"profile": profile, "database": db} for db in ("Blue", "Green")]
    tabs = [{"target": targets[i % 2], "file": str(directory / f"tab{i}.sql")} for i in range(100)]
    state = {"active": 57, "tree": targets[0], "tabs": tabs}
    path.write_text(json.dumps(state))
    return path, state


def restore(settings, case):
    # Prepare a PTY first so the timer excludes creation of the Rex session.
    label = "radverk-restore-" + secrets.token_hex(4)
    with rex_session(label, "--cwd", settings, "--shell=none", "--env", f"RADVERK_CONFIG_DIR={settings}",
                     "--", "/bin/sh", "-c", 'echo ready-to-restore; read -r start; exec "$1" restore',
                     "start", BINARY) as (block, child):
        t = Terminal(block, child)
        t.expect("ready-to-restore")
        expected = {
            "initial": ("Restored", "DEV / Green", "SELECT 57;"),
            "changed": ("1 unavailable", "DEV / Blue", "SELECT 5800;"),
            "offline": ("100 unavailable", "DEV / Green", "Missing"),
            "recovered": ("Restored", "DEV / Green", "SELECT 5700;"),
        }
        start = time.monotonic()
        t.send("\r")
        try:
            t.expect(*expected[case], "Run F5", timeout=30, interval=0.005)
            elapsed = time.monotonic() - start
            if case == "offline":
                # Editing a placeholder still requires an explicit discard.
                t.send("4\r")
                t.expect("INSERT")
                t.paste("SELECT 9999;")
                t.send("\x1b")
                t.expect("SELECT 9999;", absent=("INSERT",))
                t.send("q")
                t.expect("Discard unsaved SQL?")
                t.send("\x1b")
                t.expect("SELECT 9999;", absent=("Discard unsaved SQL?",))
                t.send("q")
                t.expect("Discard unsaved SQL?")
                t.send("y")
            elif case == "changed":
                t.send("3\x1b[A\r")
                t.expect("DEV / Green", "Missing", absent=("SELECT 5800;",))
                t.send("q")
            else:
                t.send("3\x1b[B\r")
                t.expect("DEV / Blue", "SELECT 58;" if case == "initial" else "SELECT 5800;")
                t.send("q")
            if child.wait(timeout=10):
                raise RuntimeError("Radverk did not exit cleanly")
        except Exception:
            print(t.screen, flush=True)
            raise
    return elapsed


def measure(root, files, port, url=None):
    directory = root / "webdav" if url else files
    settings = root / ("network" if url else "local")
    for i in range(100):
        (files / f"tab{i}.sql").write_text(f"SELECT {i};")
    path, state = workspace(settings, directory, port)
    for case in ("initial", "changed", "offline", "recovered"):
        if case == "offline" and not url:
            continue
        if case == "changed":
            (files / "tab57.sql").unlink()
            (files / "tab58.sql").write_text("SELECT 5800;")
        if case == "recovered":
            (files / "tab57.sql").write_text("SELECT 5700;")
        online = url and case != "offline"
        with mounted(url, directory) if online else nullcontext():
            log = root / "requests.log"
            offset = log.stat().st_size if online else 0
            elapsed = restore(settings, case)
            if online:
                requests = log.read_bytes()[offset:].decode().splitlines()
                fetched = {name for method, name, status, _ in map(str.split, requests)
                           if method == "GET" and status in ("200", "206")}
                expected = {"/" + f.name for f in files.glob("*.sql")}
                if not expected.issubset(fetched):
                    raise RuntimeError(f"Only {len(fetched & expected)} SQL files fetched")
        state["active"] = 57 if case in ("changed", "offline") else 58
        if json.loads(path.read_text()) != state:
            raise RuntimeError("Lost tab order, target, active tab or file reference")
        print(f"PASS  {settings.name} {case}: {elapsed*1000:.0f} ms", flush=True)


def check_stall(root, files, port, url, server):
    # Use uncached paths and hold only our private single-process Apache instance.
    settings = root / "stall"
    volume = root / "webdav"
    path, state = workspace(settings, volume, port)
    local = root / "local.sql"
    local.write_text("SELECT 901;")
    extra = root / "extra.sql"
    extra.write_text("SELECT 904;")
    (files / "slow.sql").write_text("SELECT 902;")
    (files / "other.sql").write_text("SELECT 903;")
    state["active"] = 0
    state["tabs"] = state["tabs"][:3]
    for tab, file in zip(state["tabs"], [volume / "slow.sql", local, volume / "other.sql"]):
        tab["file"] = str(file)
    path.write_text(json.dumps(state))
    label = "radverk-stall-" + secrets.token_hex(4)
    with mounted(url, volume), rex_session(
        label, "--cwd", settings, "--shell=none", "--env", f"RADVERK_CONFIG_DIR={settings}",
        "--", "/bin/sh", "-c", 'echo ready-to-restore; read -r start; exec "$1" restore',
        "start", BINARY,
    ) as (block, child):
        t = Terminal(block, child)
        t.expect("ready-to-restore")
        log = root / "requests.log"
        offset = log.stat().st_size
        start = time.monotonic()
        try:
            server.send_signal(signal.SIGSTOP)
            t.send("\r")
            t.expect("Loading", "DEV / Blue", "Run F5", timeout=2)
            t.send("3\x1b[B\r")
            t.expect("DEV / Green", "SELECT 901;", timeout=2)
            print(f"PASS  Local SQL during stall in {(time.monotonic()-start)*1000:.0f} ms", flush=True)
            t.send("\x0f")  # Open a new local file while the restore workers are blocked.
            t.expect("Open UTF-8 SQL")
            t.paste(extra)
            t.send("\r")
            t.expect("SELECT 904;", "extra.sql", timeout=2)
            t.send("\x17")  # Close just the extra tab.
            t.expect("Loading", absent=("SELECT 904;",))
            t.send("3\x1b[A\x1b[A\r")
            t.expect("Loading", "DEV / Blue", "slow.sql")
            t.send("4\r")
            t.expect("INSERT")
            t.paste("SELECT 9999;")
            t.send("\x1b")
            t.expect("SELECT 9999;", absent=("INSERT",))
            t.send("q")
            t.expect("Discard unsaved SQL?")
            t.send("\x1b")
            t.expect("SELECT 9999;", absent=("Discard unsaved SQL?",))
            # Keep the mount stalled past startup and exercise input again.
            time.sleep(max(0, 3 - (time.monotonic() - start)))
            t.send("q")
            t.expect("Discard unsaved SQL?", timeout=2)
            t.send("\x1b")
            t.expect("SELECT 9999;", absent=("Discard unsaved SQL?",))
        finally:
            server.send_signal(signal.SIGCONT)
            print(f"TIMING  WebDAV paused for {time.monotonic()-start:.2f} s", flush=True)
        t.send("3\x1b[B\x1b[B\r")
        t.expect("SELECT 903;", "DEV / Blue", timeout=15)
        t.send("3\x1b[A\x1b[A\r")
        t.expect("Draft", "SELECT 9999;", absent=("SELECT 902;", "Loading"))
        t.send("q")
        t.expect("Discard unsaved SQL?")
        t.send("y")
        if child.wait(timeout=10):
            raise RuntimeError("Radverk did not exit cleanly after the stall")
        fetched = log.read_bytes()[offset:].decode().splitlines()
        if not all(any(line.startswith(f"GET /{name}.sql 20") for line in fetched)
                   for name in ("slow", "other")):
            raise RuntimeError("Expected both WebDAV files to be fetched after resume")
    if json.loads(path.read_text()) != state:
        raise RuntimeError("Stall changed workspace file references or targets")
    print("PASS  WebDAV recovered, late SQL did not replace edits, discard required")


def check_layout(root, files, port):
    settings = root / "layout"
    (files / "tab57.sql").write_text("SELECT 57;", encoding="utf-8")
    path, state = workspace(settings, files, port)
    state["tabs"] = [state["tabs"][57]]
    state["active"] = 0
    path.write_text(json.dumps(state))

    for phase in ("edit", "restore", "reset"):
        label = "radverk-layout-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", settings, "--shell=none", "--env",
                         f"RADVERK_CONFIG_DIR={settings}", "--", BINARY, "restore") as (block, child):
            t = Terminal(block, child)
            try:
                t.resize(120, 34)
                t.expect("Restored", "DEV / Green", "F1 Layout")
                if phase == "edit":
                    # Resolve the two-row first-use prompt before measuring the layout.
                    t.expect("Auto-copy SQL for restore?")
                    t.click("Auto-copy SQL")
                    t.expect("K Keep off", "T Enable")
                    t.click("K Keep off")
                    t.expect("Recovery updated.", "Auto-copy OFF")
                    t.send("\x1b")
                    t.expect("F1 Layout", absent=("Workspace recovery", "Auto-copy SQL"))
                    # Rex mouse positions are one-based. Start on an unused part of each border.
                    for x, y, u, v in [(31, 12, 39, 12), (115, 9, 115, 12),
                                       (8, 6, 8, 8), (16, 26, 16, 24)]:
                        t.send(f"\x1b[<0;{x};{y}M\x1b[<32;{u};{v}M\x1b[<0;{u};{v}m")
                    t.click("F1 Layout")
                    t.expect("Panel layout", "39 columns", "12 rows", "Objects   15 rows")
                    t.send("\x1b[C\r5")
                    t.expect("z Maximize", "SELECT 57;", absent=("Panel layout",))
                    t.click("z Maximize")
                    t.expect("z Restore", "DEV / Green", "[5] Results", absent=("SELECT 57;",))
                elif phase == "restore":
                    t.resize(80, 24)
                    t.expect("z Restore", "[5] Results", "DEV / Green", absent=("SELECT 57;",))
                    t.send("4")
                    t.expect("[4] Query", "SELECT 57;", "5 Results", absent=("[5] Results",))
                    t.click("z Restore")
                    t.expect("z Maximize", "[5] Results")
                    t.resize(120, 34)
                    t.expect("Connections", "SELECT 57;")
                    t.click("F1 Layout")
                    t.expect("40 columns", "12 rows", "Objects   15 rows")
                    t.click("Reset layout")
                    t.expect("z Maximize", absent=("Panel layout",))
                else:
                    t.expect("Connections", "SELECT 57;", "z Maximize")
                    if t.position("[4] Query")[0] != 35 or t.position("[5] Results")[1] != 10:
                        raise RuntimeError("Default panel sizes were not restored")
                t.send("q")
                if child.wait(timeout=10):
                    raise RuntimeError("Layout session did not exit cleanly")
            except Exception:
                print(t.screen, flush=True)
                raise
        saved = json.loads(path.read_text())
        if phase == "edit":
            layout = saved.pop("layout")
            if layout != {"maximized": 4,
                          "preferences": {"preset": "Auto", "pinned": False, "basis": [120, 31, 31, 31]},
                          "splits": {"sidebar": 40, "query": 12,
                                     "connections": 8, "queries": 8}}:
                raise RuntimeError(f"Unexpected saved layout {layout}")
        if saved != state:
            raise RuntimeError("Layout changed workspace contents")
    print("PASS  Four panel dividers, maximize, compact restart and layout reset", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--layout", action="store_true", help="only check local layout restoration")
    args = parser.parse_args()
    def terminate(*_):
        raise SystemExit("Workspace test interrupted")

    signal.signal(signal.SIGTERM, terminate)
    build_release()
    subprocess.run([BINARY, "--version"], check=True)
    with tempfile.TemporaryDirectory(prefix="radverk-storage-", dir=None if HEADLESS else "/private/tmp") as directory, \
            socket.socket() as listener:
        root = Path(directory)
        files = root / "files"
        files.mkdir()
        (root / "webdav").mkdir()
        listener.bind((HOST, 0))
        listener.listen()
        port = listener.getsockname()[1]
        check_layout(root, files, port)
        if not args.layout:
            measure(root, files, port)
            if not HEADLESS:
                with webdav(root, files) as (url, server):
                    measure(root, files, port, url)
                    check_stall(root, files, port, url, server)
        if select.select([listener], [], [], 0)[0]:
            raise RuntimeError("Unexpected database connection")
        print("PASS  No database connection during workspace restoration")


if __name__ == "__main__":
    main()
