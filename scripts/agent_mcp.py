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
GO
CREATE SCHEMA archive;
GO
CREATE TABLE archive.Customers (Id int PRIMARY KEY);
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
GRANT SHOWPLAN TO billing_reader;
GRANT VIEW DEFINITION TO billing_reader;
GRANT SELECT ON sys.sql_expression_dependencies TO billing_reader;
GO
"""
        verify += f"""
USE {db};
IF (SELECT COUNT(*) FROM dbo.Invoices)<>2
   OR NOT EXISTS (SELECT 1 FROM dbo.Invoices WHERE Id=501 AND {column}=2 AND CustomerId=1)
   OR NOT EXISTS (SELECT 1 FROM dbo.Invoices WHERE Id=502 AND {column}=3 AND CustomerId=1)
   OR (SELECT COUNT(*) FROM sys.indexes WHERE object_id=OBJECT_ID('dbo.Invoices')
       AND name='IX_Customer')<>{index}
   OR ISNULL(OBJECT_DEFINITION(OBJECT_ID('dbo.MarkInvoice')), '') NOT LIKE '%SET {column}=4%'
   THROW 51000, 'Comparison altered a fixture', 1;
GO
"""
    subprocess.run(sqlcmd, input=seed.encode(), check=True, timeout=45)
    # sqlcmd references the fresh container's own env, with no passwords in argv.
    check_profiles(path, binary, port, password, ca, script=__file__, args=sqlcmd, timeout=450)
    subprocess.run(sqlcmd, input=verify.encode(), check=True, timeout=15)


class Client:
    def __init__(self, process, password):
        if not __debug__:
            raise RuntimeError("Run integration tests with Python assertions enabled")
        self.process, self.password, self.seq = process, password, 0
        hello = self.request("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                                clientInfo=dict(name="radverk-test", version="1")))
        assert hello["protocolVersion"] == "2025-11-25" and "tools" in hello["capabilities"]
        self.request("notifications/initialized", {}, notify=True)
        self.tools = {tool["name"] for tool in self.request("tools/list", {})["tools"]}

    def request(self, method, params, notify=False):
        self.seq += 1
        message = dict(jsonrpc="2.0", method=method, params=params)
        if not notify:
            message["id"] = self.seq
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()
        if notify:
            return
        operation = params.get("name", method)
        if not select.select([self.process.stdout], [], [], 100)[0]:
            raise RuntimeError(f"MCP timeout during {operation}")
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError(f"MCP server disconnected during {operation}")
        self.size = len(line)
        if self.password.encode() in line or b"hidden-marker" in line:
            raise RuntimeError("Private value exposed")
        reply = json.loads(line)
        assert reply["jsonrpc"] == "2.0" and reply["id"] == self.seq
        if "error" in reply:
            raise RuntimeError(f"JSON-RPC error {reply['error']['code']} during {operation}")
        return reply["result"]

    def call(self, tool, profile="billing", error=None, **args):
        assert tool in self.tools, f"{tool} missing from tools/list"
        if profile is not None:
            args["profile"] = profile
        reply = self.request("tools/call", dict(name=tool, arguments=args))
        value = reply["structuredContent"]
        assert json.loads(reply["content"][0]["text"]) == value
        code = value.get("error", {}).get("code")
        if code != error or reply["isError"] != (error is not None) or value["ok"] != (error is None):
            raise RuntimeError(f"Unexpected {tool} result, expected error {error}, got {code}")
        if error is not None:
            assert "data" not in value and "cache" not in value
        return value

    def benchmark(self):
        workload = [("get_context", dict(terms="customer invoice", budget=2000)),
                    ("search_schema", dict(term="InvoiceStatus")),
                    ("describe_objects", dict(names=["dbo.Customers", "dbo.Invoices"],
                                              fields=["columns", "foreign_keys"])),
                    ("find_join_path", {"from": "dbo.Customers", "to": "dbo.Invoices"})]
        baseline = None
        round_trips = {}
        for mode in ("cold", "warm", "uncached"):
            logins = trips = size = 0
            start = time.monotonic()
            results = []
            for name, args in workload:
                value = self.call(name, refresh=mode == "uncached", **args)
                size += self.size
                stats = value.pop("cache")
                hit = mode == "warm" or (mode == "cold" and bool(results))
                assert stats["hit"] is hit and stats["logins"] == int(not hit), f"{mode}: {name}"
                assert stats["sql_round_trips"] > 0
                logins += stats["logins"]
                trips += stats["sql_round_trips"]
                results.append(value)
            elapsed = time.monotonic() - start
            print(f"{mode}: {elapsed:.3f}s, {logins} logins, {trips} SQL round trips, {size} bytes")
            round_trips[mode] = trips
            if baseline is None:
                baseline = results
            assert results == baseline, f"{mode} results differ from cold discovery"
        assert round_trips["warm"] < round_trips["cold"] < round_trips["uncached"]
        context, search, batch, path = [result["data"] for result in baseline]
        assert context["joins"] == path["joins"] == ["[dbo].[Invoices].[CustomerId] = [dbo].[Customers].[Id]"]
        assert search[0]["column"]["name"] == "InvoiceStatus"
        assert [item["data"]["qualified_name"] for item in batch] == ["[dbo].[Customers]", "[dbo].[Invoices]"]


def check_describe(cli, call):
    target = ["--profile", "billing", "--database", "Billing"]

    def compare(names, fields=None, budget=None):
        args = [*names, *target]
        options = {}
        if fields is not None:
            args.extend(["--fields", ",".join(fields)])
            options["fields"] = fields
        if budget is not None:
            args.extend(["--budget", str(budget)])
            options["budget"] = budget
        result = cli("describe", *args)
        expected = call("describe_objects", database="Billing", names=names, **options)
        del expected["cache"]
        assert result == expected
        return result

    legacy = cli("describe", "dbo.Invoices", *target)
    single = call("describe_object", database="Billing", name="dbo.Invoices")
    del single["cache"]
    assert legacy == single and legacy["version"] == 1
    assert set(legacy["data"]) == {"qualified_name", "kind", "columns", "indexes", "foreign_keys", "row_count"}

    full = compare(["dbo.Invoices", "dbo.Customers"])
    assert not full["partial"] and full["data"][0]["data"] == legacy["data"]
    selected = compare(["dbo.Invoices"], fields=["row_count"])
    assert selected["data"] == [{"name": "dbo.Invoices", "data": {
        "qualified_name": "[dbo].[Invoices]", "kind": "table", "row_count": {"estimate": True, "rows": 2}}}]

    columns = compare(["dbo.Missing", "dbo.Invoices"], fields=["columns"])
    assert columns["partial"] and columns["data"][0]["error"]["code"] == "not_found"
    assert set(columns["data"][1]["data"]) == {"qualified_name", "kind", "columns"}

    names = ["dbo.Invoices", "dbo.Missing", "Customers", "dbo.Customers"]
    mixed = compare(names, fields=["indexes", "foreign_keys"], budget=16384)
    assert mixed["partial"] and [item["name"] for item in mixed["data"]] == names
    invoice, missing, ambiguous, customer = mixed["data"]
    assert missing["error"]["code"] == "not_found" and ambiguous["error"]["code"] == "ambiguous"
    assert invoice["data"]["foreign_keys"][0]["to"] == customer["data"]["qualified_name"]
    for item in (invoice, customer):
        assert set(item["data"]) == {"qualified_name", "kind", "indexes", "foreign_keys"}

    small = compare(["dbo.Invoices", "dbo.Customers"], budget=150)
    assert small["partial"] and len(small["data"]) == 1
    assert small["data"][0]["error"]["code"] == "budget_exceeded"
    tiny = compare(["dbo.Invoices"], budget=2)
    assert tiny["partial"] and tiny["data"] == []
    print("PASS  CLI and MCP describe parity, field selection, mixed errors and byte limits")


def check_overview(cli, call, sqlcmd):
    def compare(budget=16384, refresh=False):
        result = cli("overview", "--profile", "alt", "--database", "BillingAlt", "--budget", str(budget))
        mcp = call("overview", "alt", database="BillingAlt", budget=budget, refresh=refresh)
        cache = mcp.pop("cache")
        assert cache["hit"] == (not refresh)
        assert mcp == result
        assert len(json.dumps(result["data"], separators=(",", ":"), ensure_ascii=False).encode()) <= budget
        return result

    restricted = compare(refresh=True)
    assert restricted["partial"] and restricted["data"]["visibility"] == "restricted"
    assert restricted["data"]["counts"]["tables"] == 1
    assert "Customers" not in json.dumps(restricted)
    subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE BillingAlt;
GRANT VIEW DEFINITION TO billing_reader;
SET QUOTED_IDENTIFIER ON;
CREATE TABLE dbo.Accounts (Tenant int NOT NULL, Id int NOT NULL, PRIMARY KEY (Tenant, Id));
CREATE TABLE dbo.Entries (Tenant int, AccountId int, Amount int, Memo int,
    CONSTRAINT FK_Account FOREIGN KEY (Tenant, AccountId) REFERENCES dbo.Accounts(Tenant, Id));
CREATE INDEX IX_Short ON dbo.Entries(Tenant) INCLUDE (AccountId);
CREATE INDEX IX_Long ON dbo.Entries(Tenant, Amount) INCLUDE (AccountId, Memo);
CREATE INDEX IX_Filtered ON dbo.Entries(Tenant, AccountId) WHERE Amount > 0;
CREATE INDEX IX_Disabled ON dbo.Entries(Tenant, AccountId);
ALTER INDEX IX_Disabled ON dbo.Entries DISABLE;
GO
CREATE VIEW dbo.EntryAmounts AS SELECT Amount FROM dbo.Entries;
GO
CREATE FUNCTION dbo.ConstantValue() RETURNS int AS BEGIN RETURN 1; END;
GO
""")
    full = compare(refresh=True)
    assert full["target"]["database"] == "BillingAlt" and not full["partial"]
    data = full["data"]
    assert data["counts"] == dict(tables=5, indexes=8, functions=1, procedures=1, views=1)
    assert data["rankings"]["estimated_rows"]["items"][0] == {
        "qualified_name": "[dbo].[Invoices]", "estimated_rows": 2}
    assert data["rankings"]["columns"]["items"][0]["qualified_name"] == "[dbo].[Entries]"
    for metric in ("incoming_foreign_keys", "outgoing_foreign_keys"):
        ranking = data["rankings"][metric]
        assert ranking["total"] == 5 and [r[metric] for r in ranking["items"]] == [1, 1, 0, 0, 0]
    review = data["review_candidates"]
    assert review["no_visible_primary_key"]["items"] == [{"qualified_name": "[dbo].[Entries]"}]
    pair, = review["overlapping_indexes"]["items"]
    assert pair["covered"]["name"] == "IX_Short" and pair["covering"]["name"] == "IX_Long"
    missing = review["foreign_keys_without_leading_index"]["items"]
    assert missing[0]["constraint"] == "[dbo].[FK_Account]" and missing[0]["columns"] == ["Tenant", "AccountId"]
    assert missing[1]["constraint"] == "[dbo].[FK_Customer]"
    name = missing[0]["qualified_name"]
    follow_up = call("describe_objects", "alt", database="BillingAlt", names=[name],
                     fields=["indexes", "foreign_keys"])
    assert follow_up["cache"]["hit"] and not follow_up["partial"]
    details = follow_up["data"][0]["data"]
    assert details["foreign_keys"][0]["constraint"] == missing[0]["constraint"]
    assert pair["covered"] in details["indexes"] and pair["covering"] in details["indexes"]
    small = compare(800)
    assert small["partial"] and small["data"]["counts"] == data["counts"]
    assert compare(2)["data"] == {}
    subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE BillingAlt;
