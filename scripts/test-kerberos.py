"""Offline Kerberos profile, object browser and query checks with an empty ticket cache."""
from pathlib import Path
import secrets
import sys
import tempfile

from rex_terminal import F5, Terminal, rex_session

ROOT = Path(__file__).resolve().parents[1]


def exercise(t, root):
    t.resize(80, 24)
    t.expect("Try the demo")
    t.send("d")
    t.expect("SIMULATED")
    t.send("1p")
    t.expect("a Add")
    t.click("a Add")
    t.expect("New connection profile", "Authentication")
    t.send("lab")
    t.click("Authentication")
    t.expect("Entra MFA")
    t.send("  ")
    t.expect("Kerberos", "Current ticket", absent=("Password", "SQL user", "Tenant ID"))
    for label, value in [("Server", "sql.example.test"), ("Database ", "Sample")]:
        t.click(label)
        t.paste(value)
        t.expect(value)
    t.click("Ctrl+T Test")
    t.expect("Kerberos ticket missing or expired", "kinit", absent=("Password",))
    t.send("\x13")
    t.expect("Save connection profile", "current ticket", "Verify server certificate", "y  Save")
    t.click("y  Save")
    t.expect("Profile saved.", "lab", "Kerberos")
    t.send("e")
    t.expect("Edit connection profile", "Current ticket", absent=("Password", "SQL user"))
    t.click("Server")
    t.send("\x15")
    t.paste(r"db.example.test\REPORTS")
    t.click("Port")
    t.send("\x15")
    t.send("\x13")
    t.expect("Save connection profile", r"db.example.test\REPORTS")
    t.send("y")
    t.expect("Profile saved.", "Kerberos", r"db.example.test\REPORTS")
    t.send("t")
    t.expect("ticket missing", "kinit", "d Test with diagnostics",
             absent=("SQL password", "Diagnostics ·", "Exit status"))
    t.click("d Test with diagnostics")
    t.expect("Diagnostics · Kerberos", "Ticket cache check", "klist · Exit status", "Next")
    t.send("t")
    t.expect("ticket missing", absent=("Diagnostics ·", "Exit status"))
    t.send("d")
    t.expect("Diagnostics · Kerberos", "Exit status")
    data = (root / "config.toml").read_text()
    assert "diagnostics" not in data.lower()
    assert "kerberos = true" in data and "user =" not in data and "password" not in data
    t.send("\x1b")
    t.expect("SIMULATED")
    t.send("q")
    assert t.child.wait(timeout=10) == 0


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path:
        root = Path(path)
        sql = root / "probe.sql"
        sql.write_text("SELECT ORIGINAL_LOGIN();")
        for args in [[], ["lab", "--file", str(sql)]]:
            with rex_session("radverk-kerberos-" + secrets.token_hex(5), "--cwd", path,
                             "--shell=none", "--", "/usr/bin/env", "RADVERK_CONFIG_DIR=" + path,
                             "KRB5CCNAME=FILE:" + str(root / "missing"), str(binary), *args) as (block, child):
                t = Terminal(block, child)
                if not args:
                    exercise(t, root)
                    continue
                t.resize(140, 38)
                # The compact status bar clips the end of the ticket message at 80 columns.
                t.expect("ORIGINAL_LOGIN", "Kerberos ticket missing", absent=("SQL password",))
                t.send(F5)
                t.expect("No SQL sent", "kinit", absent=("SQL password",))
                t.send("q")
                assert child.wait(timeout=10) == 0
    print("PASS  Kerberos add, edit, test, browse and query with missing ticket")


if __name__ == "__main__":
    main()
