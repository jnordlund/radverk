"""Disposable SQL Server exercise and discovery benchmark for test-mssql.py --agent-mcp."""
import json
import os
from pathlib import Path
import secrets
import select
import subprocess
import sys
import time


def check_agents(path, binary, port, ca, sqlcmd):
    from linux_sql import check_profiles

    password = "Aa1!" + secrets.token_hex(18)
    seed = f"CREATE LOGIN billing_reader WITH PASSWORD=N'{password}';\nGO\n"
    verify = ""
    for db, column, index in [("Billing", "InvoiceStatus", 1), ("BillingAlt", "State", 0)]:
        seed += f"""
CREATE DATABASE {db};
GO
USE {db};
CREATE USER billing_reader FOR LOGIN billing_reader;
CREATE TABLE dbo.Customers (Id int CONSTRAINT PK_Customers PRIMARY KEY);
CREATE TABLE dbo.Invoices (Id int CONSTRAINT PK_Invoices PRIMARY KEY, {column} int,
    CustomerId int CONSTRAINT FK_Customer REFERENCES dbo.Customers(Id));
INSERT dbo.Customers VALUES (1);
INSERT dbo.Invoices VALUES (501, 2, 1), (502, 3, 1);
IF {index}=1 CREATE INDEX IX_Customer ON dbo.Invoices(CustomerId);
GO
CREATE PROCEDURE dbo.MarkInvoice AS UPDATE dbo.Invoices SET {column}=4;
GO
GRANT SELECT ON dbo.Invoices TO billing_reader;
GRANT VIEW DEFINITION TO billing_reader;
GRANT SELECT ON sys.sql_expression_dependencies TO billing_reader;
GO
"""
        verify += f"""
USE {db};
IF (SELECT COUNT(*) FROM dbo.Invoices)<>2 OR (SELECT SUM({column}) FROM dbo.Invoices)<>5
   OR (SELECT COUNT(*) FROM sys.indexes WHERE object_id=OBJECT_ID('dbo.Invoices')
       AND name='IX_Customer')<>{index}
   OR OBJECT_DEFINITION(OBJECT_ID('dbo.MarkInvoice')) NOT LIKE '%SET {column}=4%'
   THROW 51000, 'Comparison altered a fixture', 1;
GO
"""
    subprocess.run(sqlcmd, input=seed.encode(), check=True, timeout=45)
    # sqlcmd references the fresh container's own env, with no passwords in argv.
    check_profiles(path, binary, port, password, ca, script=__file__, args=sqlcmd, timeout=450)
    subprocess.run(sqlcmd, input=verify.encode(), check=True, timeout=15)


