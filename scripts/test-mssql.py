"""Run Radverk's driver checks only against a disposable, loopback-only SQL Server."""
from contextlib import contextmanager
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from cargo_build import build_release, test_binary

ROOT = Path(__file__).resolve().parents[1]
LINUX = sys.platform.startswith("linux")

LOGIN_TEST = "microsoft::validated_tls_and_login"
READER_TEST = "agent::query::isolated::restricted_reader"
CATALOG_TEST = "tests::connections::large_catalog"
INTERACTIVE_TEST = "tests::connections::interactive_sql"
ISOLATED_TESTS = (
    "tests::cell::isolated_cell_reload",
    "tests::cell::isolated_cell_workflow",
    "tests::cell::isolated_multiple_columns",
    "tests::cell::isolated_visible_edit_fields",
    "tests::compare::isolated_comparison_inputs",
    "tests::compare::isolated_result_context",
    "tests::completion::isolated_completion_metadata",
    "tests::completion::isolated_reserved_completions",
    "tests::csv_import::isolated_csv",
    "tests::diagnostics::isolated_bom_file",
    "tests::diagnostics::isolated_diagnostics",
    "tests::diagnostics::isolated_message_levels",
    "tests::library::isolated_quick_query",
    "tests::live::isolated_live",
    "tests::paging::isolated_paging",
    "tests::palette::isolated_job_cancel_only_selected_query",
    "tests::profiles::isolated_session_editor_settings",
    "tests::paths::isolated_path_paste",
    "tests::relations::isolated_relations",
    "tests::results::isolated_document_results",
    "tests::results::isolated_query_bursts_and_full_queue_cancel",
    "tests::results::isolated_reviewed_rerun",
    "tests::rows::isolated_rows",
    "tests::rows::isolated_row_templates",
    "tests::sqlcmd::isolated_sqlcmd",
    "tests::transactions::isolated_lost_commit",
    "tests::store::isolated_store",
)
if sys.platform == "darwin":
    ISOLATED_TESTS += ("collab::rex::workspace::tests::isolated_result_origin",)


def local_docker():
    # Pin all commands to the inspected Unix socket, including with a custom context.
    if LINUX:
        endpoint = output("docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}")
        if not endpoint.startswith("unix:///"):
            sys.exit("A local Docker Engine Unix socket is required.")
        return ["docker", "--host", endpoint]
    context = ["docker", "--context", "desktop-linux"]
    endpoint = output(*context, "context", "inspect", "desktop-linux",
                      "--format", "{{.Endpoints.docker.Host}}")
    if not endpoint.startswith("unix://"):
        sys.exit("A local Docker Desktop context is required.")
    return context


def run(*args, **kwargs):
    return subprocess.run(args, check=True, cwd=ROOT, **kwargs)


def output(*args):
    return run(*args, stdout=subprocess.PIPE, text=True).stdout.strip()


def checked_binary(kind, name, *expected):
    exe = test_binary(kind, name)
    checks = output(exe, "--ignored", "--list").splitlines()
    missing = [test for test in expected if f"{test}: test" not in checks]
    if missing:
        raise RuntimeError(f"SQL Server tests missing from {exe}: {', '.join(missing)}")
    return exe


def certificates(path, *, mismatch=False):
    def openssl(*args):
        run("openssl", *args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)

    # The CA private key never enters the container.
    ca = path / "ca.pem"
    ca_key = path / "ca.key"
    ca_config = path / "ca.cnf"
    ca_config.write_text("[req]\ndistinguished_name=dn\n[dn]\n[ca]\n"
                         "basicConstraints=critical,CA:TRUE\n"
                         "keyUsage=critical,keyCertSign,cRLSign\n")
    openssl("req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048",
            "-days", "1", "-sha256", "-subj", f"/CN=Radverk test CA {secrets.token_hex(12)}",
            "-config", ca_config, "-extensions", "ca", "-out", ca, "-keyout", ca_key)

    def issue(directory, serial, ip):
        public = path / directory
        public.mkdir()
        request = path / "server.csr"
        key = public / "server.key"
        openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", key,
                "-out", request, "-subj", "/CN=radverk.test")
        ext = path / "server.ext"
        ext.write_text(f"subjectAltName=DNS:radverk.test{ip}\nbasicConstraints=CA:FALSE\n"
                       "extendedKeyUsage=serverAuth\nkeyUsage=digitalSignature,keyEncipherment\n")
        openssl("x509", "-req", "-in", request, "-CA", ca, "-CAkey", ca_key,
                "-set_serial", serial, "-days", "1", "-sha256", "-extfile", ext,
                "-out", public / "server.pem")
        (public / "mssql.conf").write_text(
            "[network]\ntlscert = /var/opt/mssql/server.pem\n"
            "tlskey = /var/opt/mssql/server.key\nforceencryption = 1\n")
        # Docker mounts just this subdirectory. Its parent stays private on the host.
        # The container's SQL user has a different uid, even with a restrictive umask.
        public.chmod(0o755)
        for file in (key, public / "server.pem", public / "mssql.conf"):
            file.chmod(0o644)

    issue("server", "2", ",IP:127.0.0.1")
    if mismatch:
        issue("mismatch", "3", "")
    ca_key.unlink()
    return ca


