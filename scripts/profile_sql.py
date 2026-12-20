"""Exercise profile management with isolated settings and temporary Keychain entries."""
import os
import re
import secrets
import subprocess

from installed_sql import profile
from rex_terminal import Terminal, rex_session


def check_profiles(path, binary, port, password):
    settings = path / "profiles"
    config = settings / "config.toml"
    env = dict(os.environ, RADVERK_CONFIG_DIR=str(settings))

    def cli(*args):
        return subprocess.check_output([binary, "profile", *args], env=env, timeout=30)

    def ui(t):
        t.resize(80, 24)
        t.expect("Open a saved profile", "r05", "radverk_test")
        t.click("Enter Open")
        t.expect("LIVE SQL", "DEV / radverk_test", "dbo.", timeout=30)
        t.send("1p")
        t.expect("Connection profiles", "r05", "t Test", "NOT verified")
        t.click("t Test")
        t.expect("Connected. Login and database verified.", timeout=30)
        initial_id = re.search(rb'(?m)^id = "(.*?)"', config.read_bytes())[1]
        t.click("e Edit")
        t.expect("Edit connection profile", "Blank keeps password")
        t.click("F3 Databases")
        t.expect("Choose database", "radverk_test", "radverk_alt", absent=("radverk_hidden",))
        t.click("Esc Back")
        t.expect("Edit connection profile", "Group")
        t.click("Group")
        t.paste("Synthetic")
        t.send("\x14")  # Ctrl+T, test the draft with the original credential.
        t.expect("Connected. Login and database verified.", timeout=30)
        t.click("Ctrl+S Review")
        t.expect("Save connection profile", "Keep the current password", "Synthetic", "y  Save")
        t.click("y  Save")
        t.expect("Profile saved.", "Synthetic")
        if initial_id not in config.read_bytes() or b"Synthetic" not in cli("list"):
            raise RuntimeError("Metadata update changed profile identity or lost its group")
        cli("test", "r05")
        print("PASS  Saved profile and draft test, group edit, CLI and Keychain reuse", flush=True)

        t.send("\x1b")
        t.expect("▾ Synthetic", absent=("Connection profiles",))
        t.send("\x1b[Dg")
        t.expect("Edit connection group", "Editing   Synthetic")
        t.send("\x15Team/Orders\t45ACBD\x13")
        t.expect("Save connection group", "Team/Orders", "y  Save")
        cli("color", "r05", "C984AA")
        t.send("y")
        t.expect("Profiles changed elsewhere")
        if b"Synthetic" not in cli("list"):
            raise RuntimeError("Applied a stale group edit")
        t.send("\x1b")
        t.expect("▾ Synthetic", absent=("Edit connection group",))
        t.send("g")
        t.expect("Edit connection group", "Editing   Synthetic")
        t.send("\x15Team/Orders\t45ACBD\x13")
        t.expect("Save connection group", "Team/Orders", "y  Save")
        t.send("y")
        t.expect("Group saved.", "▾ Team", "▾ Orders", "DEV / radverk_test")
        if initial_id not in config.read_bytes() or b"Team/Orders" not in cli("list"):
            raise RuntimeError("Group edit changed profile identity or lost its path")
        cli("test", "r05")
        t.send("p")
        t.expect("Connection profiles", "Team/Orders")
        print("PASS  Concurrent group edit rejected, nested rename and Keychain reuse", flush=True)

        # This placeholder is never used to log in. The actual SQL password
        # stays in the setup pty and Keychain, never in Rex commands.
        marker = "mask-" + secrets.token_hex(8)
        t.send("i")
        t.expect("Import ADO.NET connection")
        t.send("temp710")
        t.click("ADO.NET string")
        t.paste("Server=example.invalid;Database=Sample;User ID=fixture;Password=" + marker)
        t.expect("••••••••", absent=(marker, "example.invalid"))
        t.click("Ctrl+S Parse")
        t.expect("New connection profile", "example.invalid", "••••••••", absent=(marker,))
        t.send("\x13")
        t.expect("Save connection profile", "y  Save", absent=(marker,))
        t.send("y")
        t.expect("Profile saved.", "temp710", absent=(marker,))
        data = config.read_bytes()
        if password.encode() in data or marker.encode() in data:
            raise RuntimeError("Secret persisted in profile settings")
        profile_id = next(i for i in re.findall(rb'(?m)^id = "(.*?)"', data) if i != initial_id)
        account = f"v2|DEV|{profile_id.decode()}|example.invalid|1433|fixture"
        lookup = ["/usr/bin/security", "find-generic-password", "-s", "radverk.sql-login", "-a", account]
        subprocess.run(lookup, capture_output=True, check=True, timeout=10)

        t.send("e")
        t.expect("Edit connection profile", "Password")
        t.click("Password")
        t.paste(marker + "-replacement")
        t.expect("••••••••", absent=(marker,))
        t.send("\x13")
        t.expect("y  Save", "Replace the password", absent=(marker,))
        t.send("y")
        t.expect("Profile saved.", "temp710")
        data = config.read_bytes()
        if profile_id in data or marker.encode() in data or password.encode() in data:
            raise RuntimeError("Profile replacement retained its old ID or exposed a secret")
        if subprocess.run(lookup, capture_output=True, timeout=10).returncode != 44:
            raise RuntimeError("Previous Keychain item remains")
        new_id = next(i for i in re.findall(rb'(?m)^id = "(.*?)"', data) if i != initial_id)
        lookup[-1] = f"v2|DEV|{new_id.decode()}|example.invalid|1433|fixture"
        subprocess.run(lookup, capture_output=True, check=True, timeout=10)
        print("PASS  Password replacement rotated identity and removed old credential", flush=True)

        t.send("e")
        t.expect("Edit connection profile")
        cli("color", "temp710", "204060")
        t.send("\x13")
        t.expect("y  Save")
        t.send("y")
        t.expect("Profile not saved", "Profiles changed elsewhere", absent=("Enter Retry",))
        t.click("Esc Back")
        t.expect("Edit connection profile")
        if b"#204060" not in cli("list"):
            raise RuntimeError("Overwrote a concurrent profile change")
        t.send("\x1b")
        t.expect("Connection profiles")
        t.send("\x1b")
        t.expect("DEV / radverk_test", absent=("Connection profiles",))
        t.send("1p")
        t.expect("Connection profiles", "temp710", "Del Remove")
        t.click("Del Remove")
        t.expect("Remove connection profile", "temp710", "y  Remove")
        t.send("\r")
        t.expect("Connection profiles", "temp710", absent=("y  Remove",))
        t.send("\x1b[3~")
        t.expect("y  Remove", "temp710")
        t.click("y  Remove")
        t.expect("Profile removed.", "1 / 1", absent=("temp710",))
        if b"temp710" in cli("list") or subprocess.run(lookup, capture_output=True, timeout=10).returncode != 44:
            raise RuntimeError("Temporary profile or Keychain entry remains")
        t.send("\x1b")
        t.expect("DEV / radverk_test", absent=("Connection profiles",))
        t.send("q")
        print("PASS  Masked import, concurrent edit rejected, removal cancelled and confirmed", flush=True)

    with profile(binary, settings, port, password):
        try:
            label = "radverk-profiles-" + secrets.token_hex(4)
            with rex_session(label, "--cwd", settings, "--shell=none",
                             "--env", f"RADVERK_CONFIG_DIR={settings}", "--", binary) as (block, child):
                t = Terminal(block, child)
                ui(t)
                if child.wait(timeout=10):
                    raise RuntimeError("Profile fixture did not exit cleanly")
        finally:
            if config.exists() and b"temp710" in config.read_bytes():
                cli("remove", "temp710")
    print("PASS  Profile fixture exited and temporary credentials removed", flush=True)
