"""Kerberos checks with an empty cache or two isolated, short-lived test tickets."""
import os
import runpy
import subprocess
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


# This script runs only in the second, network-isolated container. Only the
# short-lived caches leave the container. Realm keys and keytabs never do.
ISSUE = r"""
set -eu
umask 077
export DEBIAN_FRONTEND=noninteractive
dpkg -i /packages/*.deb >/dev/null
cd /tmp
cat >krb5.conf <<'EOF'
[libdefaults]
 default_realm = RADVERK.TEST
 dns_lookup_realm = false
 dns_lookup_kdc = false
[realms]
 RADVERK.TEST = {
  kdc = 127.0.0.1:61088
 }
EOF
cat >kdc.conf <<'EOF'
[kdcdefaults]
 kdc_ports = 61088
 kdc_tcp_ports = 61088
[realms]
 RADVERK.TEST = {
  database_name = /tmp/db
  key_stash_file = /tmp/stash
 }
EOF
export KRB5_CONFIG=/tmp/krb5.conf KRB5_KDC_PROFILE=/tmp/kdc.conf
kdb5_util create -s -P "$(openssl rand -hex 24)" >/dev/null
krb5kdc
for name in first second; do
 kadmin.local -q "addprinc -randkey $name" >/dev/null
 kadmin.local -q "ktadd -k /tmp/$name.keytab $name" >/dev/null
 KRB5CCNAME=FILE:/tmp/$name kinit -l 14m -k -t /tmp/$name.keytab "$name"
 KRB5CCNAME=FILE:/tmp/$name klist -s
 cat "/tmp/$name" > "/out/$name"
 echo "PASS ticket $name"
done
"""


def check_sessions():
    # Keep the optional ticket fixture out of the ordinary empty-cache suite.
    if os.environ.get("ACCEPT_EULA") != "Y":
        sys.exit("Set ACCEPT_EULA=Y only if you accept the SQL Server Developer license.")
    sql = runpy.run_path(str(ROOT / "scripts/test-mssql.py"))
    test = "tests::connections::isolated_ticket_change_with_open_session"
    binary = sql["checked_binary"]("bin", "radverk", test)
    docker = [*sql["local_docker"](), "run", "--pull=never", "--rm"]
    image = "rust:1-bookworm"
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path:
        root = Path(path)
        packages, config = root / "packages", root / "config"
        packages.mkdir()
        config.mkdir(mode=0o700)
        # Keep the host test user as the owner even with a rootful Linux daemon.
        for name in ("first", "second"):
            (config / name).touch(mode=0o600)
        # Download signed Debian dependencies before generating any credentials.
        subprocess.run([*docker, "-v", f"{packages}:/out", image, "sh", "-ec",
                        "apt-get update -qq; apt-get -y --no-install-recommends --download-only "
                        "install krb5-kdc krb5-user krb5-admin-server; "
                        "cp /var/cache/apt/archives/*.deb /out/"], check=True, timeout=180)
        subprocess.run([*docker, "--network", "none", "-v", f"{packages}:/packages:ro",
                        "-v", f"{config}:/out", image, "sh", "-ec", ISSUE], check=True, timeout=60)
        sql["certificates"](root)
        password = "Aa7!" + secrets.token_hex(18)
        with sql["server"](root / "server", password) as (port, _):
            env = dict(PATH=os.environ["PATH"], HOME=path, RADVERK_CONFIG_DIR=str(config),
                       KRB5CCNAME=f"FILE:{config}/active", RADVERK_TEST_PORT=port,
                       RADVERK_TEST_CERT=str(root / "server/server.pem"), RADVERK_TEST_PASSWORD=password)
            sql["run"](binary, "--ignored", "--exact", test, env=env, timeout=100)
    print("PASS  MIT cache change, existing and new SQL sessions using a SQL test login")


def main():
    if sys.argv[1:] == ["--sessions"]:
        return check_sessions()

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