def check_certificate(path, ca):
    # Limit trust to this invocation. Never install the test CA on the Mac.
    cmd = ["/usr/bin/security", "verify-cert", "-N", "-L", "-p", "ssl", "-q",
           "-c", path / "server" / "server.pem", "-r", ca, "-n"]
    run(*cmd, "127.0.0.1", capture_output=True, timeout=10)
    wrong = subprocess.run([*cmd, "localhost", "-v"], capture_output=True, timeout=10)
    if wrong.returncode == 0 or b"SSLHostname" not in wrong.stdout + wrong.stderr:
        raise RuntimeError("Expected the wrong hostname to fail certificate verification")
    print("PASS  macOS SSL policy with a temporary root and matching and mismatched names", flush=True)


def setup(docker, container, password):
    # sqlcmd runs inside the fresh container on its own loopback interface.
    command = [*docker, "exec", "-i", container, "bash", "-c",
               'export SQLCMDPASSWORD="$MSSQL_SA_PASSWORD"; '
               'exec /opt/mssql-tools18/bin/sqlcmd -l 3 -S 127.0.0.1,1433 -U sa -C -b']
    for _ in range(60):
        if output(*docker, "inspect", "-f", "{{.State.Running}}", container) != "true":
            raise RuntimeError("SQL Server exited during startup")
        if subprocess.run(command, input=b"SELECT 1\nGO\n", stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL).returncode == 0:
            break
        time.sleep(2)
    else:
        raise RuntimeError("SQL Server was not ready within the startup window")
    seed(command, password)
    return command


