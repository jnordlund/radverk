"""Check the release demo and replay the offline mouse guide in Rex."""
import argparse
import json
from pathlib import Path
import platform
import secrets
import shutil
import subprocess
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

from cargo_build import build_release, test_binary
from e2e_diagnostics import record_errors
from rex_terminal import F5, HEADLESS, Terminal, rex, rex_session

ROOT = Path(__file__).resolve().parents[1]

# Hold the same PTY open on both sides of Radverk so the parent can inspect
# its modes before any interactive shell has a chance to repair them.
SHELL = """
set -eu
before=$(stty -g)
echo terminal-ready
read -r start
status=0
"$1" || status=$?
test "$status" = "$2"
echo terminal-restored
# macOS transiently sets PENDIN when leaving raw mode. Reading the
# acknowledgement clears it before we compare every stty setting.
read -r finish
test "$before" = "$(stty -g)"
"""


def modes(t):
    if HEADLESS:
        return t.child.modes()

    def call(method):
        return json.loads(rex("block", "call", "-b", t.block, method))

    info = call("modes")
    flags = {m["name"]: m["set"] for m in info["modes"]
             if m["name"].startswith("mouse_") or m["name"] in ("cursor_visible", "bracketed_paste")}
    return info["screen"], flags, call("input_mode")


def check_inspector(t, name):
    # The inspector is wider than the FirstName column. Wait for its value,
    # then read from the right so wide grid characters do not shift the index.
    t.expect("Row detail", "FirstName  nvarchar", "│ " + name + " " * 16)
    _, y = t.position("FirstName  nvarchar")
    if t.screen.splitlines()[y].rsplit("│", 2)[-2].strip(" ┃") != name:
        raise RuntimeError(f"Expected the inspector to show {name}")


def check_choice_arrows(t):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("Connect to SQL Server", "Try the demo")
    t.send("c")
    t.expect("◀  DEV  ▶", "◀  SQL password  ▶")
    t.click("◀  DEV")
    t.expect("› Environment", "◀  LOCAL  ▶")
    t.click("▶")  # Environment is the first choice on the form.
    t.expect("◀  DEV  ▶")
    t.click("◀  SQL password")
    t.expect("› Authentication", "◀  Kerberos  ▶")
    t.send("\x1b[C")
    t.expect("◀  SQL password  ▶")
    t.send("\x1b")
    t.expect("Try the demo")
    t.send("q")
    restored(t, before)
    print("PASS  Profile choice arrows focus the clicked field and follow keyboard direction", flush=True)


def check_paste_and_save(t, root):
    # Send the paste and Ctrl+S together. When the paste fills a whole
    # terminal read, the next byte must be handled without another key.
    for size in (1024, 2048):
        path = root / f"paste-{size}.sql"
        original = b"SELECT 1;\n"
        path.write_bytes(original)
        t.send("\x0f")
        t.expect("Open UTF-8")
        t.paste(str(path))
        t.send("\r")
        t.expect(path.name, "SELECT 1;", absent=("Open UTF-8",))
        t.send("\r")
        t.expect("INSERT")
        start, end = "\x1b[200~", "\x1b[201~"
        comment = "--".ljust(size - len(start + end) - 1, "a") + "\n"
        t.send(start + comment + end + "\x13")
        t.expect(f"Saved {path.name}")
        assert path.read_bytes() == comment.encode() + original
        t.send("\x1b")
        t.expect("Enter Edit")
    print("PASS  Ctrl+S immediately after a paste at terminal read boundaries", flush=True)


def check_paste_and_snippet(t, root):
    pasted = "SELECT N'Å\r\nB';\n"
    snippet = "SELECT N'C\nD';\r\n"
    folder = root / "config/library/snippets"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "Mixed.sql").write_bytes(snippet.encode())
    t.send("n")
    t.expect("INSERT")
    t.paste(pasted)
    t.expect("SELECT N'Å", "B';")
    t.send("\x1bOR")
    t.expect("SQL library", "Save query")
    t.send("\t")
    t.expect("Save snippet", "Mixed.sql")
    t.send("\r")
    t.expect("Snippet inserted", "SELECT N'C")
    t.send("\x1a")
    t.expect("SELECT N'Å", absent=("SELECT N'C",))
    t.send("\x19")
    t.expect("SELECT N'C")
    t.send("\x13")
    t.expect("Save SQL as")
    t.paste("~/inserted.sql")
    t.send("\r")
    t.expect("Saved inserted.sql")
    assert (root / "inserted.sql").read_bytes() == (pasted + snippet).encode()
    t.send("\x1b")
    t.expect("Enter Edit")
    print("PASS  Paste and library insertion preserve mixed line endings through undo and redo", flush=True)


def check_tab_names(t, root):
    for folder, sql in (("east", "SELECT 101;"), ("west", "SELECT 202;")):
        (root / folder).mkdir()
        (root / folder / "plan.sql").write_text(sql)
        t.send("\x0f")
        t.expect("Open UTF-8")
        t.paste(f"~/{folder}/plan.sql")
        t.send("\r")
        t.expect("plan.sql", sql, absent=("Open UTF-8",))
    t.send("3")
    t.expect("east/plan.sql", "● west/plan.sql")
    t.click("east/plan.sql")
    t.expect("● east/plan.sql", "SELECT 101;")
    t.send("\x1b[B\r")
    t.expect("● west/plan.sql", "SELECT 202;")
    t.send("\x17")
    t.expect("● plan.sql", "SELECT 101;", absent=("east/plan.sql", "west/plan.sql"))
    print("PASS  Same-name SQL tabs, mouse and keyboard switching, and close", flush=True)

    t.resize(100, 32)
    for region, sql in (("north", "SELECT 303;"), ("south", "SELECT 404;")):
        name = f"monthly_reconciliation_{region}.sql"
        (root / name).write_text(sql)
        t.send("\x0f")
        t.expect("Open UTF-8")
        t.paste(f"~/{name}")
        t.send("\r")
        t.expect(sql, absent=("Open UTF-8",))
    t.send("3")
    t.expect("monthly_re…north.sql", "● monthly_re…south.sql")
    t.click("monthly_re…north.sql")
    t.expect("● monthly_re…north.sql", "SELECT 303;")
    t.send("\x1b[B\r")
    t.expect("● monthly_re…south.sql", "SELECT 404;")
    print("PASS  Distinct long filenames at 100 columns", flush=True)


