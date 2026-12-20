"""Linux PTY driver for the same synthetic sessions used by Rex on macOS."""
import argparse
from contextlib import contextmanager
import os
import subprocess
import termios
import time

import pexpect
import pyte

from e2e_diagnostics import snapshot_on_error


class Screen(pyte.Screen):
    # pyte records DEC private modes but does not switch buffers for 1049.
    primary = None

    def set_mode(self, *modes, **kwargs):
        if kwargs.get("private") and 1049 in modes and self.primary is None:
            self.primary = self.buffer, self.cursor
            alternate = pyte.Screen(self.columns, self.lines)
            self.buffer, self.cursor = alternate.buffer, alternate.cursor
        super().set_mode(*modes, **kwargs)

    def reset_mode(self, *modes, **kwargs):
        if kwargs.get("private") and 1049 in modes and self.primary is not None:
            self.buffer, self.cursor = self.primary
            self.primary = None
        super().reset_mode(*modes, **kwargs)


class Pty:
    def __init__(self, args):
        split = args.index("--")
        parser = argparse.ArgumentParser()
        parser.add_argument("--cwd")
        parser.add_argument("--shell", choices=["none"])
        parser.add_argument("--env", action="append", default=[])
        options = parser.parse_args(args[:split])
        env = dict(os.environ, TERM="xterm-256color")
        for item in options.env:
            key, sep, value = item.partition("=")
            if sep:
                env[key] = value
        self.screen = Screen(120, 34)
        self.stream = pyte.Stream(self.screen)
        self.process = pexpect.spawn(args[split + 1], args[split + 2:], cwd=options.cwd,
                                     env=env, encoding="utf-8", dimensions=(34, 120))
        self.process.delaybeforesend = 0.04

    def modes(self):
        flags = {name: code << 5 in self.screen.mode for code, name in (
            (25, "cursor_visible"), (1000, "mouse_event_normal"), (1002, "mouse_drag"),
            (1003, "mouse_motion"), (1006, "mouse_format_sgr"), (1015, "mouse_urxvt"),
            (2004, "bracketed_paste"))}
        attrs = termios.tcgetattr(self.process.child_fd)[3]
        return ("alternate" if self.screen.primary else "primary", flags,
                {"echo": bool(attrs & termios.ECHO), "canonical": bool(attrs & termios.ICANON)})

    def capture(self):
        # Drain through the end of a redraw before hit-testing its contents.
        deadline = time.monotonic() + 0.25
        while time.monotonic() < deadline:
            try:
                self.stream.feed(self.process.read_nonblocking(65536, timeout=0.025))
            except (pexpect.TIMEOUT, pexpect.EOF):
                break
        return "\n".join(self.screen.display)

    def resize(self, width, height):
        self.capture()
        self.screen.resize(lines=height, columns=width)
        self.process.setwinsize(height, width)

    def send(self, text):
        self.process.send(text)

    def poll(self):
        if not self.process.isalive():
            self.returncode = self.process.exitstatus
            if self.returncode is None:
                self.returncode = -self.process.signalstatus
            return self.returncode

    def wait(self, timeout):
        deadline = time.monotonic() + timeout
        while self.poll() is None:
            if time.monotonic() > deadline:
                raise subprocess.TimeoutExpired("PTY fixture", timeout)
            self.capture()
        return self.returncode


@contextmanager
def session(args, wait_for_cleanup):
    child = Pty(list(map(str, args)))
    try:
        with snapshot_on_error(child.screen):
            yield child, child
    finally:
        try:
            if wait_for_cleanup and child.poll() is None:
                child.wait(timeout=35)
        finally:
            child.process.close(force=True)