CREATE UNIQUE INDEX IX_Reverse ON dbo.Entries(AccountId, Tenant, Amount);
GO
""")
    covered = compare(refresh=True)["data"]["review_candidates"]
    assert covered["foreign_keys_without_leading_index"]["total"] == 1
    assert covered["overlapping_indexes"]["total"] == 1


def exercise(binary, port, ca, sqlcmd, password):
    from agent_sql import add_profile, grant, check_query_errors

    os.environ["SSL_CERT_FILE"] = ca

    def cli(*args, sql=""):
        result = subprocess.run([binary, *args, "--json"], input=sql.encode(), capture_output=True,
                                check=True, timeout=100)
        return json.loads(result.stdout)

    for name, db in [("billing", "Billing"), ("alt", "BillingAlt")]:
        add_profile(binary, port, password, name, db)
    with subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            client = Client(proc, password)
            call = client.call
            assert not call("list_profiles", profile=None)["data"]
            call("overview", error="forbidden")
            call("describe_object", name="dbo.Invoices", error="forbidden")
            for name in ("billing", "alt"):
                grant(binary, name, "metadata")
            assert {p["profile"]: p["access"] for p in call("list_profiles", profile=None)["data"]} == {
                "billing": "metadata", "alt": "metadata"}
            client.benchmark()
            call("describe_object", name="dbo.Invoices", database="BillingAlt", error="forbidden")
            for profile, field in [("billing", "InvoiceStatus"), ("alt", "State"), ("billing", "InvoiceStatus")]:
                data = call("describe_object", profile, name="dbo.Invoices")["data"]
                assert data["columns"][1]["name"] == field
                assert data["row_count"] == dict(estimate=True, rows=2)
                assert any(i["name"] == "IX_Customer" for i in data["indexes"]) == (profile == "billing")
            check_describe(cli, call)
            relation, = call("relations", name="dbo.Invoices")["data"]
            assert relation["direction"] == "outbound" and relation["to"] == "[dbo].[Customers]"
            assert relation["columns"] == [{"from": "CustomerId", "to": "Id"}]
            module = "dbo.MarkInvoice"
            hit = call("search_modules", term="InvoiceStatus")["data"]["matches"][0]
            assert "snippet" not in hit and hit["qualified_name"] == "[dbo].[MarkInvoice]"
            assert "InvoiceStatus" in call("search_modules", term="InvoiceStatus", snippets=True)["data"]["matches"][0]["snippet"]
            assert "InvoiceStatus" in call("get_definition", name=module)["data"]["definition"]
            for name, direction in [(module, "outbound"), ("dbo.Invoices", "inbound")]:
                deps = call("dependencies", name=name)
                first = deps["data"]["links"][0]
                assert deps["partial"] and first["direction"] == direction and first["resolution"] == "confirmed"
            for source, target, action in [("billing", "alt", "add"), ("alt", "billing", "remove")]:
                comparison = call("compare_schema", source, target=target)
                result = comparison["data"]
                assert result["source"]["profile"] == source and result["target"]["profile"] == target
                changes = result["difference"]["changes"]
                assert not comparison["partial"] and not result["difference"]["equal"]
                assert result["difference"]["total"] == len(changes)
                assert any(c["action"] == action and "IX_Customer" in c["name"] for c in changes)
                assert any(c["action"] == "change" and "MarkInvoice" in c["name"] for c in changes)
                assert any("InvoiceStatus" in c["name"] for c in changes)
            same = cli("compare-schema", "--profile", "billing", "--target", "billing")
            assert same["data"]["difference"]["equal"]
            subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE Billing;
GO
CREATE PROCEDURE dbo.LegacyCaller AS EXEC MarkInvoice;
GO
""")
            for name, direction, other in [(module, "inbound", "LegacyCaller"), ("dbo.LegacyCaller", "outbound", "MarkInvoice")]:
                links = call("dependencies", name=name)["data"]["links"]
                possible, = [link for link in links if link["resolution"] == "possible"]
                assert possible["direction"] == direction and possible["qualified_name"] == f"[dbo].[{other}]"
                assert links == cli("dependencies", name, "--profile", "billing")["data"]["links"]
            sql = "SELECT Id FROM dbo.Invoices ORDER BY Id"
            call("query", sql=sql, error="forbidden")
            grant(binary, "billing", "read")
            rows = call("query", sql=sql, limit=1)
            assert rows["partial"] and rows == cli("query", "--profile", "billing", "--stdin", "--limit", "1", sql=sql)
            assert rows["data"]["truncated_by"] == "rows" and rows["data"]["result_sets"][0]["rows"] == [["501"]]
            call("query", sql="SELECT Id FROM dbo.Customers", error="permission_denied")
            check_query_errors(call)
            plan = call("explain", sql=sql)["data"]["result_sets"][0]
            assert plan["rows"] and {"StmtText", "PhysicalOp"} <= {c["name"] for c in plan["columns"]}
            grant(binary, "billing", "metadata")
            call("query", sql=sql, error="forbidden")
            call("explain", sql=sql, error="forbidden")
            call("describe_object", name="dbo.Invoices", refresh=True)
            subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE Billing;
