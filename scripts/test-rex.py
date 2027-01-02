"""Drive Radverk through Rex against the disposable SQL Server fixture."""
from contextlib import contextmanager
import csv
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
import uuid
from xml.etree import ElementTree
from zipfile import ZipFile

from rex_terminal import F5, HEADLESS, REX, Terminal, rex_session

ROOT = Path(__file__).resolve().parents[1]
RIGHT = "\x1b[C"
UP = "\x1b[A"


@contextmanager
def timed(action):
    start = time.monotonic()
    try:
        yield
    finally:
        print(f"TIMING  Rex {action} {(time.monotonic() - start) * 1000:.0f} ms", flush=True)


class FixtureTerminal(Terminal):
    def preview(self, table, double=False):
        self.send(f"2/{table}\r")
        self.expect("Objects", "dbo." + table, absent=("Find object",))
        if double:
            self.click("dbo." + table, double=True)
        else:
            self.send("v")
        self.expect("PROD / radverk_test", "Table preview", "SELECT TOP (100)",
                    "FROM [dbo].[" + table.replace("]", "]]") + "]",
                    absent=("Confirm SQL", "Reading…"))

    def probe(self, value):
        self.expect("Table preview", "value", "FROM [dbo].[Probe]")
        if not re.search(rf"│\s*1\s+1\s*│\s*{value}\s*│", self.screen):
            raise RuntimeError(f"Expected Probe row 1 to contain {value}")

    def review(self, old, new):
        self.send("e")
        self.expect("Edit cell", f'Old   "{old}"', "Enter  Review")
        self.click("Clear")
        self.send(new)
        self.expect(f"New   {new}▏")
        self.click("Enter  Review")
        self.expect("Confirm cell update", "PROD · fixture", "/ radverk_test",
                    f'Old   "{old}"', f'New   "{new}"', "y  Update")


def check_selection(t):
    # The initial object checks need full table names, even in a small Rex window.
    t.resize(120, 34)
    t.expect("DEV / radverk_test", "SELECT 1 AS First;", "LIVE SQL", timeout=480, interval=0.5)
    t.send(F5)
    t.expect("Done", "1/2", "First")
    t.send("5]")
    t.expect("2/2", "Second")
    t.click("Messages")
    t.expect("2 result sets", "Ready", "· Script")
    t.click("Results")
    t.expect("2/2", "Second", absent=("· Script",))
    t.select_sql("SELECT 1 AS First;")
    t.expect("Run selection F5")
    if "Panels" in t.screen:
        t.click("Panels")
    t.expect("Connections", "PROD")
    t.click("PROD")
    t.expect("› PROD", "dbo.", "DEV / radverk_test", "Run selection F5")
    # The sidebar selection moves, but the query's target dot must stay on DEV.
    if not re.search(r"│ +DEV +fixture +✓●│", t.screen):
        raise RuntimeError("Selecting PROD moved the active query off DEV")
    t.send("4" + F5)
    t.expect("DEV / radverk_test", "Done", "First", absent=("2/2", "1/2", "Confirm SQL"))
    t.click("Run selection F5")
    t.send("5m")
    t.expect("DEV / radverk_test", "1 result set", "· Selection", absent=("Confirm SQL",))
    t.send("h")
    t.expect("Query history", "1 / 2", "×2 Done", "DEV · fixture", "F2 Expand")
    t.click("F2 Expand")
    t.expect("1 / 3", "DEV · fixture", "F2 Group", absent=("×2 Done",))
    t.click("Esc  Close")
    t.expect("· Selection", absent=("Query history",))
    print("PASS  Multiple results, Messages and DEV selection with PROD selected", flush=True)


def check_comparison(t, directory):
    run_file(t, directory / "compare.sql", "SELECT 2 AS [First];\nSELECT 2 AS [First];")
    # Resolve the two-row prompt on PROD before checking database rows and SQL paging.
    t.expect("Done", "1/2", "First", "PROD / radverk_test", "Auto-copy SQL for fixture?")
    t.click("Auto-copy SQL")
    t.expect("K Keep off", "T Enable")
    t.click("K Keep off")
    t.expect("Recovery updated.", "Auto-copy OFF")
    t.send("\x1b")
    t.expect("1/2", "First", absent=("Workspace recovery", "Auto-copy SQL"))
    t.send("5z")
    t.expect("z Restore", "PROD / radverk_test", "Run F5", absent=("[4] Query",))
    t.click("Run F5")
    t.expect("Confirm SQL · PROD", "SELECT 2 AS [First];", "y  Run SQL")
    t.send("\x1b")
    t.expect("z Restore", "1/2", absent=("Confirm SQL",))
    t.click("z Restore")
    t.expect("[4] Query", "1/2", "z Maximize")
    print("PASS  Maximized Results keeps active PROD target and review", flush=True)
    t.send("d")
    t.expect("Choose result B", "A  Tab 2 · Result 1 · PROD", "B  Tab 1 · Result 1 · DEV")
    t.click("Enter Keys")
    t.expect("[x]  First", "Enter Compare")
    t.click("Enter Compare")
    t.expect("Only A 1", "Only B 1", "First=2", "First=1", absent=("Confirm SQL",))
    t.click("Esc Back")
    t.expect("Enter Compare")
    t.click("Esc Back")
    t.expect("Choose result B")
    t.send("\x1b[B\r\r")
    t.expect("B  Tab 2 · Result 2 · PROD", "Same 1", "No differences")
    t.send("q")
    t.expect("1/2", "Done", absent=("Compare data",))
    t.send("\x17")
    t.expect("DEV / radverk_test", "Run selection F5", "Auto-copy SQL for fixture?")
    print("PASS  Comparing DEV and PROD results and two sets of a single script", flush=True)


def check_updates(t):
    t.preview("Probe", double=True)
    t.probe(0)
    t.send("e")
    t.expect("Primary key columns are read only")
    t.send(RIGHT)
    t.expect("e  Edit cell")
    t.review("0", "19")
    t.expect("[id]", "UPDATE [dbo].[Probe]", "[value]=@P2")
    t.send("\r")
    t.expect("Table preview", absent=("Confirm cell update",))
    t.preview("Probe")
    t.probe(0)
    print("PASS  Preview by double-click and v, protected key and cancelled update", flush=True)

    # Hide the primary key. The visible value must still address the
    # original row and column, including after the automatic reload.
    t.send("v ")
    t.expect("1 visible", "Space Show")
    t.send("\x1b")
    t.expect("1 hidden", "e  Edit cell")
    t.review("0", "42")
    t.expect("[id]", "[value]=@P2")
    with timed("update"):
        t.click("y  Update")
        t.expect("Updated and reloaded one row.", "1 hidden", "42")
    t.send("vr\r")
    t.expect("│ value", absent=("1 hidden", "Result columns"))
    t.probe(42)
    t.click("d Compare")
    t.expect("Choose result B", "Page only")
    t.send("\x1b[B\r")
    t.expect("[x]  id", "Enter Compare", "B  Tab 2 · Page 1")
    t.send("\r")
    t.expect("Changed 1", "id=1", "42 → 0")
    t.click("id=1")
    t.expect("Row details", "A   42", "B   0", absent=("Confirm SQL",))
    t.click("q Close")
    t.expect("Table preview", absent=("Row details",))
    t.probe(42)
    print("PASS  Current and stale table snapshots compared without rereading", flush=True)
    t.send(F5)
    t.expect("Confirm SQL · PROD", "SELECT TOP (100)", "FROM [dbo].[Probe]")
    t.send("\r")
    t.expect("Table preview", absent=("Confirm SQL",))
    t.send(F5)
    t.expect("Confirm SQL · PROD")
    t.click("y  Run SQL")
    t.expect("Done", "Read-only grid")
    t.send("e")
    t.expect("Read-only grid. Open a table")
    print("PASS  Confirmed update, PROD confirmation for SELECT and read-only results", flush=True)

    t.send("3" + UP + "\r5")
    t.probe(0)
    t.review("0", "73")
    t.send("y")
    t.expect("Reload required", "Row changed or deleted", "Reload preview")
    t.click("Reload preview")
    t.probe(42)
    print("PASS  Concurrent change rejected and original row reloaded", flush=True)