def check_sql_files(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="sql-files-") as home:
        root = Path(home)
        work = root / "work"
        work.mkdir()
        original = b"SELECT N'A\nB';\r\n"
        source = root / "mixed file.sql"
        source.write_bytes(original)
        label = "radverk-files-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", work, "--shell=none", "--", "/usr/bin/env",
                         f"HOME={home}", f"RADVERK_CONFIG_DIR={home}/config", binary) as pair:
            t = Terminal(*pair)
            t.resize(100, 32)
            t.expect("Try the demo")
            t.send("d")
            t.expect("SIMULATED", "FirstName", "Erik", "Sara", absent=("Row detail",))
            t.click("Sara", double=True)
            check_inspector(t, "Sara")
            t.resize(120, 34)
            t.expect("Erik", "Row detail")
            t.send("\r")
            t.expect("Sara", absent=("Row detail",))
            print("PASS  Demo grid at 100 columns and explicit detail across resize", flush=True)
            t.send("\x0f")
            t.expect("Open UTF-8")
            t.paste("~/mixed file.sql")
            t.send("\r")
            t.expect("mixed file.sql", "SELECT N'A")
            t.send("\x13")
            t.expect("Saved mixed file.sql")
            assert source.read_bytes() == original
            t.send("\r")
            t.expect("INSERT")
            t.paste("-- note\n")
            t.send("\x07")
            t.expect("Save SQL as")
            t.paste("~/copy.sql")
            t.send("\r")
            t.expect("Saved copy.sql")
            assert (root / "copy.sql").read_bytes() == b"-- note\n" + original
            assert source.read_bytes() == original
            t.send("\x1b")
            t.expect("Enter Edit")
            t.send("n")
            t.expect("INSERT")
            t.paste("SELECT 123;")
            t.send("\x13")
            t.expect("Save SQL as")
            t.paste("~/new.sql")
            t.send("\r")
            t.expect("Saved new.sql")
            assert (root / "new.sql").read_bytes() == b"SELECT 123;"
            t.send("\x1b")
            t.expect("Enter Edit")
            check_paste_and_save(t, root)
            check_paste_and_snippet(t, root)
            check_tab_names(t, root)
            t.send("q")
            assert t.child.wait(timeout=10) == 0
    print("PASS  Home-relative SQL paths and mixed line endings on Save and Save As", flush=True)


def check_save_all_retry(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="save-all-") as home:
        root = Path(home)
        label = "radverk-save-all-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", home, "--shell=none", "--", "/usr/bin/env",
                         f"HOME={home}", f"RADVERK_CONFIG_DIR={home}/config", binary) as pair:
            t = Terminal(*pair)
            t.resize(80, 28)
            t.expect("Try the demo")
            t.send("d")
            t.expect("SIMULATED")
            for sql in ("SELECT 111;", "SELECT 222;"):
                t.send("n")
                t.expect("Esc Done")
                t.paste(sql)
                t.expect(sql)
                t.send("\x1b")
                t.expect(absent=("Esc Done",))
            t.send("\x10")
            t.expect("Command palette")
            t.paste("Save all edited files")
            t.send("\r")
            for tab, path in (("Tab 4", "~/missing/first.sql"), ("Tab 5", "~/second.sql")):
                t.expect("Save SQL as", tab)
                t.paste(path)
                t.send("\r")
            t.expect("Save failed", "Ctrl+S on tab 4", "second.sql", absent=("Save SQL as",))
            assert (root / "second.sql").read_text() == "SELECT 222;"
            t.send("3\x1b[A\r")
            t.expect("SELECT 111;")
            t.send("\x13")
            t.expect("Save SQL as", "missing/first.sql")
            t.send("\x15")
            t.paste("~/first.sql")
            t.send("\r")
            t.expect("Saved first.sql", absent=("Save failed",))
            assert (root / "first.sql").read_text() == "SELECT 111;"
            t.send("q")
            assert t.child.wait(timeout=10) == 0
    print("PASS  Save all reports the failed tab and preserves its path for retry", flush=True)


def check_selection_export_retry(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="export-retry-") as home:
        root = Path(home)
        label = "radverk-export-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", home, "--shell=none", "--", "/usr/bin/env",
                         f"HOME={home}", f"RADVERK_CONFIG_DIR={home}/config", binary) as pair:
            t = Terminal(*pair)
            t.resize(80, 24)
            t.expect("Try the demo")
            t.send("d")
            t.expect("SIMULATED")
            t.send("\x1b5/")
            t.expect("Filter loaded rows")
            t.paste("Stockholm")
            t.send("\r")
            t.expect("17/100 rows")
            t.send("\x1b[1;2B\x1b[1;2C")  # Shift+Down, Shift+Right
            t.expect("2 × 2 selected")
            t.send("x\x1bOQ")  # F2 limits the export to the selection.
            scope = "Selection only · 2 rows × 2 columns"
            t.expect(scope)
            t.paste("missing/report.json")
            t.send("\r")
            t.expect("File or directory not found", scope, "missing/report.json")
            t.send("\x15")
            t.paste("corrected.json")
            t.send("\r")
            t.expect("Exported 2 rows", absent=("Export result",))
            rows = json.loads((root / "corrected.json").read_text())
            assert rows == [{"FirstName": "Johan", "LastName": "Holm"},
                            {"FirstName": "Ebba", "LastName": "Sjö"}], rows
            t.send("q")
            assert t.child.wait(timeout=10) == 0
    print("PASS  Retrying a failed export preserves the selected rows and columns", flush=True)


def check_sql_literal(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="literal-") as home:
        root = Path(home)
        statement = "SELECT N'Å\r\nB' AS txt;\n"
        script = "SELECT 10;\n" + statement + "SELECT 20;"
        (root / "literal.sql").write_bytes(script.encode())
        env = [f"HOME={home}", f"RADVERK_CONFIG_DIR={home}/config"]
        if sys.platform.startswith("linux"):
            # Capture Ctrl+C without access to the user's desktop clipboard.
            helper = root / "wl-copy"
            helper.write_text('#!/bin/sh\nexec /bin/cat > "$HOME/copied.sql"\n')
            helper.chmod(0o700)
            env.extend([f"PATH={home}", "WAYLAND_DISPLAY=fixture", "DISPLAY="])
        label = "radverk-literal-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", root, "--shell=none", "--", "/usr/bin/env",
                         *env, binary, "--local-history") as pair:
            t = Terminal(*pair)
            t.resize(120, 34)
            t.expect("SIMULATED")
            t.send("\x0f")
            t.expect("Open UTF-8")
            t.paste("literal.sql")
            t.send("\r")
            t.expect("literal.sql", "SELECT 10;", "SELECT 20;")
            t.send(F5)
            t.expect("Demo supports only sample queries", absent=("Read-only grid",))
            t.send("4\r")
            t.expect("INSERT")
            t.send("\x1b[B" + "\x1b[1;2B" * 2)
            t.expect("Run selection")
            if sys.platform.startswith("linux"):
                t.send("\x03")
                t.expect("Copied")
                assert (root / "copied.sql").read_bytes() == statement.encode()
            t.send(F5)
            t.expect("Demo supports only sample queries", absent=("Read-only grid",))
            t.send("\x1b")
            t.expect("SIMULATED", absent=("INSERT",))
            t.send("q")
            assert t.child.wait(timeout=10) == 0
        history = json.loads((root / "config/history/demo.json").read_text())
        assert [entry["sql"] for entry in history] == [statement, script]
    print("PASS  Script and selection keep mixed line endings in SQL literals", flush=True)


