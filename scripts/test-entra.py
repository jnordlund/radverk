"""Offline Entra profile smoke test. Never contacts Microsoft or a database."""
from pathlib import Path
import secrets
import sys
import tempfile

from rex_terminal import Terminal, rex_session

ROOT = Path(__file__).resolve().parents[1]
TENANT = "11111111-2222-4333-8444-555555555555"
CLIENT = "22222222-2222-4333-8444-555555555555"

# Execute the actual embedded MSAL adapter with a fake in-memory provider.
PYTHON = '''
import sys
import time
import types
from pathlib import Path

class Fake:
    def __init__(self, client, authority):
        assert client == sys.argv[2]
        assert authority == "https://login.microsoftonline.com/" + sys.argv[1]
    def initiate_device_flow(self, scopes):
        assert scopes == ["https://database.windows.net/.default"]
        return {"user_code": "DEMO1234"}
    def acquire_token_by_device_flow(self, flow):
        if not Path("finish").exists():
            time.sleep(60)
        return {"id_token_claims": {"preferred_username": "wrong@example.test", "tid": sys.argv[1]},
                "access_token": "private-fixture", "expires_in": 3600}

sys.modules["msal"] = types.SimpleNamespace(PublicClientApplication=Fake)
assert sys.argv[1:3] == ["-I", "-c"]
sys.argv = sys.argv[3:]
exec(sys.argv[0])
'''

AZ = '''
import json
import sys
assert sys.argv[1] == "account"
tenant = "11111111-2222-4333-8444-555555555555"
if sys.argv[2] == "show":
    print(json.dumps({"id": "33333333-2222-4333-8444-555555555555", "tenantId": tenant,
                      "user": {"name": "dev@example.test", "type": "user"}}))
else:
    assert sys.argv[2] == "get-access-token"
    print(json.dumps({"tenant": tenant, "accessToken": "private-fixture", "expires_on": 1}))
'''


def exercise(t, root):
    t.resize(80, 24)
    t.expect("SIMULATED")
    t.send("1p")
    t.expect("a Add")
    t.click("a Add")
    t.expect("New connection profile", "Authentication")
    t.send("lab")
    t.click("Authentication")
    t.expect("Entra MFA", "Tenant ID", absent=("Password",))
    for label, value in [("Server", "sample.database.windows.net"), ("Database", "Sample"),
                         ("Entra account", "dev@example.test"), ("Tenant ID", TENANT)]:
        t.click(label)
        t.paste(value)
        t.expect(value)
    for click in [True, False]:
        t.click("Ctrl+T Test")
        t.expect("devicelogin", "DEMO1234", "Esc Cancel")
        if click:
            t.click("Esc Cancel")
        else:
            t.send("\x1b")
        t.expect("sign-in cancelled", "Ctrl+T Test", absent=("DEMO1234",))
    (root / "finish").touch()
    t.send("\x14")
    t.expect("account or tenant differs", absent=("private-fixture", "DEMO1234"))
    t.send("\x13")
    t.expect("Save connection profile", "Entra MFA", TENANT, "y  Save")
    t.send("y")
    t.expect("Profile saved.", "lab")
    t.send("e")
    t.expect("Edit connection profile", "Authentication")
    t.click("Authentication")
    t.expect("Azure CLI", TENANT)
    t.send("\x14")
    t.expect("token expired", absent=("private-fixture",))
    t.send("\x13")
    t.expect("Save connection profile", "Azure CLI")
    t.click("y  Save")
    t.expect("Profile saved.", "Azure CLI")
    data = (root / "config.toml").read_text()
    assert "private-fixture" not in data and "DEMO1234" not in data and "azure-cli" in data
    t.send("\x1b")
    t.expect("SIMULATED")
    t.send("q")
    assert t.child.wait(timeout=10) == 0


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path:
        root = Path(path)
        for name, script in [("python3", PYTHON), ("az", AZ)]:
            file = root / name
            file.write_text("#!" + sys.executable + "\n" + script)
            file.chmod(0o700)
        with rex_session("radverk-entra-" + secrets.token_hex(5), "--cwd", path, "--shell=none",
                         "--", "/usr/bin/env", "PATH=" + path, "RADVERK_CONFIG_DIR=" + path,
                         "RADVERK_ENTRA_CLIENT_ID=" + CLIENT, str(binary)) as (block, child):
            exercise(Terminal(block, child), root)
    print("PASS  Device cancellation, account mismatch, Azure CLI expiry and profile editing")


if __name__ == "__main__":
    main()
