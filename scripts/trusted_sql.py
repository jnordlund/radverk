"""Check certificate trust with macOS Keychain or a process-local Linux test CA."""
from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import re
import signal
import ssl
import subprocess
import tempfile

from installed_sql import expect_value, installed_terminal, save_profile, script
from rex_terminal import HEADLESS

SECURITY = "/usr/bin/security"
HOST = "127.0.0.1"


@contextmanager
def trust_loopback(ca):
    # The issuer has already signed the two test leaves. Never import a key.
    if ca.with_suffix(".key").exists():
        raise RuntimeError("Remove the temporary CA key before granting trust")
    if HEADLESS:
        os.environ["SSL_CERT_FILE"] = str(ca)
        try:
            yield
        finally:
            del os.environ["SSL_CERT_FILE"]
        return
    keychain = Path.home() / "Library/Keychains/login.keychain-db"
    digest = hashlib.sha256(ssl.PEM_cert_to_DER_cert(ca.read_text())).hexdigest().upper()
    subject = subprocess.check_output(["openssl", "x509", "-in", ca, "-noout",
                                       "-subject", "-nameopt", "RFC2253"], text=True)
    match = re.fullmatch(r"subject=\s*CN=(Radverk test CA [a-f0-9]{24})", subject.strip())
    if not match:
        raise RuntimeError("Expected a fresh Radverk test issuer")
    name = match[1]

    def present():
        result = subprocess.run([SECURITY, "find-certificate", "-c", name, "-Z", keychain],
                                capture_output=True, timeout=10)
        if result.returncode == 44:  # errSecItemNotFound
            return False
        result.check_returncode()
        if digest.encode() not in result.stdout.upper():
            raise RuntimeError("Unexpected test certificate fingerprint")
        return True

    if present():
        raise RuntimeError("Test issuer already exists")
    print(f"Temporary issuer: {name} (SHA-256 {digest})", flush=True)
    print("macOS may request approval to add and then remove SSL trust for 127.0.0.1", flush=True)
    # Turn normal process termination into stack unwinding for cleanup.
    def terminate(*_):
        raise SystemExit("Interrupted TLS verification")

    old_term = signal.signal(signal.SIGTERM, terminate)
    added = False
    try:
        subprocess.run([SECURITY, "add-trusted-cert", "-r", "trustRoot", "-p", "ssl",
                        "-s", HOST, "-k", keychain, ca], check=True)
        added = True
        if not present():
            raise RuntimeError("Test issuer missing from login keychain")
        yield
    finally:
        # macOS can insert the certificate before the user grants trust.
        try:
            if added or present():
                removed = subprocess.run([SECURITY, "remove-trusted-cert", ca])
                if added:
                    removed.check_returncode()
            if present():
                subprocess.run([SECURITY, "delete-certificate", "-Z", digest, keychain], check=True)
            if present():
                raise RuntimeError("Test certificate was not removed")
        except BaseException:
            # Keep only the public certificate for a retry if authorization was denied.
            with tempfile.NamedTemporaryFile(prefix="radverk-cleanup-", suffix=".pem", delete=False) as recovery:
                recovery.write(ca.read_bytes())
            print(f"Check user trust for {recovery.name} and certificate SHA-256 {digest}", flush=True)
            raise
        finally:
            signal.signal(signal.SIGTERM, old_term)
        print("Removed temporary issuer from login keychain", flush=True)


@contextmanager
def test_profile(binary, settings, port, password):
    settings.mkdir()
    env = dict(os.environ, RADVERK_CONFIG_DIR=str(settings))

    def check(success):
        result = subprocess.run([binary, "profile", "test", "r05"],
                                env=dict(os.environ, RADVERK_CONFIG_DIR=str(settings)),
                                capture_output=True, timeout=30)
        if success:
            if result.returncode or not re.search(rb"Connected .*radverk_test .* [1-9]\d* visible objects", result.stdout):
                raise RuntimeError("Expected login and a non-empty catalog")
        elif result.returncode <= 0 or b"Connection failed" not in result.stderr:
            raise RuntimeError("Expected Radverk to reject the server certificate")

    try:
        save_profile(binary, env, port, password, "add")
        yield check
        # Positive control for the same credentials, port and database after removing trust.
        save_profile(binary, env, port, password, "edit", "--trust-server-certificate")
        check(True)
    finally:
        if (settings / "config.toml").exists():
            subprocess.run([binary, "profile", "remove", "r05"], env=env, check=True, timeout=30)


def verify_names(path):
    def verify(directory, host):
        return subprocess.run([SECURITY, "verify-cert", "-L", "-p", "ssl", "-v", "-n", host,
                               "-c", path / directory / "server.pem"], capture_output=True, timeout=10)

    verify("server", HOST).check_returncode()
    wrong = verify("mismatch", HOST)
    if wrong.returncode <= 0 or b"SSLHostname" not in wrong.stdout + wrong.stderr:
        raise RuntimeError("Expected a hostname mismatch for the second server")
    if verify("server", "radverk.test").returncode == 0:
        raise RuntimeError("Test root unexpectedly trusted outside loopback")


def check_trusted(path, ca, port, wrong_port, password):
    binary = path / "cargo/bin/radverk"
    with test_profile(binary, path / "matching", port, password) as matching, \
            test_profile(binary, path / "wrong", wrong_port, password) as wrong:
        matching(False)
        wrong(False)
        print("PASS  Both servers rejected before granting trust", flush=True)
        with trust_loopback(ca):
            if not HEADLESS:
                verify_names(path)
            matching(True)
            wrong(False)
            print("PASS  Installed CLI read the catalog only for the matching certificate", flush=True)
            with installed_terminal(binary, path / "matching") as t:
                t.expect("DEV / radverk_test", "dbo.", "LIVE SQL", timeout=30)
                script(t, "SELECT COUNT(*) AS CheckedRows FROM dbo.Probe;")
                t.expect("Done", "CheckedRows", "1 row", timeout=30)
                expect_value(t, 1)
            with installed_terminal(binary, path / "wrong") as t:
                t.expect("Connection failed", "TLS", absent=("dbo.",), timeout=30)
                script(t, "SELECT COUNT(*) AS CheckedRows FROM dbo.Probe;")
                t.expect("Cannot connect", absent=("Done", "1 row"), timeout=30)
            print("PASS  Rex verified both metadata and SQL sessions with matching and wrong names", flush=True)
        matching(False)
        print("PASS  Installed CLI rejected the matching certificate after removing trust", flush=True)
    print("PASS  Both logins and catalogs confirmed with the explicit local exception", flush=True)