def check_reviewed_edits(t):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("Try the demo")
    t.send("d")
    t.expect("SIMULATED")

    t.send("n")
    t.paste("SELECT x11, x12;")
    t.expect("SELECT x11, x12;")
    t.send_key("escape")
    t.expect("Enter Edit")
    t.send("n")
    t.paste("SELECT x13; -- x14")
    t.expect("SELECT x13;")
    t.send("\x06")
    t.expect("Find and replace")
    t.click("F2 Tab")
    t.expect("F2 All tabs")
    t.click("F8 All text")
    t.expect("Code only")
    t.click("F7 Regex")
    t.expect("✓Regex")
    t.paste(r"x(1[1-4])")
    t.expect("3 matches")
    t.send("\t")
    t.paste("Å$1")
    t.expect("3 matches", "Å$1")
    t.click("Ctrl+T Review all")
    t.expect("3 of 3 selected", "Å11", "x11, x12")
    t.click("Space Toggle hit")
    t.expect("2 of 3 selected")
    t.click("Enter Apply selected")
    t.expect("Replaced 2")
    t.send_key("escape")
    t.expect("INSERT", absent=("Find and replace",))
    t.expect("SELECT Å13; -- x14")
    t.send("\x1a")
    t.expect("SELECT x13; -- x14")
    t.send("\x06")
    t.expect("F2 Tab")
    t.click("F2 Tab")
    t.paste("x1")
    t.expect("4 matches")
    t.send_key("escape")
    t.expect("INSERT", absent=("Find and replace",))
    print("PASS 80x24 multi-tab regex, code only, excluded hit, apply and single undo")
    t.send("\x01")
    t.paste("SELECT * FROM dbo.Users u JOIN")
    t.send(" ")
    t.expect("JOIN dbo.Accounts", "F2 Hide", " ON ")
    t.click("F3 Inline")
    t.expect("F3 ✓Inline")
    t.click("F2 Hide")
    t.expect("F2 Details")
    t.click("F2 Details")
    t.expect("F2 Hide", "[u].[Id]")
    t.click("JOIN dbo.Accounts")
    t.expect(" ON ", absent=("F2 Hide",))
    t.send("\x1a")
    t.expect("u JOIN", absent=(" ON ",))
    print("PASS JOIN details, click insertion and undo")
    t.send_key("escape")
    t.expect("Enter Edit")
    t.send("q")
    t.expect("Discard unsaved SQL?")
    t.send("y")
    restored(t, before)


def check_sql_review(t):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("Try the demo")
    t.send("d")
    t.expect("SIMULATED")
    t.send("n")
    t.paste("select  42, from dbo.T;")
    t.expect("Syntax 1/1", timeout=20)
    t.click("Syntax 1/1")
    t.expect("Line 1, column 13", "F Quick Fix")
    t.click("F Quick Fix")
    t.expect("select  42 from dbo.T;", absent=("F Quick Fix",))
    t.send("\x1a")
    t.expect("select  42, from dbo.T;", "Syntax 1/1")
    t.click("Syntax 1/1")
    t.expect("F Quick Fix")
    t.send("f")
    t.expect("select  42 from dbo.T;")
    t.send("\x1b[18;2~")
    t.expect("SQL Formatter", "Enter Apply", "SELECT 42")
    t.click("V Changes")
    t.expect("Before | After")
    t.click("Keywords UPPER")
    t.expect("Keywords lower", "Enter Apply", "select 42")
    t.click("S Save style")
    t.expect("Save a new style")
    t.paste("Team")
    t.send("\r")
    t.expect("Style preferences saved", "Tab Style · Team")
    t.click("G Global")
    t.expect("F7 · Team")
    t.send_key("escape")
    t.expect("select  42 from dbo.T;", absent=("SQL Formatter",))
    t.click("F7 Format")
    t.expect("select 42", "from dbo.T;", "SQL formatted")
    t.send("\x1a")
    t.expect("select  42 from dbo.T;")
    t.send("\x1bOQ")
    t.expect("Editor tools")
    t.click("Review SQL formatting")
    t.expect("Enter Apply", "Tab Style · Team")
    t.click("Enter Apply")
    t.expect("SQL updated", "from dbo.T;")
    t.send_key("escape")
    t.expect("Enter Edit")
    t.send("q")
    t.expect("Discard unsaved SQL?")
    t.send("y")
    restored(t, before)
    print("PASS  Local syntax, reviewed fix, style preview, saved default, F7 and undo")


def check_editor(t):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("Try the demo")
    t.send("d")
    t.expect("SIMULATED")
    t.send("n")
    t.paste("SELECT N'Åby';\n    SELECT N'Åby';")
    t.expect("INSERT", "F2 Tools", "Åby")
    t.click("F2 Tools")
    t.expect("Editor tools", "Move lines up")
    t.click("Find and replace")
    t.expect("Match case", "Enter Next")
    t.paste("Åby")
    t.click("Enter Next")
    t.expect("Match 1 of 2 · line 1")
    t.send("\t")
    t.paste("Malmö")
    t.resize(120, 34)
    t.expect("Malmö", "Ctrl+T Review all")
    t.click("Ctrl+T Review all")
    t.expect("Review replacements", "2 of 2 selected", "Åby", "Malmö")
    t.click("Enter Apply selected")
    t.expect("Replaced 2", absent=("N'Åby'",))
    t.click("Esc  Close")
    t.expect("N'Malmö'", "INSERT", absent=("Match case",))
    t.send("\x1a")
    t.expect("N'Åby'", absent=("Malmö",))
    t.send("\x0c2")
    t.expect("Go to line", "Enter Go")
    t.click("Enter Go")
    t.expect("INSERT", absent=("Enter Go",))
    t.send("\x0b")
    t.expect("2 │    -- SELECT")
    t.send("\x04")
    t.expect("3 │    -- SELECT")
    t.click("F2 Tools")
    t.expect("Editor tools")
    t.click("Move lines up")
    t.expect("INSERT", absent=("Editor tools",))
    t.send("\x0b\x1b[F\r")
    t.paste("next")
    t.expect("2 │    SELECT", "3 │    next", "4 │    -- SELECT")
    t.send("\x1b")
    t.expect("Enter Edit")
    t.send("q")
    t.expect("Discard unsaved SQL?")
    t.send("y")
    restored(t, before)
    print("PASS  Editor tools, replace all, undo, line jump, comment, duplicate, move and indent", flush=True)