ALTER TABLE dbo.Invoices ADD LastAttempt int;
DENY VIEW DEFINITION ON dbo.MarkInvoice TO billing_reader;
GO
CREATE PROCEDURE dbo.PrivateReport WITH ENCRYPTION AS SELECT 1;
GO
EXECUTE AS LOGIN = 'billing_reader';
IF OBJECT_ID('dbo.MarkInvoice') IS NOT NULL OR OBJECT_ID('dbo.PrivateReport') IS NULL
   THROW 51000, 'Unexpected module visibility', 1;
REVERT;
GO
""")
            call("describe_object", name="dbo.Invoices", error="stale_metadata")
            fresh = call("describe_object", name="dbo.Invoices", refresh=True)
            assert not fresh["cache"]["hit"] and fresh["data"]["columns"][-1]["name"] == "LastAttempt"
            call("get_definition", name=module, error="not_found")
            encrypted = call("get_definition", name="dbo.PrivateReport")
            assert encrypted["partial"] and not encrypted["data"]["available"]
            assert encrypted["data"]["definition"] is None
            assert not call("search_modules", term="InvoiceStatus", snippets=True)["data"]["matches"]
            assert not call("dependencies", name="dbo.Invoices")["data"]["links"]
            assert not call("dependencies", name="dbo.LegacyCaller")["data"]["links"]
            # Both local grants still exist. The helper must check the SQL grant too.
            subprocess.run(sqlcmd, check=True, timeout=15, input=b"""
