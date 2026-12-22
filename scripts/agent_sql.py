"""End-to-end agent exercise for test-mssql.py --agent-cli (isolated Linux keyring)."""
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time


# Static fixtures only. Check the actual effect independently of the agent
# login's permissions, in the disposable server created by test-mssql.py.
NUMERIC_CASES = [
    ("SELECT 0xINSERT dbo.t VALUES(1)", "(SELECT COUNT(*) FROM dbo.t) = 2"),
    ("SELECT 1e0EXEC('UPDATE dbo.t SET x = 1')", "EXISTS (SELECT 1 FROM dbo.t WHERE x = 1)"),
    ("SELECT 0xTRUNCATE TABLE dbo.t", "NOT EXISTS (SELECT 1 FROM dbo.t)"),
    ("SELECT 0x1INSERT dbo.t VALUES(1)", "(SELECT COUNT(*) FROM dbo.t) = 2"),
    ("SELECT .5e1EXEC('UPDATE dbo.t SET x = 1')", "EXISTS (SELECT 1 FROM dbo.t WHERE x = 1)"),
    ("SELECT 1e0EXECUTE AS LOGIN = 'x'", "SUSER_SNAME() = N'x'"),
]


def check_numeric_literals(sqlcmd):
    for statement, effect in NUMERIC_CASES:
        # Check impersonation inside the dynamic scope, before automatic REVERT.
        probe = f"{statement}; IF {effect} SET @seen = 1;".replace("'", "''")
        sql = f"""
USE Billing;
BEGIN TRANSACTION;
CREATE TABLE dbo.t (x int);
INSERT dbo.t VALUES (0);
DECLARE @seen bit = 0;
EXEC sys.sp_executesql N'{probe}', N'@seen bit OUTPUT', @seen OUTPUT;
ROLLBACK TRANSACTION;
IF @seen <> 1 THROW 51003, 'Second statement did not execute', 1;
GO
"""
        subprocess.run(sqlcmd, input=sql.encode(), check=True, timeout=15)
        print(f"SQL Server executed a separate statement: {statement}", flush=True)


