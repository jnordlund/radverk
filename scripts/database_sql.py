"""Exercise SQL Server database operations in the disposable terminal fixture."""
import json
import re
import subprocess
import time
from functools import partial
from pathlib import Path
from installed_sql import F6, profile, installed_terminal, script


def check_review_filename(t, name):
    # Read just the dialog, excluding the underlying panels on both sides.
    # A long absolute path can wrap inside the basename or at a space.
    rows = t.screen.splitlines()
    header = next(row for row in rows if "┌ Confirm " in row)
    start = header.index("┌ Confirm ")
    end = header.index("┐", start)
    lines = [row[start + 1:end].strip() for row in rows if row[start:start + 1] == "│"]
    if name not in " ".join(lines) and name not in "".join(lines):
        raise RuntimeError(f"Missing file in database review: {name}")


def check_profiler(path, port, password, sqlcmd):
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), check=True, timeout=45)

    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("p Profiler")
        t.send("/radverk_test\r")
        t.expect("radverk_test", absent=("Find database",))
        t.click("p Profiler")
        t.expect("Live Query Profiler", "radverk_test", "y  Start", "sensitive")
        t.send("\r")
        t.expect("p Profiler", absent=("y  Start",))
        t.send("p")
        t.expect("y  Start")
        t.click("y  Start")
        t.expect("ALTER ANY EVENT SESSION", "Enter  Close", timeout=30)
        t.send("\r")
        sql("""GRANT ALTER ANY EVENT SESSION TO radverk_probe;
GRANT VIEW SERVER PERFORMANCE STATE TO radverk_probe;""")
        t.resize(80, 24)
        t.send("p")
        t.expect("y  Start")
        t.send("y")
        t.expect("Live · UTC", "F6  Stop", timeout=30)
        sql("""USE radverk_test;
GO
SELECT 708 AS CapturedEvent;
GO
USE master;
GO
SELECT 709 AS OtherDatabaseEvent;""")
        t.expect("CapturedEvent", "Batch", "CPU", "reads", absent=("OtherDatabaseEvent",), timeout=15)
        t.click("p Pause view")
        t.expect("Paused · p Resume", "CapturedEvent")
        sql("USE radverk_test;\nGO\nSELECT 710 AS WhilePaused;")
        t.expect("Paused · p Resume", absent=("WhilePaused",))
        t.send("p")
        t.expect("WhilePaused", "p Pause view", timeout=15)
        t.click("n New")
        t.expect("t Template", "d Duration", "b Buffer")
        t.click("t Template")
        t.send("bbb")
        t.expect("Batch · 60 seconds · latest 25 events")
        t.send("y")
        t.expect("1 Live", "2 Live", "max 25", timeout=30)
        t.click("1 Live")
        t.expect("max 100")
        t.click("F6  Stop")
        t.expect("Stopped · Session removed", "2 Live", timeout=30)
        sql("""IF (SELECT COUNT(*) FROM sys.server_event_sessions WHERE name LIKE 'Radverk[_]%') <> 1
THROW 51001, 'Wrong session count', 1;
GO
USE radverk_test;
GO
SELECT 1 AS OverflowEvent;
GO 40""")
        t.click("2 Live")
        # A burst can share a timestamp. Wait for the rolling buffer to fill
        # before creating the one clipped batch that must sort to the top.
        t.expect("OverflowEvent", "25/25 shown", absent=("omitted 0 ",), timeout=20)
        sql("""USE radverk_test;
GO
SELECT 2 AS StillRunning /* """ + "a" * 500 + " */;")
        t.expect("StillRunning", "[clipped]", "max 25", absent=("omitted 0 ",), timeout=20)
        t.click("f Filters")
        t.expect("SQL contains", "Session ID")
        t.click("SQL contains")
        t.send("stillrunning\r")
        t.expect("1/", "StillRunning", "Filters ON", absent=("OverflowEvent",))
        t.click("x Export")
        t.expect("sensitive SQL", "Enter  Save")
        export = path / "events.json"
        t.paste(str(export))
        t.send("\r")
        t.expect("Exported filtered snapshot.")
        data = json.loads(export.read_text())
        assert len(data["events"]) == 1 and "StillRunning" in data["events"][0]["sql"]
        assert data["events"][0]["clipped"] and data["omitted"] > 0
        # Simulate the loss of only the remaining disposable collector connection.
        sql("""DECLARE @spid int, @tries int=0;
WHILE @spid IS NULL AND @tries<2000
BEGIN
    SELECT @spid=s.session_id FROM sys.dm_exec_sessions s
    JOIN sys.dm_exec_requests r ON r.session_id=s.session_id
    WHERE s.program_name=N'Radverk XE' AND s.login_name=N'radverk_probe'
      AND r.database_id=DB_ID('radverk_test');
    SET @tries+=1;
    IF @spid IS NULL WAITFOR DELAY '00:00:00.005';
END
IF @spid IS NULL THROW 51001, 'Missing active collector', 1;
DECLARE @cmd nvarchar(32)=CONCAT('KILL ',@spid);
EXEC (@cmd);""")
        t.expect("Cannot read the event buffer", "Enter  Close", timeout=30)
        t.send("\rp")
        t.expect("y  Start")
        t.send("ddd")
        t.expect("10 seconds")
        t.send("y")
        t.expect("Live · UTC", timeout=30)
        t.expect("Stopped · Session removed", "Enter  Close", timeout=40, interval=1)
        sql("""IF EXISTS (SELECT * FROM sys.server_event_sessions WHERE name LIKE 'Radverk[_]%')
THROW 51001, 'Profiler session leaked', 1;""")
        t.send("\r")
        # Revoke cleanup rights after CREATE. An unrelated session must survive.
        sql("CREATE EVENT SESSION [Radverk_Guard] ON SERVER ADD EVENT sqlserver.rpc_completed;")
        t.send("p")
        t.expect("y  Start")
        t.send("ttt")
        t.expect("Statements · 60 seconds")
        t.send("y")
        t.expect("Live · UTC", timeout=30)
        name = re.search(r"Radverk_[0-9a-f]{32}", t.screen).group()
        sql("REVOKE ALTER ANY EVENT SESSION FROM radverk_probe;")
        t.send(F6)
        t.expect("Cleanup unconfirmed", name, timeout=30)
        sql(f"""IF NOT EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=N'Radverk_Guard')
    THROW 51001, 'Unrelated session missing', 1;
DROP EVENT SESSION [Radverk_Guard] ON SERVER;
IF EXISTS (SELECT 1 FROM sys.server_event_sessions WHERE name=N'{name}')
    DROP EVENT SESSION [{name}] ON SERVER;""")
        t.send("\r")
        print("PASS  Independent XE sessions, overflow, filters, export, connection loss and cleanup", flush=True)

        sql("""CREATE EVENT SESSION [XelFixture] ON SERVER
ADD EVENT sqlserver.sql_batch_completed(ACTION(sqlserver.session_id,sqlserver.client_app_name))
ADD TARGET package0.event_file(SET filename=N'/var/opt/mssql/log/radverk_fixture.xel');
ALTER EVENT SESSION [XelFixture] ON SERVER STATE=START;
GO
SELECT 123 AS OfflineSample;
GO
ALTER EVENT SESSION [XelFixture] ON SERVER STATE=STOP;
DROP EVENT SESSION [XelFixture] ON SERVER;""")
        sample = path / "sample.xel"
        # Use the same Docker context and container as the fixture's sqlcmd.
        prefix = sqlcmd[:sqlcmd.index("bash")]
        with sample.open("wb") as file:
            subprocess.run([*prefix, "bash", "-c", "cat /var/opt/mssql/log/radverk_fixture*.xel"],
                           stdout=file, timeout=15, check=True)
        t.send("\x10")
        t.expect("Command palette")
        t.send("xel\r")
        t.expect("Open local .xel", "sensitive SQL")
        t.paste(str(sample))
        t.send("\r")
        t.expect("Offline · UTC", "OfflineSample", timeout=30)
        t.send("\r")
        t.send("\x10")
        t.expect("Command palette")
        t.send("xel\r")
        t.expect("Open local .xel")
        t.paste(f"multi:{sample}|{sample}|{path / 'missing.xel'}")
        t.send("\r")
        t.expect("Partial · UTC", "2/3 files", "OfflineSample", timeout=60)
        t.send("\r")
        print("PASS  Offline XEL inspection, overlapping files and partial completion", flush=True)