USE BillingAlt;
REVOKE VIEW DEFINITION FROM billing_reader;
GO
""")
            call("compare_schema", target="alt", error="permission_denied")
            check_overview(cli, call, sqlcmd)
            # Replacing a grant between requests must invalidate a warm session,
            # even if the resulting grant file has identical content.
            assert call("describe_object", name="dbo.Invoices", refresh=True)["cache"]["hit"] is False
            assert call("describe_object", name="dbo.Invoices")["cache"]["hit"] is True
            cli("profile", "access", "billing", "off")
            grant(binary, "billing", "metadata")
            assert call("describe_object", name="dbo.Invoices")["cache"]["hit"] is False
            cli("profile", "access", "billing", "off")
            assert [p["profile"] for p in call("list_profiles", profile=None)["data"]] == ["alt"]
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
    assert all(s not in audit for s in [password, "InvoiceStatus", "SELECT", "MarkInvoice",
                                         "hidden-marker", "sql_number", "batch_line"])
    events = [json.loads(line) for line in audit.splitlines()]
    outcomes = {(e["operation"], e["profile"], e["outcome"]) for e in events}
    assert {("describe_object", "billing", "stale_metadata"),
            ("compare_target", "alt", "permission_denied"),
            ("compare_target", "billing", "forbidden"),
            ("query", "billing", "partial"),
            ("query", "billing", "server_error"),
            ("explain", "billing", "server_error"),
            ("query", "billing", "forbidden")} <= outcomes
    print("PASS  MCP discovery, bounded reads, schema comparison, refresh and revocation")


if __name__ == "__main__":
    if not sys.argv[4:]:
        sys.exit("Run through scripts/test-mssql.py --agent-mcp with a disposable SQL Server.")
    exercise(*sys.argv[1:4], sys.argv[4:], sys.stdin.buffer.read().decode())
