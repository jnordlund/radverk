"""R01, R05 and R08 checks against the installed CLI and a disposable SQL Server."""
from contextlib import contextmanager
import csv
import errno
import json
import os
from pathlib import Path
import pty
import re
import secrets
import select
import subprocess
import termios
import time

from rex_terminal import F5, HEADLESS, REX, Terminal, rex_session

F6 = "\x1b[17~"


def save_profile(binary, env, port, password, command, *options, name="r05", environment="DEV"):
    """Use the CLI's hidden prompt. Keep the secret out of Rex, arguments and files."""
    args = [binary, "profile", command, name, environment, f"127.0.0.1,{port}",
            "radverk_test", "radverk_probe", *options]
    if HEADLESS:
        args.append("--secret-service")
    pid, master = pty.fork()
    if pid == 0:
        os.execve(binary, args, env)
    try:
        deadline = time.monotonic() + 30
        prompt = b""
        sent = False
        while time.monotonic() < deadline:
            if select.select([master], [], [], 0.05)[0]:
                try:
                    chunk = os.read(master, 1024)
                except OSError as error:
                    if error.errno == errno.EIO:  # Linux PTY slave closed.
                        break
                    raise
                if not chunk:
                    break
                if not sent:
                    prompt += chunk
            if not sent and b"SQL password" in prompt and not termios.tcgetattr(master)[3] & termios.ECHO:
                os.write(master, password.encode() + b"\n")
                sent = True
        else:
            raise TimeoutError("Profile setup timed out")
    finally:
        os.close(master)
        _, status = os.waitpid(pid, 0)
    if status or not sent:
        raise RuntimeError("Could not create the temporary keyring profile")


@contextmanager
def profile(binary, settings, port, password):
    settings.mkdir()
    env = dict(os.environ, RADVERK_CONFIG_DIR=str(settings))
    try:
        save_profile(binary, env, port, password, "add")
        strict = subprocess.run([binary, "profile", "test", "r05"], env=env,
                                capture_output=True, timeout=30)
        if strict.returncode == 0 or b"Connection failed" not in strict.stderr:
            raise RuntimeError("Expected the installed client to reject the untrusted issuer")
        subprocess.run([binary, "profile", "color", "r05", "A78BFA"], env=env, check=True, timeout=10)
        save_profile(binary, env, port, password, "edit", "--trust-server-certificate")
        listed = subprocess.check_output([binary, "profile", "list"], env=env, timeout=10)
        if b"#A78BFA" not in listed or b"TLS certificate unchecked" not in listed:
            raise RuntimeError("Profile edit lost the marker or the local TLS warning")
        subprocess.run([binary, "profile", "test", "r05"], env=env, check=True, timeout=30)
        yield
    finally:
        if (settings / "config.toml").exists():
            subprocess.run([binary, "profile", "remove", "r05"], env=env, check=True, timeout=30)


def script(t, sql):
    t.send("4\r\x01")  # Edit and replace all text in the same session.
    t.paste(sql)
    # INSERT can also occur in the SQL text or a previous server error.
    t.expect("Esc Done")
    t.send("\x1b")
    t.expect("Run F5", "Enter Edit")
    t.send(F5)


def expect_value(t, value):
    if not re.search(rf"│ *1 +{value} *│", t.screen):
        raise RuntimeError(f"Missing result row with value {value}")


