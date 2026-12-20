"""Measure a real BACPAC round trip in the disposable Linux SQL Server fixture."""
import os
import re
import subprocess
from time import monotonic

import pexpect
import pyte
from e2e_diagnostics import snapshot_on_error


TABLES = 256
ROWS = 4096
SOURCE = "rv_large"
TARGET = "rv_restored"
PACKAGE = "large.bacpac"
HOME = "\x1b[H"
END = "\x1b[F"
POSITION = re.compile(r"(\d+) / (\d+)  (● LIVE|Paused|Finished)")


def seed(sqlcmd):
    # Many tables produce activity throughout the transfer. Random bytes keep
    # the 1 GiB payload large even after BACPAC compression.
    print(f"Creating {TABLES} tables with {TABLES * ROWS:,} rows (1 GiB payload)", flush=True)
    sql = [f"""CREATE DATABASE {SOURCE};
GO
ALTER AUTHORIZATION ON DATABASE::{SOURCE} TO radverk_probe;
GRANT CREATE ANY DATABASE TO radverk_probe;
USE {SOURCE};
SET NOCOUNT ON;"""]
    for i in range(TABLES):
        sql.append(f"""CREATE TABLE dbo.Batch{i:03} (id int PRIMARY KEY, payload binary(1024) NOT NULL);
INSERT dbo.Batch{i:03} SELECT value, CRYPT_GEN_RANDOM(1024) FROM GENERATE_SERIES(1, {ROWS});""")
    subprocess.run(sqlcmd, input=("\n".join(sql) + "\nGO\n").encode(), check=True, timeout=600)


def verify(sqlcmd):
    checks = []
    for i in range(TABLES):
        table = f"dbo.Batch{i:03}"
        checks.append(f"""IF (SELECT COUNT(*) FROM {SOURCE}.{table}) <> {ROWS}
    OR (SELECT COUNT(*) FROM {TARGET}.{table}) <> {ROWS}
    OR EXISTS (SELECT 1 FROM {SOURCE}.{table} s FULL JOIN {TARGET}.{table} t ON s.id=t.id
               WHERE s.id IS NULL OR t.id IS NULL OR s.payload <> t.payload)
    THROW 51000, 'Incorrect round trip for {table}', 1;
GO""")
    subprocess.run(sqlcmd, input=("\n".join(checks) + "\n").encode(), check=True, timeout=300)
    print("PASS  All source and imported keys and payloads matched in a separate SQL session")


class Terminal:
    def __init__(self, child):
        self.child = child
        self.screen = pyte.Screen(80, 24)
        self.stream = pyte.Stream(self.screen)
        self.text = ""

    def read(self):
        try:
            self.stream.feed(self.child.read_nonblocking(65536, timeout=0.1))
            self.text = "\n".join(self.screen.display)
        except pexpect.TIMEOUT:
            pass

    def expect(self, *labels, timeout=30):
        deadline = monotonic() + timeout
        while not all(label in self.text for label in labels):
            if monotonic() > deadline:
                raise TimeoutError(f"Missing terminal labels {labels}")
            self.read()

    def cancel(self, operation, path):
        self.child.send("y")
        self.expect("● LIVE", f"F6  Cancel {operation}", timeout=60)
        self.expect("dbo.Batch", timeout=120)
        started = monotonic()
        self.child.send("\x1b[17~")
        self.expect("Finished", "Enter  Close", timeout=30)
        forced_stop = (operation == "import" and monotonic() - started >= 10
                       and "Outcome unknown. Check the server before retrying." in self.text)
        if f"{operation.capitalize()} cancelled" not in self.text and not forced_stop:
            raise RuntimeError(f"Expected {operation} cancellation")
        if operation == "export" and (path.exists() or list(path.parent.glob(".radverk-*"))):
            raise RuntimeError("Cancelled export left files behind")
        self.child.send("\r")
        self.expect("i Import BACPAC")
        print(f"PASS  Cancelled large {operation} after table activity", flush=True)

    def measure(self, operation, database):
        started = last_tick = monotonic()
        self.child.send("y")
        clock = None
        longest_gap = 0
        page = paused_at = None
        followed = saw_table = False
        while True:
            self.read()
            now = monotonic()
            timer = re.search(rf"{database} +((?:\d+h )?(?:\d+m )?\d+s)", self.text)
            if timer and timer[1] != clock:
                longest_gap = max(longest_gap, now - last_tick)
                clock, last_tick = timer[1], now
            if now - last_tick > 3 or now - started > 900:
                raise TimeoutError(f"{operation} stalled after {now - started:.2f}s (clock {clock})")

            position = POSITION.search(self.text)
            if not position:
                continue
            visible, total = map(int, position.group(1, 2))
            state = position[3]
            if state == "Finished" and "Enter  Close" in self.text:
                break
            if page is None and state == "● LIVE" and total >= 20:
                self.child.send(HOME)
                self.expect("Paused", f"Starting {operation}", timeout=3)
                page, paused_at = map(int, POSITION.search(self.text).group(1, 2))
            elif page is not None and not followed and total > paused_at:
                # The event count should advance without moving the first page.
                if visible != page or state != "Paused" or f"Starting {operation}" not in self.text:
                    raise RuntimeError("New events moved the paused log")
                self.child.send(END)
                self.expect("● LIVE", timeout=3)
                followed = True
            elif followed and state == "● LIVE" and visible == total and "dbo.Batch" in self.text:
                saw_table = True

        duration = now - started
        success = f"BACPAC {operation}ed" in self.text
        print(f"{operation}: {duration:.2f}s, {total} events, max clock gap {longest_gap:.2f}s, "
              f"{'success' if success else 'failed'}", flush=True)
        if not success or not saw_table or clock in (None, "0s") or longest_gap > 3:
            raise RuntimeError(f"{operation} did not complete with responsive activity")

        # Home should still reach the oldest retained page after rollover.
        self.child.send(HOME)
        self.expect("Latest 500", f"{total - 500 + page} / {total}  Finished", timeout=3)
        self.child.send("\x1b[6~")  # Page Down
        self.expect(f"{total - 500 + 2 * page} / {total}  Finished", timeout=3)
        self.child.send(END)
        self.expect(f"{total} / {total}  Finished", "Completed", timeout=3)
        print(f"PASS  {operation} activity scrolled during transfer and after completion", flush=True)
        self.child.send("\r")
        self.expect("i Import BACPAC")


