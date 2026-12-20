"""Exercise the PTY protocol and verify that diagnostics cannot reproduce input."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import rex_terminal
from e2e_diagnostics import record_errors
from rex_terminal import Terminal, rex_session


PROBE = r"""
import os
import tty

def check(expected):
    received = b""
    while len(received) < len(expected):
        received += os.read(0, len(expected) - len(received))
    assert received == expected

print("primary", flush=True)
tty.setraw(0)
print("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[?2004h"
      "\x1b[3;4HÅby", end="", flush=True)
check(b"\x1b[<0;4;3M\x1b[<0;4;3m" * 2)
check(b"\x1b[<0;4;3M\x1b[<32;7;3M\x1b[<0;7;3m")
check(b"\x1b[200~text\x1b[201~")
check(b"x")
assert os.get_terminal_size() == (80, 24)
print("\x1b[?2004l\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[?1049l done", flush=True)
check(b"q")
"""


@patch.object(rex_terminal, "HEADLESS", True)
class DriverTests(unittest.TestCase):
    def test_protocol(self):
        with rex_session("probe", "--shell=none", "--", sys.executable, "-c", PROBE) as pair:
            terminal = Terminal(*pair)
            terminal.expect("Åby", absent=("primary",))
            screen, flags, inputs = terminal.child.modes()
            self.assertEqual(screen, "alternate")
            self.assertFalse(flags["cursor_visible"] or inputs["echo"] or inputs["canonical"])
            self.assertTrue(flags["mouse_format_sgr"] and flags["bracketed_paste"])
            terminal.click("Åby", double=True)
            terminal.select_sql("Åby")
            terminal.paste("text")
            terminal.resize(80, 24)
            terminal.send("x")
            terminal.expect("primary", "done", absent=("Åby",))
            self.assertEqual(terminal.child.modes()[0], "primary")
            terminal.send("q")
            self.assertEqual(terminal.child.wait(timeout=3), 0)

    def test_private_failure_and_teardown(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "report.txt"
            with patch.dict(os.environ, RADVERK_E2E_REPORT=str(log)):
                with self.assertRaises(RuntimeError), record_errors(), rex_session(
                    "probe", "--cwd", tmp, "--env", "MARK=private", "--", sys.executable,
                    "-c", 'import os; print("│" + os.environ["MARK"] + "│", flush=True); input()'
                ) as pair:
                    terminal = Terminal(*pair)
                    terminal.expect("│private│")
                    terminal.expect("secret-label", timeout=0.1)
            report = log.read_text()
            self.assertIn("│#######│", report)
            self.assertIn("test-pty.py", report)
            self.assertIn("Missing labels [1]", report)
            self.assertNotIn("private│", report)
            self.assertNotIn("secret-label", report)
            self.assertIsNotNone(terminal.child.poll())

    def test_failed_exit(self):
        with rex_session("probe", "--", sys.executable, "-c", "raise SystemExit(17)") as (_, child):
            self.assertEqual(child.wait(timeout=3), 17)


if __name__ == "__main__":
    unittest.main()
