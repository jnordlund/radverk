"""Exercise terminal shutdown with synthetic data and a private configuration."""
import json
import os
from pathlib import Path
import pty
import select
import signal
import socket
import sys
import tempfile
import termios
import time
import uuid


def check(binary, root, how, workspace, port, *, fail_save=False):
    path = root / "exit.sql"
    path.write_text("SELECT 81234 AS token;")
    args = [binary, "--file", path]
    if workspace:
        # A bound but non-listening loopback port cannot reach a real database.
        mode = "session_only=true" if sys.platform == "darwin" else "secret_service=false"
        (root / "config.toml").write_text(f'''[[profiles]]
id="{uuid.uuid4()}"
name="Offline"
environment="DEV"
group=""
host="127.0.0.1"
port={port}
database="Fixture"
user="test"
{mode}
''')
        args.extend(["--profile", "Offline"])
    else:
        args.append("--local-history")
    pid, fd = pty.fork()
    if not pid:
        if how == "close-before-sighup":
            # Force terminal I/O to notice the hangup before the signal thread.
            signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGHUP})
        termios.tcsetwinsize(0, (40, 132))
        os.chdir(root)
        os.execve(binary, args, dict(HOME=str(root), RADVERK_CONFIG_DIR=str(root),
                                    TERM="xterm-256color", LANG="en_US.UTF-8", PATH="/usr/bin:/bin"))

    output = bytearray()

    def read():
        if fd is None:
            time.sleep(0.01)
        elif select.select([fd], [], [], 0.02)[0]:
            try:
                output.extend(os.read(fd, 65536))
            except OSError:
                pass  # Linux returns EIO after the slave closes.

    def expect(marker):
        deadline = time.monotonic() + 5
        while marker not in output:
            if time.monotonic() > deadline:
                raise TimeoutError(marker)
            read()

    try:
        if workspace:
            expect(b"SQL password")
            os.write(fd, b"synthetic-only\r")
        expect(b"81234")
        if not workspace:
            output.clear()
            os.write(fd, b"\x1b[15~")
            expect(b"Simulated")
            if fail_save:
                # The history lock cannot be opened as a file during shutdown.
                (root / "history/demo.lock").mkdir(parents=True)
        if how in ("close", "close-before-sighup"):
            os.close(fd)
            fd = None
        else:
            os.kill(pid, how)
        deadline = time.monotonic() + 4
        while True:
            read()
            child, status = os.waitpid(pid, os.WNOHANG)
            if child:
                pid = None
                if fail_save:
                    assert os.waitstatus_to_exitcode(status) == 1, (how, status)
                    return
                assert os.waitstatus_to_exitcode(status) == 0, (how, workspace, status, output[-150:])
                break
            if time.monotonic() > deadline:
                raise TimeoutError(how)
        if fd is not None:
            read()
            assert b"\x1b[?1000l" in output and b"\x1b[?1049l" in output
        if workspace:
            assert any("exit.sql" in f.read_text() for f in (root / "workspaces").glob("*.json"))
        else:
            history = json.loads((root / "history/demo.json").read_bytes())
            assert [item["sql"] for item in history] == [path.read_text()]
    finally:
        if pid:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
        if fd is not None:
            os.close(fd)


if __name__ == "__main__":
    with socket.socket() as guard:
        guard.bind(("127.0.0.1", 0))
        cases = [signal.SIGHUP, signal.SIGTERM, "close"]
        if sys.platform == "darwin":
            cases.append("close-before-sighup")
        for how in cases:
            for workspace in (False, True):
                with tempfile.TemporaryDirectory() as folder:
                    check(Path(sys.argv[1]).resolve(), Path(folder), how, workspace, guard.getsockname()[1])
        with tempfile.TemporaryDirectory() as folder:
            check(Path(sys.argv[1]).resolve(), Path(folder), "close", False,
                  guard.getsockname()[1], fail_save=True)
    print("PASS  terminal close, SIGHUP and SIGTERM with workspace and local history")