def check_export(t):
    with tempfile.TemporaryDirectory(prefix="radverk-rex-") as directory:
        for ext in ("csv", "json"):
            path = Path(directory) / f"result.{ext}"
            t.send("x")
            t.expect("Export result", "1 of 1 row · 2 columns")
            t.send(f"\x1b[200~{path}\x1b[201~\r")
            t.expect("Exported 1 row", absent=("Export result",))
            with path.open(encoding="utf-8", newline="") as file:
                if ext == "csv":
                    valid = list(csv.reader(file)) == [["id", "value"], ["1", "42"]]
                else:
                    valid = json.load(file) == [{"id": 1, "value": 42}]
            if not valid:
                raise RuntimeError(f"Unexpected {ext} export")
    print("PASS  CSV and JSON contain the reloaded row", flush=True)


def check_return_to_dev(t):
    t.send("3" + UP + "\r4")
    t.expect("DEV / radverk_test", "SELECT 1 AS First;", "SELECT 2 AS Second;", "Run selection F5")
    print("PASS  DEV script and selection preserved after PROD edits", flush=True)


def check_guards(t):
    for table, reason in [("NoKey", "No primary key"), ("Intercepted", "UPDATE trigger"),
                          ("ReadOnlyTest", "No UPDATE permission")]:
        t.preview(table)
        t.send((RIGHT if table == "ReadOnlyTest" else "") + "e")
        t.expect(reason, absent=("Enter  Review",))
    print("PASS  No primary key, trigger and denied UPDATE", flush=True)

    t.preview("Edit]Test")
    t.click("Second")
    t.expect("e  Edit cell")
    t.review("Second", "Räksmörgås")
    t.expect('[tenant] = "2"', '[id] = "1"', "rowversion", "[rv]=@P4")
    t.click("y  Update")
    t.expect("Updated and reloaded one row.", "Räksmörgås", "First", absent=("Second",))
    t.preview("Edit]Test")
    t.expect("Räksmörgås", "First", absent=("Second",))
    print("PASS  Composite key, rowversion, escaped identifiers and Unicode", flush=True)


def check_query_store(t):
    t.send("/radverk_store\r")
    t.expect("radverk_store", "u Query Store", absent=("Find database",))
    t.click("u Query Store")
    t.expect("READ_WRITE", "avg/run", "COUNT_BIG(*) AS Store", "in progress")
    t.click("COUNT_BIG(*) AS Store")
    t.expect("Waits · capture ON", "Plan ", "StoreFixture", "Tab Next plan")
    t.click("Tab Next plan")
    t.expect("Window A · Plan", "3 runs", absent=("StoreFixture", "Waits · capture"))
    t.click("Shift+Tab Previous")
    t.expect("Waits · capture ON", "StoreFixture")
    t.click("Esc Back")
    t.expect("Tab Rank A/B")
    t.click("l Reads")
    t.expect("avg/run · 8 KiB pages")
    t.send("a")
    t.expect("total · 8 KiB pages")
    t.click("Tab Rank A/B")
    t.expect("No executions in B")
    t.send("\t")
    t.expect("Top 50 by A", "← Older")
    t.click("← Older")
    t.expect("No executions in A", "→ Newer")
    t.send(RIGHT)
    t.expect("in progress", "COUNT_BIG(*) AS Store")
    t.click("Esc Close")
    t.expect("u Query Store", absent=("Top 50",))
    t.send("/radverk_alt\ru")
    t.expect("Query Store OFF", "radverk_alt")
    t.send("\x1b")
    t.expect("u Query Store", absent=("Collection disabled",))
    print("PASS  Query Store ranking, periods, plan detail and disabled capture at 80x24", flush=True)


def check_tree(t):
    t.send("2/summary\r")
    t.expect("P reports.Summary", absent=("Find object",))
    t.click("P reports.Summary")
    t.expect("@limit", "@total", "int OUT")
    t.send("v")
    t.expect("Only tables and views", absent=("Confirm SQL",))
    t.send("/tax\r\r")
    t.expect("F reports.Tax", "@price", "RETURNS")
    t.send("/parent\r")
    # The compact Objects footer omits Keys. Wait for the wider layout before clicking.
    t.resize(120, 34)
    t.expect("reports.Detail", "int FK", "int UQ", "k Keys")
    t.click("k Keys")
    t.expect("Table keys", "FK ", "[parent] → [dbo].[Probe].[id]", "UQ ")
    t.click("Enter  Close")
    t.expect("reports.Detail", absent=("Table keys",))
    print("PASS  Routine metadata, preview guard and key references", flush=True)

    t.expect("i Indexes", "t Triggers", "reports.Detail")
    t.click("i Indexes")
    t.expect("Type to filter", "Table reports.Detail", "[IX_Detail]]Pair]",
             "Keys  [parent] DESC, [code] ASC", "IS NOT NULL", "Include  [parent]", "Disabled")
    t.send("cover")
    t.expect("1 / 3", "IX_DetailCover", "Ctrl+U Clear", absent=("IX_Detail]]Pair",))
    t.click("Ctrl+U Clear")
    t.expect("3 / 3", "IX_Detail]]Pair")
    t.send("\x1b")
    t.expect("t Triggers", absent=("Enter  Close",))
    t.click("t Triggers")
    t.expect("[DetailChanges]", "AFTER INSERT, UPDATE · Disabled", "Table reports.Detail")
    t.click("Enter  Close")
    t.resize(80, 24)
    t.expect("i Indexes", "t Triggers", absent=("Enter  Close",))
    t.send("/emptyview\r\rt")
    t.expect("View dbo.EmptyView", "[ViewInsert]", "INSTEAD OF INSERT · Enabled")
    t.send("\ri")
    t.expect("View dbo.EmptyView", "No visible indexes.")
    t.send("\r/triggered\rt")
    t.expect("[BlockEdit]", "AFTER UPDATE · Enabled")
    t.send("\r/parent\r")
    t.expect("int FK", "int UQ", "PROD / radverk_test", "d DBs", absent=("Enter  Close",))
    print("PASS  Table and view indexes, triggers, filter, enabled and disabled events", flush=True)

    t.click("d DBs")
    t.expect("radverk_alt", "× radverk_hidden")
    t.click("radverk_hidden")
    t.expect("No access", "radverk_alt")
    check_query_store(t)
    with timed("switch to radverk_alt"):
        t.send("/radverk_alt\r\r")
        t.expect("› PROD  radverk_alt", "▸ T dbo.Probe", "PROD / radverk_test",
                 absent=("Find database", "Databases", "Connecting…"))
    t.send("/probe\ri")
    t.expect("radverk_alt · Table dbo.Probe", "UNIQUE constraint", "PRIMARY KEY", "[other] ASC")
    t.send("\rv")
    t.expect("PROD / radverk_alt", "Table preview", "other", "91")
    t.send("3" + UP + "\r5")
    t.expect("PROD / radverk_test", "Räksmörgås", "Table preview")
    print("PASS  Denied access and two databases with independent tabs", flush=True)


