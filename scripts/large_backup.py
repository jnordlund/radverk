"""Cancel native transfers in Rex after SQL Server confirms real progress."""
import select
import subprocess

from installed_sql import F6, installed_terminal, profile

DATA = "/var/opt/mssql/data"
PARTIAL = f"{DATA}/partial.bak"
BACKUP = f"{DATA}/complete.bak"
ROWS = 131072


def check_large_backup(path, port, password, sqlcmd):
    # Inspect files inside the same disposable server as the SQL observer.
    container = sqlcmd[:sqlcmd.index("bash")]

    def files(*args):
        return subprocess.check_output([*container, *args], text=True, timeout=60).strip()

    def sql(batch):
        result = subprocess.run(sqlcmd, input=f"SET NOCOUNT ON;\n{batch}\nGO\n", text=True,
                                stdout=subprocess.PIPE, timeout=180)
        if result.returncode:
            raise RuntimeError(f"SQL check failed: {result.stdout}")
        return result.stdout.strip()

    def verify(name):
        # Unique keys, the entire key range and every byte of the deterministic payload.
        sql(f"""IF (SELECT COUNT_BIG(*) FROM {name}.dbo.Sample) <> {ROWS}
    OR EXISTS (SELECT 1 FROM {name}.dbo.Sample WHERE id NOT BETWEEN 1 AND {ROWS}
               OR payload <> CONVERT(binary(8000), id))
    THROW 51001, 'Unexpected contents of {name}', 1;""")
        print(f"PASS  {name}: all {ROWS:,} keys and payloads intact", flush=True)

    def cancel(t, command, database):
        # VERIFYONLY can take seconds. Match the actual transfer batch, not the UI phase.
        batch = f"""PRINT 'Ready';
GO
DECLARE @pct real, @until datetime2 = DATEADD(second, 90, SYSDATETIME());
WHILE SYSDATETIME() < @until
BEGIN
    SELECT @pct = r.percent_complete
    FROM sys.dm_exec_requests r
    CROSS APPLY sys.dm_exec_sql_text(r.sql_handle) s
    WHERE r.command = '{command}' AND CHARINDEX(N'{command} [{database}]', s.text) > 0
      AND r.percent_complete BETWEEN 5 AND 85;
    IF @pct IS NOT NULL BREAK;
    WAITFOR DELAY '00:00:00.050';
END;
IF @pct IS NULL THROW 51002, 'Missed active transfer', 1;
PRINT CONVERT(decimal(6,2), @pct);
GO
"""
        # Start sqlcmd before confirming. On fast disks its startup can outlast a backup.
        # The first GO flushes the ready signal before the polling loop starts.
        with subprocess.Popen(sqlcmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True) as process:
            try:
                process.stdin.write(batch)
                process.stdin.flush()
                ready, _, _ = select.select([process.stdout], [], [], 15)
                if not ready or process.stdout.readline().strip() != "Ready":
                    raise RuntimeError("SQL observer did not start")
                t.send("y")
                output, _ = process.communicate(timeout=100)
                if process.returncode:
                    raise RuntimeError(f"Missed {command} transfer: {output}")
                progress = float(output.strip())
                t.send(F6)
            finally:
                if process.poll() is None:
                    process.kill()
        print(f"F6  {command} observed at {progress}%", flush=True)
        t.expect(database, "Cancellation requested. Check the server for partial files or a database.",
                 "Finished", "Enter  Close", absent=("Backup written and verified", "Database restored"),
                 timeout=20)
        sql(f"""IF EXISTS (SELECT 1 FROM sys.dm_exec_requests WHERE command = '{command}')
    THROW 51003, 'Transfer still running', 1;""")
        t.send("\r")

    print("Creating a 1 GiB synthetic source", flush=True)
    print(sql(f"""PRINT CONVERT(varchar(40), SERVERPROPERTY('ProductVersion'));
CREATE DATABASE rv_source;
GO
ALTER DATABASE rv_source SET RECOVERY SIMPLE;
GRANT CREATE ANY DATABASE TO radverk_probe;
USE rv_source;
GO
CREATE USER radverk_probe FOR LOGIN radverk_probe;
ALTER ROLE db_backupoperator ADD MEMBER radverk_probe;
CREATE TABLE dbo.Sample (id int PRIMARY KEY, payload binary(8000) NOT NULL);
DECLARE @n int = 0;
WHILE @n < {ROWS}
BEGIN
    INSERT dbo.Sample WITH (TABLOCK)
    SELECT value, CONVERT(binary(8000), value) FROM GENERATE_SERIES(@n + 1, @n + 8192);
    SET @n += 8192;
END;
CHECKPOINT;"""), flush=True)
    binary = path / "cargo/bin/radverk"
    settings = path / "settings"
    with profile(binary, settings, port, password), installed_terminal(binary, settings) as t:
        t.resize(120, 34)
        t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
        t.click("d DBs")
        t.expect("b Backup", "[Restore]", "rv_source")
        t.send("/rv_source\r")
        t.expect("b Backup", absent=("Find database",))

        def review_backup(file):
            t.send("b" + file + "\r")
            t.expect("BACKUP DATABASE [rv_source]", "y  Backup")

        def review_restore(name):
            t.expect("[Restore]", absent=("Enter  Close",))
            t.click("[Restore]")
            t.expect("Restore database", "Enter  Inspect")
            t.send(BACKUP + "\t" + name + "\r")
            t.expect("Confirm database restore", "rv_source", "Checksums", name, "y  Restore", timeout=15)

        review_backup(PARTIAL)
        cancel(t, "BACKUP DATABASE", "rv_source")
        sql("""IF EXISTS (SELECT 1 FROM msdb.dbo.backupset WHERE database_name = 'rv_source')
    THROW 51004, 'Backup completed before cancellation', 1;""")
        partial = files("find", DATA, "-maxdepth", "1", "-path", PARTIAL, "-printf", "%f %s bytes")
        print(f"Backup destination: {partial or 'absent'}", flush=True)
        verify("rv_source")
        t.expect("b Backup", absent=("Enter  Close",))
        review_backup(BACKUP)
        t.send("y")
        t.expect("Backup written and verified", "Finished", "Enter  Close", timeout=180)
        t.send("\r")
        digest = files("sha256sum", BACKUP)
        print("PASS  New backup written and verified", flush=True)

        review_restore("rv_partial")
        cancel(t, "RESTORE DATABASE", "rv_partial")
        state = sql("""DECLARE @state nvarchar(60) = (SELECT state_desc FROM sys.databases WHERE name = 'rv_partial');
PRINT COALESCE(@state, 'Absent');
IF @state = 'ONLINE' OR EXISTS (SELECT 1 FROM msdb.dbo.restorehistory WHERE destination_database_name = 'rv_partial')
    THROW 51005, 'Restore completed before cancellation', 1;""")
        remaining = files("find", DATA, "-maxdepth", "1", "-name", "radverk_*_[01].[ml]df",
                          "-printf", "%f %s bytes\\n")
        print(f"Restore destination: rv_partial {state}, files: {remaining or 'none'}", flush=True)
        if digest != files("sha256sum", BACKUP):
            raise RuntimeError("Restore changed the source backup")
        print("PASS  Source backup SHA-256 unchanged", flush=True)
        verify("rv_source")
        review_restore("rv_copy")
        t.send("y")
        t.expect("Database restored", "rv_copy", "Finished", "Enter  Close", timeout=180)
        t.send("\r")
        verify("rv_copy")
        verify("rv_source")
