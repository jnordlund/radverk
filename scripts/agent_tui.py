"""Approval exercise for test-mssql.py --agent-tui, using its private Linux desktop."""
from contextlib import contextmanager
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time


def check_agents(path, binary, port, ca, sqlcmd):
    from linux_sql import check_profiles

    password = "Aa1!" + secrets.token_hex(18)
    # This operator has ALTER on one synthetic table. Only grant agent metadata access.
    subprocess.run(sqlcmd, check=True, timeout=30, input=f"""
CREATE DATABASE Billing;
GO
CREATE LOGIN billing_reader WITH PASSWORD=N'{password}';
GO
USE Billing;
CREATE USER billing_reader FOR LOGIN billing_reader;
CREATE TABLE dbo.Invoices (Id int PRIMARY KEY, CustomerId int);
INSERT dbo.Invoices VALUES (501, 1);
GRANT ALTER, SELECT ON dbo.Invoices TO billing_reader;
GRANT SHOWPLAN TO billing_reader;
GO
""".encode())
    check_profiles(path, binary, port, password, ca, script=__file__, args=sqlcmd, timeout=150)


def verify(sqlcmd, count):
    if not sqlcmd:
        return
    subprocess.run(sqlcmd, check=True, timeout=15, input=f"""
USE Billing;
IF (SELECT COUNT(*) FROM sys.indexes WHERE object_id=OBJECT_ID('dbo.Invoices')
   AND name='IX_Reviewed')<>{count}
   OR EXISTS (SELECT 1 FROM sys.indexes WHERE name='IX_Original')
   OR (SELECT COUNT(*) FROM dbo.Invoices)<>1
   THROW 51000, 'Unexpected proposal side effects', 1;
GO
""".encode())


@contextmanager
def session(binary, password):
    from agent_mcp import Client

    with subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            client = Client(proc, password)

            def tool(name, error=None, **args):
                reply = client.request("tools/call", {"name": name, "arguments": args})["structuredContent"]
                if reply.get("error", {}).get("code") != error:
                    raise RuntimeError(f"Unexpected result for {name}")
                return reply.get("data")

            yield tool
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                raise


def exercise(binary, port, ca, sqlcmd, password):
    import pexpect
    import pyte
    from agent_sql import add_profile

    os.environ["SSL_CERT_FILE"] = ca
    add_profile(binary, port, password, "billing", "Billing")
    subprocess.run([binary, "profile", "access", "billing", "metadata"], check=True, capture_output=True)
    screen = pyte.Screen(80, 24)
    stream = pyte.Stream(screen)
    with pexpect.spawn(binary, ["billing"], encoding="utf-8", dimensions=(24, 80)) as tui, \
            session(binary, password) as first, session(binary, password) as second:
        def wait(pattern):
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                try:
                    stream.feed(tui.read_nonblocking(65536, timeout=0.1))
                except pexpect.TIMEOUT:
                    pass
                match = re.search(pattern, "\n".join(screen.display))
                if match:
                    return match
            raise TimeoutError(f"Missing terminal state {pattern}")

        def agents():
            tui.send("\x10agents\r")
            wait("Local agents")

        def pair(tool, label):
            tui.send("p")
            code = wait(r"pair_tui · ([a-f0-9]{32})").group(1)
            assert tool("pair_tui", code=code, origin=label)["paired"]
            wait(label)

        wait("Connections")
        tui.send("4\r\x1b[200~SELECT 'hidden-marker' FROM dbo.Invoices\x1b[201~\x01")
        agents()
        pair(first, "one")
        pair(second, "two")
        first("get_shared_context", error="not_shared")
        tui.send("s1")
        wait(r"SELECT \? FROM dbo.Invoices")
        tui.send("\x13")
        wait("Shared for 5 minutes")
        assert first("get_shared_context")["text"] == "Selected SQL (masked)\nSELECT ? FROM dbo.Invoices"
        second("get_shared_context", error="not_shared")
        tui.send("r")
        wait("Future reads revoked")
        first("get_shared_context", error="not_shared")
        original = "CREATE INDEX IX_Original ON dbo.Invoices(CustomerId)"
        proposal = dict(profile="billing", sql=original, explanation="Invoice lookup")
        assert first("propose_change", id="reject", **proposal)["status"] == "pending"
        second("proposal_status", id="reject", error="not_found")
        tui.send("3\r")
        wait("Invoice lookup")
        tui.send("x")
        wait("Rejected")
        assert first("proposal_status", id="reject")["status"] == "rejected"
        verify(sqlcmd, 0)
        first("propose_change", id="edit", **proposal)
        tui.send("3\re")
        wait("Editing draft")
        tui.send("\x01\x1b[200~" + original.replace("IX_Original", "IX_Reviewed") + "\x1b[201~\x13")
        wait("revision 1")
        tui.send("\x1b[15~")
        wait("Confirm SQL")
        wait("IX_Reviewed")
        assert first("proposal_status", id="edit")["status"] == "pending"
        verify(sqlcmd, 0)
        tui.send("y")
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            status = first("proposal_status", id="edit")["status"]
            if status not in ("pending", "running"):
                break
        assert status == ("completed" if sqlcmd else "failed"), status
        assert first("propose_change", id="edit", **proposal)["status"] == status
        verify(sqlcmd, 1)
        audit = (Path(os.environ["RADVERK_CONFIG_DIR"]) / "agent-audit.jsonl").read_text()
        assert all(value not in audit for value in (password, "IX_Original", "IX_Reviewed", "Invoice lookup"))
        print("PASS  Two MCP clients, 80x24 TUI, private sharing, revocation, rejection and edited approval")


if __name__ == "__main__":
    exercise(*sys.argv[1:4], sys.argv[4:], sys.stdin.buffer.read().decode())