def check(t, bundled=False):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(120, 34)
    t.send("\r")
    t.expect("Connect to SQL Server", "Try the demo")
    t.click("Try the demo")
    t.expect("SIMULATED", "Connections", "Row detail", "Sara")
    screen, flags, inputs = modes(t)
    if (screen != "alternate" or flags["cursor_visible"] or not flags["mouse_format_sgr"]
            or not flags["mouse_event_normal"] or not flags["bracketed_paste"]
            or inputs["echo"] or inputs["canonical"]):
        raise RuntimeError("Expected raw input, mouse capture, bracketed paste and a hidden cursor")

    # The isolated HOME has no manually installed tools.
    if bundled:
        t.click("F7 Format")
        t.expect("SQL formatted", "active.sql *", timeout=20)
        t.click("SELECT TOP")
        t.send("\x1a")
        t.expect("SELECT TOP (100)", absent=("active.sql *",))
        t.click("F8 Run current")
        t.expect("Run selection F5", timeout=20)
        t.click("Messages")
        t.expect("Fixture data", "FROM dbo.Users")
        t.click("Results")
        t.expect("Sara")
        print("PASS  Installed F7 and F8 with an empty HOME", flush=True)
    else:
        for button in ("F7 Format", "F8 Run current"):
            t.click(button)
            t.expect("Install or update the SQL helper", "Run F5", "Sara", absent=("active.sql *", "Run selection"))
            t.send("4")
            t.expect("Enter Edit", absent=("Install or update the SQL helper",))
        print("PASS  Missing SQL helper leaves the script and selection unchanged", flush=True)

    t.select_sql("SELECT TOP (100)")
    t.expect("Run selection F5", "INSERT", "Selection 1:1–1:17")
    t.resize(79, 24)
    t.expect("Resize to 80 × 24")
    t.paste("hidden")
    t.send("123q" + F5)
    t.resize(80, 24)
    t.expect("Panels", "INSERT", "Run selection F5", "SELECT TOP (100)",
             absent=("Connections", "hidden", "active.sql *"))
    t.send("\x1b")
    t.expect("Run selection F5", absent=("INSERT",))
    t.click("Run selection F5")
    t.click("Messages")
    t.expect("Demo supports only sample queries", absent=("Fixture data",))
    result = t.screen.split("Demo supports only sample queries", 1)[1]
    if "SELECT TOP (100)" not in result or "FROM dbo.Users" in result:
        raise RuntimeError("The executed selection changed after resizing")
    print("PASS  Editor selection, input below minimum size and Run selection", flush=True)

    t.click("Results")
    t.expect("Demo supports only sample queries", absent=("Sara",))
    t.send("2v")
    t.expect("FirstName", "Sara", "Table preview")
    t.send("1")
    t.expect("Connections", "Anna", "Berg")
    x, y = t.position("Anna")
    end_x, end_y = t.position("Berg")
    t.send(f"\x1b[<0;{x};{y}M")
    t.expect("Connections", "y Copy")
    if t.position("Berg") != (end_x, end_y):
        raise RuntimeError("Grid moved during a drag")
    t.send(f"\x1b[<32;{end_x};{end_y}M\x1b[<0;{end_x};{end_y}m")
    t.expect("Panels", "Sara", absent=("Connections",))
    t.click("Sara", double=True)
    check_inspector(t, "Sara")
    t.resize(160, 46)
    t.expect("Connections", "Row detail", "FirstName  nvarchar")
    check_inspector(t, "Sara")
    t.send("\x1b[B")
    check_inspector(t, "Erik")
    # Shrink below the height threshold while the inspector has focus.
    t.resize(80, 23)
    t.expect("Resize to 80 × 24")
    t.send("1\x1b[B")
    t.resize(80, 24)
    t.expect("Panels", "Row detail", "FirstName  nvarchar", absent=("Connections",))
    check_inspector(t, "Erik")
    t.send("\x1b")
    t.expect("FirstName", absent=("Row detail",))
    print("PASS  Grid focus and row inspector across narrow and wide layouts", flush=True)

    t.click("? Help")
    t.expect("Keyboard shortcuts", "› Results", "Help · Demo")
    t.click("Files")
    t.expect("› Files", "Ctrl+O", "Save as ›")
    t.click("General")
    t.expect("› General", "Quit ›")
    t.click("Quit ›")
    restored(t, before)


def restored(t, before):
    t.expect("terminal-restored", absent=("SIMULATED",))
    if modes(t) != before:
        raise RuntimeError("Rex screen, cursor, mouse, paste or input modes changed on exit")
    t.send("done\r")
    if t.child.wait(timeout=10):
        raise RuntimeError("Terminal check failed")
    print("PASS  Original screen, cursor, mouse, paste, input modes and stty settings", flush=True)


def prepare_guide():
    folder = ROOT / "target" / "mouse-guide"
    folder.mkdir(parents=True, exist_ok=True)
    shutil.copy(test_binary("bin", "radverk"), folder / "mouse-test")
    runner = folder / "run.sh"
    shutil.copy(ROOT / "scripts" / "mouse-guide.sh", runner)
    runner.chmod(0o755)
    archive = folder.parent / f"radverk-mouse-guide-{platform.machine()}.zip"
    with ZipFile(archive, "w", ZIP_DEFLATED) as package:
        for file in (runner, folder / "mouse-test"):
            package.write(file, f"radverk-mouse-guide/{file.name}")
    print(f"Physical mouse check ready in {folder} and {archive}", flush=True)
    return runner


def replay(t, minimum=False):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("OFFLINE | 1/23", "Connections", "Erik", "Dahl")
    x, y = t.position("Erik")
    end_x, end_y = t.position("Dahl")
    t.send(f"\x1b[<0;{x};{y}M")
    t.expect("Connections", "y Copy")
    t.send(f"\x1b[<32;{end_x};{end_y}M\x1b[<0;{end_x};{end_y}m")
    t.expect("2/23 Resize", absent=("Connections",))
    width, height = (100, 30) if minimum else (120, 34)
    t.resize(width, height)
    t.expect("Check selection", "Erik", "Dahl")
    t.send("\r")

    # Each step accepts only the indicated hit target, including while
    # dragging through other panels. A click alone must not pass a drag.
    t.expect("3/23 Drag", "Connections")
    t.click("Run F5")
    side = t.position("[4] Query")[0] - 4
    query = t.position("[5] Results")[1] - 1
    queries = t.position("[3] Queries")[1]
    t.send(f"\x1b[<0;{side};12M\x1b[<0;{side};12m")
    t.expect("3/23 Drag", absent=("Confirm SQL",))
    drags = [(side, 12, side + 8, 12), (width - 5, query, width - 5, query + 3),
             (8, 6, 8, 8), (12, queries, 12, queries - 2)]
    for n, (x, y, u, v) in enumerate(drags, 3):
        t.expect(f"{n}/23 Drag")
        t.send(f"\x1b[<0;{x};{y}M\x1b[<32;{u};{v}M\x1b[<0;{u};{v}m")
    t.expect("7/23 Click", "z Maximize")
    t.click("z Maximize")
    t.expect("8/23 Check", "z Restore", "[5] Results", absent=("Connections",))
    t.click("z Restore")
    t.expect("9/23 Click", "d Compare", absent=("LIVE SQL",))
    t.click("d Compare")
    t.expect("10/23 Click", "Choose result B", "Result 2")
    t.click("Enter Keys")
    t.expect("11/23 Check", "[x]  Id")
    t.click("Enter Compare")
    t.expect("12/23 Click", "Changed 1", "Id=1")
    t.click("Id=1")
    t.expect("13/23 Check", "Row details", "A   7", "B   9")
    t.click("q Close")
    t.expect("14/23 Click", "dbo.Report", "s Script as")
    t.click("s Script as")
    t.expect("15/23 Click", "d  DROP")
    t.click("d  DROP")
    t.expect("16/23 Check", "DROP PROCEDURE [dbo].[Report];", absent=("Confirm SQL",))
    t.click("DROP PROCEDURE")

    first = "SELECT 907 AS Chosen;"
    last = "SELECT 908 AS Tail;"
    target = ("Confirm SQL · PROD", "PROD · fixture · 127.0.0.1:1433 / radverk_test")
    t.expect("17/23 Click", "Run F5", first, absent=("LIVE SQL",))
    t.click("Run F5")
    t.expect("18/23 Check", *target, "Entire script", first)
    t.click(" End ")
    t.expect("19/23 Check", *target, last)
    t.click("Esc  Cancel")
    t.expect("20/23 Drag", first, "Connections", absent=("Confirm SQL",))
    t.select_sql(first)
    t.expect("21/23 Resize", "Run selection F5")
    t.resize(80, 24)
    t.expect("Check selection", "Run selection F5", "INSERT")
    t.send("\r")
    t.expect("22/23 Click", "Run selection F5")
    t.click("Run selection F5")
    t.expect("23/23 Check", *target, "Selection from line 1, column 1", first,
             absent=(last, "Entire script", "LIVE SQL"))
    t.click("y  Run SQL")
    t.expect(f"Windows: 80x24 -> {width}x{height} -> 80x24", "PASS  Offline mouse steps and stty")
    restored(t, before)
    print("PASS  Automated replay of the offline mouse guide", flush=True)