def check_editor(t, directory, read_board):
    # The tree is still on radverk_alt while the active tab belongs to radverk_test.
    original = directory / "alternate.sql"
    saved = directory / "primary.sql"
    sql = "SELECT p FROM dbo.Probe AS p;\r\n-- Malmö\t12345 q/?"
    original.write_bytes(sql.encode())
    t.send("\x0f")  # Ctrl+O
    t.expect("Open UTF-8 SQL")
    t.paste(original)
    t.send("\r")
    t.expect("PROD / radverk_alt", "SELECT p FROM", "Malmö    12345", "Ready")
    t.click(" FROM dbo.Probe")
    t.send(".")
    t.expect("SELECT p. FROM", "other", absent=("value",))
    t.click("other")
    t.expect("SELECT p.other FROM")
    t.send("\x1a")  # Ctrl+Z
    t.expect("SELECT p. FROM", absent=("p.other",))
    t.send("\x19")  # Ctrl+Y
    t.expect("SELECT p.other FROM")
    t.send("\x13")  # Ctrl+S
    t.expect("Saved alternate.sql")
    alternate = sql.replace("SELECT p ", "SELECT p.other ")
    if original.read_bytes() != alternate.encode():
        raise RuntimeError("Saved file changed encoding, tabs or CRLF")

    t.send("\x01\x03")  # Ctrl+A, Ctrl+C
    t.expect("Copied", "Run selection F5")
    copied = read_board()
    if copied != alternate:
        raise RuntimeError("Clipboard differs from the selected SQL")
    t.send("\x1b")
    t.expect("Run selection F5", absent=("INSERT",))
    # Submit before the database list has necessarily arrived. A miss must
    # keep Enter in the search dialog instead of opening the first row.
    t.send("2d/radverk_missing\r")
    t.expect("Find database", "radverk_missing", "No matching database")
    t.send("\r")
    t.expect("Find database", "No matching database")
    t.send("\x1b")
    t.expect("Databases", "● radverk_alt", "× radverk_hidden", absent=("Find database",))
    with timed("switch to radverk_test"):
        # At 80x24 the database tools leave only five rows before filtering.
        t.send("/radverk_test\r")
        t.expect("Databases", "○ radverk_test", absent=("Find database",))
        t.send("\r")
        t.expect("dbo.", "PROD / radverk_alt", absent=("Databases",))
    t.send("n")
    t.expect("PROD / radverk_test", "INSERT")
    t.paste(copied)
    t.expect("SELECT p.other FROM", "Malmö    12345 q/?", "INSERT")
    t.select_sql("p.other")
    t.expect("Run selection F5")
    t.send("p.")
    t.expect("SELECT p. FROM", "value", absent=("other",))
    t.send("\x1b[B\t")  # Down then Tab
    t.expect("SELECT p.value FROM")
    t.send("\x07")  # Ctrl+G
    t.expect("Save SQL as")
    t.paste(saved)
    t.send("\r")
    t.expect("Saved primary.sql")
    if saved.read_bytes() != alternate.replace("p.other", "p.value").encode():
        raise RuntimeError("Pasted SQL or accepted column changed during Save As")
    t.send("\x1b")
    t.expect("Ready", absent=("INSERT", "Confirm SQL"))
    print("PASS  UTF-8 files, undo/redo, clipboard and per-database completion", flush=True)


def check_completion(t):
    t.resize(120, 34)
    t.send("n")
    t.expect("INSERT", "PROD / radverk_test")
    t.paste("SELECT p.id FROM dbo.Probe AS p\n")
    t.send("JOIN ")
    t.expect("JOIN reports.Detail")
    t.send("De")
    t.expect("JOIN reports.Detail", "[p].[id] = [Detail].[parent]", absent=("Confirm SQL",))
    t.click("JOIN reports.Detail")
    join = "JOIN [reports].[Detail] ON [p].[id] = [Detail].[parent]"
    t.expect(join, "Ready", absent=("Confirm SQL",))
    t.send("\x1a")
    t.expect("JOIN De", absent=(join,))
    t.send("\x19")
    t.expect(join)
    t.send(F5)
    t.expect("Confirm SQL · PROD", join, "y  Run SQL")
    t.send("y")
    t.expect("Done", "0 rows", "Read-only grid")
    t.send("4\r\x01")
    t.paste("SELECT * FROM reports.Detail d WHERE d")
    t.send(".")
    t.expect("int FK NULL", "int UQ NULL")
    t.send("pa\t")
    t.expect("WHERE d.parent")
    t.send("\x01")
    t.paste("SELECT reports")
    t.send(".")
    t.expect("Tax", "(@price int) → int")
    t.click("(@price int) → int")
    t.send("12")
    t.expect("SELECT reports.[Tax](12)")
    t.send("\x01")
    t.paste("top100")
    t.send_key("ctrl+space")
    t.expect("Snippet", "top100")
    t.send("\tPro")
    t.expect("SELECT TOP (100) * FROM Pro", "dbo.Probe", "Table")
    t.send("\t")
    t.expect("SELECT TOP (100) * FROM [dbo].[Probe]", absent=("Confirm SQL",))
    t.send("\x17")
    t.expect("Discard unsaved SQL?")
    t.send("y")
    t.expect("primary.sql", absent=("Discard unsaved SQL?",))
    print("PASS  Foreign-key JOIN, explicit PROD run, nullable columns, function and snippet", flush=True)


def open_file(t, source, sql):
    source.write_text(sql, encoding="utf-8")
    t.send("\x0f")
    t.expect("Open UTF-8 SQL")
    t.paste(source)
    t.send("\r")
    t.expect(source.name, "PROD / radverk_test", "Ready")
    t.send("\x1b")
    t.expect("Run F5", absent=("INSERT",))


def run_file(t, source, sql):
    open_file(t, source, sql)
    t.send(F5)
    t.expect("Confirm SQL · PROD", "radverk_test", sql.splitlines()[0][:22], "y  Run SQL")
    t.send("y")


def check_grid(t, directory, read_board):
    run_file(t, directory / "results.sql", """SELECT Seq, CAST(n AS decimal(38,2)) AS Amount, Label,
       1 AS SpacerA, 2 AS SpacerB, 3 AS SpacerC, 4 AS SpacerD, 5 AS SpacerE, 6 AS FarEdge
FROM (VALUES (1,10,N'Malmö'), (2,-10,N'Umeå'),
             (3,2,N'Malmö'+NCHAR(9)+N'0123456789abcdef'))
AS data(Seq,n,Label) ORDER BY Seq;""")
    t.expect("Done", "3 rows", "│ Amount", "│ Label", absent=("│ FarEdge",))

    # Resize the first column, then double-click its divider to fit it.
    t.send("5")
    x, y = t.position("│ Amount")
    start = t.screen.splitlines()[y - 1].index("Seq ") + 1
    t.send(f"\x1b[<0;{x};{y}M\x1b[<32;{x+4};{y}M\x1b[<0;{x+4};{y}m")
    t.expect("Seq".ljust(x + 4 - start) + "│ Amount", absent=("Seq ↑",))
    t.click("│ Amount", double=True)
    t.expect("Seq   │ Amount", absent=("Seq ↑",))
    t.click(" Amount ")
    t.expect("Amount ↑", "Local sort", "ORDER BY")
    if not re.search(r"│ *1 +2 *│ +-10\.00 │", t.screen):
        raise RuntimeError("Negative decimal did not sort first")
    t.send("p" + RIGHT + "s")
    t.expect("◆Seq", "Amount ↓")
    if not re.search(r"│ *1 +1 *│ +10\.00 │", t.screen):
        raise RuntimeError("Decimal 10 did not sort ahead of 2")
    t.send("s" + RIGHT + "p" + RIGHT * 7)
    t.expect("◆Seq", "◆Label", "│ FarEdge", absent=("Amount ↑",))
    if not re.search(r"│ *1 +2 *│ Umeå", t.screen):
        raise RuntimeError("Lost row numbers or pinned columns on horizontal scroll")
    t.send("\x1b[D" * 8 + "/Malmö\r")
    t.expect("2/3 rows", "Filter: Malmö", "Amount ↑")
    t.send("\x1b[H" + RIGHT + "y")
    t.expect("Copied")
    if read_board() != "Malmö\t0123456789abcdef":
        raise RuntimeError("Clipped cell or changed Unicode in clipboard")
    t.send("\x1b[D" + "\x1b[1;2C" * 2 + "\x1b[1;2B")
    t.expect("y Copy", absent=("Copied",))
    t.click("y Copy")
    t.expect("Copied")
    if read_board() != '3\t"Malmö\t0123456789abcdef"\t2.00\n1\tMalmö\t10.00':
        raise RuntimeError("TSV differs from filtered rows in pinned display order")
    print("PASS  Resize, fit, decimal sort, two pins, scroll, filter, full cell and TSV", flush=True)


