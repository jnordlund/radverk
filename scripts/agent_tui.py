"""Approval exercise for test-mssql.py --agent-tui, using its private Linux desktop."""
from contextlib import contextmanager
from e2e_diagnostics import record_errors, snapshot_on_error
import json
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
GO
""".encode())
    check_profiles(path, binary, port, password, ca, script=__file__, args=sqlcmd, timeout=150)


def verify(sqlcmd, count):
    if not sqlcmd:
        return
    subprocess.run(sqlcmd, check=True, timeout=15, input=f"""
USE Billing;
IF (SELECT COUNT(*) FROM sys.indexes WHERE object_id=OBJECT_ID('dbo.Invoices')
    AND is_primary_key=0)<>{count}
   OR (SELECT COUNT(*) FROM sys.indexes WHERE object_id=OBJECT_ID('dbo.Invoices')
       AND name='IX_Reviewed' AND INDEX_COL('dbo.Invoices', index_id, 1)='CustomerId')<>{count}
   OR (SELECT COUNT(*) FROM dbo.Invoices)<>1
   OR NOT EXISTS (SELECT 1 FROM dbo.Invoices WHERE Id=501 AND CustomerId=1)
   THROW 51000, 'Unexpected proposal side effects', 1;
GO
""".encode())


@contextmanager
def session(binary, password):
    from agent_mcp import Client

    with subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            client = Client(proc, password)

            def tool(name, profile=None, **args):
                return client.call(name, profile=profile, **args).get("data")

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
    from agent_sql import add_profile, grant

    os.environ["SSL_CERT_FILE"] = ca
    add_profile(binary, port, password, "billing", "Billing")
    grant(binary, "billing", "metadata")
    screen = pyte.Screen(80, 24)
    stream = pyte.Stream(screen)
    with pexpect.spawn(binary, ["billing"], encoding="utf-8", dimensions=(24, 80)) as tui, \
            snapshot_on_error(screen), \
            session(binary, password) as first, session(binary, password) as second:
        def read_screen():
            try:
                stream.feed(tui.read_nonblocking(65536, timeout=0.1))
            except pexpect.TIMEOUT:
                pass

        def wait(pattern):
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                read_screen()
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
            wait(r"#\d+ MCP · " + label)
            return code

        wait("Connections")
        tui.send("4\r\x1b[200~SELECT 'hidden-marker' FROM dbo.Invoices\x1b[201~\x01")
        agents()
        code = pair(first, "one")
        second("pair_tui", code=code, origin="two", error="pairing_failed")
        second_code = pair(second, "two")
        first("get_shared_context", error="not_shared")
        tui.send("s1")
        wait(r"SELECT \? FROM dbo.Invoices")
        first("get_shared_context", error="not_shared")
        tui.send("\x13")
        wait("Shared for 5 minutes")
        shared = first("get_shared_context")
        assert shared["text"] == "Selected SQL (masked)\nSELECT ? FROM dbo.Invoices"
        assert 0 < shared["expires_in_seconds"] <= 300
        second("get_shared_context", error="not_shared")
        tui.send("r")
        wait("Future reads revoked")
        first("get_shared_context", error="not_shared")
        first("query", profile="billing", sql="SELECT Id FROM dbo.Invoices", error="forbidden")
        original = "CREATE INDEX IX_Original ON dbo.Invoices(CustomerId)"
        proposal = dict(profile="billing", sql=original, explanation="Invoice lookup")
        assert first("propose_change", id="reject", **proposal)["status"] == "pending"
        second("proposal_status", id="reject", error="not_found")
        tui.send("3\r")
        wait("Invoice lookup")
        tui.send("x")
        wait("Rejected")
        assert first("proposal_status", id="reject")["status"] == "rejected"
        assert first("propose_change", id="reject", **proposal)["status"] == "rejected"
        verify(sqlcmd, 0)
        assert first("propose_change", id="edit", **proposal)["status"] == "pending"
        second("propose_change", id="edit", error="conflict", **proposal)
        tui.send("3\re")
        wait("Editing draft")
        tui.send("\x01\x1b[200~" + original.replace("IX_Original", "IX_Reviewed") + "\x1b[201~\x13")
        wait("revision 1")
        tui.send("\x1b[15~")
        wait("Confirm SQL · Agent proposal")
        wait("IX_Reviewed")
        # Revoking access while review is open must block even a human confirmation.
        subprocess.run([binary, "profile", "access", "billing", "off"],
                       check=True, capture_output=True, timeout=10)
        tui.send("y")
        wait("Profile or grant changed")
        assert first("proposal_status", id="edit")["status"] == "pending"
        verify(sqlcmd, 0)
        grant(binary, "billing", "metadata")
        agents()
        tui.send("3\r\x1b[15~")
        wait("Confirm SQL · Agent proposal")
        wait("IX_Reviewed")
        assert first("proposal_status", id="edit")["status"] == "pending"
        verify(sqlcmd, 0)
        tui.send("y")
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            # Drain the PTY as the new tab renders so SQL completion can't block on stdout.
            read_screen()
            status = first("proposal_status", id="edit")["status"]
            if status not in ("pending", "running"):
                break
        assert status == ("completed" if sqlcmd else "failed"), status
        # At 80 columns the endpoint can leave no room for the tab name in the header.
        tui.send("3")
        wait("● Agent result")
        assert first("propose_change", id="edit", **proposal)["status"] == status
        verify(sqlcmd, 1)
        audit = (Path(os.environ["RADVERK_CONFIG_DIR"]) / "agent-audit.jsonl").read_text()
        assert all(value not in audit for value in (
            password, code, second_code, "hidden-marker", "IX_Original", "IX_Reviewed", "Invoice lookup"))
        events = [json.loads(line) for line in audit.splitlines()]
        assert [(e["operation"], e["outcome"]) for e in events
                if e["operation"] in ("proposal_review", "proposal_run")] == [
            ("proposal_review", "rejected"), ("proposal_run", "approved"), ("proposal_run", status)]
        outcome = "reviewed index verified" if sqlcmd else "offline connection failure verified"
        print(f"PASS  Two MCP clients, 80x24 TUI, sharing, revocation, rejection and edited approval ({outcome})")


if __name__ == "__main__":
    if not sys.argv[4:]:
        sys.exit("Run through scripts/test-mssql.py --agent-tui with a disposable SQL Server.")
    with record_errors():
        exercise(*sys.argv[1:4], sys.argv[4:], sys.stdin.buffer.read().decode())