def cancel_guide(t):
    t.expect("terminal-ready")
    before = modes(t)
    t.resize(80, 24)
    t.send("\r")
    t.expect("OFFLINE | 1/23")
    t.send("\x1b")
    t.expect("Mouse check incomplete", absent=("PASS  Offline",))
    restored(t, before)
    print("PASS  Escape aborts the guide without reporting a pass", flush=True)


def run_in_rex(binary, scenario, expected_status=0):
    with tempfile.TemporaryDirectory(prefix="radverk-terminal-") as home:
        label = "radverk-terminal-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", home, "--shell=none", "--", "/usr/bin/env",
                         f"HOME={home}", f"RADVERK_CONFIG_DIR={home}/.config/radverk",
                         "/bin/sh", "-c", SHELL, "terminal-check", binary,
                         str(expected_status)) as (block, child):
            t = Terminal(block, child)
            try:
                scenario(t)
            except BaseException:
                print(t.screen, file=sys.stderr)
                raise


def check_store_comparison(binary):
    label = "radverk-store-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::store::interactive_store") as (block, child):
        t = Terminal(block, child)
        t.resize(80, 24)
        t.expect("Top 50 by A", "Analytics / Shop", "+200.0%", "-25.0%", "1 / 10")
        t.send("\x1b[B")
        t.expect("2 / 10")
        t.click("Esc Close")
        t.expect("Ctrl+P Commands", absent=("Top 50 by A",))
        t.send("\x1b")
        t.expect("Ctrl+P Commands")
        t.send("q")
        if child.wait(timeout=8):
            raise RuntimeError("Query Store replay failed")
        print("PASS  Query Store comparison with missing and changing values at 80x24", flush=True)


def check_preview_choices(binary):
    label = "radverk-choices-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::paging::interactive_choices") as pair:
        t = Terminal(*pair)
        t.resize(80, 24)
        t.expect("LIVE SQL", "Table preview")
        t.send("f")
        t.expect("Server filter", "Equals", "Value")
        t.click("◀")
        t.expect("No value needed")
        t.click("▶")
        t.expect("Value", absent=("No value needed",))
        t.send("\x1b")
        t.expect("Table preview", absent=("Filters · AND",))
        t.send("2c")
        t.expect("[CSV]", absent=("Delimiter",))
        t.click("[CSV]")
        t.expect("Delimiter", "◀  Comma (,)  ▶")
        t.click("◀")
        t.expect("◀  Pipe (|)  ▶")
        t.click("▶")
        t.expect("◀  Comma (,)  ▶")
        t.send("\x1b")
        t.expect("LIVE SQL", absent=("Delimiter",))
        t.send("q")
        assert t.child.wait(timeout=10) == 0
    print("PASS  Server filter and CSV delimiter arrows wrap in both directions", flush=True)


def check_plan_tree(binary):
    label = "radverk-plan-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::plan::interactive_plan") as (block, child):
        t = Terminal(block, child)
        try:
            t.resize(80, 24)
            t.expect("t Tree", "1/2")
            t.send("t")
            t.expect("Actual plan · Tree", "Statement 1/2", "!~", "Nested Loops")
            t.click("h Highest cost")
            t.expect("Depth 2")
            t.click("Nested Loops")
            t.expect("Depth 1", "Row 2/4")
            t.click("← Fold")
            t.expect("Row 2/2", absent=("Index Seek",))
            t.send("\x1b[C")
            t.expect("Row 2/4", "Index Seek")
            t.send("\x1b[B\x1b[B")
            t.expect("Row 4/4", "Object  [dbo].[Items]")
            t.send("\r")
            t.expect("Operator details · Index Seek", "NodeId")
            t.send("\x1b")
            t.expect("Row 4/4", "Esc Grid")
            t.click("] Next")
            t.expect("Statement 2/2", "Constant Scan")
            t.send("[")
            t.expect("Statement 1/2", "Nested Loops")
            t.click("c Compare")
            t.expect("Choose baseline A", "Tab 2 · Actual · R2 S2", "No SQL runs")
            t.send("\r")
            t.expect("Choose comparison B", "Statement 3 / 4")
            t.click("Enter Compare")
            t.expect("Differences", "Nested Loops", "Hash Match", "Added", "Changed")
            t.click("s Swap")
            t.expect("Removed")
            t.click("s Swap")
            t.expect("Added", "Changed")
            t.click("Index Scan")
            t.expect("PK_Orders", "IX_Orders_Date", "−25990")
            t.click("Enter Details")
            t.expect("A · Index Scan", "PK_Orders")
            t.click("→ B Comparison")
            t.expect("B · Index Seek", "IX_Orders_Date")
            t.send("\x1b[D")
            t.expect("A · Index Scan")
            t.click("Esc Differences")
            t.expect("Esc Plans")
            t.click("Esc Plans")
            t.expect("Choose comparison B")
            t.click("Esc Baseline")
            t.expect("Choose baseline A", "Esc Back")
            t.click("Esc Back")
            t.expect("Esc Grid", "Statement 1/2")
            t.click("Esc Grid")
            t.expect("1/2", "Id", absent=("Statement 1/2",))
            t.send("q")
            if child.wait(timeout=8):
                raise RuntimeError("Plan replay failed")
            print("PASS  Execution tree, comparison, operator details and statements at 80x24", flush=True)
        except BaseException:
            print(t.screen, file=sys.stderr)
            raise