def check_batches(t):
    script(t, "SELECT 17 AS First;\nGO\nPRINT N'R05 '+N'message'; SELECT 2 AS Empty WHERE 1=0;\n"
              "/*\nGO\n*/ SELECT 29 AS Last;")
    t.expect("Done", "1/3", "17", " ms")
    expect_value(t, 17)
    t.send("5]")
    t.expect("2/3", "Empty", "0 rows")
    t.send("]")
    t.expect("3/3", "Last", "29")
    expect_value(t, 29)
    t.click("Messages")
    t.expect("3 result sets", "R05 message", "· Script")

    t.send("4\r\x01")
    t.paste("THROW 51000, 'Do not execute', 1;\nSELECT 71 AS Chosen;")
    t.expect("SELECT 71 AS Chosen;", "INSERT")
    t.select_sql("SELECT 71 AS Chosen;")
    t.expect("Run selection F5")
    t.send(F5)
    t.expect("Done", "1 row", "Read-only grid", absent=("3/3",))
    expect_value(t, 71)
    t.click("Messages")
    t.expect("· Selection", "1 result set")

    script(t, "SELECT 11;\nGO\nTHROW 51011, 'Batch failed', 1;\nGO\nSELECT 33;")
    t.expect("Failed", "Batch 2 · line 3 · SQL 51011", "1 result set")
    t.click("Batch 2 · line 3 · SQL 51011")
    t.expect("INSERT", "F4 Go to error")
    t.send("\x0b")
    t.expect("-- THROW 51011", "SQL changed since execution")
    t.send("\x1a")
    t.expect("THROW 51011", absent=("-- THROW",))
    t.select_sql("THROW 51011, 'Batch failed', 1;")
    t.expect("Run selection F5")
    t.send(F5)
    t.expect("Batch 1 · line 3 · SQL 51011", "F4 Go to error", "· Selection")
    t.send("\x1bOS")
    t.expect("Run F5", "INSERT", absent=("Run selection F5",))
    t.paste("-- fixed ")
    t.expect("-- fixed THROW 51011")
    print("PASS  SQL error click after GO, changed SQL guard and F4 for selection", flush=True)
    print("PASS  Selection, GO, ordered and empty results, timing and diagnostics", flush=True)


def check_transfer(t, directory):
    # The last matching row lies just outside the limit. A replay would increment
    # the counter again, even if it happened in a new session.
    script(t, "USE radverk_alt; SELECT DB_NAME() AS StartDB;")
    t.expect("Done", "DEV / radverk_alt", "StartDB")
    script(t, """-- R08 export
UPDATE radverk_test.dbo.Plain SET qty=ISNULL(qty,0)+1 WHERE id=1;
USE radverk_test;
GO
WITH tally AS (
    SELECT TOP (10001) ROW_NUMBER() OVER (ORDER BY a.object_id,b.object_id) AS Seq
    FROM sys.all_objects a CROSS JOIN sys.all_objects b
    ORDER BY Seq
)
SELECT Seq, CASE WHEN Seq % 1000=0 OR Seq=10001
                 THEN N'Malmö, "R08"' ELSE N'Umeå' END AS City,
       CAST(Seq AS decimal(38,2)) AS Amount
FROM tally ORDER BY Seq;
GO
SELECT 88 AS NextResult;""")
    t.expect("DEV / radverk_test", "Partial", "10000 rows", "1/2", "│ City", timeout=20)
    t.send("5]")
    t.expect("2/2", "Other results partial", "1 row")
    expect_value(t, 88)
    t.send("x")
    t.expect("Result 2 of 2 · Other results partial or omitted", "1 of 1 row · 1 column ·")
    t.send("\x1b")
    t.expect("2/2", absent=("Export result",))
    t.send("[")
    t.expect("1/2", "10000 rows", "x Export")

    warning = "Result 1 of 2 · Partial · Only loaded rows are available"
    t.click("x Export")
    t.expect(warning, "10000 of 10000 rows", "3 columns", "all loaded rows")
    full = directory / "all loaded.csv"
    t.paste(full)
    t.send("\r")
    t.expect("Exported 10000 rows · Partial")
    with full.open(encoding="utf-8", newline="") as file:
        rows = csv.reader(file)
        if next(rows) != ["Seq", "City", "Amount"] or [int(r[0]) for r in rows] != list(range(1, 10001)):
            raise RuntimeError("Unfiltered export differs from the 10,000 loaded rows")

    # Descending numbers, City pinned first, and a filter independent of case.
    t.send("ss\x1b[Cp/malmö\r")
    t.expect("Partial", "10/10000 rows", "◆City", "Seq ↓", "Filter: malmö")
    filtered = "10 of 10000 rows · 3 columns · filtered rows"
    expected = [{"City": 'Malmö, "R08"', "Seq": n, "Amount": f"{n}.00"}
                for n in range(10000, 0, -1000)]

    def export(path):
        t.send("x")
        t.expect("Export result", warning, filtered)
        t.paste(path)
        t.send("\r")

    report = directory / "filtered.csv"
    export(report)
    t.expect("Exported 10 rows · Partial")
    with report.open(encoding="utf-8", newline="") as file:
        rows = csv.reader(file)
        if next(rows) != list(expected[0]) or list(rows) != [[str(v) for v in r.values()] for r in expected]:
            raise RuntimeError("CSV changed the filtered row order, pinned columns or values")

    report = directory / "filtered.json"
    report.write_bytes(b"original")
    export(report)
    t.expect("Replace existing file?", warning, filtered, "y  Replace")
    t.send("\r")
    t.expect("Filter: malmö", absent=("Replace existing file?",))
    if report.read_bytes() != b"original":
        raise RuntimeError("Enter overwrote an existing export")
    export(report)
    t.expect("Replace existing file?", warning, filtered, "y  Replace")
    t.click("y  Replace")
    t.expect("Exported 10 rows · Partial")
    data = json.loads(report.read_text(encoding="utf-8"))
    if data != expected or any(list(row) != list(expected[0]) for row in data):
        raise RuntimeError("JSON differs from the filtered CSV or pinned order")
    print("PASS  Partial results, loaded rows, filtered CSV and JSON, overwrite guard", flush=True)

    t.send("h")
    t.expect("Query history", "DEV · r05 / radverk_alt", "-- R08 export")
    t.send("\r")
    t.expect("history", "DEV / radverk_alt", "-- R08 export", "Ready", "Not executed",
             absent=("Cancel F6", "10000 rows"))
    # Ctrl+W returns to the original session and its unchanged filtered result.
    t.send("\x17" + "5")
    t.expect("DEV / radverk_test", "10/10000 rows", "◆City", "Seq ↓", "Filter: malmö")
    script(t, "SELECT qty AS Executions FROM dbo.Plain WHERE id=1;")
    t.expect("Done", "Executions", "1 row")
    expect_value(t, 1)
    print("PASS  History restored the starting database, no replay during export or recall", flush=True)


