"""Offline Entra smoke test. The loopback HTTPS proxy never forwards a request."""
from base64 import urlsafe_b64encode
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
import json
from pathlib import Path
import secrets
import ssl
import subprocess
import sys
import tempfile
from threading import Thread
import time
from urllib.parse import parse_qs

from rex_terminal import Terminal, rex_session

ROOT = Path(__file__).resolve().parents[1]
TENANT = "11111111-2222-4333-8444-555555555555"
CLIENT = "22222222-2222-4333-8444-555555555555"
PRIVATE = ("private-fixture", "private-device", "private-diagnostic", "eyJ")
AZ = '''
import json
import os
import sys
assert sys.argv[1] == "account"
tenant = "11111111-2222-4333-8444-555555555555"
if sys.argv[2] == "show":
    print(json.dumps({"environmentName": os.environ["TEST_CLOUD"],
                      "id": "33333333-2222-4333-8444-555555555555", "tenantId": tenant,
                      "user": {"name": "dev@example.test", "type": "user"}}))
else:
    assert sys.argv[2:5] == ["get-access-token", "--resource", os.environ["TEST_RESOURCE"]]
    print(json.dumps({"tenant": tenant, "accessToken": "private-fixture", "expires_on": 1}))
'''


def b64(data):
    return urlsafe_b64encode(data).rstrip(b"=").decode()


def identity(server):
    claims = {"tid": TENANT, "iss": server.issuer.replace("{tenantid}", TENANT),
              "aud": CLIENT, "exp": int(time.time()) + 600, "upn": "dev@example.test"}
    if server.case == "account":
        claims["preferred_username"] = "wrong@example.test"
    elif server.case == "tenant":
        claims["tid"] = CLIENT
    elif server.case == "audience":
        claims["aud"] = TENANT
    elif server.case == "expired_id":
        claims["exp"] = 1
    elif server.case == "success":
        claims["nbf"] = int(time.time()) + 30
    data = b64(b'{"alg":"RS256","kid":"fixture"}') + "." + b64(json.dumps(claims).encode())
    signature = subprocess.check_output(["openssl", "dgst", "-sha256", "-sign", server.key],
                                        input=data.encode())
    if server.case == "signature":
        signature = bytes([signature[0] ^ 1]) + signature[1:]
    return data + "." + b64(signature)


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_CONNECT(self):
        assert self.path == self.server.host + ":443"
        self.send_response(200)
        self.end_headers()
        with self.server.tls.wrap_socket(self.connection, server_side=True) as conn:
            Provider(conn, self.client_address, self.server)

    def reply(self, body, status=200):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        s = self.server
        form = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
        assert form.pop("client_id") == [CLIENT]
        base = f"/{TENANT}/oauth2/v2.0/"
        if self.path == base + "devicecode":
            assert form == {"scope": [s.resource + ".default openid profile"]}
            s.last = time.monotonic()
            if s.case == "renewal":
                s.issued += 1
                first = s.issued == 1
                self.reply({"device_code": f"private-device-{s.issued}",
                            "user_code": "FIRST123" if first else "NEXT4567",
                            "expires_in": 3 if first else 60, "interval": 6 if first else 1})
                return
            self.reply({"device_code": "private-device+/=", "user_code": "DEMO1234",
                        "expires_in": 60, "interval": 30 if s.case == "cancel" else 1})
            return
        assert self.path == base + "token"
        if s.case == "renewal":
            s.polls.append(form["device_code"][0])
        assert form == {"grant_type": ["urn:ietf:params:oauth:grant-type:device_code"],
                        "device_code": ["private-device-2" if s.case == "renewal" else "private-device+/="]}
        if s.errors:
            error = s.errors.pop(0)
            s.last = time.monotonic()
            self.reply({"error": error, "error_description": "private-diagnostic",
                        "error_codes": [53003]}, 400)
            return
        if s.case == "success":
            assert time.monotonic() - s.last >= 6
        self.reply({"token_type": "Bearer", "id_token": identity(s),
                    "access_token": "private-fixture", "expires_in": 3600})

    def do_GET(self):
        s = self.server
        assert self.path == f"/{TENANT}/discovery/v2.0/keys"
        if s.case == "success":
            # Make SQL setup stop at the pin check after a successful sign-in, before DNS.
            s.pin.unlink()
        self.reply({"keys": [{"kid": "fixture", "use": "sig", "kty": "RSA",
                              "issuer": s.issuer.replace("{tenantid}", TENANT),
                              "n": s.modulus, "e": "AQAB"}]})