def check_profile_save_errors(binary):
    if not sys.platform.startswith("linux"):
        return
    import fcntl

    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="save-") as home:
        root = Path(home)
        config = root / "config.toml"
        label = "radverk-save-" + secrets.token_hex(4)
        with rex_session(label, "--cwd", home, "--shell=none", "--", "/usr/bin/env",
                         f"RADVERK_CONFIG_DIR={home}", f"DBUS_SESSION_BUS_ADDRESS=unix:path={home}/missing",
                         binary) as pair:
            t = Terminal(*pair)
            t.resize(80, 24)
            t.expect("Try the demo")
            t.send("d")
            t.expect("SIMULATED")
            t.send("1p")
            t.expect("a Add")
            t.click("a Add")
            t.expect("F4 Advanced")
            marker = "synthetic-" + secrets.token_hex(8)
            t.send("lab\t\tsql.example.test\t\tSample\treader\t")
            t.paste(marker)
            t.click("Password storage")
            t.expect("Secret Service", "••••••••", absent=(marker,))
            t.send("\x13")
            t.expect("Save connection profile", "y  Save")
            t.send("y")
            t.expect("Profile not saved", "Secret Service", "Enter Retry", "S Session only",
                     absent=(marker,))
            t.click("S Session only")
            t.expect("Save connection profile", "memory until exit", "y  Save")
            assert not config.exists()
            t.send("y")
            t.expect("Profile saved.", "lab")
            before = config.read_bytes()
            assert marker.encode() not in before and b"secret_service = true" not in before
            t.send("e")
            t.expect("Edit connection profile")
            t.send("2\x13")
            t.expect("Save connection profile", "lab2", "y  Save")
            with (root / "config.lock").open("a") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                t.send("y")
                t.expect("Profile not saved", "File is locked.", "Enter Retry",
                         absent=("Session only", marker))
                assert config.read_bytes() == before
            t.click("Enter Retry")
            t.expect("Profile saved.", "lab2")
            after = config.read_bytes()
            assert after.count(b"[[profiles]]") == 1 and marker.encode() not in after
            t.send("\x1b")
            t.expect("SIMULATED", absent=("Connection profiles",))
            t.send("q")
            assert t.child.wait(timeout=10) == 0
    print("PASS  Secret Service fallback, explicit review and locked settings retry", flush=True)


def check_profile_picker(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="picker-") as home:
        root = Path(home)
        config = root / "config.toml"
        config.write_text("".join(
            f'[[profiles]]\nid = "cee10975-21db-47b2-baef-dccb35a4ba8{i}"\n'
            f'name = "{name}"\nenvironment = "{env}"\ngroup = ""\n'
            f'host = "sql.example.test"\nport = 1433\ndatabase = "{db}"\nkerberos = true\n'
            for i, (name, env, db) in enumerate([("lab", "DEV", "Shop"), ("archive", "PROD", "Records")])))
        # An empty ticket cache prevents real logins. Seed the saved file tab
        # through a direct launch, then reopen it from both picker entry points.
        sql = root / "restore.sql"
        sql.write_text("SELECT 102;")
        for mode in ("direct", "keyboard", "mouse", "demo-keyboard", "demo-mouse"):
            args = ["lab", "--file", str(sql)] if mode == "direct" else []
            label = "radverk-picker-" + secrets.token_hex(4)
            with rex_session(label, "--cwd", home, "--shell=none", "--", "/usr/bin/env",
                             f"RADVERK_CONFIG_DIR={home}", f"KRB5CCNAME=FILE:{root / 'missing'}",
                             binary, *args) as pair:
                t = Terminal(*pair)
                t.resize(80, 24)
                if not args:
                    t.expect("Open a saved profile", "PROD", "archive", "sql.example.test:1433",
                             "Records", "DEV / Shop", "a Add", "i Import", "Try the demo", "q Quit", absent=("SIMULATED",))
                    mouse = mode.endswith("mouse")
                    if mode.startswith("demo"):
                        if mouse:
                            t.click("Try the demo")
                        else:
                            t.send("d")
                        t.expect("SIMULATED", "c Connect")
                        t.send(F5)
                        t.send("h")
                        t.expect("Query history", "1 / 1")
                        t.send("\x1b")
                        t.expect("c Connect", absent=("Query history",))
                        if mouse:
                            t.click("c Connect")
                        else:
                            t.send("c")
                        t.expect("Open a saved profile", "lab")
                    if mouse:
                        x, y = t.position("lab")
                        t.send(f"\x1b[<2;{x};{y}M\x1b[<2;{x};{y}m")
                        t.expect("Profile actions", "DEV · lab")
                        t.click("Preview saved tabs")
                    else:
                        t.send("\x1b[B")
                        t.expect("DEV / Shop", "F2 Saved tabs")
                        t.send("\x1bOQ")
                    t.expect("Saved query tabs", "restore.sql", "Shop", "No login or SQL",
                             absent=("LIVE SQL", "SELECT 102"))
                    if mouse:
                        t.click("Esc Back")
                    else:
                        t.send("\x1b")
                    t.expect("DEV / Shop", "Enter Open")
                    if mouse:
                        t.click("Enter Open")
                    else:
                        t.send("\r")
                t.expect("LIVE SQL", "DEV / Shop", "SELECT 102", absent=("active.sql", "SIMULATED"))
                t.send("h")
                t.expect("Query history", "No queries yet")
                t.send("\x1b")
                t.expect("LIVE SQL", absent=("Query history",))
                t.send("q")
                if t.child.wait(timeout=10):
                    raise RuntimeError("Profile picker failed to exit")
    print("PASS  Saved profile picker, demo handoff, workspace restoration and private history", flush=True)


def check_connection_groups(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="groups-") as home:
        config = Path(home) / "config.toml"
        profiles = [("local", "LOCAL", ""), ("orders", "PROD", "West"),
                    ("archive", "DEV", "West/Archive")]
        config.write_text("".join(
            f'[[profiles]]\nid = "cee10975-21db-47b2-baef-dccb35a4ba8{i}"\n'
            f'name = "{name}"\nenvironment = "{env}"\ngroup = "{group}"\n'
            'host = "sql.example.test"\nport = 1433\ndatabase = "Shop"\nuser = "reader"\n'
            for i, (name, env, group) in enumerate(profiles)) + 'color = "A78BFA"\n')
        for restart in (False, True):
            label = "radverk-groups-" + secrets.token_hex(4)
            with rex_session(label, "--shell=none", "--env", f"RADVERK_CONFIG_DIR={home}",
                             "--", binary, "--nocapture", "--ignored", "--exact",
                             "tests::profiles::interactive_groups") as (block, child):
                t = Terminal(block, child)
                try:
                    t.resize(80, 24)
                    t.expect("PROD / Shop", "Connections")
                    if not restart:
                        t.expect("LOCAL local", "▾ West", "PROD  orders")
                        t.click("▾ West")
                        t.expect("▸ West", "g Edit group", absent=("Unexpected connection",))
                        t.click("g Edit group")
                        t.expect("Edit connection group", "Editing   West")
                        t.send("\x15North\t18BFAA\x13")
                        t.expect("Save connection group", "North", "2 (including", "y  Save")
                        t.click("y  Save")
                        t.expect("Group saved.", "North")
                        t.send("p")
                        t.expect("Connection profiles", "e Edit")
                        t.send("e")
                        t.expect("Edit connection profile", "North")
                        t.click("Group")
                        t.send("/Live\x13")
                        t.expect("Save connection profile", "North/Live", "y  Save")
                        t.send("y")
                        t.expect("Profile saved.", "North/Live")
                        t.send("\x1b")
                        t.expect("▾ Live", "PROD / Shop")
                        t.send("\x1b[D")
                        t.expect("g Edit group")
                        t.send("\r")
                        t.expect("▸ Live")
                    else:
                        t.expect("▸ Live", "Restored", absent=("West",))
                        t.click("▸ Live")
                        t.send("\x1b[B")
                        t.expect("PROD  orders", "Enter Connect", absent=("Unexpected connection",))
                        t.send("z")
                        t.expect("▾ North", "▾ Archive", "▾ Live", "LOCAL local", "DEV   archive")
                        t.click("LOCAL local")
                        t.expect("› LOCAL local", "Disconnected", "i Info",
                                 absent=("Unexpected connection",))
                        t.click("i Info")
                        t.expect("Active SQL tab", "PROD / Shop", "LOCAL / Shop", "SQL password",
                                 absent=("Unexpected connection",))
                        t.send_key("escape")
                        t.expect("› LOCAL local", absent=("Active SQL tab",))
                        t.send("z")
                        t.expect("PROD / Shop", "n New", absent=("Unexpected connection",))
                        t.click("n New")
                        t.expect("INSERT", "LOCAL / Shop", absent=("Unexpected connection",))
                        t.send_key("escape")
                        t.expect("LOCAL / Shop", absent=("INSERT",))
                    t.send("q")
                    if child.wait(timeout=8):
                        raise RuntimeError("Connection group replay failed")
                except BaseException:
                    print(t.screen, file=sys.stderr)
                    raise
        print("PASS  Nested groups, color, rename, profile move, collapse and restart", flush=True)