def check_agents(path, binary, port, ca, sqlcmd):
    from linux_sql import check_profiles

    password = "Aa1!" + secrets.token_hex(18)
    seed = f"""
CREATE DATABASE Billing;
GO
CREATE LOGIN billing_reader WITH PASSWORD=N'{password}';
CREATE LOGIN x WITH PASSWORD=N'Aa1!{secrets.token_hex(18)}';
GO
USE Billing;
CREATE USER x FOR LOGIN x;
CREATE USER billing_reader FOR LOGIN billing_reader;
CREATE TABLE dbo.Customers (Id int PRIMARY KEY, InternalNote nvarchar(50));
CREATE TABLE dbo.Invoices (Id int PRIMARY KEY, CustomerId int REFERENCES dbo.Customers(Id),
    SentAt datetime2 NULL);
CREATE TABLE dbo.InvoiceQueue (InvoiceId int PRIMARY KEY REFERENCES dbo.Invoices(Id),
    Attempts int NOT NULL, LastError nvarchar(60));
INSERT dbo.Customers VALUES (1, N'hidden-marker');
INSERT dbo.Invoices VALUES (501, 1, NULL), (502, 1, '2026-01-02');
INSERT dbo.InvoiceQueue VALUES (501, 3, N'Mailbox unavailable'), (502, 1, NULL);
GRANT SELECT ON dbo.Customers (Id) TO billing_reader;
GRANT SELECT ON dbo.Invoices TO billing_reader;
GRANT SELECT ON dbo.InvoiceQueue TO billing_reader;
GRANT SHOWPLAN TO billing_reader;
GO
"""
    subprocess.run(sqlcmd, input=seed.encode(), check=True, timeout=30,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    check_numeric_literals(sqlcmd)
    # Bypass the CLI guard. Compile each probe in its own scope so that SQL
    # permission errors reach CATCH. Other errors and unexpected success fail.
    subprocess.run(sqlcmd, input=b"""
USE Billing;
EXECUTE AS LOGIN = 'billing_reader';
IF NOT EXISTS (SELECT Id FROM dbo.Customers WHERE Id=1)
    THROW 51000, 'Reader cannot see the approved column', 1;
BEGIN TRY
    EXEC(N'UPDATE dbo.InvoiceQueue SET Attempts=0 WHERE InvoiceId=501');
    THROW 51001, 'Reader could write to the queue', 1;
END TRY
BEGIN CATCH
    IF ERROR_NUMBER() NOT IN (229, 230) THROW;
END CATCH;
BEGIN TRY
    EXEC(N'DECLARE @v nvarchar(50); SELECT @v=x.note FROM
        (SELECT InternalNote AS note FROM dbo.Customers) AS x');
    THROW 51002, 'Reader could access the hidden column', 1;
END TRY
BEGIN CATCH
    IF ERROR_NUMBER() NOT IN (229, 230) THROW;
END CATCH;
REVERT;
GO
""", check=True, timeout=15)
    check_profiles(path, binary, port, password, ca, script=__file__)
    subprocess.run(sqlcmd, input=b"""
USE Billing;
IF (SELECT COUNT(*) FROM dbo.InvoiceQueue) <> 2
   OR NOT EXISTS (SELECT 1 FROM dbo.InvoiceQueue WHERE InvoiceId=501 AND Attempts=3)
    THROW 51000, 'Queue changed', 1;
GO
""", check=True, timeout=15)


def add_profile(binary, port, password, name, database, *, environment="DEV"):
    save_login(binary, ["add", name, environment, f"127.0.0.1,{port}", database, "billing_reader"], password)


def save_login(binary, args, password):
    import pexpect

    with pexpect.spawn(binary, ["profile", *args, "--secret-service"],
                       encoding="utf-8", timeout=10) as child:
        if child.expect_exact(["SQL password (save in Secret Service): ", pexpect.TIMEOUT]) or not child.waitnoecho(timeout=2):
            raise RuntimeError("Missing hidden SQL login prompt")
        child.sendline(password)
        if child.expect([pexpect.EOF, pexpect.TIMEOUT]):
            raise RuntimeError("Profile save timed out")
    if child.exitstatus != 0:
        raise RuntimeError("Profile save failed")


def legacy_login(config, port, password):
    # Only the billing profile exists in this disposable desktop so far.
    profile_id, = re.findall(r'(?m)^id = "([0-9a-f-]{36})"$', (config / "config.toml").read_text())
    account = f"false|{profile_id}|127.0.0.1|{port}|billing_reader"
    attrs = ["service", "radverk.sql-login", "account"]
    subprocess.run(["secret-tool", "store", "--label=Legacy billing", *attrs, account],
                   input=password.encode(), check=True, timeout=10)
    subprocess.run(["secret-tool", "clear", *attrs, "v2|DEV|" + account],
                   stdin=subprocess.DEVNULL, check=True, timeout=10)


def grant(binary, name, level):
    import pexpect

    with pexpect.spawn(str(binary), ["profile", "access", name, level],
                       encoding="utf-8", timeout=10) as child:
        child.expect_exact("Type the profile name to confirm: ")
        child.sendline(name)
        child.expect(pexpect.EOF)
    if child.exitstatus != 0:
        raise RuntimeError("Interactive grant failed")


def check_query_errors(call):
    for statement, _ in NUMERIC_CASES:
        call("query", sql=statement, error="forbidden")
    transaction = call("query", sql="SELECT @@TRANCOUNT, XACT_STATE()")
    if transaction["data"]["result_sets"][0]["rows"] != [["1", "1"]]:
        raise RuntimeError("Agent read outside the expected transaction")

    # Both transports reject hidden-marker anywhere in the response. Exercise
    # compile errors, a value quoted by SQL Server and a discarded result set.
    for operation, number, statement in [
        ("query", 102, "SELECT 1 + )"),
        ("query", 156, "SELECT FROM dbo.Invoices"),
        ("explain", 195, "SELECT RadverkMissingFunction(N'hidden-marker')"),
        ("explain", 207, "SELECT [hidden-marker] FROM dbo.Invoices"),
        ("explain", 208, "SELECT Id FROM dbo.[hidden-marker]"),
        ("query", 209, "SELECT Id FROM dbo.Invoices a JOIN dbo.Invoices b ON a.Id=b.Id"),
        ("query", 241, "SELECT CONVERT(date, N'hidden-marker', 112)"),
        ("query", 242, "SELECT CAST(CAST('17520101' AS date) AS datetime)"),
        ("query", 245, "SELECT N'hidden-marker'; SELECT CAST(N'hidden-marker' AS int)"),
        ("query", 8114, "SELECT CAST(N'hidden-marker' AS decimal(5,2))"),
        ("query", 4104, "SELECT [hidden-marker].Id FROM dbo.Invoices"),
        ("query", 8115, "SELECT 2147483647 + 1"),
        ("query", 8120, "SELECT Id, COUNT(*) FROM dbo.Invoices"),
        ("query", 8134, "SELECT 1 / 0"),
    ]:
        reply = call(operation, sql="-- first line\n" + statement, error="server_error")
        error = reply["error"]
        if (reply["version"] != 1 or "data" in reply or error.get("sql_number") != number
                or error.get("batch_line") != 2 or error["message"] == "SQL request failed."):
            raise RuntimeError(f"Unexpected {operation} diagnostic for SQL {number}")


def exercise(binary, port, ca, password):
    # check_profiles creates a private desktop for the credential and lock tests.
    config = Path(os.environ["RADVERK_CONFIG_DIR"])
    if (config != Path.home() / "profiles"
            or os.environ.get("GNOME_KEYRING_CONTROL") != os.environ["XDG_RUNTIME_DIR"] + "/keyring"):
        raise RuntimeError("Expected the isolated test keyring")
    os.environ["SSL_CERT_FILE"] = ca
    add_profile(binary, port, password, "billing", "Billing")
    legacy_login(config, port, password)
    measurements = []

    def cli(*args, sql=None, error=None, profile="billing"):
        target = [] if args[0] == "profile" else ["--profile", profile]
        start = time.monotonic()
        result = subprocess.run([binary, *args, *target, "--json"], input=(sql or "").encode(),
                                capture_output=True, timeout=25)
        measurements.append((time.monotonic() - start, len(result.stdout)))
        if any(s.encode() in result.stdout + result.stderr for s in (password, "hidden-marker")):
            raise RuntimeError("Private value exposed")
        reply = json.loads(result.stdout)
        expected_exit = 1 if error == "server_error" else 3 if error else 0
        if (result.returncode != expected_exit or reply["version"] != 1
                or reply["ok"] != (error is None) or reply.get("error", {}).get("code") != error):
            raise RuntimeError(f"Unexpected {args[0]} result, exit {result.returncode}, "
                               f"code {reply.get('error', {}).get('code')}")
        if not error and target and reply["target"]["database"] != "Billing":
            raise RuntimeError("Unexpected target")
        return reply

    def report(step):
        print(f"{step}: {len(measurements)} calls, {sum(t for t, _ in measurements):.3f}s, "
              f"{sum(size for _, size in measurements)} bytes")
        measurements.clear()

    add_profile(binary, port, password, "prod", "Billing", environment="PROD")
    subprocess.run([binary, "profile", "add", "session", "DEV", f"127.0.0.1,{port}",
                    "Billing", "billing_reader", "--session-only"],
                   stdin=subprocess.DEVNULL, check=True, timeout=10)
    if cli("profile", "list")["data"]:
        raise RuntimeError("New profiles visible before approval")
    cli("describe", "dbo.Invoices", error="forbidden")
    grant(binary, "session", "metadata")
    cli("describe", "dbo.Invoices", profile="session", error="authentication")
    cli("profile", "access", "session", "off")
    grant(binary, "prod", "metadata")
    cli("profile", "access", "prod", "read", "--dedicated-reader", error="forbidden")
    cli("query", "--stdin", profile="prod", sql="SELECT 1", error="forbidden")
    cli("profile", "access", "prod", "off")
    # Even a new grant in a copied directory must not unlock a PROD secret.
    shadow = config.parent / "shadow"
    shadow.mkdir()
    copied = shadow / "config.toml"
    copied.write_text((config / "config.toml").read_text().replace('"PROD"', '"DEV"'))
    os.environ["RADVERK_CONFIG_DIR"] = str(shadow)
    try:
        cli("profile", "access", "prod", "read", "--dedicated-reader", error="forbidden")
        grant(binary, "prod", "read")
        cli("query", "--stdin", profile="prod", sql="SELECT 1", error="authentication")
    finally:
        os.environ["RADVERK_CONFIG_DIR"] = str(config)
    log = Path.home() / ".config/radverk/agent-audit.jsonl"
    if not any(item.get("config_path") == str(copied) and item["operation"] == "query"
               and item["outcome"] == "authentication" for item in map(json.loads, log.read_text().splitlines())):
        raise RuntimeError("Missing shadow query in default audit")
    grant(binary, "billing", "metadata")
    if cli("profile", "list")["data"] != [
        dict(profile="billing", database="Billing", environment="DEV", access="metadata")
    ]:
        raise RuntimeError("Unexpected effective agent access")
    subprocess.run([binary, "profile", "test", "billing"], stdin=subprocess.DEVNULL,
                   capture_output=True, check=True, timeout=25)
    legacy = cli("context", "invoice", error="authentication")["error"]
    if "without a prompt" not in legacy["message"] or "#upgrade-a-saved-password" not in legacy["message"]:
        raise RuntimeError("Missing credential recovery guidance")
    # A second request must still fail locally, without migration or revocation.
    cli("describe", "dbo.Invoices", error="authentication")
    save_login(binary, ["edit", "billing"], password)
    cli("describe", "dbo.Invoices", error="forbidden")
    grant(binary, "billing", "metadata")
    cli("describe", "dbo.Invoices", "-d", "master", error="forbidden")
    cli("query", "--stdin", sql="SELECT 1", error="forbidden")
    cli("explain", "--stdin", sql="SELECT 1", error="forbidden")
    measurements.clear()
    cli("schema", "search", "invoice")
    names = ["dbo.Customers", "dbo.Invoices", "dbo.InvoiceQueue"]
    descriptions = [cli("describe", name)["data"] for name in names]
    links = cli("relations", "dbo.Invoices")["data"]
    if {link["direction"] for link in links} != {"inbound", "outbound"}:
        raise RuntimeError("Missing foreign key directions")
    report("Separate discovery")
    batch = cli("describe", *names, "--fields", "indexes,foreign_keys", "--budget", "16384", "-d", "Billing")
    fields = ("qualified_name", "kind", "indexes", "foreign_keys")
    expected = [{"name": name, "data": {key: data[key] for key in fields}}
                for name, data in zip(names, descriptions)]
    if batch["partial"] or batch["data"] != expected:
        raise RuntimeError("Batch descriptions differ from individual lookups")
    report("Batch description")
    ctx = cli("context", "customer invoice", "--budget", "2000")
    if ctx["partial"] or len(ctx["data"]["joins"]) != 2:
        raise RuntimeError("Missing billing relationships")
    report("Compact discovery")
    grant(binary, "billing", "read")
    cli("query", "--stdin", "-d", "master", sql="SELECT 1", error="forbidden")
    measurements.clear()
    query = """SELECT q.InvoiceId, q.Attempts, q.LastError
FROM dbo.InvoiceQueue AS q JOIN dbo.Invoices AS i ON i.Id = q.InvoiceId
WHERE q.InvoiceId = 501 AND i.SentAt IS NULL AND q.LastError IS NOT NULL ORDER BY q.InvoiceId;"""
    rows = cli("query", "--stdin", "--limit", "5", "--timeout", "10", sql=query)
    if rows["partial"] or rows["data"]["result_sets"][0]["rows"] != [["501", "3", "Mailbox unavailable"]]:
        raise RuntimeError("Incorrect evidence for failed invoice")
    report("Failed delivery lookup")
    plan = cli("explain", "--stdin", sql=query)
    if plan["partial"] or not plan["data"]["result_sets"][0]["row_count"]:
        raise RuntimeError("Missing estimated plan")
    prefix = cli("query", "--stdin", "--limit", "1", sql="SELECT Id FROM dbo.Invoices ORDER BY Id")
    if not prefix["partial"] or prefix["data"]["truncated_by"] != "rows":
        raise RuntimeError("Missing row limit")
    cli("query", "--stdin", sql="DELETE FROM dbo.InvoiceQueue", error="forbidden")
    cli("query", "--stdin", sql="SELECT InternalNote AS note FROM dbo.Customers", error="permission_denied")
    cli("query", "--stdin", sql="SELECT id FROM radverk_test.dbo.Probe", error="permission_denied")
    check_query_errors(lambda operation, **kwargs: cli(operation, "--stdin", **kwargs))
    # Debian 12's secret-tool can crash on lock. Use the private bus directly.
    subprocess.run(["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.secrets",
                    "/org/freedesktop/secrets", "org.freedesktop.Secret.Service.Lock",
                    "array:objpath:/org/freedesktop/secrets/collection/login"],
                   check=True, timeout=10, stdout=subprocess.DEVNULL)
    locked = cli("query", "--stdin", sql="SELECT 1", error="authentication")["error"]
    if locked != legacy:
        raise RuntimeError("Credential errors disclosed a store-specific cause")
    cli("profile", "access", "billing", "off")
    cli("describe", "dbo.Invoices", error="forbidden")
    if cli("profile", "list")["data"]:
        raise RuntimeError("Revoked profile still visible")
    audit = (config / "agent-audit.jsonl").read_text()
    if any(s in audit for s in (password, "billing_reader", "SELECT", "DELETE", "Mailbox unavailable",
                                "hidden-marker", "sql_number", "batch_line")):
        raise RuntimeError("Sensitive audit entry")
    outcomes = {entry["outcome"] for entry in map(json.loads, audit.splitlines())
                if entry["operation"] == "query" and entry["profile"] == "billing"
                and entry["database"] == "Billing" and entry["time"]}
    if not {"forbidden", "complete", "partial", "permission_denied", "authentication", "server_error"} <= outcomes:
        raise RuntimeError("Missing audit outcomes")
    print("PASS  Agent metadata, read limits, estimated plan, permissions and revocation")


if __name__ == "__main__":
    exercise(*sys.argv[1:], sys.stdin.buffer.read().decode())