def check_dacpac(path, port, password, sqlcmd, *, home=None):
    from zipfile import ZipFile

    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), check=True, timeout=45)

    sql("""CREATE DATABASE rv_schema;
GO
ALTER AUTHORIZATION ON DATABASE::rv_schema TO radverk_probe;
USE rv_schema;
CREATE TABLE dbo.Sample (id int PRIMARY KEY, city nvarchar(30));
INSERT dbo.Sample VALUES (1, N'Malmö');""")
    binary = path / "cargo/bin/radverk"
    settings = path / "dacpac-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings, home=home) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("s DACPAC", "m Compare", "rv_schema")
        t.send("/rv_schema\r")
        t.expect("rv_schema", absent=("Find database",))
        package = settings / "sample schema.dacpac"
        t.click("s DACPAC")
        t.expect("Export DACPAC", "rv_schema", "Save to")
        t.paste(package.name)
        t.click("Enter  Review")
        t.expect("Confirm DACPAC export", "y  Export", "No table data")
        t.send("\r")
        t.expect("s DACPAC", absent=("Confirm DACPAC export",))
        assert not package.exists()
        t.send("s")
        t.expect("Export DACPAC", "Enter  Review")
        t.paste(package.name)
        t.send("\r")
        t.expect("Confirm DACPAC export", "y  Export")
        t.click("y  Export")
        t.expect("DACPAC exported", "Activity", "Finished", "Enter  Close", timeout=90)
        with ZipFile(package) as archive:
            assert "model.xml" in archive.namelist()
            assert not any(name.lower().endswith(".bcp") for name in archive.namelist())
        assert not package.stat().st_mode & 0o077
        t.send("\r")
        print("PASS  Cancelled export and private DACPAC without table data", flush=True)

        def compare(file, script_name=None):
            t.expect("m Compare")
            t.click("m Compare")
            t.expect("Schema Compare", "rv_schema", "Enter  Review")
            t.paste(file)
            if script_name:
                t.send("\t")
                t.paste(script_name)
            t.send("\r")
            if script_name:
                t.expect("Confirm schema comparison")
                t.send("\x1b[6~" * 8)
            t.expect("Confirm schema comparison", "y  Compare")
            if script_name:
                t.expect("Save SQL")
                check_review_filename(t, script_name)
            t.click("y  Compare")
            t.expect("Enter  Close", timeout=90)

        (settings / "bad.dacpac").write_bytes(b"invalid")
        compare("bad.dacpac")
        t.expect("Comparison failed")
        t.send("\r")
        compare(package.name)
        t.expect("No schema differences found", "Tab  Activity")
        t.click("Tab  Activity")
        t.expect("Finished", "Comparing schemas", "Tab  Report")
        t.send("\t")
        t.expect("No schema differences found")
        t.send("\r")
        sql("""USE rv_schema;
ALTER TABLE dbo.Sample ADD AddedColumn int NULL;
CREATE TABLE dbo.Extra (id int PRIMARY KEY);""")
        t.resize(80, 24)
        script_path = settings / "review.sql"
        compare(package.name, script_path.name)
        t.expect("SQL script saved")
        assert "Extra" in script_path.read_text(encoding="utf-8")
        assert not script_path.stat().st_mode & 0o077
        t.expect("Differences:", "Sample", "Extra", "AddedColumn", "No changes applied", absent=("Property",))
        t.send("\r")
        t.expect("m Compare")
        t.expect("m Compare")
        t.send("m")
        t.expect("F4 Select objects")
        t.paste(package.name)
        t.click("F4 Select objects")
        t.expect("Enter Compare", package.name, "rv_schema")
        t.send("\r")
        t.expect("Schema differences", "Extra", "AddedColumn", timeout=90)
        t.click("[dbo].[Extra]")
        t.send(" ")
        t.expect("[ ]")
        t.send("g")
        t.expect("Review target SQL", "s Save SQL", timeout=60)
        t.send("s")
        t.expect("Enter Save")
        t.paste("selected.sql")
        t.send("\r")
        t.expect("SQL saved. No changes applied.")
        selected = (settings / "selected.sql").read_text()
        assert "AddedColumn" in selected and "[Extra]" not in selected
        for label in ("Schema differences", "Enter Compare", "m Compare"):
            t.send("\x1b")
            t.expect(label)
        print("PASS  Interactive DACPAC selection omitted the excluded table", flush=True)
        sql("""USE rv_schema;
IF OBJECT_ID('dbo.Extra') IS NULL OR COL_LENGTH('dbo.Sample','AddedColumn') IS NULL
OR NOT EXISTS (SELECT 1 FROM dbo.Sample WHERE city=N'Malmö')
THROW 51003, 'Compare changed target', 1;""")
        print("PASS  Invalid, equal and changed schema with unchanged target", flush=True)