def check_quick_queries(binary):
    label = "radverk-quick-queries-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::library::interactive_quick_queries") as (block, child):
        t = Terminal(block, child)
        try:
            t.resize(100, 26)
            t.expect("Operations", "Ctrl+P Commands")
            t.send(" ")
            t.expect("Quick Queries", "Run on   PROD · Northwind / Operations",
                     "1   Active sessions.sql", "5   Recent orders.sql", "Enter Run")
            t.send("/sessions")
            t.expect("Active sessions.sql", "SELECT 26 AS Sessions;", absent=("Recent orders.sql",))
            t.click("F4 Number")
            t.expect("F4 Recent", "SELECT 26 AS Sessions;")
            t.click("Esc Cancel")
            t.expect("Ctrl+P Commands", absent=("Quick Queries",))
            t.send("\x1bOR")
            t.expect("Active sessions.sql", "Ctrl+K Quick Queries")
            t.click("Ctrl+K Quick Queries")
            t.expect("Run on", "PROD · Northwind / Operations", "Space 1", "Current", "Space 9")
            t.resize(80, 24)
            t.expect("Blocking queries.sql", "Enter Save", "Ctrl+R Remove")
            t.send(F5)
            t.expect("Reserved", absent=("Confirm SQL",))
            t.click("Space 2")
            t.expect("already assigned", absent=("Enter Save",))
            t.click("Space 4")
            t.expect("Space 4  →  Active sessions.sql")
            t.click("Enter Save")
            t.expect("Shortcut saved.", "Space 4", absent=("Space 1",))
            t.send("\x1b")
            t.expect("Ctrl+P Commands", absent=("SQL library",))
            t.send(" 4")
            t.expect("Confirm SQL · PROD", "Operations", "SELECT 26 AS Sessions;")
            t.send("\x1b")
            t.expect("Ctrl+P Commands", absent=("Confirm SQL",))
            t.send(" ")
            t.expect("Quick Queries", "2   Blocking queries.sql", "Enter Run")
            t.click("Blocking queries.sql")
            t.expect("Confirm SQL · PROD", "SELECT 0 AS Blocked;")
            t.send("\x1b")
            t.expect("Ctrl+P Commands", absent=("Confirm SQL",))
            t.send("\x17")
            t.expect("SELECT 26 AS Sessions;", absent=("Confirm SQL",))
            t.send("\x10quick query")
            t.expect("Quick Query · Active sessions.sql", "Run on   PROD", "Space 4")
            t.send("\x1b")
            t.expect("Ctrl+P Commands", absent=("Command palette",))
            t.send("\x1bOR")
            t.expect("Ctrl+K Quick Queries")
            t.send("\x0b")
            t.expect("Current", "Ctrl+R Remove")
            t.click("Ctrl+R Remove")
            t.expect("Shortcut removed.", "Active sessions.sql", absent=("Space 4",))
            t.click("Esc Close")
            t.expect("Ctrl+P Commands", absent=("SQL library",))
            t.send("q")
            if child.wait(timeout=10):
                raise RuntimeError("Quick Query replay failed")
            print("PASS  Quick Query assignment, conflict, palette, PROD cancellation and removal", flush=True)
        except BaseException:
            print(t.screen, file=sys.stderr)
            raise


def check_object_search(binary):
    label = "radverk-object-search-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::object_search::interactive") as (block, child):
        t = Terminal(block, child)
        try:
            t.resize(80, 24)
            t.expect("Objects", "dbo.AccountLog")
            t.click("/ Find")
            t.send("accounts")
            t.expect("Find object", "1 of 2", "dbo.Accounts", "Column / parameter")
            x, y = t.position("Accounts")
            t.send(f"\x1b[<65;{x};{y}M")
            t.expect("2 of 2", "report.Accounts")
            t.click("Schema")
            t.paste("report")
            t.expect("1 of 1", "report.Accounts")
            t.click("Type All")
            t.expect("No matches", "Type Table")
            t.click("Type Table")
            t.expect("1 of 1", "Type View")
            t.click("Enter Reveal")
            t.expect("report.Accounts", absent=("Find object",))
            t.send("/field23\r")
            t.expect("dbo.Accounts", "› Field23", absent=("Find object",))
            t.send("/owner")
            t.expect("1 of 4", "report.Accounts · Owner")
            t.click("Esc Cancel")
            t.expect("› Field23", absent=("Find object",))
            t.send("q")
            if child.wait(timeout=10):
                raise RuntimeError("Object search replay failed")
            print("PASS  Object search, filters, wheel, late columns and cancel at 80x24", flush=True)
        except BaseException:
            print(t.screen, file=sys.stderr)
            raise


