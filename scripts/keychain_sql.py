"""Exercise a denied Keychain read without asking the user to lock a keychain."""
import os
import re
import secrets
import subprocess

from installed_sql import profile, script
from rex_terminal import F5, Terminal, rex_session


def check_keychain(path, ui, port, password, sqlcmd):
    owner = path / "cargo/bin/radverk"
    settings = path / "settings"
    config = settings / "config.toml"
    with profile(owner, settings, port, password):
        saved = config.read_bytes()
        profile_id = re.search(rb'(?m)^id = "([0-9a-f-]{36})"$', saved)
        if not profile_id:
            raise RuntimeError("Expected a fresh profile ID")
        account = f"v2|DEV|{profile_id[1].decode()}|127.0.0.1|{port}|radverk_probe"
        lookup = ["/usr/bin/security", "find-generic-password", "-s", "radverk.sql-login", "-a", account]
        subprocess.run(lookup, capture_output=True, timeout=10, check=True)
        command = [ui, "--ignored", "--exact", "tests::connections::keychain_denied", "--nocapture"]
        env = dict(os.environ, RADVERK_CONFIG_DIR=str(settings), RADVERK_TEST_PORT=port)
        probe = subprocess.run(command, env=env, capture_output=True, timeout=30)
        status = re.search(rb"Denied Keychain read: OSStatus -[0-9]+", probe.stderr)
        if probe.returncode or not status:
            raise RuntimeError(probe.stderr.decode(errors="replace").replace(password, "[redacted]"))
        print(status[0].decode(), flush=True)
        # Only the installed CLI has created and read this item. Pass the second
        # executable the profile directory and loopback port, never the password.
        label = "radverk-keychain-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", settings, "--shell=none", "--", "/usr/bin/env",
                         f"RADVERK_CONFIG_DIR={settings}", f"RADVERK_TEST_PORT={port}",
                         *command) as (block, child):
            t = Terminal(block, child)
            t.expect("Keychain access", "denied", absent=("dbo.",), timeout=20)
            if password in t.screen:
                raise RuntimeError("Keychain secret appeared in Objects")
            print("PASS  Keychain denied the test process, profile test and catalog read", flush=True)
            script(t, "UPDATE dbo.Probe SET value = 91 WHERE id = 1;")
            t.expect("Failed", "Keychain access denied", "No SQL sent.", absent=("Done",))
            if password in t.screen:
                raise RuntimeError("Keychain secret appeared in Messages")
            t.send(F5)
            t.expect("Session closed. Open a new tab.", absent=("Running",))
            t.send("q")
            t.expect("Discard unsaved SQL?")
            t.send("y")
            if child.wait(timeout=20):
                raise RuntimeError("Keychain denial fixture failed")

        subprocess.run(sqlcmd, input=b"IF NOT EXISTS (SELECT 1 FROM radverk_test.dbo.Probe "
                       b"WHERE id=1 AND value=0) THROW 50000, 'Unexpected write', 1;\nGO\n",
                       check=True, timeout=15)
        if config.read_bytes() != saved or any(password.encode() in f.read_bytes()
                                               for f in settings.rglob("*") if f.is_file()):
            raise RuntimeError("Profile changed or secret persisted after denial")
        print("PASS  Denied query left the test row and profile intact", flush=True)
        subprocess.run([owner, "profile", "test", "r05"], check=True, timeout=30,
                       env=dict(os.environ, RADVERK_CONFIG_DIR=str(settings)))
        print("PASS  Original executable could still read the item and connect", flush=True)
    if subprocess.run(lookup, capture_output=True, timeout=10).returncode != 44:
        raise RuntimeError("Expected errSecItemNotFound after profile removal")
    print("PASS  Test Keychain item removed", flush=True)