def check_databases(path, port, password, sqlcmd, *, home=None):
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), check=True, timeout=45)

    sql("""CREATE DATABASE radverk_source;
GO
ALTER AUTHORIZATION ON DATABASE::radverk_source TO radverk_probe;
USE radverk_source;
CREATE TABLE dbo.Sample (id int PRIMARY KEY, city nvarchar(30));
CREATE INDEX IX_City ON dbo.Sample(city);
INSERT dbo.Sample VALUES (1, N'Malmö'), (2, N'Umeå');""")
    binary = path / "cargo/bin/radverk"
    settings = path / "databases-settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings, home=home) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        package = settings / "sample data.bacpac"
        subprocess.run(["dotnet", "run", "--project",
                        Path(__file__).resolve().parents[1] / "tools/bacpac-fixture", "-c", "Release",
                        "--", port, package], input=(password + "\n").encode(), check=True, timeout=120)
        (settings / "bad.bacpac").write_bytes(b"invalid archive")
        t.click("d DBs")
        t.expect("Databases", "radverk_source", "[Create]", "i Import BACPAC")
        _, row = t.position("radverk_source")
        column = t.screen.splitlines()[row - 1].index("↑") + 1
        t.send(f"\x1b[<0;{column};{row}M\x1b[<0;{column};{row}m")
        t.expect("Export BACPAC", "Source", "radverk_source", "Save to")
        t.send("\x1b")
        t.expect("[Create]", absent=("Save to",))
        t.click("[Create]")
        t.expect("New database", "Database", "Enter  Review")
        t.send("rv_created\r")
        t.expect("CREATE DATABASE [rv_created];", "y  Create")
        t.send("\r")
        t.expect("[Create]", absent=("New database",))
        t.send("\x10create database\r")
        t.expect("New database", "Enter  Review")
        t.send("rv_created\ry")
        t.expect("CREATE DATABASE permission denied.", timeout=30)
        t.send("\r")

        def review(file, name):
            t.expect("i Import BACPAC")
            t.click("i Import BACPAC")
            t.expect("File", "Database", "Enter  Review")
            t.paste(file)
            t.send("\t" + name + "\r")
            t.expect("Confirm BACPAC import", "y  Import", "New DB   " + name, "DacFx will create")
            check_review_filename(t, file)

        review(package.name, "rv_denied")
        t.send("y")
        t.expect("CREATE DATABASE permission denied.", "Checking database name",
                 absent=("Importing schema and data",), timeout=30)
        t.send("\r")
        sql("IF DB_ID(N'rv_denied') IS NOT NULL THROW 51003, 'Unexpected import target', 1;")
        sql("GRANT CREATE ANY DATABASE TO radverk_probe;")
        t.send("\x10create database\r")
        t.expect("New database", "Enter  Review")
        t.send("rv_created\r")
        t.expect("y  Create", "DEV · r05")
        t.click("y  Create")
        t.expect("Database created", timeout=30)
        t.send("\r")
        t.expect("rv_created", "DEV / radverk_test", "[Create]")
        t.send("\x10create database\r")
        t.expect("New database", "Enter  Review")
        t.send("rv_created\ry")
        t.expect("Database already exists")
        t.send("\r")
        print("PASS  Cancel, permission denial, create, refresh and duplicate", flush=True)

        review("bad.bacpac", "rv_bad")
        t.send("y")
        t.expect("Cannot read BACPAC", timeout=30)
        t.send("\r")
        # The name was free at review time. Recheck it on the server after approval.
        review(package.name, "rv_claimed")
        sql("CREATE DATABASE rv_claimed;")
        t.send("y")
        t.expect("Database already exists", "Checking database name",
                 absent=("Importing schema and data",), timeout=30)
        t.send("\r")
        sql("""IF DB_ID(N'rv_bad') IS NOT NULL THROW 51000, 'Unexpected database', 1;
IF EXISTS (SELECT 1 FROM rv_claimed.sys.tables) THROW 51001, 'Existing database changed', 1;""")
        print("PASS  Invalid package and existing empty destination rejected", flush=True)
        t.resize(80, 24)
        review(package.name, "rv_cancel")
        t.send("y")
        t.expect("Importing schema and data", "Activity", "End  Follow", "F6  Cancel import", timeout=30)
        start = time.monotonic()
        t.click("F6  Cancel import")
        t.expect("Enter  Close", "rv_cancel", timeout=25)
        if "Import cancelled" in t.screen:
            print("PASS  DacFx acknowledged import cancellation", flush=True)
        elif time.monotonic() - start >= 10 and "Outcome unknown. Check the server before retrying." in t.screen:
            print("PASS  Forced stop reported an unknown import outcome", flush=True)
        else:
            raise RuntimeError("Expected import cancellation or a forced stop")
        # DacFx may acknowledge cancellation before creating the database.
        t.send("\r")
        t.expect("i Import BACPAC", absent=("Enter  Close",))
        t.resize(120, 34)
        t.expect("radverk_source", "i Import BACPAC", timeout=30)
        # Select a different source from the active query tab. An export must
        # not change the target, create a database, or replace any existing file.
        t.send("/radverk_source\r")
        t.expect("x Export BACPAC", "radverk_source", "DEV / radverk_test")

        def export_review(filename):
            t.send("x")
            t.expect("Export BACPAC", "Save to", "radverk_source", "Enter  Review")
            t.paste(filename)
            t.send("\r")
            t.expect("Confirm BACPAC export", "Source   radverk_source", "y  Export")
            check_review_filename(t, filename)

        original = package.read_bytes()
        export_review(package.name)
        t.send("y")
        t.expect("File already exists")
        if package.read_bytes() != original:
            raise RuntimeError("Export overwrote the original")
        t.send("\r")
        exported = settings / "round trip.bacpac"
        export_review(exported.name)
        t.send("y")
        t.expect("Exporting schema and data", "F6  Cancel export", timeout=30)
        t.click("F6  Cancel export")
        t.expect("Export cancelled", timeout=25)
        if exported.exists() or list(settings.glob(".radverk-*")):
            raise RuntimeError("Cancelled export left data on disk")
        t.send("\r")
        print("PASS  Existing BACPAC unchanged and cancelled export cleaned up", flush=True)
        t.expect("x Export BACPAC", "DEV / radverk_test")
        t.click("x Export BACPAC")
        t.expect("Save to", "Enter  Review")
        t.paste(exported.name)
        t.click("Enter  Review")
        t.expect("Source   radverk_source", "y  Export")
        t.click("y  Export")
        # The PTY can deliver the final activity rows before the dialog buttons.
        t.expect("BACPAC exported", exported.name, "Finished", "Checking BACPAC",
                 "Process table · dbo.Sample", "Enter  Close", timeout=120)
        if not exported.stat().st_size or exported.stat().st_mode & 0o077:
            raise RuntimeError("Expected a nonempty, private package")
        t.click("Enter  Close")
        t.expect("DEV / radverk_test", "i Import BACPAC")
        print("PASS  Exported selected database independently of query tab", flush=True)
        review(exported.name, "rv_import")
        t.click("y  Import")
        t.expect("BACPAC imported", "Finished", "End  Latest", timeout=120)
        t.send("\x1b[H")
        t.expect("Reading BACPAC", "Checking database name", "Importing schema and data",
                 absent=("Creating database",))
        t.click("End  Latest")
        t.expect("Process table · dbo.Sample", "Enable index · IX_City", "Log position",
                 "Enable indexes", "Completed", "Enter  Close")
        if not re.search(r"✓ Enable index · IX_City +\d+ ?m?s", t.screen):
            raise RuntimeError("Missing index duration")
        t.click("Enter  Close")
        t.expect("rv_import", "DEV / radverk_test", timeout=15)
        sql("""IF (SELECT COUNT(*) FROM rv_import.dbo.Sample) <> 2
OR NOT EXISTS (SELECT 1 FROM rv_import.dbo.Sample WHERE id=1 AND city=N'Malmö')
OR NOT EXISTS (SELECT 1 FROM rv_import.dbo.Sample WHERE id=2 AND city=N'Umeå')
THROW 51002, 'Wrong imported data', 1;""")
        print("PASS  BACPAC schema, both Unicode rows and unchanged tab target", flush=True)