class Client:
    def __init__(self, process, password):
        self.process, self.password, self.seq = process, password, 0
        self.request("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                       clientInfo=dict(name="radverk-test", version="1")))
        self.request("notifications/initialized", {}, notify=True)
        assert len(self.request("tools/list", {})["tools"]) >= 13

    def request(self, method, params, notify=False):
        self.seq += 1
        message = dict(jsonrpc="2.0", method=method, params=params)
        if not notify:
            message["id"] = self.seq
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()
        if notify:
            return
        if not select.select([self.process.stdout], [], [], 100)[0]:
            raise RuntimeError("MCP timeout")
        line = self.process.stdout.readline()
        self.size = len(line)
        if self.password.encode() in line or b"hidden-marker" in line:
            raise RuntimeError("Private value exposed")
        reply = json.loads(line)
        assert reply["id"] == self.seq
        return reply["result"]

    def call(self, tool, profile="billing", error=None, **args):
        reply = self.request("tools/call", dict(name=tool, arguments=dict(profile=profile, **args)))
        value = reply["structuredContent"]
        assert json.loads(reply["content"][0]["text"]) == value
        code = value.get("error", {}).get("code")
        if code != error or reply["isError"] != (error is not None):
            raise RuntimeError(f"Unexpected {tool} result, error code {code}")
        return value

    def benchmark(self):
        workload = [("get_context", dict(terms="customer invoice", budget=2000)),
                    ("search_schema", dict(term="InvoiceStatus")),
                    ("describe_objects", dict(names=["dbo.Customers", "dbo.Invoices"],
                                              fields=["columns", "foreign_keys"])),
                    ("find_join_path", {"from": "dbo.Customers", "to": "dbo.Invoices"})]
        baseline = None
        for mode in ("cold", "warm", "uncached"):
            logins = trips = size = 0
            start = time.monotonic()
            results = []
            for name, args in workload:
                value = self.call(name, refresh=mode == "uncached", **args)
                size += self.size
                stats = value.pop("cache")
                logins += stats["logins"]
                trips += stats["sql_round_trips"]
                results.append(value)
            elapsed = time.monotonic() - start
            print(f"{mode}: {elapsed:.3f}s, {logins} logins, {trips} SQL round trips, {size} bytes")
            assert logins == {"cold": 1, "warm": 0, "uncached": len(workload)}[mode]
            if baseline is None:
                baseline = results
            assert results == baseline and results[0]["data"]["joins"]


def exercise(binary, port, ca, sqlcmd, password):
    from agent_sql import add_profile

    os.environ["SSL_CERT_FILE"] = ca

    def cli(*args, sql=""):
        result = subprocess.run([binary, *args, "--json"], input=sql.encode(), capture_output=True,
                                check=True, timeout=100)
        return json.loads(result.stdout)

    for name, db in [("billing", "Billing"), ("alt", "BillingAlt")]:
        add_profile(binary, port, password, name, db)
        cli("profile", "access", name, "metadata")
    with subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            client = Client(proc, password)
            client.benchmark()
            call = client.call
            for profile, field in [("billing", "InvoiceStatus"), ("alt", "State"), ("billing", "InvoiceStatus")]:
                data = call("describe_object", profile, name="dbo.Invoices")["data"]
                assert data["columns"][1]["name"] == field
                assert data["row_count"] == dict(estimate=True, rows=2)
                assert any(i["name"] == "IX_Customer" for i in data["indexes"]) == (profile == "billing")
            batch = call("describe_objects", names=["dbo.Missing", "dbo.Invoices"], fields=["columns"])
            assert batch["partial"] and batch["data"][0]["error"]["code"] == "not_found"
            assert "indexes" not in batch["data"][1]["data"]
            module = "dbo.MarkInvoice"
            hit = call("search_modules", term="InvoiceStatus")["data"]["matches"][0]
            assert "snippet" not in hit and hit["qualified_name"] == "[dbo].[MarkInvoice]"
            assert "InvoiceStatus" in call("search_modules", term="InvoiceStatus", snippets=True)["data"]["matches"][0]["snippet"]
            assert "InvoiceStatus" in call("get_definition", name=module)["data"]["definition"]
            for name, direction in [(module, "outbound"), ("dbo.Invoices", "inbound")]:
                deps = call("dependencies", name=name)
                assert deps["partial"] and deps["data"]["links"][0]["direction"] == direction
            for source, target, action in [("billing", "alt", "add"), ("alt", "billing", "remove")]:
                result = call("compare_schema", source, target=target)["data"]
                assert result["source"]["profile"] == source and result["target"]["profile"] == target
                changes = result["difference"]["changes"]
                assert any(c["action"] == action and "IX_Customer" in c["name"] for c in changes)
                assert any(c["action"] == "change" and "MarkInvoice" in c["name"] for c in changes)
                assert any("InvoiceStatus" in c["name"] for c in changes)
            same = cli("compare-schema", "--profile", "billing", "--target", "billing")
            assert same["data"]["difference"]["equal"]
            cli("profile", "access", "billing", "read", "--dedicated-reader")
            sql = "SELECT Id FROM dbo.Invoices ORDER BY Id"
            rows = call("query", sql=sql, limit=1)
            assert rows["partial"] and rows == cli("query", "--profile", "billing", "--stdin", "--limit", "1", sql=sql)
            cli("profile", "access", "billing", "metadata")
            call("describe_object", name="dbo.Invoices", refresh=True)
            subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE Billing;
ALTER TABLE dbo.Invoices ADD LastAttempt int;
DENY VIEW DEFINITION ON dbo.MarkInvoice TO billing_reader;
GRANT EXECUTE ON dbo.MarkInvoice TO billing_reader;
GO
""")
            call("describe_object", name="dbo.Invoices", error="stale_metadata")
            fresh = call("describe_object", name="dbo.Invoices", refresh=True)
            assert not fresh["cache"]["hit"] and fresh["data"]["columns"][-1]["name"] == "LastAttempt"
            assert not call("get_definition", name=module)["data"]["available"]
            assert not call("search_modules", term="InvoiceStatus", snippets=True)["data"]["matches"]
            assert not call("dependencies", name="dbo.Invoices")["data"]["links"]
            cli("profile", "access", "billing", "off")
            call("describe_object", name="dbo.Invoices", error="forbidden")
            call("compare_schema", "alt", target="billing", error="forbidden")
            call("compare_schema", target="alt", error="forbidden")
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise
        assert proc.returncode == 0
    audit = (Path(os.environ["RADVERK_CONFIG_DIR"]) / "agent-audit.jsonl").read_text()
    assert all(s not in audit for s in [password, "InvoiceStatus", "SELECT", "MarkInvoice"])
    print("PASS  MCP discovery, bounded reads, schema comparison, refresh and revocation")


if __name__ == "__main__":
    exercise(*sys.argv[1:4], sys.argv[4:], sys.stdin.buffer.read().decode())
