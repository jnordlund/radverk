"""Exercise a Linux release in a temporary home with a private X display and keyring."""
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

import pexpect

from draft_linux import package_hashes
from install_archive import check_skills
from linux_pages import INSTALLERS, render


def desktop(binary, env):
    with pexpect.spawn(str(binary), env=env, encoding="utf-8", dimensions=(34, 120), timeout=30) as demo:
        demo.expect_exact("Try the demo")
        demo.send("d")
        demo.expect_exact("SIMULATED")
        demo.send("y")
        demo.expect_exact("Copied")
        copied = subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], env=env, timeout=10)
        if copied != b"Sara":
            raise RuntimeError("The demo selection did not reach the clipboard")
        demo.send("q")
        demo.expect(pexpect.EOF)
    if demo.exitstatus != 0:
        raise RuntimeError("Demo did not exit cleanly")

    args = ["profile", "add", "lab", "DEV", "localhost,1", "sample", "reader", "--secret-service"]
    with pexpect.spawn(str(binary), args, env=env, encoding="utf-8", timeout=30) as profile:
        profile.expect_exact("SQL password (save in Secret Service): ")
        profile.sendline("synthetic-login")
        profile.expect(pexpect.EOF)
    if profile.exitstatus != 0:
        raise RuntimeError("Could not save the test profile")


def exercise(dist, home):
    arch = platform.machine()
    suffix = f"-{arch}-unknown-linux-gnu.tar.gz"
    archive, = dist.glob(f"radverk-*{suffix}")
    version = archive.name.removeprefix("radverk-").removesuffix(suffix)
    hashes = package_hashes(dist, version)
    assets = {name: dict(state="uploaded", digest="sha256:" + hashes[name]) for name in INSTALLERS.values()}
    channel = "preview" if "-linux." in version else "install"
    bootstrap = render(channel, (None, "v" + version, assets))
    # Supply the unreleased installer from disk. The standalone script starts
    # a new shell and uses the real curl for the pinned Microsoft downloads.
    bootstrap = """curl() {
        while [ "$1" != -o ]; do shift; done
        cp "$DIST/${3##*/}" "$2"
    }
""" + bootstrap
    env = dict(os.environ, HOME=str(home), TERM="xterm-256color", DIST=str(dist))
    binary = home / ".local/bin/radverk"
    tools = home / ".local/libexec/radverk"

    def install(dest, *args):
        install_env = dict(env, HOME=str(dest))
        subprocess.run(["sh", "-s", "--", *args], env=install_env,
                       input=bootstrap, text=True, check=True, timeout=300)
        result = subprocess.check_output([dest / ".local/bin/radverk", "--version"], env=install_env, text=True)
        if result.strip() != f"radverk {version}":
            raise RuntimeError(f"Unexpected installed version: {result}")

    def check_agents(dest):
        installed = dest / ".local/bin/radverk"
        root = Path(__file__).resolve().parents[1]
        check_skills(installed, dest, source=root)
        # Exercise the installed TUI and two MCP clients without a Rex session.
        (root / "target").mkdir(exist_ok=True)
        subprocess.run([sys.executable, "-B", root / "scripts/test-agent-selection.py", installed],
                       env=env, check=True, timeout=60)

    minimal = home / "minimal"
    install(minimal, "--minimal")
    if (minimal / ".local/libexec/radverk").exists():
        raise RuntimeError("Minimal installation installed tools")
    check_agents(minimal)
    install(home)
    check_agents(home)
    desktop(binary, env)
    settings = home / ".config/radverk/config.toml"
    before = settings.read_bytes()
    offline = dict(env, DBUS_SESSION_BUS_ADDRESS=f"unix:path={home}/missing")
    result = subprocess.run([binary, "profile", "test", "lab"], env=offline,
                            capture_output=True, timeout=15)
    if not result.returncode or b"Secret Service unavailable" not in result.stderr or settings.read_bytes() != before:
        raise RuntimeError("Expected a credential error and an unchanged profile without D-Bus")
    old = binary.stat()
    install(home, "--minimal")
    if os.path.samestat(old, binary.stat()) or settings.read_bytes() != before:
        raise RuntimeError("Expected binary replacement and unchanged profile data")
    listing = subprocess.check_output([binary, "profile", "list"], env=env, text=True)
    secret = subprocess.check_output(["secret-tool", "lookup", "service", "radverk.sql-login"], env=env)
    if "lab" not in listing or "[Secret Service]" not in listing or secret != b"synthetic-login":
        raise RuntimeError("Profile or Secret Service login did not survive update")
    formatted = subprocess.check_output([tools / "radverk-sql", "format", "0", "0"], env=env,
                                        input="select 1 as x;", text=True)
    ready = subprocess.check_output([tools / "radverk-bacpac", "--self-test"], env=env, text=True)
    if json.loads(formatted)["formatted"] != "SELECT 1 AS x;" or ready.strip() != "DacFx ready":
        raise RuntimeError("Minimal update broke the installed tools")
    print(f"PASS  {arch} {version} minimal, full, demo, clipboard, keyring, profile update and tools")


def private_session(dist):
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(HOME=tmp, PATH=os.environ["PATH"], LANG="C.UTF-8", XDG_RUNTIME_DIR=tmp,
                   LD_LIBRARY_PATH=os.getenv("LD_LIBRARY_PATH", ""), GNOME_KEYRING_CONTROL=tmp + "/keyring",
                   RADVERK_PACKAGE_TEST_HOME=tmp)
        subprocess.run(["dbus-run-session", "--", "xvfb-run", "-a", "sh", "-ec", """
            printf temporary | gnome-keyring-daemon --unlock --components=secrets \\
                --control-directory="$GNOME_KEYRING_CONTROL" >/dev/null
            exec "$@"
        """, "test-package", sys.executable, __file__, "--private", dist], env=env, check=True)


if __name__ == "__main__":
    if len(sys.argv) == 2:
        private_session(sys.argv[1])
    elif len(sys.argv) == 3 and sys.argv[1] == "--private" and os.getenv("RADVERK_PACKAGE_TEST_HOME") == str(Path.home()):
        exercise(Path(sys.argv[2]).resolve(), Path.home())
    else:
        sys.exit("Usage: python3 scripts/test-linux-package.py DIST")
