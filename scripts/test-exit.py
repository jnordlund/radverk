"""Exercise terminal shutdown with synthetic data and a private configuration."""
from contextlib import contextmanager
import errno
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

import pyte


def profile(root, port):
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


class Terminal:
    def __init__(self, pid, fd):
        self.pid = pid
        self.fd = fd
        self.output = bytearray()
        self.screen = pyte.Screen(132, 40)
        self.stream = pyte.ByteStream(self.screen)

    def send(self, keys):
        os.write(self.fd, keys.encode())

    def drain(self, timeout=0.05):
        if self.fd is None:
            time.sleep(0.01)
            return False
        if not select.select([self.fd], [], [], timeout)[0]:
            return False
        try:
            data = os.read(self.fd, 65536)
        except OSError as error:
            if error.errno == errno.EIO:  # Linux PTY slave closed.
                return False
            raise
        if not data:
            return False
        self.output.extend(data)
        self.stream.feed(data)
        return True

    def expect(self, *labels, absent=()):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            self.drain()
            view = "\n".join(self.screen.display)
            if all(s in view for s in labels) and not any(s in view for s in absent):
                return
        raise TimeoutError(labels, absent)

    def finish(self, how, *, fail_save=False):
        if how in ("close", "close-before-sighup"):
            os.close(self.fd)
            self.fd = None
        elif how != "quit":
            os.kill(self.pid, how)
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            self.drain()
            child, status = os.waitpid(self.pid, os.WNOHANG)
            if child:
                self.pid = None
                assert os.waitstatus_to_exitcode(status) == int(fail_save), (how, status)
                if self.fd is not None:
                    # A reaped child can leave several short reads queued on the PTY.
                    while self.drain(timeout=0):
                        pass
                    assert b"\x1b[?1000l" in self.output, (how, "mouse capture still enabled")
                    assert b"\x1b[?1049l" in self.output, (how, "alternate screen still active")
                return
        raise TimeoutError(how)


@contextmanager
def terminal(binary, root, *, workspace=True, file=None, block_hangup=False):
    args = [binary]
    if file:
        args.extend(["--file", file])
    args.extend(["--profile", "Offline"] if workspace else ["--local-history"])
    pid, fd = pty.fork()
    if not pid:
        if block_hangup:
            # Force terminal I/O to notice the hangup before the signal thread.
            signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGHUP})
        termios.tcsetwinsize(0, (40, 132))
        os.chdir(root)
        os.execve(binary, args, dict(HOME=str(root), RADVERK_CONFIG_DIR=str(root),
                                    TERM="xterm-256color", LANG="en_US.UTF-8", PATH="/usr/bin:/bin"))

    term = Terminal(pid, fd)
    try:
        if workspace:
            term.expect("SQL password")
            term.send("synthetic-only\r")
        yield term
    finally:
        if term.fd is not None:
            os.close(term.fd)
        if term.pid:
            os.kill(term.pid, signal.SIGKILL)
            os.waitpid(term.pid, 0)


def check(binary, root, how, workspace, port, *, fail_save=False):
    path = root / "exit.sql"
    path.write_text("SELECT 81234 AS token;")
    if workspace:
        profile(root, port)
    with terminal(binary, root, workspace=workspace, file=path,
                  block_hangup=how == "close-before-sighup") as term:
        term.expect("81234")
        if not workspace:
            term.output.clear()
            term.send("\x1b[15~")
            deadline = time.monotonic() + 5
            while b"Simulated" not in term.output:
                if time.monotonic() >= deadline:
                    raise TimeoutError("simulated execution")
                term.drain()
            if fail_save:
                # The history lock cannot be opened as a file during shutdown.
                (root / "history/demo.lock").mkdir(parents=True)
        term.finish(how, fail_save=fail_save)
    if fail_save:
        return
    if workspace:
        assert any("exit.sql" in f.read_text() for f in (root / "workspaces").glob("*.json"))
    else:
        history = json.loads((root / "history/demo.json").read_bytes())
        assert [item["sql"] for item in history] == [path.read_text()]


def recovery(binary, root, port, case):
    profile(root, port)
    sql = "SELECT 81234 AS UnsavedMarker;"
    drafts = root / "recovery"
    with terminal(binary, root) as term:
        term.expect("Auto-copy SQL for Offline?", "Local plain text every 30s")
        term.send("\x10restore previous workspace\r")
        term.expect("T Enable", "K Keep off")
        term.send("k" if case == "off" else "t")
        term.expect("Recovery updated.", "Auto-copy OFF" if case == "off" else "Auto-copy ON")
        term.send("\x1b")
        term.expect("Ctrl+P", absent=("Workspace recovery", "Auto-copy SQL for"))
        term.send("n")
        term.expect("INSERT")
        term.send(f"\x1b[200~{sql}\x1b[201~")
        term.expect("UnsavedMarker")
        if case == "after":
            deadline = time.monotonic() + 36
            while not list(drafts.glob("*/*.json")):
                if time.monotonic() >= deadline:
                    raise TimeoutError("first recovery copy")
                term.drain()
            term.send("\x1b[200~ -- newer edit\x1b[201~")
            term.expect("newer edit")
        elif case == "off":
            deadline = time.monotonic() + 32
            while time.monotonic() < deadline:
                term.drain()
        term.finish("close")

    copies = list(drafts.glob("*/*.json"))
    assert len(copies) == int(case == "after")
    if copies:
        assert json.loads(copies[0].read_bytes())["sql"] == sql
    workspace, = (root / "workspaces").glob("*.json")
    assert "UnsavedMarker" not in workspace.read_text()
    assert "newer edit" not in workspace.read_text()
    with terminal(binary, root) as term:
        term.expect("terminal closed with unsaved SQL", "Previous tab 2", "Untitled · empty editor",
                    absent=("Previous tab 1", "UnsavedMarker", "Auto-copy SQL for"))
        if copies:
            term.expect("Enter Review copies")
            term.send("\r")
            term.expect("O Open draft", "UnsavedMarker", absent=("newer edit",))
            term.send("o")
            term.expect("Recovered SQL", "UnsavedMarker", "INSERT", absent=("Workspace recovery",))
        else:
            term.expect("No recovery copies available")
            term.send("\x1b")
            term.expect("Ctrl+P", absent=("Workspace recovery", "UnsavedMarker"))
            term.send("n")
            term.expect("INSERT")
            term.send("\x1b[200~SELECT 98765;\x1b[201~")
            term.expect("98765")
        term.send("\x1b")
        term.expect("Ctrl+P", absent=("INSERT",))
        term.send("q")
        term.expect("Discard unsaved SQL?")
        term.send("y")
        term.finish("quit")
    assert "interrupted" not in workspace.read_text()
    with terminal(binary, root) as term:
        # A reviewed copy remains available until explicitly deleted.
        term.expect("O Open draft" if copies else "Ctrl+P Commands",
                    absent=("terminal closed with unsaved SQL", "Auto-copy SQL for"))
        term.finish("close")
    print("PASS  recovery", case, flush=True)


if __name__ == "__main__":
    with socket.socket() as guard:
        guard.bind(("127.0.0.1", 0))
        for case in ("before", "after", "off"):
            with tempfile.TemporaryDirectory() as folder:
                recovery(Path(sys.argv[1]).resolve(), Path(folder), guard.getsockname()[1], case)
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