def check_database_changes(path, port, password, sqlcmd):
    """Exercise only synthetic databases owned by the disposable test login."""
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), check=True, timeout=45)

    sql("""CREATE DATABASE rv_original;
GO
ALTER AUTHORIZATION ON DATABASE::rv_original TO radverk_probe;
GRANT CREATE ANY DATABASE TO radverk_probe;
CREATE TABLE rv_original.dbo.Sample (id int PRIMARY KEY);
INSERT rv_original.dbo.Sample VALUES (99);
GO
CREATE DATABASE rv_force;
GO
ALTER AUTHORIZATION ON DATABASE::rv_force TO radverk_probe;
CREATE TABLE rv_force.dbo.Sample (id int);
BACKUP DATABASE rv_force TO DISK=N'/var/opt/mssql/data/rv_force.bak' WITH COPY_ONLY, CHECKSUM;
BACKUP DATABASE rv_original TO DISK=N'/var/opt/mssql/data/rv_other.bak' WITH COPY_ONLY;
USE msdb;
CREATE USER radverk_probe FOR LOGIN radverk_probe;
GRANT EXECUTE ON dbo.sp_delete_database_backuphistory TO radverk_probe;""")
    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("Databases", "rv_original", "F2 Rename", "Del Delete")

        def select(name):
            t.expect("master", "Databases", absent=("Enter  Close",))
            t.send("/" + name + "\r")
            t.expect(name, "F2 Rename", absent=("Find database",))

        def opened_drop():
            t.expect("Drop Database", "Database Details", "Owner", "Status", "Normal",
                     "radverk_probe", "[x] Drop active connections", "[x] Delete backup and restore history",
                     "[ ] I understand", absent=("y  Drop Database",))

        def acknowledge():
            t.click("I understand")
            t.expect("[x] I understand", "y  Drop Database")

        def unforced_drop():
            t.click("Del Delete")
            opened_drop()
            t.click("Drop active connections")
            t.click("Delete backup and restore history")
            t.expect("[ ] Drop active connections", "[ ] Delete backup and restore history")
            acknowledge()

        select("master")
        t.click("Del Delete")
        t.expect("Protected database", absent=("Drop Database",))
        select("radverk_hidden")
        t.send("\x1bOQ")
        t.expect("No access to this database")
        select("rv_original")
        t.click("F2 Rename")
        t.expect("Rename database", "New name", "rv_original")
        t.send("rv_new\r")
        t.expect("ALTER DATABASE [rv_original] MODIFY NAME = [rv_new];", "y  Rename")
        t.send("\r")
        t.expect("F2 Rename", absent=("Confirm database rename",))
        sql("IF DB_ID(N'rv_new') IS NOT NULL THROW 51001, 'Unexpected rename', 1;")
        print("PASS  System database, denied access and cancelled rename", flush=True)
        t.send("\x1bOQ")
        t.expect("Rename database")
        t.send("rv_new\r")
        t.expect("y  Rename")
        t.click("y  Rename")
        t.expect("Database renamed", timeout=30)
        t.send("\r")
        select("rv_new")
        sql("""IF DB_ID(N'rv_original') IS NOT NULL THROW 51002, 'Old database still present', 1;
IF NOT EXISTS (SELECT * FROM rv_new.dbo.Sample WHERE id=99) THROW 51003, 'Data missing', 1;""")
        print("PASS  Renamed the database and verified its data", flush=True)

        # Keep the editor's session in the target database during a drop.
        script(t, "USE rv_new; SELECT 1 AS id INTO #keep_session;")
        t.expect("DEV / rv_new", "Done")
        t.send("2/rv_new\r")
        t.expect("Del Delete", "rv_new", absent=("Find database",))
        unforced_drop()
        t.send("y")
        t.expect("Database in use", timeout=30)
        t.send("\r")
        script(t, "USE radverk_test; SELECT id AS SessionAlive FROM #keep_session;")
        t.expect("Done", "SessionAlive", "1 row", "DEV / radverk_test")
        t.send("2/rv_new\r")
        t.expect("Del Delete", "rv_new", absent=("Find database",))
        print("PASS  Busy database rejected and the editor session survived", flush=True)

        t.resize(80, 24)
        t.expect("Del Delete", "rv_new")
        t.click("Del Delete")
        opened_drop()
        t.send("y")
        opened_drop()
        acknowledge()
        t.send("\r")
        t.expect("Del Delete", absent=("Drop Database",))
        t.send("\x1b[3~")
        opened_drop()
        t.send(" ")
        t.expect("[x] I understand", "y  Drop Database")
        t.send("\x1bOS")
        t.expect("[ ] Delete backup and restore history", "[ ] I understand", absent=("y  Drop Database",))
        acknowledge()
        sql("""ALTER DATABASE rv_new MODIFY NAME = rv_keep;
GO
CREATE DATABASE rv_new;
GO
ALTER AUTHORIZATION ON DATABASE::rv_new TO radverk_probe;""")
        t.send("y")
        t.expect("Database changed or access lost", timeout=30)
        sql("IF DB_ID(N'rv_new') IS NULL THROW 51004, 'Replacement was dropped', 1;")
        print("PASS  Required acknowledgement, reset on change, Enter cancels and stale target protected", flush=True)
        t.send("\r")
        t.resize(120, 34)
        select("rv_new")
        unforced_drop()
        t.click("y  Drop Database")
        t.expect("Database deleted", timeout=30)
        t.send("\r")
        t.expect("rv_keep", "DEV / radverk_test", absent=("rv_new", "Enter  Close"))
        sql("""IF DB_ID(N'rv_new') IS NOT NULL THROW 51005, 'Database still present', 1;
IF NOT EXISTS (SELECT * FROM rv_keep.dbo.Sample WHERE id=99) THROW 51006, 'Other database changed', 1;""")
        print("PASS  Deleted only the confirmed database, refreshed list and unchanged tab", flush=True)

        # Retry the same reviewed target after SQL Server refuses a normal DROP.
        script(t, "USE rv_force; BEGIN TRANSACTION; insert dbo.Sample VALUES(1);")
        t.expect("DEV / rv_force", "OPEN TRANSACTION")
        t.send("2/rv_force\r")
        t.expect("Del Delete", "rv_force", absent=("Find database",))
        t.click("Del Delete")
        opened_drop()
        t.click("Drop active connections")
        t.expect("[ ] Drop active connections")
        acknowledge()
        t.send("y")
        t.expect("Database in use", "Review delete options", timeout=30)
        sql("""IF NOT EXISTS (SELECT 1 FROM msdb.dbo.backupset WHERE database_name=N'rv_force')
THROW 51007, 'History removed before DROP', 1;""")
        t.click("Review delete options")
        t.expect("[ ] I understand", "rv_force", "[x] Delete backup and restore history")
        t.click("Drop active connections")
        t.expect("[x] Drop active connections", "Backup files are kept")
        t.resize(80, 24)
        opened_drop()
        t.click("View SQL")
        t.expect("Disconnect all users", "SINGLE_USER", "Keep backup files")
        t.send("\x1b[6~" * 16)
        t.expect("sp_delete_database_backuphistory", "Esc  Back", absent=("y  Drop Database",))
        t.click("Esc  Back")
        opened_drop()
        acknowledge()
        t.click("y  Drop Database")
        t.expect("Database deleted. Backup and restore history cleared.", "Enter  Close", timeout=40)
        t.send("\r")
        t.resize(120, 34)
        t.expect("Database changed", "rv_keep", absent=("OPEN TRANSACTION", "Enter  Close"))
        sql("""IF DB_ID('rv_force') IS NOT NULL THROW 51008, 'Busy database still present', 1;
IF EXISTS (SELECT 1 FROM msdb.dbo.backupset WHERE database_name=N'rv_force')
THROW 51009, 'History still present', 1;
IF NOT EXISTS (SELECT 1 FROM msdb.dbo.backupset WHERE database_name=N'rv_original')
THROW 51010, 'Other history lost', 1;
RESTORE VERIFYONLY FROM DISK=N'/var/opt/mssql/data/rv_force.bak' WITH CHECKSUM;""")
        print("PASS  Forced disconnect, open transaction, scoped history cleanup and intact backup", flush=True)

        sql("""USE msdb;
DENY EXECUTE ON dbo.sp_delete_database_backuphistory TO radverk_probe;""")
        select("rv_keep")
        t.click("Del Delete")
        opened_drop()
        t.send("\x1bOR")
        t.expect("[ ] Drop active connections", "[x] Delete backup and restore history")
        acknowledge()
        t.send("y")
        t.expect("Database deleted. History cleanup unconfirmed", timeout=30)
        t.send("\r")
        sql("IF DB_ID('rv_keep') IS NOT NULL THROW 51011, 'Expected confirmed DROP', 1;")
        print("PASS  Denied history cleanup reports the confirmed deletion separately", flush=True)