def configure(server, root, authority, resource):
    server.host = authority.removeprefix("https://")
    server.resource = resource
    server.issuer = authority.replace("login.chinacloudapi.cn", "login.partner.microsoftonline.cn") + "/{tenantid}/v2.0"
    server.case, server.errors = "account", []
    server.key, server.pin = root / "key.pem", root / "pin.pem"
    cert = root / "cert.pem"
    subprocess.run(["openssl", "req", "-newkey", "rsa:2048", "-nodes", "-x509", "-days", "1",
                    "-subj", "/CN=fixture", "-addext", "subjectAltName=DNS:" + server.host,
                    "-addext", "basicConstraints=CA:FALSE", "-keyout", server.key, "-out", cert],
                   stderr=subprocess.DEVNULL, check=True)
    modulus = subprocess.check_output(["openssl", "x509", "-in", cert, "-modulus", "-noout"])
    server.modulus = b64(bytes.fromhex(modulus.decode().split("=")[1]))
    server.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    server.tls.load_cert_chain(cert, server.key)
    server.pin.write_bytes(cert.read_bytes())
    Thread(target=server.serve_forever, daemon=True).start()


def session(args, *command):
    return rex_session("radverk-entra-" + secrets.token_hex(5), *args, *command)


def exercise(t, root, host, verification, server, full, args):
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
    t.expect("Entra MFA", "Tenant ID", "Client ID", absent=("Password",))
    fields = [("Server", host), ("Database ", "Sample"),
              ("Entra account", "dev@example.test"), ("Tenant ID", TENANT)]
    if full:
        fields.append(("Client ID", CLIENT))
    for label, value in fields:
        t.click(label)
        t.paste(value)
        t.expect(value)
    for click in [True, False]:
        t.click("Ctrl+T Test")
        t.expect(verification, "DEMO1234", "Esc Cancel", absent=PRIVATE)
        if click:
            t.click("Esc Cancel")
        else:
            t.send("\x1b")
        t.expect("Connection test cancelled.", "Ctrl+T Test", absent=PRIVATE + ("DEMO1234",), timeout=2)

    def test(case, message, errors=()):
        server.case, server.errors = case, list(errors)
        t.send("\x14")
        t.expect("DEMO1234", absent=PRIVATE)
        t.expect(message, absent=PRIVATE + ("DEMO1234",), timeout=12)
        assert not server.errors

    test("account", "account or tenant differs")
    if full:
        test("tenant", "account or tenant differs")
        for case in ["signature", "expired_id", "audience"]:
            test(case, "Device sign-in failed")
        for denial in ["authorization_declined", "access_denied"]:
            test(denial, "sign-in denied", [denial])
        test("expiry", "device code expired", ["expired_token"])
        t.click("F4 Advanced")
        t.expect("Pin certificate")
        t.click("Pin certificate")
        t.paste(str(server.pin))
        t.expect("pin.pem")
        # Compare with the provider fixture's original certificate, not the UI.
        expected = hashlib.sha256(ssl.PEM_cert_to_DER_cert((root / "cert.pem").read_text())).hexdigest()
        t.send("\x0b")
        t.expect("TLS · Inspect", "Issuer", "Enter Use verified pin")
        t.paste(expected)
        t.send("\r")
        t.expect("Pin verified · Ctrl+T Test this draft", "Profile not saved")
        test("success", "File or directory not found.", ["authorization_pending", "slow_down"])
        t.send("\x15")
        t.expect("Ctrl+T Test", absent=("pin.pem",))
    t.send("\x13")
    t.expect("Save connection profile", "Entra MFA", TENANT, "y  Save")
    t.send("y")
    t.expect("Profile saved.", "lab", "d Test with diagnostics")
    if full:
        server.case, server.errors = "denied", ["access_denied"]
        t.click("d Test with diagnostics")
        t.expect("Diagnostics · Microsoft Entra ID", "Token request", "AADSTS53003",
                 absent=PRIVATE + ("DEMO1234",))
        server.errors = ["access_denied"]
        t.send("t")
        t.expect("DEMO1234", absent=PRIVATE + ("AADSTS53003",))
        t.expect("sign-in denied", absent=PRIVATE + ("DEMO1234", "AADSTS53003", "Diagnostics ·"))
    data = (root / "config.toml").read_text()
    assert (CLIENT in data) == full
    assert all(s not in data for s in PRIVATE + ("DEMO1234",))
    if full:
        server.case = "cancel"
        for command in [("profile", "test", "lab"), ()]:
            with session(args, *command) as (block, child):
                cli = Terminal(block, child)
                if not command:
                    cli.expect("Open a saved profile", "lab", absent=PRIVATE + ("DEMO1234",))
                    cli.send("\r")
                cli.expect("DEMO1234", "Ctrl+C cancels", absent=PRIVATE)
                cli.send("\x03")
                child.wait(timeout=2)
    t.send("e")
    t.expect("Edit connection profile", "Authentication", CLIENT if full else "Client ID")
    t.click("Authentication")
    t.expect("Azure CLI", TENANT, absent=("Client ID",))
    t.send("\x14")
    t.expect("token expired", absent=PRIVATE)
    t.send("\x13")
    t.expect("Save connection profile", "Azure CLI")
    t.click("y  Save")
    t.expect("Profile saved.", "Azure CLI")
    data = (root / "config.toml").read_text()
    assert "azure-cli" in data and CLIENT not in data
    t.send("\x1b")
    t.expect("SIMULATED")
    t.send("q")
    assert t.child.wait(timeout=10) == 0
    for path in root.rglob("*"):
        if path.is_file() and path.name not in ("az", "cert.pem", "key.pem", "pin.pem"):
            assert all(s.encode() not in path.read_bytes() for s in PRIVATE + ("DEMO1234",))