def check_shortcuts(binary):
    label = "radverk-shortcuts-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::shortcuts::interactive") as (block, child):
        t = Terminal(block, child)
        try:
            t.resize(80, 24)
            t.expect("Keyboard shortcuts", "› Databases", "Compare schema", "Live Profiler")
            t.click("Search all shortcuts")
            t.expect("Matches", "Ctrl+U  Clear")
            t.send("m")
            t.expect("Compare schema", "Toggle messages", absent=("Import BACPAC",))
            t.send("\x15")
            t.paste("IMPORT BACPAC")
            t.expect("Import BACPAC", "Matches", absent=("Toggle messages",))
            t.click("Esc  Back")
            t.expect("› Databases", "Database backup")
            x, y = t.position("Compare schema")
            t.send(f"\x1b[<65;{x};{y}M")
            t.expect("Publish a trusted DACPAC", "Query Store history", "↑ ↓  Scroll")
            t.send(f"\x1b[<65;{x};{y}M")
            t.expect("Toggle disconnect", "↑ ↓  Scroll")
            t.click("SQL Editor")
            t.expect("› SQL Editor", "PROD requires confirmation")
            t.resize(120, 34)
            t.expect("Ctrl+Space", "Undo", "Redo")
            t.send("/ctrl+g")
            t.expect("Matches", "Save SQL as a new file")
            t.send("\x1b")
            t.expect("› SQL Editor", "Esc  Close")
            t.click("Esc  Close")
            t.expect("i Import BACPAC", "d Back", absent=("Keyboard shortcuts",))
            t.send("q")
            if child.wait(timeout=10):
                raise RuntimeError("Shortcut replay failed")
            print("PASS  Shortcut context, search, clicks, wheel and resize", flush=True)
        except BaseException:
            print(t.screen, file=sys.stderr)
            raise


def check_activity(binary):
    label = "radverk-activity-" + secrets.token_hex(4)
    with rex_session(label, "--shell=none", "--", binary, "--nocapture", "--ignored",
                     "--exact", "tests::activity::interactive") as (block, child):
        t = Terminal(block, child)
        try:
            t.resize(80, 24)
            t.expect("Importing schema and data", "Activity", "● LIVE", "Sample0", "15m", absent=("Starting import",))
            x, y = t.position("Sample0")
            t.send(f"\x1b[<64;{x};{y}M")
            t.expect("Paused")
            t.send("\x1b[H")
            t.expect("Starting import", "00:00:00")
            t.resize(120, 34)
            t.expect("Paused", "Starting import", "Sample010")
            t.click("End  Follow")
            t.expect("● LIVE", "Process table", absent=("Starting import",))
            t.click("↑ PgUp")
            t.expect("Paused")
            t.send("\x1b[F")
            t.expect("● LIVE")
            t.click("m Minimize")
            t.expect("BACPAC job", absent=("F6  Cancel import",))
            t.click("BACPAC job")
            t.expect("F6  Cancel import", "● LIVE")
            t.click("F6  Cancel import")
            t.expect("Finished", "Import cancelled", "Cancellation requested")
            t.send("\x1b[H")
            t.expect("Starting import", "Enter  Close")
            t.click("Enter  Close")
            t.send("q")
            if child.wait(timeout=10):
                raise RuntimeError("Activity replay failed")
            print("PASS  Activity follow, wheel, resize, keyboard, cancellation and history", flush=True)
        except BaseException:
            print(t.screen, file=sys.stderr)
            raise


def check_local_history(binary):
    with tempfile.TemporaryDirectory(prefix="radverk-history-") as temp:
        root = Path(temp).resolve()
        saved = root / "history" / "demo.json"
        for step in ("default", "save", "private", "clear", "verify"):
            local = step in ("save", "clear", "verify")
            options = ["--local-history"] if local else []
            label = "radverk-history-" + secrets.token_hex(4)
            with rex_session(label, "--cwd", root, "--shell=none", "--env", f"HOME={root}",
                             "--env", f"RADVERK_CONFIG_DIR={root}", "--", binary, *options) as (block, child):
                t = Terminal(block, child)
                try:
                    t.resize(80, 24)
                    if not local:
                        t.expect("Try the demo")
                        t.send("d")
                    t.expect("SIMULATED")
                    if step in ("default", "save"):
                        t.send(F5 + F5)
                    t.send("h")
                    t.expect("Query history", "Local · Demo only" if local else "This session")
                    if step in ("private", "verify"):
                        t.expect("No queries yet")
                    else:
                        t.expect("1 / 1", "×2 Simulated", "F2 Expand", "Local time", "Duration", "DEV / Demo")
                        if step == "clear":
                            t.click("F2 Expand")
                        else:
                            t.send("\x1bOQ")  # F2
                        t.expect("1 / 2", "F2 Group", absent=("×2 Simulated",))
                    if step == "clear":
                        t.send("\x1b[<65;20;10M")
                        t.expect("2 / 2")
                        t.paste("users dev")
                        t.expect("1 / 2", "users dev▏")
                        t.click("Ctrl+X Clear all")
                        t.expect("including hidden entries", "y  Clear all")
                        t.send("\r")
                        t.expect("1 / 2", "users dev▏")
                        t.send("\x18")  # Ctrl+X
                        t.expect("y  Clear all")
                        t.click("y  Clear all")
                        t.expect("Query history cleared")
                    else:
                        t.click("Esc  Close")
                    t.send("q")
                    if child.wait(timeout=8):
                        raise RuntimeError("History demo failed to exit")
                except Exception:
                    print(t.screen, file=sys.stderr)
                    raise
            if step == "default" and saved.parent.exists():
                raise RuntimeError("Unexpected history directory")
            if step != "default":
                expected = 2 if step in ("save", "private") else 0
                if len(json.loads(saved.read_text())) != expected:
                    raise RuntimeError("Unexpected local history count")
    print("PASS  History opt-in, restart, private session, wheel and confirmed clearing", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--installed-demo", type=Path, metavar="BINARY",
                       help="only check the demo in a trusted installed executable")
    group.add_argument("--prepare", action="store_true", help="only build the portable mouse guide")
    args = parser.parse_args()
    if args.installed_demo:
        binary = args.installed_demo.resolve(strict=True)
        bundled = (binary.parent.parent / "libexec/radverk").is_dir()
        run_in_rex(binary, lambda t: check(t, bundled))
        if bundled:
            run_in_rex(binary, check_sql_review)
        return
    runner = prepare_guide()
    if not args.prepare:
        binary = build_release()
        fixture = runner.parent / "mouse-test"
        # Each replay owns its session. Report every failing scenario in one CI run.
        scenarios = [
            lambda: run_in_rex(binary, check),
            lambda: run_in_rex(binary, check_editor),
            lambda: run_in_rex(binary, check_reviewed_edits),
            lambda: run_in_rex(binary, check_choice_arrows),
            lambda: check_sql_files(binary),
            lambda: check_save_all_retry(binary),
            lambda: check_selection_export_retry(binary),
            lambda: check_sql_literal(binary),
            lambda: check_local_history(binary),
            lambda: check_profile_picker(binary),
            lambda: check_profile_save_errors(binary),
            lambda: run_in_rex(runner, replay),
            lambda: run_in_rex(runner, lambda t: replay(t, minimum=True)),
            lambda: run_in_rex(runner, cancel_guide, expected_status=101),
        ]
        failures = []
        for scenario in scenarios + [
            lambda fn=fn: fn(fixture) for fn in (
                check_activity, check_shortcuts, check_object_search, check_quick_queries,
                check_connection_groups, check_plan_tree, check_store_comparison, check_preview_choices,
            )
        ]:
            try:
                with record_errors():
                    scenario()
            except Exception as error:
                if not HEADLESS:
                    raise
                failures.append(error)
        if failures:
            raise RuntimeError(f"{len(failures)} terminal scenarios failed") from failures[0]


if __name__ == "__main__":
    main()