def check_backup(path, port, password, sqlcmd):
    """All files stay on the disposable SQL Server's own filesystem."""
    def sql(text):
        subprocess.run(sqlcmd, input=(text + "\nGO\n").encode(), check=True, timeout=60)

    sql("""CREATE DATABASE rv_source;
GO
GRANT CREATE ANY DATABASE TO radverk_probe;
USE rv_source;
GO
CREATE USER radverk_probe FOR LOGIN radverk_probe;
ALTER ROLE db_backupoperator ADD MEMBER radverk_probe;
CREATE TABLE dbo.Sample (id int PRIMARY KEY, city nvarchar(30));
INSERT dbo.Sample VALUES (12, N'Malmö');""")
    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    file = "/var/opt/mssql/data/radverk test.bak"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("b Backup", "[Restore]", "rv_source")
        t.send("/rv_source\r")
        t.expect("b Backup", absent=("Find database",))
        t.click("b Backup")
        t.expect("Back up database", "Server file", "rv_source")
        t.paste(file)
        t.send("\r")
        t.expect("BACKUP DATABASE [rv_source]", "COPY_ONLY", "CHECKSUM", "y  Backup")
        t.send("\r")
        t.expect("b Backup", absent=("y  Backup",))
        t.send("b" + file + "\r")
        t.expect("y  Backup")
        t.click("y  Backup")
        t.expect("Backup written and verified", "Backing up database", "Verifying backup", "Finished", timeout=25)
        t.send("\r")
        t.expect("b Backup", absent=("Enter  Close",))
        t.send("b" + file + "\r")
        t.expect("y  Backup")
        t.send("y")
        t.expect("File exists or folder unavailable")
        t.send("\r")
        sql("""IF (SELECT COUNT(*) FROM msdb.dbo.backupset
WHERE database_name='rv_source' AND is_copy_only=1 AND has_backup_checksums=1)<>1
    THROW 51020, 'Expected just one copy-only backup with checksums', 1;
UPDATE rv_source.dbo.Sample SET city=N'Umeå' WHERE id=12;""")
        print("PASS  Cancel review, verified copy-only backup and refused existing file", flush=True)

        def inspect(name):
            t.expect("[Restore]", absent=("Enter  Close",))
            t.click("[Restore]")
            t.expect("Restore database", "Server file", "Enter  Inspect")
            t.paste(file)
            t.send("\t" + name + "\r")

        def review(name, checksums="Checksums"):
            inspect(name)
            t.expect("Confirm database restore", "rv_source", checksums, name, "y  Restore", timeout=15)

        inspect("rv_source")
        t.expect("Database already exists. Choose a new name.", "Enter  Inspect",
                 absent=("Confirm database restore", "y  Restore"))
        t.send("\x1b")
        # A name can also become unavailable after the local check and inspection.
        review("rv_restore_claimed")
        sql("CREATE DATABASE rv_restore_claimed;")
        t.send("y")
        t.expect("Database already exists", "Enter  Close", absent=("Restoring database",))
        t.send("\r")
        sql("""IF DB_ID('rv_restore_claimed') IS NULL OR EXISTS (SELECT 1 FROM rv_restore_claimed.sys.tables)
    THROW 51028, 'Restore changed a claimed destination', 1;""")
        print("PASS  Restore refused both a listed name and a target claimed after review", flush=True)
        t.resize(80, 24)
        review("rv_copy")
        t.send("\r")
        t.expect("[Restore]", absent=("y  Restore",))
        sql("IF DB_ID('rv_copy') IS NOT NULL THROW 51021, 'Unconfirmed restore', 1;")
        review("rv_copy")
        t.click("y  Restore")
        t.expect("Database restored", "Verifying backup", "Restoring database", "Finished", timeout=35)
        t.send("\r")
        t.resize(120, 34)
        t.expect("rv_copy", "DEV / radverk_test", absent=("Enter  Close",))
        sql("""IF NOT EXISTS (SELECT * FROM rv_copy.dbo.Sample WHERE id=12 AND city=N'Malmö')
    THROW 51022, 'Restored data missing', 1;
IF NOT EXISTS (SELECT * FROM rv_source.dbo.Sample WHERE id=12 AND city=N'Umeå')
    THROW 51023, 'Source changed', 1;
IF (SELECT COUNT(*) FROM sys.master_files WHERE database_id=DB_ID('rv_copy')
    AND physical_name LIKE '%/radverk[_]%')<>2 THROW 51024, 'File relocation failed', 1;""")
        print("PASS  Existing target rejected, new files, restored Unicode data and unchanged source", flush=True)
        review("rv_cancel")
        t.send("y" + F6)
        t.expect("Cancellation requested", "Enter  Close", timeout=15)
        t.send("\r")
        sql("IF DB_ID('rv_cancel') IS NOT NULL THROW 51026, 'Cancellation too late', 1;")
        print("PASS  F6 immediately after confirmation left the target absent", flush=True)
        review("rv_changed")
        sql(f"BACKUP DATABASE rv_source TO DISK=N'{file}' WITH COPY_ONLY, FORMAT, NO_CHECKSUM;")
        t.send("y")
        t.expect("Backup changed")
        t.send("\r")
        sql("IF DB_ID('rv_changed') IS NOT NULL THROW 51025, 'Restored a changed file', 1;")
        print("PASS  Backup changed after inspection and restore stopped", flush=True)
        review("rv_plain", "No backup checksums")
        t.send("y")
        t.expect("Database restored", "Verifying backup", "Restoring database", "Finished", timeout=35)
        t.send("\r")
        sql(f"""IF NOT EXISTS (SELECT * FROM rv_plain.dbo.Sample WHERE city=N'Umeå')
    THROW 51027, 'Unexpected data from backup without checksums', 1;
BACKUP DATABASE rv_source TO DISK=N'{file}' WITH COPY_ONLY, NOINIT;""")
        inspect("rv_multiple")
        t.expect("Use one complete full database backup", absent=("y  Restore",))
        t.send("\x1b")
        print("PASS  Restored a backup without checksums, refused multiple backup sets", flush=True)


