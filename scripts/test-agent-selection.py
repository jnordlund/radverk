"""Exercise a file tab and two real MCP clients in the offline demo, without Rex."""
import os
from pathlib import Path
import re
import sys
import tempfile
import time

from agent_tui import session as mcp
from pty_terminal import session as terminal


def exercise(binary, home):
    for name in ("REX_BLOCK", "REX_BIN_DIR", "RADVERK_BLOCK", "RADVERK_REX_LINK", "XDG_CONFIG_HOME"):
        os.environ.pop(name, None)
    config = home / ".config" / "radverk"
    os.environ.update(HOME=str(home), RADVERK_CONFIG_DIR=str(config))
    path = home / "sample.sql"
    sql = "SELECT N'Malmö';\r\n-- sample-note"
    path.write_bytes(sql.encode())
    with terminal(["--cwd", home, "--", binary, "--file", path], False) as (tui, _), \
            mcp(binary, "never-return-this") as first, mcp(binary, "never-return-this") as second:
        def wait(pattern):
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                match = re.search(pattern, tui.capture())
                if match:
                    return match
            raise TimeoutError(f"Missing terminal state {pattern}")

        def pair(tool, label):
            tui.send("p")
            code = wait(r"pair_tui · ([a-f0-9]{32})").group(1)
            assert tool("pair_tui", code=code, origin=label)["paired"]
            wait(r"#\d+ MCP · " + label)
            return code

        wait("sample-note")
        tui.send("\r\x01\x05")
        wait("Local agents")
        codes = [pair(first, "one"), pair(second, "two")]
        first("get_live_selection", error="not_shared")
        tui.send("s1")
        wait(r"SELECT N\?;")
        first("get_shared_context", error="not_shared")
        tui.send("\x13")
        wait("Shared for 5 minutes")
        snapshot = first("get_shared_context")["text"]
        assert "SELECT N?;" in snapshot and "Malmö" not in snapshot and "sample-note" not in snapshot
        second("get_shared_context", error="not_shared")
        tui.send("ly")
        wait("Live selection on")
        assert first("get_live_selection") == {"text": sql}
        second("get_live_selection", error="not_shared")
        tui.send("ey")
        wait("LIVE \\+ EDIT")
        stale = first("get_live_selection")["edit_id"]
        current = first("get_live_selection")
        assert current["text"] == sql and stale != current["edit_id"]
        replacement = dict(edit_id=current["edit_id"], sql="SELECT City FROM Places")
        second("replace_selection", **replacement, error="edit_unavailable")
        first("replace_selection", edit_id=stale, sql="SELECT stale", error="edit_unavailable")
        assert first("replace_selection", **replacement) == {"applied": True}
        wait("SELECT City FROM Places")
        assert path.read_bytes() == sql.encode()
        assert first("get_live_selection") == {"text": ""}
        first("replace_selection", **replacement, error="edit_unavailable")
        assert first("get_shared_context")["text"] == snapshot
        tui.send("\x1a")
        wait("sample-note")
        tui.send("\x05r")
        wait("Future reads revoked")
        first("get_shared_context", error="not_shared")
        first("get_live_selection", error="not_shared")
        assert first("send_query_draft", sql="SELECT Region FROM Places") == {"pending": True}
        wait("Open draft")
        tui.send("o")
        wait("SELECT Region FROM Places")
        assert path.read_bytes() == sql.encode()
        log = (config / "agent-audit.jsonl").read_text()
        assert all(value not in log for value in [*codes, stale, current["edit_id"],
                                                  "sample-note", "Malmö", "Places"])
        print("PASS  Offline PTY, two MCP clients, snapshot, selection, one edit, undo, revoke and draft")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2:
        sys.exit("Run python3 -B scripts/test-agent-selection.py target/debug/radverk with assertions enabled")
    with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "target") as folder:
        exercise(str(Path(sys.argv[1]).resolve()), Path(folder))