def check_large_bacpac(path, binary, port, password, ca, sqlcmd):
    seed(sqlcmd)
    env = dict(HOME=str(path), RADVERK_CONFIG_DIR=str(path / "profiles"), SSL_CERT_FILE=str(ca),
               PATH=os.environ["PATH"], LANG="C.UTF-8")
    for key in ("DOTNET_ROOT", "DOTNET_ROOT_X64", "DOTNET_ROOT_ARM64", "LD_LIBRARY_PATH"):
        if key in os.environ:
            env[key] = os.environ[key]
    subprocess.run([binary, "profile", "add", "lab", "DEV", f"127.0.0.1,{port}",
                    "radverk_test", "radverk_probe"], env=env, check=True, timeout=15)
    with pexpect.spawn(str(binary), ["lab"], env=env, cwd=str(path), dimensions=(24, 80),
                       encoding="utf-8", timeout=15) as child:
        child.expect_exact("SQL password (this session only): ")
        if not child.waitnoecho(timeout=2):
            raise RuntimeError("SQL password prompt still echoes input")
        child.sendline(password)
        child.delaybeforesend = None
        tui = Terminal(child)
        with snapshot_on_error(tui.screen):
            exercise(tui, child, path)
    verify(sqlcmd)


def exercise(tui, child, path):
    tui.expect("DEV / radverk_test", "dbo.")
    child.send("2d")
    tui.expect("i Import BACPAC", "b Backup")
    child.send(f"/{SOURCE}\rxcancel.bacpac\r")
    tui.expect("Confirm BACPAC export", f"Source   {SOURCE}", "cancel.bacpac", "y  Export")
    tui.cancel("export", path / "cancel.bacpac")
    child.send(f"/{SOURCE}\rx{PACKAGE}\r")
    tui.expect("Confirm BACPAC export", f"Source   {SOURCE}", PACKAGE, "y  Export")
    tui.measure("export", SOURCE)
    package = (path / PACKAGE).stat()
    if not package.st_size or package.st_mode & 0o077:
        raise RuntimeError("Expected a nonempty private BACPAC")
    print(f"BACPAC: {package.st_size:,} bytes", flush=True)
    child.send(f"i{PACKAGE}\trv_cancel\r")
    tui.expect("Confirm BACPAC import", "CREATE DATABASE [rv_cancel]", PACKAGE, "y  Import")
    tui.cancel("import", path / PACKAGE)
    child.send(f"i{PACKAGE}\t{TARGET}\r")
    tui.expect("Confirm BACPAC import", f"CREATE DATABASE [{TARGET}]", PACKAGE, "y  Import")
    tui.measure("import", TARGET)