def seed(command, password):
    print("Creating synthetic SQL Server databases", flush=True)
    sql = f"""
CREATE DATABASE radverk_test;
GO
CREATE DATABASE radverk_alt;
GO
CREATE DATABASE radverk_hidden;
GO
CREATE LOGIN radverk_probe WITH PASSWORD = N'{password}';
GO
USE radverk_alt;
GO
CREATE USER radverk_probe FOR LOGIN radverk_probe;
CREATE TABLE dbo.Probe (id int PRIMARY KEY, other int UNIQUE);
INSERT dbo.Probe VALUES (1, 91);
GRANT SELECT ON dbo.Probe TO radverk_probe;
GO
USE radverk_test;
GO
CREATE USER radverk_probe FOR LOGIN radverk_probe;
GRANT SHOWPLAN TO radverk_probe;
CREATE TABLE dbo.Probe (id int PRIMARY KEY, value int NOT NULL);
INSERT dbo.Probe VALUES (1, 0);
EXEC sys.sp_addextendedproperty @name=N'MS_Description', @value=N'Fixture quantity',
     @level0type=N'SCHEMA', @level0name=N'dbo', @level1type=N'TABLE', @level1name=N'Probe',
     @level2type=N'COLUMN', @level2name=N'value';
GRANT SELECT, UPDATE, DELETE ON dbo.Probe TO radverk_probe;
CREATE TABLE dbo.LinkRoot (
    tenant int NOT NULL, [co]]de] nvarchar(30) NOT NULL,
    PRIMARY KEY (tenant, [co]]de]));
CREATE TABLE dbo.LinkChild (
    id int PRIMARY KEY, owner int NOT NULL, ref nvarchar(30) NULL,
    FOREIGN KEY (owner, ref) REFERENCES dbo.LinkRoot(tenant, [co]]de]));
INSERT dbo.LinkRoot VALUES (1, N'Malmö''s'), (2, N'Malmö''s'), (3, N'Unused');
INSERT dbo.LinkChild VALUES (10, 1, N'Malmö''s'), (20, 2, N'Malmö''s'),
    (30, 1, N'Malmö''s'), (40, 1, NULL);
GRANT SELECT, UPDATE, DELETE, INSERT ON dbo.LinkChild TO radverk_probe;
GRANT SELECT ON dbo.LinkRoot TO radverk_probe;
CREATE TABLE dbo.TickParent (stamp datetime, label nvarchar(32), PRIMARY KEY(stamp,label));
CREATE TABLE dbo.TickChild (id int PRIMARY KEY, ref datetime, label nvarchar(32),
    FOREIGN KEY(ref,label) REFERENCES dbo.TickParent(stamp,label));
INSERT dbo.TickParent VALUES ('2025-03-05T12:23:34.003', N'Tab'+NCHAR(9)+N'LF'+NCHAR(10)+N'End');
INSERT dbo.TickChild SELECT 1, stamp, label FROM dbo.TickParent;
GRANT SELECT ON dbo.TickParent TO radverk_probe;
GRANT SELECT ON dbo.TickChild TO radverk_probe;
CREATE TABLE dbo.LinkMasked (
    id int PRIMARY KEY, owner int MASKED WITH (FUNCTION = 'default()') NULL REFERENCES dbo.LinkMasked(id));
INSERT dbo.LinkMasked VALUES (1, NULL), (2, 1);
GRANT SELECT ON dbo.LinkMasked TO radverk_probe;
CREATE TABLE dbo.[Odd]]Name] (id int PRIMARY KEY, city nvarchar(40), missing int,
    amount decimal(38,4), stamp datetimeoffset(7), payload varbinary(8));
INSERT dbo.[Odd]]Name] SELECT TOP (105) ROW_NUMBER() OVER (ORDER BY (SELECT NULL)),
    N'Malmö', NULL, 1234567890123456789012345678901234.5600, '2026-01-02T03:04:05.1234567+05:30',
    0x00FF10 FROM sys.all_objects;
GRANT SELECT ON dbo.[Odd]]Name] TO radverk_probe;
CREATE TABLE dbo.[Edit]]Test] (tenant int, id int, [n]]ote] nvarchar(50) NULL,
    qty int NOT NULL, [computed] AS qty+1, rv rowversion, PRIMARY KEY (tenant,id));
INSERT dbo.[Edit]]Test] (tenant,id,[n]]ote],qty) VALUES (1,1,N'First',10),(2,1,N'Second',20);
GRANT SELECT, INSERT, UPDATE, DELETE ON dbo.[Edit]]Test] TO radverk_probe;
CREATE TABLE dbo.[Plain] (id int PRIMARY KEY, note nvarchar(50), qty int NULL);
INSERT dbo.[Plain] VALUES (1,N'Text',NULL);
GRANT SELECT, INSERT, UPDATE, DELETE ON dbo.[Plain] TO radverk_probe;
CREATE TABLE dbo.RowItems (id int IDENTITY PRIMARY KEY, label nvarchar(40) NOT NULL,
  qty int NOT NULL DEFAULT 7, note nvarchar(40) NULL, calc AS qty+1, rv rowversion);
GRANT SELECT, INSERT, UPDATE, DELETE ON dbo.RowItems TO radverk_probe;
CREATE TABLE dbo.Transfer (id int PRIMARY KEY, [n]]ote] nvarchar(max) NULL, qty int NOT NULL DEFAULT 7,
  active bit NOT NULL DEFAULT 1, rv rowversion, amount decimal(5,2) NULL, booked date NULL);
GRANT SELECT, INSERT ON dbo.Transfer TO radverk_probe;
CREATE TABLE dbo.AutoRow (id int IDENTITY PRIMARY KEY, qty int DEFAULT 9);
GRANT SELECT, INSERT, DELETE ON dbo.AutoRow TO radverk_probe;
CREATE TABLE dbo.GuardRows (id int PRIMARY KEY);
GRANT SELECT, INSERT, DELETE ON dbo.GuardRows TO radverk_probe;
GO
CREATE TRIGGER dbo.BlockRows ON dbo.GuardRows AFTER INSERT, DELETE AS BEGIN SET NOCOUNT ON; END;
GO
CREATE TABLE dbo.DropReply (id int PRIMARY KEY, qty int NOT NULL);
INSERT dbo.DropReply VALUES (1,0);
GRANT SELECT, UPDATE ON dbo.DropReply TO radverk_probe;
-- A non-persisted conversion fails only when the updated row is read in full.
CREATE TABLE dbo.ReloadTest (id int PRIMARY KEY, note nvarchar(20) NOT NULL,
    skip_check int NOT NULL, parsed AS CONVERT(int, CASE WHEN skip_check=0 THEN note END));
INSERT dbo.ReloadTest (id, note, skip_check) VALUES (1, N'123', 0);
GRANT SELECT, UPDATE ON dbo.ReloadTest TO radverk_probe;
CREATE TABLE dbo.NoKey (id int, note nvarchar(20));
CREATE TABLE dbo.ReadOnlyTest (id int PRIMARY KEY, qty int);
INSERT dbo.ReadOnlyTest VALUES (1,1);
GRANT SELECT ON dbo.ReadOnlyTest TO radverk_probe;
DENY UPDATE ON dbo.ReadOnlyTest TO radverk_probe;
CREATE TABLE dbo.CommonTypes (id int PRIMARY KEY, label varchar(20) COLLATE Latin1_General_100_CI_AS,
    CreatedAt datetime2(7), amount decimal(38,4), booked date, clocktime time(2), legacy datetime);
INSERT dbo.CommonTypes VALUES (1,'Text','2026-03-04T05:06:07.1234567',
    1234567890123456789012345678901234.5600, '20260304', '14:15:16.12', '2026-03-04T05:06:07.003');
GRANT SELECT, INSERT, UPDATE, DELETE ON dbo.CommonTypes TO radverk_probe;
CREATE TABLE dbo.Intercepted (id int PRIMARY KEY, qty int);
INSERT dbo.Intercepted VALUES (1,1);
GRANT SELECT, UPDATE ON dbo.Intercepted TO radverk_probe;
GO
CREATE TRIGGER dbo.SkipEdit ON dbo.Intercepted INSTEAD OF UPDATE AS BEGIN SET NOCOUNT ON; END;
GO
CREATE TABLE dbo.[Triggered] (id int PRIMARY KEY, qty int, audited int);
INSERT dbo.[Triggered] VALUES (1,1,0);
GRANT SELECT, UPDATE ON dbo.NoKey TO radverk_probe;
GRANT SELECT, UPDATE ON dbo.[Triggered] TO radverk_probe;
GO
CREATE TRIGGER dbo.BlockEdit ON dbo.[Triggered] AFTER UPDATE AS
BEGIN
    SET NOCOUNT ON;
    IF TRIGGER_NESTLEVEL()>1 RETURN;
    UPDATE t SET audited=t.audited+1, qty=ABS(i.qty)
    FROM dbo.[Triggered] t JOIN inserted i ON i.id=t.id;
END;
GO
CREATE TABLE dbo.Restricted (id int NOT NULL);
GRANT VIEW DEFINITION ON dbo.Restricted TO radverk_probe;
DENY SELECT ON dbo.Restricted TO radverk_probe;
GO
CREATE SCHEMA reports;
GO
CREATE PROCEDURE reports.Summary @limit int, @total int OUTPUT AS SELECT @total=@limit;
GO
CREATE FUNCTION reports.Tax(@price int) RETURNS int AS BEGIN RETURN @price / 4; END;
GO
CREATE TABLE reports.Detail (code int UNIQUE, parent int REFERENCES dbo.Probe(id));
SET QUOTED_IDENTIFIER ON;
SET ANSI_NULLS ON;
SET ANSI_PADDING ON;
SET ANSI_WARNINGS ON;
SET ARITHABORT ON;
SET CONCAT_NULL_YIELDS_NULL ON;
SET NUMERIC_ROUNDABORT OFF;
CREATE UNIQUE INDEX [IX_Detail]]Pair] ON reports.Detail(parent DESC, code ASC) WHERE parent IS NOT NULL;
CREATE INDEX IX_DetailCover ON reports.Detail(code) INCLUDE(parent);
ALTER INDEX IX_DetailCover ON reports.Detail DISABLE;
GO
CREATE TRIGGER reports.DetailChanges ON reports.Detail AFTER INSERT, UPDATE AS BEGIN SET NOCOUNT ON; END;
GO
DISABLE TRIGGER reports.DetailChanges ON reports.Detail;
GRANT VIEW DEFINITION ON SCHEMA::reports TO radverk_probe;
GRANT SELECT ON reports.Detail TO radverk_probe;
GO
CREATE VIEW dbo.EmptyView AS SELECT id FROM dbo.Probe WHERE 1=0;
GO
CREATE TRIGGER dbo.ViewInsert ON dbo.EmptyView INSTEAD OF INSERT AS BEGIN SET NOCOUNT ON; END;
GO
GRANT SELECT ON dbo.EmptyView TO radverk_probe;
GO
"""
    # Avoid echoing SQL or credentials even on setup failure.
    run(*command, input=sql.encode(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def seed_reader(sqlcmd):
    password = "Aa7!" + secrets.token_hex(20)
    sql = f"""
CREATE LOGIN radverk_reader WITH PASSWORD = N'{password}';
GO
USE radverk_test;
CREATE USER radverk_reader FOR LOGIN radverk_reader;
GRANT SHOWPLAN TO radverk_reader;
GRANT SELECT ON dbo.LinkRoot TO radverk_reader;
GRANT SELECT ON dbo.LinkChild TO radverk_reader;
GRANT SELECT ON dbo.Probe TO radverk_reader;
GO
"""
    run(*sqlcmd, input=sql.encode(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
    return password


def seed_live(sqlcmd, password):
    # Keep the regular test login unprivileged to check the fallback path.
    sql = f"""
CREATE LOGIN radverk_live WITH PASSWORD = N'{password}';
GRANT VIEW SERVER PERFORMANCE STATE TO radverk_live;
GO
USE radverk_test;
CREATE USER radverk_live FOR LOGIN radverk_live;
GRANT VIEW DATABASE PERFORMANCE STATE TO radverk_live;
GO
"""
    run(*sqlcmd, input=sql.encode(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def seed_store(sqlcmd, *, periods=False):
    # Only the disposable integration instance receives these database options.
    interval = "INTERVAL_LENGTH_MINUTES = 1, " if periods else ""
    sql = f"""
CREATE DATABASE radverk_store;
GO
ALTER DATABASE radverk_store SET QUERY_STORE = ON
  ({interval}OPERATION_MODE = READ_WRITE, QUERY_CAPTURE_MODE = ALL, WAIT_STATS_CAPTURE_MODE = ON);
GO
ALTER DATABASE radverk_alt SET QUERY_STORE = OFF;
GO
USE radverk_alt;
GRANT VIEW DATABASE STATE TO radverk_probe;
GO
USE radverk_store;
GO
CREATE USER radverk_probe FOR LOGIN radverk_probe;
GRANT VIEW DATABASE PERFORMANCE STATE TO radverk_probe;
CREATE TABLE dbo.StoreFixture(id int PRIMARY KEY);
INSERT dbo.StoreFixture VALUES(1),(2),(3);
GO
DECLARE @tries int = 0;
WHILE NOT EXISTS (SELECT 1 FROM sys.query_store_query_text WHERE query_sql_text LIKE N'SELECT id AS Warmup%')
BEGIN
  IF @tries >= 60 THROW 51001, 'Query Store capture not ready', 1;
  SET @tries += 1;
  EXEC sys.sp_executesql N'SELECT id AS Warmup FROM dbo.StoreFixture;';
  WAITFOR DELAY '00:00:00.250';
END;
GO
DECLARE @stmt nvarchar(max) = N'SELECT COUNT_BIG(*) AS StoreProbe FROM dbo.StoreFixture;';
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
GO
EXEC sys.sp_query_store_flush_db;
GO
"""
    run(*sqlcmd, input=sql.encode(), stdout=subprocess.DEVNULL)


def seed_inspection(sqlcmd):
    run(*sqlcmd, input=(ROOT / "scripts/inspection.sql").read_bytes(),
        stdout=subprocess.DEVNULL, timeout=120)


def seed_store_periods(sqlcmd):
    # Wait for a real bucket boundary. Never adjust the host or server clock.
    print("Capturing two one-minute intervals with different plans", flush=True)
    sql = """
USE radverk_store;
GO
CREATE TABLE dbo.PeriodFixture(id int PRIMARY KEY, category int NOT NULL);
INSERT dbo.PeriodFixture SELECT TOP (5000) ROW_NUMBER() OVER (ORDER BY (SELECT NULL)),
  ROW_NUMBER() OVER (ORDER BY (SELECT NULL)) FROM sys.all_objects a CROSS JOIN sys.all_objects b;
GO
CREATE PROCEDURE dbo.PeriodRoutine AS
    SELECT COUNT_BIG(*) AS RoutineProbe FROM dbo.PeriodFixture WHERE category=42 OPTION (MAXDOP 1);
GO
GRANT VIEW DEFINITION ON OBJECT::dbo.PeriodRoutine TO radverk_probe;
GO
IF DATEPART(second,SYSUTCDATETIME()) >= 55 WAITFOR DELAY '00:00:06';
DECLARE @stmt nvarchar(max) = N'SELECT COUNT_BIG(*) AS PeriodProbe FROM dbo.PeriodFixture WHERE category=42 OPTION (MAXDOP 1);';
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC dbo.PeriodRoutine;
EXEC dbo.PeriodRoutine;
EXEC sys.sp_query_store_flush_db;
DECLARE @boundary datetimeoffset = (
 SELECT MAX(i.end_time) FROM sys.query_store_runtime_stats_interval i
 JOIN sys.query_store_runtime_stats r ON r.runtime_stats_interval_id=i.runtime_stats_interval_id
 JOIN sys.query_store_plan p ON p.plan_id=r.plan_id
 JOIN sys.query_store_query q ON q.query_id=p.query_id
 JOIN sys.query_store_query_text t ON t.query_text_id=q.query_text_id
 WHERE t.query_sql_text LIKE N'SELECT COUNT_BIG(*) AS PeriodProbe%');
IF @boundary IS NULL OR @boundary > DATEADD(second,65,SYSUTCDATETIME())
 THROW 51002, 'Missing one-minute Query Store interval', 1;
WHILE SYSUTCDATETIME() <= @boundary WAITFOR DELAY '00:00:00.250';
CREATE INDEX ix_category ON dbo.PeriodFixture(category);
EXEC dbo.PeriodRoutine;
EXEC dbo.PeriodRoutine;
EXEC dbo.PeriodRoutine;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_executesql @stmt;
EXEC sys.sp_query_store_flush_db;
GO
"""
    run(*sqlcmd, input=sql.encode(), timeout=100, stdout=subprocess.DEVNULL)


def verify_changes(sqlcmd, *, rex):
    # Check committed state from a new connection, independent of the grid.
    # Rex sets Probe to 42. The app paging test replaces the earlier cell edit with 904.
    remaining = "EXISTS (SELECT 1 FROM dbo.RowItems)" if rex else """
        (SELECT COUNT(*) FROM dbo.RowItems) <> 1 OR NOT EXISTS
        (SELECT 1 FROM dbo.RowItems WHERE label=N'First' AND qty=7 AND note IS NULL)"""
    sql = f"""SET NOCOUNT ON;
USE radverk_test;
IF (SELECT COUNT(*) FROM dbo.Probe) <> 1
   OR NOT EXISTS (SELECT 1 FROM dbo.Probe WHERE id=1 AND value={42 if rex else 904})
    THROW 51001, 'Wrong committed cell', 1;
IF (SELECT COUNT(*) FROM radverk_alt.dbo.Probe) <> 1
   OR NOT EXISTS (SELECT 1 FROM radverk_alt.dbo.Probe WHERE id=1 AND other=91)
    THROW 51002, 'Alternate database changed', 1;
IF {remaining}
    THROW 51003, 'Wrong committed rows', 1;
GO
"""
    run(*sqlcmd, input=sql.encode(), timeout=15)
    print("PASS  Committed rows and alternate database checked in a separate session", flush=True)


def populate_catalog(sqlcmd):
    # This fixture is only ever created inside setup()'s disposable container.
    sql = ["USE radverk_test;", "GO", "SET NOCOUNT ON;"]
    for schema in range(20):
        name = f"scale{schema:02}"
        sql.extend(["GO", f"CREATE SCHEMA {name};", "GO",
                    f"GRANT VIEW DEFINITION ON SCHEMA::{name} TO radverk_probe;"])
        for table in range(100):
            fields = ", ".join(f"field{schema:02}_{table:02}_{i:02} int" for i in range(19))
            sql.append(f"CREATE TABLE {name}.item{table:02} (id int PRIMARY KEY, {fields});")
    sql.append("GO")
    run(*sqlcmd, input=("\n".join(sql) + "\n").encode(), timeout=180)


@contextmanager
def server(directory, password, version=2022):
    image = f"mcr.microsoft.com/mssql/server:{version}-latest"
    docker = local_docker()
    name = "radverk-test-" + secrets.token_hex(8)
    container = run(*docker, "run", "--detach", "--rm", "--pull=never",
                       "--platform", "linux/amd64", "--name", name,
                       "--label", "io.radverk.e2e=fixture",
                       "--publish", "127.0.0.1::1433", "--env", "ACCEPT_EULA=Y",
                       "--env", "MSSQL_PID=Developer", "--env", "MSSQL_SA_PASSWORD",
                       "--volume", f"{directory}:/fixture:ro",
                       "--entrypoint", "/bin/bash", image, "-ec",
                       "umask 077; cp /fixture/* /var/opt/mssql/; "
                       "exec /opt/mssql/bin/sqlservr",
                       env=dict(os.environ, MSSQL_SA_PASSWORD="Aa7!" + secrets.token_hex(20)),
                       stdout=subprocess.PIPE, text=True).stdout.strip()
    try:
        print(f"Preparing temporary SQL Server {version} Developer", flush=True)
        sqlcmd = setup(docker, container, password)
        port = output(*docker, "port", container, "1433/tcp").removeprefix("127.0.0.1:")
        if not port.isdecimal():
            raise RuntimeError("Expected a single loopback port")
        yield port, sqlcmd
    finally:
        run(*docker, "rm", "-f", "-v", container, stdout=subprocess.DEVNULL)
        print("Removed temporary SQL Server", flush=True)


def main():
    if os.environ.get("ACCEPT_EULA") != "Y":
        sys.exit("Set ACCEPT_EULA=Y only if you accept the SQL Server Developer license.")
    installed_binary = None
    manual = len(sys.argv) == 4 and sys.argv[1:3] == ["--manual-tools", "--binary"]
    if manual or (len(sys.argv) == 4 and sys.argv[1:3] == ["--databases", "--binary"]):
        installed_binary = Path(sys.argv[3]).resolve(strict=True)
        bundled = installed_binary.parent.parent / "libexec/radverk"
        if manual and installed_binary.parent.name == "bin" and bundled.is_dir():
            sys.exit("Use the standalone Radverk executable without Homebrew helpers.")
        if not manual and not (bundled / "radverk-bacpac").is_file():
            sys.exit("Expected a Homebrew installation with the bundled BACPAC tool.")
        del sys.argv[2:]
    sql2025 = sys.argv[1:] == ["--server-2025"]
    if sys.argv[1:] in (["--profiles-2025"], ["--trusted-tls-2025"], ["--store-periods-2025"],
                       ["--interactive-2025"], ["--catalog-2025"]):
        sql2025 = True
        sys.argv[1] = sys.argv[1].removesuffix("-2025")
    periods = sys.argv[1:] == ["--store-periods"]
    interactive = sys.argv[1:] == ["--interactive"]
    profiles = sys.argv[1:] == ["--profiles"]
    mcp = LINUX and sys.argv[1:] == ["--agent-mcp"]
    tui = LINUX and sys.argv[1:] == ["--agent-tui"]
    agents = tui or mcp or (LINUX and sys.argv[1:] == ["--agent-cli"])
    installed = sys.argv[1:] == ["--installed"]
    databases = manual or sys.argv[1:] in (
        ["--databases"], ["--database-changes"], ["--backup"], ["--large-backup"],
        ["--scripts"], ["--scripts-2025"], ["--project"], ["--dacpac"], ["--profiler"]
    )
    trusted = sys.argv[1:] == ["--trusted-tls"]
    keychain = sys.argv[1:] == ["--keychain"]
    catalog = sys.argv[1:] == ["--catalog"]
    packages = sys.argv[1:] == ["--packages"]
    large_bacpac = LINUX and sys.argv[1:] == ["--large-bacpac"]
    if LINUX and (installed_binary or keychain):
        sys.exit("Homebrew and Keychain checks require macOS.")
    if sys.argv[1:] and not (sql2025 or periods or interactive or installed or databases or catalog or trusted or keychain or profiles or agents or packages or large_bacpac):
        sys.exit("Usage: python3 scripts/test-mssql.py [--server-2025 | --store-periods | --store-periods-2025 | --interactive | --interactive-2025 | --installed | --databases [--binary PATH] | --manual-tools --binary PATH | --dacpac | --profiler | --database-changes | --backup | --large-backup | --scripts | --scripts-2025 | --project | --catalog | --catalog-2025 | --trusted-tls | --trusted-tls-2025 | --keychain | --profiles | --profiles-2025 | --agent-cli | --agent-mcp | --agent-tui (Linux) | --packages | --large-bacpac (Linux)]")
    linux_ui = LINUX and (databases or installed or trusted)
    if profiles or agents or large_bacpac or linux_ui:
        build_release()
    elif packages:
        exe = test_binary("test", "packages")
    elif not (installed or databases or trusted):
        inspection = "tests::inspection::isolated_inspection"
        procedure = "tests::procedure::isolated_procedure"
        period_test = "tests::store::isolated_store_periods"
        tests = ISOLATED_TESTS
        if sql2025:
            tests += ("tests::results::isolated_sql_server_2025",)
        ui = checked_binary("bin", "radverk", CATALOG_TEST, INTERACTIVE_TEST, period_test, inspection, procedure, *tests)
        if not (periods or interactive or catalog or keychain):
            exe = checked_binary("test", "mssql", LOGIN_TEST, "microsoft::reject_unknown_issuer_and_wrong_pin",
                                 "microsoft::bounded_stream", "microsoft::cancel_mid_stream")
            library = checked_binary("lib", "radverk", READER_TEST)
    with tempfile.TemporaryDirectory(prefix="radverk-") as directory:
        path = Path(directory).resolve()
        if packages or mcp or large_bacpac:
            helper = path / ".local/share/radverk/bacpac"
            run("dotnet", "restore", "tools/bacpac", "--locked-mode")
            run("dotnet", "publish", "tools/bacpac", "-c", "Release", "--no-restore", "-o", helper)
            run(helper / "radverk-bacpac", "--self-test", timeout=30)
        elif linux_ui:
            (path / "cargo/bin").mkdir(parents=True)
            shutil.copy(ROOT / "target/release/radverk", path / "cargo/bin/radverk")
        elif installed_binary:
            (path / "cargo/bin").mkdir(parents=True)
            (path / "cargo/bin/radverk").symlink_to(installed_binary)
        elif installed or databases or trusted or keychain:
            run("cargo", "install", "--locked", "--path", ".", "--root", path / "cargo")
        if not installed_binary and sys.argv[1:] in (["--profiler"], ["--dacpac"], ["--project"], ["--databases"]):
            run("dotnet", "restore", "tools/bacpac", "--locked-mode")
            run("dotnet", "publish", "tools/bacpac", "-c", "Release", "--no-restore",
                "-o", path / "cargo/libexec/radverk")
        ca = certificates(path, mismatch=trusted or packages or (LINUX and profiles))
        if installed and not LINUX:
            check_certificate(path, ca)
        password = "Åa7;" + secrets.token_hex(18)
        version = 2025 if sql2025 or sys.argv[1:] == ["--scripts-2025"] else 2022
        with server(path / "server", password, version) as (port, sqlcmd):
            if large_bacpac:
                from large_bacpac import check_large_bacpac
                check_large_bacpac(path, ROOT / "target/release/radverk", port, password, ca, sqlcmd)
                return
            if packages:
                from linux_sql import check_packages
                check_packages(path, exe, port, password, sqlcmd)
                return
            if agents:
                if tui:
                    from agent_tui import check_agents
                elif mcp:
                    from agent_mcp import check_agents
                else:
                    from agent_sql import check_agents
                check_agents(path, ROOT / "target/release/radverk", port, ca, sqlcmd)
                return
            if profiles:
                binary_path = ROOT / "target/release/radverk"
                if LINUX:
                    import linux_sql
                    linux_sql.check_profiles(path, binary_path, port, password, ca)
                else:
                    from profile_sql import check_profiles
                    check_profiles(path, binary_path, port, password)
                return
            if manual:
                from manual_tools import check_manual_tools
                check_manual_tools(path, port, password, sqlcmd)
                return
            if linux_ui:
                import database_sql
                import linux_sql

                def exercise(*args):
                    linux_sql.check_profiles(path, path / "cargo/bin/radverk", port, password, ca,
                                             script=database_sql.__file__, args=[sys.argv[1], *args],
                                             timeout=1200)

                if trusted:
                    with server(path / "mismatch", password, version) as (wrong_port, _):
                        exercise(wrong_port)
                else:
                    exercise(*sqlcmd)
                return
            if databases:
                from database_sql import check_suite
                check_suite(sys.argv[1], path, port, password, sqlcmd)
                return
            if keychain:
                from keychain_sql import check_keychain
                check_keychain(path, ui, port, password, sqlcmd)
                return
            if trusted:
                from trusted_sql import check_trusted
                with server(path / "mismatch", password, version) as (wrong_port, _):
                    check_trusted(path, ca, port, wrong_port, password)
                return
            if installed:
                from installed_sql import check_installed
                check_installed(path, port, password, sqlcmd)
                return
            env = dict(os.environ, RADVERK_TEST_PORT=port, RADVERK_TEST_CA=str(ca),
                       RADVERK_TEST_CERT=str(path / "server" / "server.pem"),
                       RADVERK_TEST_PASSWORD=password)
            if periods:
                seed_store(sqlcmd, periods=True)
                seed_store_periods(sqlcmd)
                run(ui, "--ignored", "--nocapture", "--exact", period_test,
                    "tests::store::isolated_store", env=env, timeout=60)
            elif catalog:
                print("Creating 2,000 synthetic tables in 20 schemas", flush=True)
                populate_catalog(sqlcmd)
                run(ui, "--ignored", "--nocapture", "--exact", CATALOG_TEST,
                    env=env, timeout=120)
            elif interactive:
                print("Starting interactive SQL test", flush=True)
                inspect = env.get("RADVERK_REX_INSPECTION") == "1"
                if "RADVERK_REX_BOARD" in env:
                    seed_store(sqlcmd)
                    if inspect:
                        seed_live(sqlcmd, password)
                        seed_inspection(sqlcmd)
                    # Use the isolated helper unless the Rex runner selected system pbcopy.
                    helper = Path(env["RADVERK_REX_PBCOPY"])
                    env["PATH"] = str(helper.parent) + os.pathsep + env["PATH"]
                    if LINUX:
                        env["WAYLAND_DISPLAY"] = "radverk-test"
                        env.pop("DISPLAY", None)
                    if shutil.which("wl-copy" if LINUX else "pbcopy", path=env["PATH"]) != str(helper):
                        raise RuntimeError("Missing isolated clipboard helper")
                run(ui, "--ignored", "--nocapture", "--test-threads=1", "--exact", INTERACTIVE_TEST,
                    env=env, timeout=600)
                if "RADVERK_REX_BOARD" in env and not inspect:
                    verify_changes(sqlcmd, rex=True)
            else:
                # Keep the temporary CA out of the unknown-issuer test and the host trust store.
                skip = []
                if LINUX:
                    run(exe, "--ignored", "--nocapture", "--exact", LOGIN_TEST,
                        env=dict(env, SSL_CERT_FILE=str(ca)), timeout=30)
                    skip = ["--skip", LOGIN_TEST]
                else:
                    check_certificate(path, ca)
                run("/usr/bin/time", "-v" if LINUX else "-l", exe, "--ignored", "--nocapture",
                    "--test-threads=1", *skip, env=env, timeout=180)
                run(library, "--ignored", "--exact", READER_TEST,
                    env=dict(env, RADVERK_READER_PASSWORD=seed_reader(sqlcmd)), timeout=45)
                seed_store(sqlcmd)
                seed_live(sqlcmd, password)
                run(ui, "--ignored", "--nocapture", "--test-threads=1", "--exact", *tests,
                    env=env, timeout=90)
                verify_changes(sqlcmd, rex=False)
                seed_inspection(sqlcmd)
                run(ui, "--ignored", "--exact", inspection, env=env, timeout=60)
                run(ui, "--ignored", "--exact", procedure,
                    env=dict(env, RADVERK_CONFIG_DIR=str(path / "procedure")), timeout=60)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        if sys.argv[1:] == ["--interactive"] and "RADVERK_REX_BOARD" in os.environ:
            # Preserve the traceback for the runner before Rex removes the block.
            import traceback
            traceback.print_exc()
            time.sleep(2)
        raise