def check_inspector(t, directory, read_board):
    run_file(t, directory / "inspect.sql", """SELECT Payload, Note FROM (VALUES
 (1, N'  [{"city":"Malmö"}]', NULL),
 (2, N'  {"active":true}', N''),
 (3, REPLICATE(CAST(N'line'+NCHAR(10) AS nvarchar(max)),70000)
     + N'LAST' + N'-VALUE', N'NULL')
) AS data(Seq,Payload,Note) ORDER BY Seq;""")
    t.expect("Done", "3 rows", "│ Note")
    x, y = t.position("│    1 ")
    click = f"\x1b[<0;{x+9};{y}M\x1b[<0;{x+9};{y}m"
    t.send(click * 2)
    t.expect("Row detail", "Payload  NVarchar", '"city": "Malmö"', "SQL NULL")
    t.send("y")
    t.expect("Copied")
    if read_board() != '  [{"city":"Malmö"}]':
        raise RuntimeError("Inspector changed original JSON")
    t.send("\x1b[B")
    t.expect('"active": true', '"" (empty string)', absent=("SQL NULL",))
    t.send("\x1b[B")
    t.expect("Row detail", " Top ", " End ", "Payload  NVarchar", absent=("Preparing row",))
    # Middle clipping can also expose the suffix in the grid behind the inspector.
    last_line = "│ LAST-VALUE "
    t.click(" End ")
    t.expect(last_line, '"NULL"')
    t.click(" Top ")
    t.expect("Payload  NVarchar", absent=(last_line,))
    t.send("\x1b[1;3F")  # Alt+End
    t.expect(last_line)
    t.send("\x1b")
    t.expect("3 rows", absent=("Row detail",))
    t.send("\r")
    t.expect("Row detail", " End ")
    t.click(" End ")
    t.expect(last_line)
    _, y = t.position("Row detail")
    x = t.screen.splitlines()[y-1].rindex("×") + 1
    t.send(f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m")
    t.expect("3 rows", absent=("Row detail",))
    t.send("y")
    t.expect("Copied")
    if read_board() != "line\n" * 70000 + "LAST-VALUE":
        raise RuntimeError("Closing the inspector lost the selected cell or truncated its value")
    print("PASS  Inspector, JSON, NULL variants, 70,001 lines and selection after close", flush=True)


def check_production(t, directory):
    t.resize(80, 24)
    first = "SELECT 907 AS Chosen;"
    last = "SELECT 908 AS Tail;"
    sql = first + "\n-- " + "a" * 210 + " wrapped\n"
    sql += "".join(f"-- review row {i:04d} for the PROD dialog\n" for i in range(300))
    open_file(t, directory / "review.sql", sql + last)
    target = ("Confirm SQL · PROD", "PROD · fixture · 127.0.0.1:", "/ radverk_test")
    t.click("Run F5")
    t.expect(*target, "Entire script", "↳ ", "wrapped", "y  Run SQL")
    # A click at the old button location and a typed approval must be
    # ignored while the resize prompt hides the destination and SQL.
    x, y = t.position("y  Run SQL")
    t.resize(79, 24)
    t.expect("Resize to 80 × 24", absent=("Confirm SQL",))
    t.send(f"\x1b[<0;{x};{y}M\x1b[<0;{x};{y}my")
    t.expect("Resize to 80 × 24")
    t.resize(80, 24)
    t.expect(*target, "Entire script", "wrapped", "y  Run SQL")
    t.send("\x1b[<65;30;10M")
    t.expect(*target, "3–", "review row")
    t.send("\x1b[6~")
    t.expect(*target, "Entire script", "review row", absent=("wrapped",))
    t.click(" End ")
    t.expect(*target, last, "Entire script")
    t.send("\x1b[H")
    t.expect(*target, "wrapped", absent=(last,))
    t.send(F5)
    t.paste("y")
    t.expect(*target, "y  Run SQL")
    t.click("Esc  Cancel")
    t.expect("Ready", "Run F5", first, absent=("Confirm SQL",))
    t.select_sql(first)
    t.expect("Run selection F5")
    t.send(F5)
    t.expect(*target, "Selection from line 1, column 1", first, "y  Run SQL", absent=("Entire script",))
    t.click("y  Run SQL")
    t.expect("Done", "Chosen", "Read-only grid", absent=("1/2", "Confirm SQL"))
    if not re.search(r"│\s*1\s+907\s*│", t.screen):
        raise RuntimeError("Expected the selected statement to return 907")
    t.click("Messages")
    t.expect("1 result set", "· Selection")
    print("PASS  PROD resize guard, wheel, pinned target, cancel and approve only the selection", flush=True)


def check_sql_tools(t, directory):
    t.resize(120, 34)
    commented = directory / "comment.sql"
    open_file(t, commented, "select 1 as id -- hi\n,\nN'A\r\nB' as [Payload]")
    t.send("\x1b[18~")
    t.expect("SQL formatted", "SELECT 1 AS id -- hi")
    t.send("\x13")
    t.expect("Saved comment.sql")
    saved = commented.read_bytes()
    if b"SELECT 1 AS id -- hi\n," not in saved or b"N'A\r\nB' AS [Payload]" not in saved:
        raise RuntimeError("Formatting changed a line comment or a literal's line endings")
    t.send("\x17")
    t.expect("LIVE SQL", absent=("comment.sql",))
    source = directory / "tools.sql"
    first = "select N'Malmö; GO' as [a;b];"
    middle = "select  912 as Chosen;"
    last = "select 913 as Tail;"
    sql = f"{first}\n{middle}\n{last}"
    open_file(t, source, sql)
    t.click("F7 Format")
    t.expect("SQL formatted", "SELECT 912 AS Chosen;", "SELECT N'Malmö; GO' AS [a;b];", "Ready")
    t.click("912")
    t.send("\x1a")
    t.expect(middle, first, last)
    t.select_sql(middle)
    t.send("\x1b[18~")  # F7
    t.expect("SQL formatted", first, "SELECT 912 AS Chosen;", last, "Run selection F5")
    t.send("\x13")
    t.expect("Saved tools.sql")
    if source.read_text() != sql.replace(middle, "SELECT 912 AS Chosen;"):
        raise RuntimeError("Formatting changed text outside the selection")
    t.click("912")
    t.expect("F8 Run current")
    t.click("F8 Run current")
    t.expect("Confirm SQL · PROD", "Selection from line 2, column 1", "SELECT 912 AS Chosen;")
    t.send("\x1b")
    t.expect("Run selection F5", "Ready", absent=("Confirm SQL",))
    t.resize(80, 24)
    t.expect("Panels", "912", "Run selection F5")
    t.click("912")
    t.send("\x1b[19~")  # F8
    t.expect("Confirm SQL · PROD", "Selection from line 2, column 1", "y  Run SQL")
    t.click("y  Run SQL")
    t.expect("Done", "Read-only grid", "Chosen", absent=("1/2", "1/3", "Confirm SQL"))
    if not re.search(r"│\s*1\s+912\s*│", t.screen):
        raise RuntimeError("Expected the current statement to return 912")
    t.send("\x1b")
    t.expect("Done", absent=("INSERT",))
    t.click("Messages")
    t.expect("1 result set", "· Selection")
    print("PASS  SQL formatting, selection, undo and PROD current statement by mouse and key", flush=True)


def check_diagnostics(t, directory):
    t.resize(120, 34)
    open_file(t, directory / "plan.sql", "SELECT id, value FROM dbo.Probe WHERE id=1;")
    t.click("F9 Plan")
    t.expect("Estimated plan · PROD", "No execution", "y  Estimate")
    t.send("\r")
    t.expect("Ready", "F9 Plan", absent=("y  Estimate",))
    t.send("\x1b[20~")
    t.expect("y  Estimate")
    t.click("y  Estimate")
    t.expect("Estimated plan", "PhysicalOp", "EstimateRows", "Read-only grid", "t Tree")
    t.click("t Tree")
    t.expect("Estimated plan · Tree", "Statement 1/1", "Est. rows")
    t.send("\x1b[B")
    t.expect("Depth 1", "Probe")
    t.click("Enter Details")
    t.expect("Operator details", "NodeId")
    t.click("Esc Tree")
    t.expect("Esc Grid")
    t.click("Esc Grid")
    t.expect("PhysicalOp", "EstimateRows")
    t.send("\x17")
    t.expect("plan.sql", "Ready", "F10 Profile")
    t.click("F10 Profile")
    t.expect("Query Profiler", "PROD", "Writes can commit", "y  Profile")
    t.send("\x1b")
    t.expect("Ready", absent=("y  Profile",))
    t.resize(80, 24)
    t.send("\x1b[21~")
    t.expect("Query Profiler", "PROD", "y  Profile")
    t.click("y  Profile")
    t.expect("Profiled", "1/2", "value")
    t.send("5]")
    t.expect("2/2", "Rows", "PhysicalOp", "EstimateRows", "t Tree")
    t.send("t")
    t.expect("Actual plan · Tree", "Statement 1/1", "Result 2", "Est. rows", "Actual")
    t.send("\x1b[D")
    t.expect("Row 1/1")
    t.send("\x1b[C\x1b[B")
    t.expect("Depth 1", "Probe")
    t.send("\x1b")
    t.expect("2/2", "PhysicalOp")
    t.resize(120, 40)
    t.expect("Connections", "2/2", "Messages", absent=("Panels",))
    t.click("Messages")
    t.expect("Actual plan", "Batch 1", "logical reads", "CPU time")
    t.send("\x17")
    t.expect("plan.sql", "Ready")
    t.resize(120, 34)
    print("PASS  Estimated plan, profile, actual rows, CPU and logical reads", flush=True)


def check_pages(t):
    t.resize(120, 34)
    t.preview("Odd]Name", double=True)
    t.expect("Page 1", "ORDER BY [id]", "Table preview · 100", "Next ]")
    t.click("Next ]")
    t.expect("Page 2", "OFFSET 100 ROWS", "Table preview · 5", "101")
    t.send("[")
    t.expect("Page 1", "Table preview · 100", absent=("OFFSET 100",))
    t.click("f Server filter")
    t.expect("Server filter · Preview", "Column   id", " > ")
    t.click(" > ")
    t.send("100\r")
    t.expect("f Server · id > 100", "WHERE [id] > N'100'", "Table preview · 5")
    t.send("x")
    t.expect("Page 1 only", "5 of 5 rows")
    t.send("\x1b")
    t.expect("Table preview · 5", absent=("Page 1 only",))
    t.send(F5)
    t.expect("Confirm SQL · PROD", "WHERE [id] > N'100'")
    t.send("\r")
    t.expect("Table preview · 5", absent=("Confirm SQL",))
    t.send("f")
    t.expect("Remove filter")
    t.click("Remove filter")
    t.expect("Table preview · 100", "f Server filter", absent=("WHERE [id]",))
    t.send("f")
    t.expect("Column   id", " > ")
    t.click(" > ")
    t.send("2\r")
    t.expect("WHERE [id] > N'2'", "Table preview · 100")
    t.send(RIGHT + "f")
    t.expect("Column   city", "Filters · AND (1)")
    t.click("Contains")
    t.paste("mö")
    t.expect("mö▏")
    t.click("Enter  Apply")
    t.expect("2 filters", "AND CHARINDEX(N'mö'", "Table preview · 100")
    t.send("\x1b[D")
    t.click("o Sort")
    t.expect("Server sort · Preview", "Column   id")
    t.click("Descending")
    t.click("Enter  Apply")
    t.expect("ORDER BY [id] DESC", "o Sort ↓", "Table preview · 100")
    t.click("Next ]")
    t.expect("Page 2", "OFFSET 100 ROWS", "Table preview · 3", "ORDER BY [id] DESC")
    t.send("x")
    t.expect("Page 2 only", "Server sort", "3 of 3 rows")
    t.send("\x1b")
    t.expect("Table preview · 3", absent=("Page 2 only",))
    t.resize(80, 24)
    t.send("f")
    t.expect("Filters · AND (2)", "2. city Contains mö")
    t.click("2. city Contains mö")
    t.expect("Column   city", "Remove filter")
    t.click("Remove filter")
    t.expect("Page 1", "Table preview · 100", absent=("CHARINDEX",))
    t.send("o")
    t.expect("Sort priority (1)", "Remove sort")
    t.click("Clear all")
    t.expect("ORDER BY [id];", "Table preview · 100", absent=("DESC",))
    t.resize(120, 34)
    print("PASS  Combined server filters, sorting, paging, export scope and PROD review", flush=True)


def check_relations(t):
    t.resize(120, 34)
    t.preview("LinkChild")
    t.expect("l Related", "Table preview · 4")
    t.click("l Related")
    t.expect("Related rows · Read only", "Parent", "owner → tenant, ref → co]de")
    t.click("owner → tenant")
    t.expect("FROM [dbo].[LinkRoot]", "WHERE [tenant] = N'1'", "AND [co]]de] = N'Malmö''s'",
             "Table preview · 1", "b Back", absent=("Confirm SQL",))
    t.send("l")
    t.expect("Children", "tenant → owner, co]de → ref")
    t.send("\r")
    t.expect("FROM [dbo].[LinkChild]", "WHERE [owner] = N'1'", "AND [ref] = N'Malmö''s'",
             "Table preview · 2", "b Back", "e  Read only", absent=("Confirm SQL",))
    t.resize(80, 24)
    t.expect("b Back", "l Related")
    t.send(F5)
    t.expect("Confirm SQL · PROD", "WHERE [owner] = N'1'")
    t.send("\x1b")
    t.expect("Table preview · 2", "b Back", absent=("Confirm SQL",))
    t.click("b Back")
    t.expect("FROM [dbo].[LinkRoot]", "Table preview · 1")
    t.send("b")
    t.expect("FROM [dbo].[LinkChild]", "Table preview · 4", absent=("b Back", "WHERE [owner]"))
    t.send("\x1b[F" + "l")
    t.expect("Related rows · Read only", "Row 4")
    t.click("Enter  Open rows")
    t.expect("key column is SQL NULL")
    t.click("Esc  Cancel")
    t.expect("Table preview · 4", absent=("Related rows · Read only",))
    t.resize(120, 34)
    print("PASS  Related rows both ways, composite keys, NULL, PROD review and back", flush=True)


def check_rows(t):
    t.resize(120, 34)
    t.preview("RowItems")
    t.expect("Table preview · 0", "i Insert", "Del Delete")
    t.click("i Insert")
    t.expect("Insert row", "[label]", "Required", "Enter  Review")
    t.click("Enter  Review")
    t.expect("required column")
    t.paste("Cancelled")
    t.send("\r")
    t.expect("Confirm row insertion", "PROD · fixture", "Cancelled", "y  Insert")
    t.send("\r")
    t.expect("Table preview · 0", absent=("Confirm row insertion",))
    t.send("i")
    t.expect("Insert row")
    t.paste("Malmö's")
    t.expect("Malmö's▏")
    t.click("[note]")
    t.expect("Ctrl+N NULL")
    t.click("Ctrl+N NULL")
    t.click("Enter  Review")
    t.expect("Confirm row insertion", "INSERT INTO [dbo].[RowItems]", "[note] = NULL",
             "[qty] = DEFAULT", "y  Insert")
    with timed("insert"):
        t.click("y  Insert")
        t.expect("Inserted one row", "Table preview · 1", "Malmö's")
    t.resize(80, 24)
    t.expect("Del Delete", "Table preview · 1")
    t.click("Del Delete")
    t.expect("Confirm row deletion", "PROD · fixture", "Key   [id]", "Malmö's", "y  Delete")
    t.send(F5)
    t.paste("y")
    t.expect("Confirm row deletion")
    t.click("Esc  Cancel")
    t.expect("Table preview · 1", absent=("Confirm row deletion",))
    t.send("\x1b[3~")
    t.expect("Confirm row deletion", "DELETE FROM", "rowversion", "y  Delete")
    with timed("delete"):
        t.send("y")
        t.expect("Deleted one row", "Table preview · 0", "No rows", absent=("Malmö's",))
    t.resize(120, 34)
    print("PASS  Insert, defaults, NULL, delete, cancellation and explicit PROD approvals", flush=True)


def check_csv_and_excel(t, directory):
    path = directory / "rows.csv"
    book = directory / "filtered.xlsx"
    t.resize(120, 34)
    t.preview("Transfer")
    t.expect("c Import CSV", "Table preview · 0")
    t.click("c Import CSV")
    t.expect("Import CSV", "Enter  Review")
    path.write_text("id,n]ote\nno,invalid", encoding="utf-8")
    t.paste(str(path))
    t.send("\r")
    t.expect("Data row 1", "[id]", "Enter  Review")
    path.write_text('n]ote;id\r\n"=Malmö; 1";1\r\nOther;2\r\n', encoding="utf-8")
    t.click("Enter  Review")
    t.expect("Confirm CSV import", "Append 2 rows", "PROD · fixture",
             "=Malmö; 1", "OPENJSON", "y  Import")
    t.send("\r")
    t.expect("Table preview · 0", absent=("Confirm CSV import",))
    t.resize(80, 24)
    t.send("c")
    t.expect("Import CSV", "Enter  Review")
    t.paste(str(path))
    t.send("\r")
    t.expect("Confirm CSV import", "PROD · fixture", "y  Import")
    t.click("y  Import")
    t.expect("CSV imported", "Table preview · 2", "=Malmö; 1", "Other")
    t.send(RIGHT + "p/malmö\r")
    t.expect("Filter: malmö", "1/2", absent=("Other",))
    t.send("x")
    t.expect("Export result", "1 of 2 rows", ".xlsx")
    t.paste(str(book))
    t.send("\r")
    t.expect("Exported 1 row")
    with ZipFile(book) as archive:
        sheet = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
        rows = sheet.findall(".//{*}row")
        if len(rows) != 2 or sheet.findall(".//{*}f"):
            raise RuntimeError("Unexpected worksheet rows or formula")
        if [r.find(".//{*}t").text for r in rows] != ["n]ote", "=Malmö; 1"]:
            raise RuntimeError("Expected pinned column first with literal text")
    t.resize(120, 34)
    print("PASS  CSV validation, cancel, confirmed import, filtered Excel and inert text", flush=True)


def check_history(t, directory):
    t.resize(80, 24)
    t.send("h")
    t.expect("Query history · This session", "Local time", "Duration", "LibraryResult")
    t.paste("libraryRESULT radverk_test prod")
    t.expect("1 / 1", "PROD · fixture / radverk_test", "SELECT 75", "Done")
    t.send("q5")
    t.expect("No matching queries")
    t.click("Ctrl+U Clear")
    t.expect("Search   ▏", "LibraryResult")
    t.send("libraryresult")
    t.expect("1 / 1", "Enter  Open")
    t.click("Enter  Open")
    t.expect("history", "Not executed", "SELECT 75 AS LibraryResult;", absent=("Query history", "Confirm SQL"))
    t.resize(120, 34)
    t.send(F5)
    t.expect("Confirm SQL · PROD", "SELECT 75 AS LibraryResult;")
    t.send("\x1b")
    t.expect("Ready", absent=("Confirm SQL",))
    if (directory / "config" / "history").exists():
        raise RuntimeError("Default history must stay in memory")
    print("PASS  Search history, starting database, no replay and fresh PROD approval", flush=True)


def check_large_results(t, directory, read_board):
    open_file(t, directory / "large.sql", """WITH d(n) AS (SELECT n FROM (VALUES (0),(1),(2),(3),(4),(5),(6),(7),(8),(9)) a(n)),
seq(n) AS (SELECT ROW_NUMBER() OVER (ORDER BY (SELECT NULL))
           FROM d a CROSS JOIN d b CROSS JOIN d c CROSS JOIN d e CROSS JOIN d f)
SELECT CAST(n AS int) AS Seq, N'omit' AS HiddenText, CAST(n AS decimal(12,2)) AS Amount
FROM seq ORDER BY n;""")
    t.expect("F11")
    t.click("F11")
    t.expect("Run large result", "100,000 rows/set", "PROD · fixture", "y  Run SQL")
    t.send("\x1b")
    t.expect("Ready", absent=("Run large result",))
    t.send("\x1b[23~")
    t.expect("Run large result", "100,000 rows/set", "y  Run SQL")
    t.send("y")
    t.expect("Done", "100000 rows", "HiddenText", timeout=35)
    t.send("5")
    t.expect("v Columns")
    t.click("v Columns")
    t.expect("Result columns", "1 / 3", "3 visible")
    t.send("\x1b[B")
    t.expect("2 / 3", "Space Hide")
    t.click("Space Hide")
    t.expect("2 visible", "Space Show")
    t.send("\x1b[B")
    t.expect("3 / 3", "Space Hide")
    t.click("← Left")
    t.expect("2 / 3")
    t.click("← Left")
    t.expect("1 / 3")
    t.click("Enter Done")
    t.expect("1 hidden", "│ Seq", absent=("Result columns",))
    t.send("\x1b[1;2C\x1b[1;2By")
    t.expect("Copied")
    if read_board() != "1.00\t1\n2.00\t2":
        raise RuntimeError("Selection did not follow visible columns")
    t.click("= Sum")
    t.expect("Sum   6.00", "4 cells selected", "4 numeric")
    t.send("\x1b")
    t.expect("v Columns", absent=("Selection summary",))
    t.send("/omit\r")
    t.expect("Filter: omit", "hidden match")
    t.send("x")
    t.expect("Export result", "100000 of 100000 rows", "2 columns", "1 hidden excluded")
    path = directory / "large.csv"
    t.paste(path)
    t.send("\r")
    t.expect("Exported 100000 rows", timeout=25)
    with path.open(encoding="utf-8", newline="") as file:
        rows = csv.reader(file)
        if next(rows) != ["Amount", "Seq"]:
            raise RuntimeError("Unexpected exported columns")
        for n in range(1, 100001):
            if next(rows) != [f"{n}.00", str(n)]:
                raise RuntimeError(f"Wrong values on row {n}")
        if next(rows, None) is not None:
            raise RuntimeError("Too many rows exported")
    t.click("hidden match")
    t.expect("1 hidden", absent=("Filter: omit", "hidden match"))
    t.send(F5)
    t.expect("Confirm SQL · PROD", "y  Run SQL")
    t.send("y")
    t.expect("Partial", "10000 rows", timeout=25)
    print("PASS  Large run, hidden and moved columns, TSV, sum, 100000 CSV rows and F5 limit", flush=True)


def check_transactions(t, directory):
    f12 = "\x1b[24~"
    open_file(t, directory / "tx79.sql", """SELECT @@TRANCOUNT AS TxDepth,
       CASE WHEN XACT_STATE() = 1 THEN 'inside79' ELSE 'outside79' END AS TxState;""")
    t.resize(80, 24)
    t.expect("F12 TX · None", "tx79.sql")
    t.click("F12 TX")
    t.expect("Transaction status", "No open transaction", "b Begin", absent=("c Commit",))
    t.click("b Begin")
    t.expect("Begin transaction", "PROD · fixture", "tx79.sql", "BEGIN TRANSACTION;", "y  Begin")
    t.send("\r")
    t.expect("F12 TX · None", "Ready", absent=("y  Begin",))
    t.send(f12 + "b")
    t.expect("y  Begin")
    t.click("y  Begin")
    t.expect("Transaction started", "OPEN TRANSACTION", "F12 TX · Open")
    t.send(F5)
    t.expect("Confirm SQL · PROD", "SELECT @@TRANCOUNT")
    t.send("y")
    t.expect("Done", "TxDepth", "OPEN TRANSACTION")
    if not re.search(r"│\s*1\s+1\s*│\s*inside79", t.screen):
        raise RuntimeError("Editor SQL missed the transaction")
    t.send("\x17")
    t.expect("Open transaction", "F12 Review transaction", absent=("y  Disconnect",))
    t.send("y")
    t.expect("Resolve each open transaction")
    t.send("\x1b")
    t.expect("TxDepth", absent=("F12 Review transaction",))
    t.send("n")
    t.expect("INSERT", "F12 TX · None")
    t.send(f12)
    t.expect("b Begin", absent=("c Commit", "r Rollback"))
    t.send("\x1b")
    t.expect("INSERT", absent=("Transaction status",))
    t.send("\x17")
    t.expect("tx79.sql", "F12 TX · Open")
    t.click("F12 TX")
    t.expect("c Commit", "r Rollback", "Recent submissions", "Open for", "SELECT @@TRANCOUNT", absent=("b Begin",))
    t.click("Older")
    t.expect("Transaction started", "2 of 2")
    t.click("Newer")
    t.expect("SELECT @@TRANCOUNT", "1 of 2")
    t.click("c Commit")
    t.expect("Commit transaction", "COMMIT TRANSACTION;", "y  Commit")
    t.click("Esc  Cancel")
    t.expect("TxDepth", "OPEN TRANSACTION", absent=("y  Commit",))
    t.send(f12 + "r")
    t.expect("y  Rollback", "ROLLBACK TRANSACTION;", "PROD · fixture")
    t.click("y  Rollback")
    t.expect("Rolled back", "F12 TX · None", absent=("OPEN TRANSACTION",))
    t.send(f12 + "b")
    t.expect("y  Begin")
    t.send("y")
    t.expect("Transaction started", "F12 TX · Open")
    t.send("\x10")
    t.expect("Command palette")
    t.paste("commit transaction")
    t.expect("1 of 1", "Commit transaction")
    t.send("\r")
    t.expect("COMMIT TRANSACTION;", "y  Commit")
    t.send("y")
    t.expect("Committed", "F12 TX · None", absent=("OPEN TRANSACTION",))
    t.send(F5)
    t.expect("Confirm SQL · PROD", "SELECT @@TRANCOUNT")
    t.send("y")
    t.expect("Done", "TxDepth", "F12 TX · None")
    if not re.search(r"│\s*1\s+0\s*│\s*outside79", t.screen):
        raise RuntimeError("Expected a closed transaction")
    print("PASS  Transaction controls, PROD review, tab isolation, close guard, rollback and commit", flush=True)


def check_palette(t):
    sql = "SELECT 75 AS LibraryResult;"
    t.send("4\r\x01")
    t.expect("Run selection F5", "INSERT")
    t.send("\x10")  # Ctrl+P
    t.expect("Command palette", "Active tab   PROD")
    t.paste("selection RUN")
    t.expect("selection RUN▏", "1 of 1", "Enter Choose")
    t.click("Enter Choose")
    t.expect("Confirm SQL · PROD", sql, "y  Run SQL")
    t.send("\x1b")
    t.expect("Run selection F5", absent=("Confirm SQL",))
    t.send("\x1b")
    t.expect("Ctrl+P Commands", absent=("INSERT",))
    t.click("Ctrl+P Commands")
    t.expect("Command palette")
    t.send("F5\r")
    t.expect("Confirm SQL · PROD", sql, "y  Run SQL")
    t.send("y")
    t.expect("Done", "Read-only grid", "LibraryResult", "1 row", absent=("Confirm SQL",))
    t.send("2/probe\r")
    t.expect("Objects", "dbo.Probe", absent=("Find object",))
    t.send("\x10preview 100")
    t.expect("Preview up to 100 rows", "1 of 1")
    t.click("Preview up to 100 rows")
    t.expect("Table preview", "FROM [dbo].[Probe]", absent=("Confirm SQL", "Command palette"))
    print("PASS  Command palette, selected SQL, PROD review and fixed preview", flush=True)


def check_library(t, directory):
    library = directory / "config" / "library"
    f3 = "\x1bOR"
    t.resize(120, 34)
    t.send("2/summary\r")
    t.expect("P reports.Summary", "F3 Favorites")
    t.click("F3 Favorites")
    t.expect("SQL library", "Selected in Objects   reports.Summary", "No entries yet")
    t.click("Add favorite")
    t.expect("Favorite added.", "› reports.Summary")
    t.send("\x1b")
    t.expect("P reports.Summary", absent=("SQL library",))
    t.send("/probe\r" + f3)
    t.expect("› reports.Summary", "Selected in Objects   dbo.Probe")
    t.send("\r")
    t.expect("P reports.Summary", "@limit", absent=("SQL library",))
    t.send(f3)
    t.expect("› reports.Summary")
    t.click("Remove favorite")
    t.expect("Favorite removed.", "No entries yet")
    t.send("\x1b")
    t.expect("P reports.Summary", absent=("SQL library",))
    t.send("n")
    t.expect("INSERT", "PROD / radverk_test")
    sql = "SELECT 75 AS LibraryResult;"
    t.paste(sql)
    t.send(f3)
    t.expect("Open on   PROD", "No entries yet", "Save query")
    t.click("Save query")
    t.expect("Name", "Enter Save copy")
    t.send("query75\r")
    t.expect("Copy saved", "› query75.sql")
    if (library / "queries" / "query75.sql").read_text() != sql:
        raise RuntimeError("Saved query text changed")
    t.click("Snippets")
    t.expect("Insert in   PROD", "No entries yet")
    t.send("\x0e")
    t.expect("Enter Save copy")
    t.send("piece75\r")
    t.expect("Copy saved", "› piece75.sql")
    t.send("\x1b")
    t.expect("INSERT", absent=("SQL library",))
    t.send("\x1a")
    t.expect("INSERT", absent=(sql,))
    t.resize(80, 24)
    t.send(f3 + "\t")
    t.expect("Insert in   PROD", "› piece75.sql")
    t.click("piece75.sql")
    t.expect("Snippet inserted", sql, absent=("Confirm SQL",))
    t.send("\x1a")
    t.expect("INSERT", absent=(sql,))
    t.send(f3)
    t.expect("› query75.sql")
    t.send("75\r")
    t.expect("query75.sql", sql, "Ready", absent=("SQL library", "Confirm SQL"))
    t.send(F5)
    t.expect("Confirm SQL · PROD", sql)
    t.send("\x1b")
    t.expect("Ready", absent=("Confirm SQL",))
    t.resize(120, 34)
    print("PASS  Favorite navigation, query files, snippet insertion, undo and PROD guard", flush=True)


def check_committed_reload(t, directory):
    t.preview("ReloadTest")
    t.send(RIGHT)
    t.expect("e  Edit cell")
    t.review("123", "saved")
    t.expect("UPDATE [dbo].[ReloadTest]")
    t.click("y  Update")
    warning = "Committed. Reload failed."
    t.expect("Reload required", warning, "Reload preview",
             absent=("Outcome unknown", "Updated and reloaded"))
    t.click("Reload preview")
    t.expect("Preview failed", warning, "Reload preview")
    t.click("Results")
    t.expect("123", "Read only")
    t.send("e")
    t.expect(warning, absent=("Enter  Review",))
    t.click("Messages")
    t.expect("Reload preview", warning)

    # Restore SELECT * in another session only if the edit already committed.
    run_file(t, directory / "repair.sql", """UPDATE dbo.ReloadTest SET skip_check=1
WHERE id=1 AND note=N'saved';
SELECT note FROM dbo.ReloadTest WHERE id=1;""")
    t.expect("Done", "1 row", "Read-only grid")
    t.send("\x17")  # Ctrl+W returns to the original preview
    t.expect("Reload preview", warning)
    t.send("5r")
    t.expect("Table preview", "saved", "skip_check", absent=(warning, "Reload required"))
    t.send(RIGHT)
    t.expect("e  Edit cell")
    print("PASS  Committed edit, repeated read failure, stale grid locked and preview restored", flush=True)


def main():
    if sys.argv[1:] not in ([], ["--system-clipboard"], ["--sql-tools"], ["--inspection"]):
        sys.exit("Usage: python3 scripts/test-rex.py [--system-clipboard | --sql-tools | --inspection]")
    if os.environ.get("ACCEPT_EULA") != "Y":
        sys.exit("Set ACCEPT_EULA=Y only if you accept the SQL Server Developer license.")
    if not HEADLESS and not Path(REX).is_file():
        sys.exit("Rex CLI not found. Install Rex or add rex to PATH.")
    with tempfile.TemporaryDirectory(prefix="radverk-editor-") as temp:
        directory = Path(temp).resolve()
        if HEADLESS:
            if "--system-clipboard" in sys.argv:
                sys.exit("The system clipboard exercise requires macOS.")
            board = directory / "clipboard"
            helper = directory / "wl-copy"
            helper.write_text('#!/bin/sh\nexec cat > "$RADVERK_REX_BOARD"\n')
            helper.chmod(0o700)
            run_fixture(directory, helper, board, lambda: board.read_bytes().decode())
            return
        if sys.argv[1:] == ["--system-clipboard"]:
            print("Using the system clipboard. This replaces its contents.", flush=True)
            def read_system():
                return subprocess.check_output(["/usr/bin/pbpaste"], timeout=10).decode("utf-8")
            run_fixture(directory, Path("/usr/bin/pbcopy"), "system", read_system)
            return
        helper = directory / "pbcopy"
        subprocess.run(["swiftc", ROOT / "scripts/test-pasteboard.swift", "-o", helper], check=True)
        token = str(uuid.uuid4())
        env = dict(os.environ, RADVERK_REX_BOARD=token)
        def read_board():
            return subprocess.check_output([helper, "read"], env=env, timeout=10).decode("utf-8")

        try:
            run_fixture(directory, helper, token, read_board)
        finally:
            subprocess.run([helper, "release"], env=env, check=True, timeout=10)


def check_procedure_sets(t):
    # This fixture has a private configuration directory and synthetic inputs.
    t.click("F4 Include")
    t.expect("[x]")
    t.click("F2 Save")
    t.expect("Save parameter set", "Plain text")
    t.paste("Totals")
    t.expect("Totals")
    t.click("Enter Save set")
    t.expect("Set saved locally")
    t.click("F3 Sets")
    t.expect("Saved sets", "Totals")
    t.click("Totals")
    t.click("Enter Recall")
    t.expect("Set recalled", "‹unset›", "NULL", absent=('"Paid"',))
    t.click("F4 Include")
    t.expect("[x]")
    t.click("F3 Sets")
    t.expect("Totals", "F2 Replace")
    t.click("F2 Replace")
    t.expect("Replace saved parameter set?", "Totals")
    t.click("Esc Back")
    t.expect("Del Delete", "Totals")
    t.click("Del Delete")
    t.expect("Delete saved parameter set?", "Totals")
    t.click("Enter Delete set")
    t.expect("Set deleted", absent=("Totals",))
    t.click("Esc Back")
    t.expect("F5 Review", "F3 Sets")


def check_inspection(t, read_board):
    t.expect("o Definition", "LIVE SQL", timeout=480, interval=0.5)
    for width, height in ((80, 24), (132, 40)):
        t.resize(width, height)
        t.expect("o Definition", "Draft")
        t.click("o Definition")
        t.expect("p Parameters", "[sales].[InvoiceSummary]", "y Copy SQL")
        t.click("y Copy SQL")
        for _ in range(30):
            try:
                if "CREATE PROCEDURE sales.InvoiceSummary" in read_board():
                    break
            except (FileNotFoundError, subprocess.CalledProcessError):
                # The clipboard worker may not have populated the board yet.
                pass
            time.sleep(0.1)
        else:
            raise RuntimeError("Missing definition on isolated clipboard")
        t.send("p")
        t.expect("[decimal](12,2) OUTPUT")
        t.click("p Source")
        t.expect("L Dependencies")
        t.click("L Dependencies")
        t.expect("Depends on 1", "Referenced by", "[Invoices]", "Possible caller")
        t.click("[LegacyReport]")
        t.expect("Possible target", "[archive].[InvoiceSummary]", "[sales].[InvoiceSummary]", "does not mean unused")
        t.send_key("escape")
        t.expect("Possible caller")
        t.click("[Invoices]")
        t.expect("Table  [sales].[Invoices]", "Partial")
        t.click("Esc Back")
        t.expect("Depends on 1")
        t.send_key("escape")
        t.expect("u Performance")
        t.send("u")
        t.expect("3 calls", "Weighted mean")
        t.click("Enter Query Store")
        t.expect("Statements", "Top 50 by A")
        t.send("\r")
        t.expect("p Compare plans", "Runtime intervals")
        t.click("p Compare plans")
        t.expect("Space Operators")
        t.click("Space Operators")
        t.expect("Estimated rows")
        for label in ("Space Operators", "p Compare plans", "Top 50 by A", "Weighted mean",
                      "p Parameters", "o Definition"):
            t.send_key("escape")
            t.expect(label)
        t.send("F")
        t.expect("Enter Search")
        t.paste("Å%_[")
        t.click("Enter Search")
        t.expect("4 matches", "Trigger")
        t.click("Trigger")
        t.expect("[sales].[AuditInvoice]", "Line 4 /")
        t.send_key("escape")
        t.expect("4 matches")
        t.click("Esc Back")
        t.expect("Draft", "o Definition")
        t.send("E")
        t.expect("Execute procedure", "@region", "@total", "F5 Review")
        t.paste("Paid")
        t.expect('"Paid"')
        t.click("@total")
        t.expect("› @total")
        t.click("→ Mode")
        t.expect("NULL", "2/2")
        t.click("F5 Review")
        t.expect("@p1 =", "Scroll to review SQL")
        t.click("End")
        t.expect("EXEC @rv_return", "y  Execute")
        t.click("Esc  Cancel")
        t.expect("Nothing executed", '"Paid"')
        check_procedure_sets(t)
        t.send_key("escape")
        t.expect("Draft", "o Definition")
        print(f"PASS  Procedure form, dependencies, Query Store and trigger search at {width}x{height}", flush=True)
    # Execute only after the inspection checks have verified the original cache count.
    t.send("E")
    t.expect("@region", "@total")
    t.send("Paid\t\x1b[C")
    t.expect("› @total", '"Paid"', "OUTPUT")
    t.click("F5 Review")
    t.expect("Scroll to review SQL")
    t.click("End")
    t.expect("y  Execute")
    t.click("y  Execute")
    t.expect("InvoiceStatus", "Paid")
    t.send("]")
    t.expect("Return code", "@total", "27.00")
    print("PASS  Executed in a new tab with return code and OUTPUT", flush=True)


def run_fixture(directory, helper, token, read_board):
    label = "radverk-test-" + secrets.token_hex(4)
    print(f"Starting {label} with a disposable SQL Server", flush=True)
    # Rex can outlive the invoking shell. Use this run's helper, build and temporary paths.
    env = [arg for key in ("HOME", "CARGO_HOME", "DOCKER_CONFIG", "DOTNET_ROOT", "TMPDIR", "RADVERK_E2E_PREBUILT")
           if key in os.environ for arg in ("--env", key)]
    inspection = sys.argv[1:] == ["--inspection"]
    if inspection:
        env.extend(["--env", "RADVERK_REX_INSPECTION=1"])
    with rex_session(label, "--cwd", ROOT, "--shell=none", "--env", "PATH", *env,
                     "--env", "ACCEPT_EULA=Y",
                     "--env", f"RADVERK_CONFIG_DIR={directory / 'config'}",
                     "--env", f"RADVERK_REX_BOARD={token}",
                     "--env", f"RADVERK_REX_PBCOPY={helper}",
                     "--", sys.executable, "scripts/test-mssql.py", "--interactive-2025" if inspection else "--interactive",
                     wait_for_cleanup=True) as (block, child):
        t = FixtureTerminal(block, child)
        try:
            if inspection:
                check_inspection(t, read_board)
            else:
                check_selection(t)
                check_comparison(t, directory)
                check_updates(t)
                check_export(t)
                check_return_to_dev(t)
                check_guards(t)
                check_tree(t)
                check_editor(t, directory, read_board)
                check_completion(t)
                check_grid(t, directory, read_board)
                check_inspector(t, directory, read_board)
                check_production(t, directory)
                if sys.argv[1:] == ["--sql-tools"]:
                    check_sql_tools(t, directory)
                check_diagnostics(t, directory)
                check_pages(t)
                check_relations(t)
                check_rows(t)
                check_csv_and_excel(t, directory)
                check_committed_reload(t, directory)
                check_library(t, directory)
                check_palette(t)
                check_history(t, directory)
                check_large_results(t, directory, read_board)
                check_transactions(t, directory)
        except Exception:
            if not inspection:
                print(t.screen, file=sys.stderr)
            raise
        finally:
            if child.poll() is None:
                for _ in range(8 if inspection and sys.exc_info()[0] else 2):
                    t.send_key("escape")
                    time.sleep(0.12)
                t.send("q")
                if not inspection and sys.exc_info()[0] is not None:
                    # A failed editor check can leave a dirty synthetic tab.
                    time.sleep(0.25)
                    if child.poll() is None:
                        screen = t.capture()
                        if "Discard unsaved SQL?" in screen or "y  Disconnect" in screen:
                            t.send("y")
        if child.wait(timeout=30):
            raise RuntimeError("Rex fixture or SQL Server cleanup failed")
    print("PASS  Rex fixture cleanup", flush=True)


if __name__ == "__main__":
    main()