def check_cancel(t):
    script(t, "SET XACT_ABORT OFF; CREATE TABLE #keep(n int); BEGIN TRAN; insert #keep VALUES(6);")
    t.expect("Done", "OPEN TRANSACTION")
    script(t, "WAITFOR DELAY '00:00:30';")
    t.expect("Cancel F6", "Running")
    t.send("5m")
    t.expect("· Script", "Running")
    t.send(F6)
    t.expect("Cancelled", "Run cancelled.", "OPEN TRANSACTION", timeout=15)
    script(t, "ROLLBACK; SELECT COUNT(*) AS Remaining FROM #keep;")
    t.expect("Done", "Remaining", "1 row", absent=("OPEN TRANSACTION",))
    expect_value(t, 0)
    print("PASS  F6, responsive Messages, open transaction and reuse after ROLLBACK", flush=True)


def check_loss(t, sqlcmd):
    script(t, "USE radverk_alt; SELECT DB_NAME() AS CurrentDB;")
    t.expect("DEV / radverk_alt", "Done", "CurrentDB")
    token = secrets.token_hex(16)
    script(t, f"SET CONTEXT_INFO 0x{token};\n"
              "UPDATE radverk_test.dbo.Probe SET value=value+1 WHERE id=1;\n"
              "GO\nSELECT 123 AS Sent; WAITFOR DELAY '00:00:45';")
    t.expect("Running", "Cancel F6")
    # Only interrupt our marked waiting request inside the container we just created.
    interrupt = f"""
SET NOCOUNT ON;
DECLARE @id int, @tries int=0;
WHILE @id IS NULL AND @tries<50
BEGIN
  SELECT @id=s.session_id FROM sys.dm_exec_sessions s
  JOIN sys.dm_exec_requests r ON r.session_id=s.session_id
  WHERE s.login_name='radverk_probe' AND SUBSTRING(s.context_info,1,16)=0x{token}
    AND r.database_id=DB_ID('radverk_alt') AND r.wait_type='WAITFOR';
  SET @tries+=1;
  IF @id IS NULL WAITFOR DELAY '00:00:00.1';
END
IF @id IS NULL THROW 51012, 'Test session not found', 1;
DECLARE @cmd nvarchar(32) = CONCAT('KILL ',@id);
EXEC (@cmd);
GO
"""
    subprocess.run(sqlcmd, input=interrupt.encode(), check=True, timeout=15)
    t.expect("Disconnected", "Session lost", "Outcome unknown", timeout=15)
    t.expect("DEV / radverk_alt", absent=("OPEN TRANSACTION",))
    t.send(F5)
    t.expect("Session closed. Open a new tab.", "Disconnected", absent=("Running",))
    t.send("n")
    t.paste("SELECT value AS Applied FROM dbo.Probe WHERE id=1;")
    t.send(F5)
    t.expect("DEV / radverk_test", "Done", "Applied", "1 row")
    expect_value(t, 1)
    print("PASS  Lost session, last database, no replay and independent new tab", flush=True)