def check_suite(mode, path, port, password, sqlcmd):
    from csv_create_sql import check_csv_create
    from designer_sql import check_designer
    from installed_sql import check_installed
    from large_backup import check_large_backup
    from object_scripts import check_scripts
    from project_sql import check_project
    from publish_sql import check_publish
    from schema_sql import check_live_schema

    checks = {
        "--installed": [check_installed],
        "--profiler": [check_profiler],
        "--dacpac": [check_dacpac, check_live_schema, check_publish],
        "--database-changes": [check_database_changes],
        "--backup": [check_backup],
        "--large-backup": [check_large_backup],
        "--databases": [check_databases],
        "--scripts": [check_scripts, check_designer, check_csv_create],
        "--scripts-2025": [partial(check_scripts, vectors=True), check_designer, check_csv_create],
        "--project": [check_project],
    }
    for check in checks[mode]:
        check(path, port, password, sqlcmd)


if __name__ == "__main__":
    # linux_sql.check_profiles runs this inside a private D-Bus session.
    import sys
    from e2e_diagnostics import record_errors

    with record_errors():
        binary, port, ca, mode, *args = sys.argv[1:]
        password = sys.stdin.buffer.read().decode()
        if mode == "--trusted-tls":
            from trusted_sql import check_trusted
            check_trusted(Path.home(), Path(ca), port, args[0], password)
        else:
            check_suite(mode, Path.home(), port, password, args)
