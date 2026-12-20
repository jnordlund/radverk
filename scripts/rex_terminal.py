"""Drive one explicitly targeted Rex terminal with synthetic input."""
from contextlib import contextmanager
import json
import os
import shutil
import subprocess
import sys
import time

from e2e_diagnostics import masked_screen, report

REX = shutil.which("rex") or "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex"
F5 = "\x1b[15~"
HEADLESS = sys.platform.startswith("linux")


def rex_env():
    # A run launched inside Rex must reach its own new session by block ID.
    env = os.environ.copy()
    env.pop("REX_BLOCK", None)
    return env


def rex(*args):
    return subprocess.check_output([REX, *args], env=rex_env(), text=True, timeout=15)


def _close_session(session_id, label, block):
    # A terminal can exit before Rex removes its block. Close only our block
    # and leave the session intact if someone added another tab or pane.
    def exists():
        return any(s["session_id"] == session_id for s in json.loads(rex("ls", "--json"))["sessions"])

    if not exists():
        return
    try:
        blocks = json.loads(rex("block", "ls", "-s", session_id, "--json"))["blocks"]
        if any(b["block_id"] == block for b in blocks):
            try:
                rex("block", "close", "-s", session_id, block)
            except subprocess.CalledProcessError:
                remaining = json.loads(rex("block", "ls", "-s", session_id, "--json"))["blocks"]
                if any(b["block_id"] == block for b in remaining):
                    raise
        session = json.loads(rex("session", "inspect", session_id, "--json"))
        if session["label"] == label and not session.get("windows"):
            rex("kill", session_id)
    except subprocess.CalledProcessError:
        # Some Rex configurations remove an empty session automatically.
        if exists():
            raise


@contextmanager
def rex_session(label, *args, wait_for_cleanup=False):
    if HEADLESS:
        from pty_terminal import session
        with session(args, wait_for_cleanup) as pair:
            yield pair
        return
    session = json.loads(rex("new", label, "--json", *args))
    block = session["initial_windows"][0]["block_ids"][0]
    try:
        with subprocess.Popen([REX, "wait", block], env=rex_env()) as child:
            try:
                yield block, child
            finally:
                # The SQL fixture owns a container and must finish its own teardown.
                if not wait_for_cleanup and child.poll() is None:
                    child.terminate()  # Only the local rex wait process.
    finally:
        failed = sys.exc_info()[0] is not None
        try:
            _close_session(session["session_id"], label, block)
        except Exception as error:
            if not failed:
                raise
            print(f"Could not clean up {label}: {error}", file=sys.stderr)


class Terminal:
    def __init__(self, block, child):
        self.block = block
        self.child = child
        self.screen = ""

    def send(self, text):
        if HEADLESS:
            return self.child.send(text)
        rex("send", "-b", self.block, "--", text)

    def send_key(self, key):
        if HEADLESS:
            return self.send({"escape": "\x1b", "ctrl+space": "\x1b[32;5u"}[key])
        rex("send-key", "-b", self.block, key)

    def capture(self):
        if HEADLESS:
            return self.child.capture()
        return rex("capture", "-b", self.block, "--trim")

    def resize(self, width, height):
        if HEADLESS:
            return self.child.resize(width, height)
        rex("block", "call", "-b", self.block, "resize",
            json.dumps({"columns": width, "rows": height}))

    def paste(self, text):
        self.send(f"\x1b[200~{text}\x1b[201~")

    def expect(self, *labels, absent=(), timeout=8, interval=0.08):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.child.poll() is not None:
                raise RuntimeError(f"Fixture exited early (status {self.child.returncode})")
            self.screen = self.capture()
            if all(s in self.screen for s in labels) and not any(s in self.screen for s in absent):
                return
            time.sleep(interval)
        if os.getenv("RADVERK_E2E_REPORT"):
            # Only record positions. Labels can contain temporary passwords and pairing codes.
            missing = [i for i, label in enumerate(labels, 1) if label not in self.screen]
            unexpected = [i for i, label in enumerate(absent, 1) if label in self.screen]
            report(f"Timeout after {timeout}s. Missing labels {missing}, unexpected labels {unexpected}")
            report(masked_screen(self.screen.splitlines()))
        raise RuntimeError(f"Expected {labels}, excluding {absent}")

    def position(self, label):
        # The synthetic labels here occupy one terminal cell per character.
        for y, line in enumerate(self.screen.splitlines(), 1):
            if label in line:
                return line.index(label) + 1, y
        raise RuntimeError(f"Missing mouse target {label!r}")

    def click(self, label, double=False):
        x, y = self.position(label)
        click = f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m"
        self.send(click * (2 if double else 1))

    def select_sql(self, sql):
        x, y = self.position(sql)
        end = x + len(sql)
        self.send(f"\x1b[<0;{x};{y}M\x1b[<32;{end};{y}M\x1b[<0;{end};{y}m")