def check_timeout(t):
    script(t, "CREATE TABLE #deadline(n int);")
    t.expect("Done", "0 result sets")
    script(t, "WAITFOR DELAY '00:01:30';")
    t.expect("Running", "Cancel F6")
    print("Checking the installed 60-second timeout", flush=True)
    t.expect("Timed out", "Time limit reached.", timeout=75)
    script(t, "SELECT COUNT(*) AS AfterTimeout FROM #deadline;")
    t.expect("Done", "AfterTimeout", "1 row")
    expect_value(t, 0)
    print("PASS  Deadline and session reuse after timeout", flush=True)


@contextmanager
def installed_terminal(binary, settings, *args, home=None):
    if not HEADLESS and not Path(REX).is_file():
        raise RuntimeError("Rex CLI not found")
    label = "radverk-installed-" + secrets.token_hex(4)
    print(f"Starting {label}", flush=True)
    env = [f"RADVERK_CONFIG_DIR={settings}"]
    if home is not None:
        env.append(f"HOME={home}")
    with rex_session(label, "--cwd", settings, "--shell=none", "--", "/usr/bin/env",
                     *env, binary, "r05", *args) as (block, child):
        t = Terminal(block, child)
        try:
            yield t
        except Exception:
            if "LIVE SQL" in t.screen or "OPEN TRANSACTION" in t.screen:
                print(t.screen)
            raise
        finally:
            if child.poll() is None:
                t.send(F6)
                t.send("\x1b")
                time.sleep(0.2)
                t.expect("Run ", absent=("Cancel F6",), timeout=15)
                t.send("q")
                time.sleep(0.3)
                if child.poll() is None:
                    screen = t.capture()
                    if "Discard unsaved SQL?" in screen or "Open transaction" in screen:
                        t.send("y")
            if child.wait(timeout=20):
                raise RuntimeError("Installed binary failed to exit")