def check_cloud(binary, host, cloud, authority, resource, verification):
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path, \
            ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(path)
        configure(server, root, authority, resource)
        proxy = "http://127.0.0.1:" + str(server.server_port)
        az = root / "az"
        az.write_text("#!" + sys.executable + "\n" + AZ)
        az.chmod(0o700)
        full = cloud == "AzureCloud"
        args = ["--cwd", path, "--shell=none", "--", "/usr/bin/env", "-i",
                "PATH=" + path, "TERM=xterm-256color", "RADVERK_CONFIG_DIR=" + path,
                "HTTPS_PROXY=" + proxy, "SSL_CERT_FILE=" + str(root / "cert.pem"),
                "TEST_CLOUD=" + cloud, "RADVERK_ENTRA_CLIENT_ID=" + (TENANT if full else CLIENT),
                "TEST_RESOURCE=" + resource, "RADVERK_ENTRA_HOSTS=sql.corp.test=AzureUSGovernment",
                str(binary)]
        try:
            with session(args) as (block, child):
                exercise(Terminal(block, child), root, host, verification, server, full, args)
        finally:
            server.shutdown()
    print("PASS", host, "native device sign-in, cancellation, mismatch and Azure CLI")


def check_renewal():
    from cargo_build import test_binary
    binary = test_binary("bin", "radverk")
    test = "tests::connections::isolated_device_code_renewal"
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as path, \
            ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(path)
        configure(server, root, "https://login.microsoftonline.com", "https://database.windows.net/")
        server.case, server.issued, server.polls = "renewal", 0, []
        try:
            env = dict(HOME=path, RADVERK_CONFIG_DIR=path, PATH=path,
                       HTTPS_PROXY=f"http://127.0.0.1:{server.server_port}",
                       SSL_CERT_FILE=str(root / "cert.pem"))
            result = subprocess.run([binary, "--ignored", "--exact", test], env=env,
                                    capture_output=True, timeout=30)
            markers = PRIVATE + ("FIRST123", "NEXT4567")
            for data in [result.stdout, result.stderr, *(p.read_bytes() for p in root.rglob("*")
                         if p.is_file() and p.name not in ("key.pem", "cert.pem", "pin.pem"))]:
                assert all(s.encode() not in data for s in markers)
            if result.returncode or b"1 passed" not in result.stdout:
                raise RuntimeError(result.stdout.decode() + result.stderr.decode())
            assert server.issued == 2 and server.polls == ["private-device-2"]
        finally:
            server.shutdown()
    print("PASS  Device deadline, second code, sign-out, unchanged reports, results and SQL")


def main():
    if sys.argv[1:] == ["--renewal"]:
        return check_renewal()
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/debug/radverk").resolve(strict=True)
    check_cloud(binary, "mi.zone.database.windows.net", "AzureCloud",
                "https://login.microsoftonline.com", "https://database.windows.net/", "devicelogin")
    for host in ["sql.database.usgovcloudapi.net", "sql.corp.test"]:
        check_cloud(binary, host, "AzureUSGovernment", "https://login.microsoftonline.us",
                    "https://database.usgovcloudapi.net/", "login.microsoftonline.us/common/oauth2/deviceauth")
    check_cloud(binary, "sql.database.chinacloudapi.cn", "AzureChinaCloud",
                "https://login.chinacloudapi.cn", "https://database.chinacloudapi.cn/",
                "login.chinacloudapi.cn/common/oauth2/deviceauth")


if __name__ == "__main__":
    main()
