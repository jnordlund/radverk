"""End-to-end agent exercise for test-mssql.py --agent-cli (isolated Linux keyring)."""
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import time


def check_agents(path, binary, port, ca, sqlcmd):
    from linux_sql import check_profiles

    password = "Aa1!" + secrets.token_hex(18)
    seed = f"""
CREATE DATABASE Billing;
GO
CREATE LOGIN billing_reader WITH PASSWORD=N'{password}';
GO
USE Billing;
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
    subprocess.run(sqlcmd, input=seed.encode(), check=True, timeout=30)
    check_profiles(path, binary, port, password, ca, script=__file__)
    subprocess.run(sqlcmd, input=b"""
USE Billing;
IF (SELECT COUNT(*) FROM dbo.InvoiceQueue) <> 2 THROW 51000, 'Queue changed', 1;
GO
""", check=True, timeout=15)


def add_profile(binary, port, password, name, database):
    import pexpect

    with pexpect.spawn(binary, ["profile", "add", name, "DEV", f"127.0.0.1,{port}",
                                database, "billing_reader", "--secret-service"],
                       encoding="utf-8", timeout=10) as child:
        if child.expect_exact(["SQL password (save in Secret Service): ", pexpect.TIMEOUT]) or not child.waitnoecho(timeout=2):
            raise RuntimeError("Missing hidden SQL login prompt")
        child.sendline(password)
        if child.expect([pexpect.EOF, pexpect.TIMEOUT]):
            raise RuntimeError("Profile creation timed out")
    if child.exitstatus:
        raise RuntimeError("Profile creation failed")


def exercise(binary, port, ca, password):
    os.environ["SSL_CERT_FILE"] = ca
    add_profile(binary, port, password, "billing", "Billing")
    measurements = []

    def cli(*args, sql=None, error=None):
        target = [] if args[0] == "profile" else ["--profile", "billing"]
        start = time.monotonic()
        result = subprocess.run([binary, *args, *target, "--json"], input=(sql or "").encode(),
                                capture_output=True, timeout=25)
        measurements.append((time.monotonic() - start, len(result.stdout)))
        if any(s.encode() in result.stdout + result.stderr for s in (password, "hidden-marker")):
            raise RuntimeError("Private value exposed")
        reply = json.loads(result.stdout)
        if (result.returncode == 0) != (error is None) or reply.get("error", {}).get("code") != error:
            raise RuntimeError(f"Unexpected {args[0]} result, exit {result.returncode}, "
                               f"code {reply.get('error', {}).get('code')}")
        if not error and target and reply["target"]["database"] != "Billing":
            raise RuntimeError("Unexpected target")
        return reply

    def report(step):
        print(f"{step}: {len(measurements)} calls, {sum(t for t, _ in measurements):.3f}s, "
              f"{sum(size for _, size in measurements)} bytes")
        measurements.clear()

    cli("profile", "access", "billing", "metadata")
    cli("query", "--stdin", sql="SELECT 1", error="forbidden")
    cli("profile", "access", "billing", "read", "--dedicated-reader")
    measurements.clear()
    cli("schema", "search", "invoice")
    cli("describe", "dbo.Customers")
    cli("describe", "dbo.Invoices")
    cli("describe", "dbo.InvoiceQueue")
    cli("relations", "dbo.Invoices")
    report("Separate discovery")
    ctx = cli("context", "customer invoice", "--budget", "2000")
    if ctx["partial"] or len(ctx["data"]["joins"]) != 2:
        raise RuntimeError("Missing billing relationships")
    report("Compact discovery")
    query = """SELECT q.InvoiceId, q.Attempts, q.LastError
FROM dbo.InvoiceQueue AS q JOIN dbo.Invoices AS i ON i.Id = q.InvoiceId
WHERE q.InvoiceId = 501 AND i.SentAt IS NULL AND q.LastError IS NOT NULL ORDER BY q.InvoiceId;"""
    rows = cli("query", "--stdin", "--limit", "5", "--timeout", "10", sql=query)
    if rows["partial"] or rows["data"]["result_sets"][0]["rows"] != [["501", "3", "Mailbox unavailable"]]:
        raise RuntimeError("Incorrect evidence for failed invoice")
    report("Failed delivery lookup")
    cli("explain", "--stdin", sql=query)
    prefix = cli("query", "--stdin", "--limit", "1", sql="SELECT Id FROM dbo.Invoices ORDER BY Id")
    if not prefix["partial"] or prefix["data"]["truncated_by"] != "rows":
        raise RuntimeError("Missing row limit")
    cli("query", "--stdin", sql="DELETE FROM dbo.InvoiceQueue", error="forbidden")
    cli("query", "--stdin", sql="SELECT InternalNote AS note FROM dbo.Customers", error="permission_denied")
    cli("profile", "access", "billing", "off")
    cli("describe", "dbo.Invoices", error="forbidden")
    audit = (Path(os.environ["RADVERK_CONFIG_DIR"]) / "agent-audit.jsonl").read_text()
    if any(s in audit for s in (password, "SELECT", "Mailbox unavailable")):
        raise RuntimeError("Sensitive audit entry")
    print("PASS  Agent metadata, read limits, estimated plan, permissions and revocation")


if __name__ == "__main__":
    exercise(*sys.argv[1:], sys.stdin.buffer.read().decode())