def check_concurrent_saves(binary, settings, workspace):
    @contextmanager
    def session():
        # Keep the terminal alive to read Radverk's own exit code on both Rex and PTY.
        label = "radverk-save-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", settings, "--shell=none", "--", "/usr/bin/env",
                         f"RADVERK_CONFIG_DIR={settings}", "/bin/sh", "-c",
                         '"$1" r05; echo "save-status=$?"; read done', "sh", binary) as pair:
            t = Terminal(*pair)
            t.resize(120, 34)
            t.expect("LIVE SQL", "dbo.", timeout=30)
            yield t

    def quit_session(t, status):
        t.send("q")
        t.expect(f"save-status={status}")
        t.send("\r")
        t.child.wait(timeout=10)

    for case in ("fresh", "unchanged", "same file", "different files"):
        open_files = case in ("same file", "different files")
        with session() as a, session() as b:
            if open_files:
                for t, name in ((a, "valid.sql"), (b, "old.sql" if case == "different files" else "valid.sql")):
                    t.send("\x0f")
                    t.expect("Open UTF-8")
                    t.send(name + "\r")
                    t.expect(name, absent=("Open UTF-8",))
            quit_session(a, 0)
            first = workspace.read_bytes()
            snapshot = json.loads(first)
            expected = str(settings / "valid.sql") if open_files else None
            if snapshot["tabs"][snapshot["active"]]["file"] != expected:
                raise RuntimeError(f"Incorrect saved file for {case}")
            quit_session(b, int(case == "different files"))
            if workspace.read_bytes() != first:
                raise RuntimeError(f"Second session changed the saved workspace for {case}")
        if case != "fresh":
            workspace.unlink()
    print("PASS  Identical saves exit successfully and conflicting saves preserve the first session", flush=True)


def check_launch_file(binary, settings):
    profile_id = re.search(r'(?m)^id = "([^"]+)"', (settings / "config.toml").read_text())[1]
    workspace = settings / "workspaces" / f"{profile_id}.json"
    workspace.parent.mkdir(exist_ok=True)
    old = settings / "old.sql"
    old.write_text("SELECT 999 AS PreviousQuery;")
    (settings / "valid.sql").write_text("SELECT DB_NAME() AS Actual;")
    (settings / "invalid.sql").write_bytes(b"\xff")
    (settings / "directory.sql").mkdir()
    check_concurrent_saves(binary, settings, workspace)
    override = ("-d", "radverk_alt", "--file")
    for args, database, error in (
        ((*override, "missing.sql"), "radverk_alt", "Cannot open file."),
        ((*override, "invalid.sql"), "radverk_alt", "Cannot read UTF-8 file."),
        ((*override, "directory.sql"), "radverk_alt", "Choose a regular file."),
        ((*override, "valid.sql"), "radverk_alt", None),
        (("--file", "missing.sql"), "radverk_test", "Cannot open file."),
        (("valid.sql",), "radverk_test", None),
    ):
        previous = "radverk_test" if database == "radverk_alt" else "radverk_alt"
        target = {"profile": profile_id, "database": previous}
        prior = {"target": target, "file": str(old)}
        workspace.write_text(json.dumps({"active": 0, "tree": target, "tabs": [prior]}))
        with installed_terminal(binary, settings, *args) as t:
            t.resize(120, 34)
            t.expect("LIVE SQL", "dbo.", timeout=30)
            t.expect(f"DEV / {database}", error or "SELECT DB_NAME()", absent=("PreviousQuery",))
            t.send(F5)
            if error:
                t.expect("No SQL to run", absent=("PreviousQuery",))
                script(t, "SELECT DB_NAME() AS Actual;")
            t.expect("Done", "1 row", "Actual", timeout=15)
            expect_value(t, database)
        saved = json.loads(workspace.read_text())
        tabs = saved["tabs"]
        if len(tabs) != 2 or tabs[0] != prior or saved["active"] != 1:
            raise RuntimeError("Launch changed the restored tab or left an extra tab")
        if tabs[1]["target"] != {"profile": profile_id, "database": database}:
            raise RuntimeError("Launch saved the wrong query target")
    print("PASS  File launch and F5 use the requested or default database after restore", flush=True)


def check_installed(path, port, password, sqlcmd):
    binary = path / "cargo/bin/radverk"
    with profile(binary, path / "launch", port, password):
        check_launch_file(binary, path / "launch")
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.expect("◆ DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        print("PASS  Installed CLI, unknown issuer, local exception and profile color after edit", flush=True)
        check_batches(t)
        check_transfer(t, path)
        check_cancel(t)
        check_loss(t, sqlcmd)
        check_timeout(t)
    print("PASS  Installed binary and temporary profile cleanup", flush=True)
