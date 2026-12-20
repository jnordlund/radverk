"""Linux login and package checks against the disposable SQL Server."""
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check_profiles(path, binary, port, password, ca, *, script=__file__, args=(), timeout=120):
    # Keep the host's session bus, config and keyring out of this test.
    with tempfile.TemporaryDirectory() as runtime:
        env = dict(PATH=os.environ["PATH"], LD_LIBRARY_PATH=os.getenv("LD_LIBRARY_PATH", ""),
                   HOME=str(path), XDG_RUNTIME_DIR=runtime, GNOME_KEYRING_CONTROL=runtime + "/keyring",
                   RADVERK_CONFIG_DIR=str(path / "profiles"), LANG="C.UTF-8")
        # The framework-dependent DacFx helper may use a non-system SDK in CI.
        for key in ("DOTNET_ROOT", "DOTNET_ROOT_X64", "DOTNET_ROOT_ARM64", "RADVERK_E2E_REPORT"):
            if key in os.environ:
                env[key] = os.environ[key]
        subprocess.run(["dbus-run-session", "--", "sh", "-ec", """
            printf temporary | gnome-keyring-daemon --unlock --components=secrets \\
                --control-directory="$GNOME_KEYRING_CONTROL" >/dev/null
            exec "$@"
        """, "radverk-keyring", sys.executable, script, binary, port, ca, *args],
            env=env, input=password.encode(), check=True, timeout=timeout)


def exercise(binary, port, ca, password):
    import pexpect

    env = os.environ.copy()
    settings = Path(env["RADVERK_CONFIG_DIR"]) / "config.toml"

    def profile(*args, prompt=None, secret=None, failure=False):
        output = io.StringIO()
        with pexpect.spawn(binary, ["profile", *args], env=env, encoding="utf-8", timeout=20) as child:
            child.logfile_read = output
            if prompt:
                child.expect_exact(prompt)
                if not child.waitnoecho(timeout=2):
                    raise RuntimeError("Password prompt still echoes input")
                child.sendline(secret)
            # A pexpect timeout exception includes terminal output. Keep it private.
            if child.expect([pexpect.EOF, pexpect.TIMEOUT]) != 0:
                raise TimeoutError(f"Timed out running profile {args[0]}")
        text = output.getvalue()
        if password in text or (settings.exists() and password in settings.read_text()):
            raise RuntimeError("SQL password exposed by the profile CLI")
        if failure:
            if child.exitstatus != 1 or "Connection failed" not in text:
                raise RuntimeError("Expected login failure")
        elif child.exitstatus != 0 or (args[0] == "test" and "Connected · DEV / radverk_test" not in text):
            raise RuntimeError(f"Unexpected result from profile {args[0]}")

    prompt = "SQL password (this session only): "
    profile("add", "lab", "DEV", f"127.0.0.1,{port}", "radverk_test", "radverk_probe")
    profile("test", "lab", prompt=prompt, secret=password, failure=True)
    env["SSL_CERT_FILE"] = ca
    profile("test", "lab", prompt=prompt, secret=password)
    profile("test", "lab", prompt=prompt, secret=password + "-wrong", failure=True)
    print("PASS  Untrusted issuer rejected, temporary CA accepted, session login and bad password")
    profile("edit", "lab", "--secret-service", prompt="SQL password (save in Secret Service): ",
            secret=password)
    profile("test", "lab")
    profile("test", "lab", "--session-only", prompt=prompt, secret=password + "-wrong", failure=True)
    profile("test", "lab")
    profile("remove", "lab")
    print("PASS  Secret Service login and recovery after a failed session override")


def check_packages(home, exe, port, password, sqlcmd):
    subprocess.run(sqlcmd, input="""CREATE DATABASE radverk_source;
GO
ALTER AUTHORIZATION ON DATABASE::radverk_source TO radverk_probe;
GRANT CREATE ANY DATABASE TO radverk_probe;
USE radverk_source;
CREATE TABLE dbo.Sample (id int PRIMARY KEY, city nvarchar(30));
INSERT dbo.Sample VALUES (1, N'Malmö'), (2, N'Umeå');
GO
""".encode(), check=True, timeout=45)
    subprocess.run([exe, "--ignored", "--exact", "package_round_trip", "--nocapture"],
                   env=dict(os.environ, HOME=str(home), RADVERK_TEST_PORT=port,
                            RADVERK_TEST_PASSWORD=password), check=True, timeout=240)
    subprocess.run(sqlcmd, input="""USE radverk_restored;
GO
IF (SELECT COUNT(*) FROM dbo.Sample) <> 2
   OR NOT EXISTS (SELECT 1 FROM dbo.Sample WHERE id=1 AND city=N'Malmö')
   OR NOT EXISTS (SELECT 1 FROM dbo.Sample WHERE id=2 AND city=N'Umeå')
    THROW 51004, 'Wrong restored BACPAC data', 1;
GO
""".encode(), check=True, timeout=15)
    print("PASS  Restored Unicode rows checked in a separate session")


if __name__ == "__main__":
    exercise(*sys.argv[1:], sys.stdin.buffer.read().decode())
