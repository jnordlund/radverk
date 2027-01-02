"""Verify the bytes saved by the demo after fragmented Unix terminal input."""
import os
from pathlib import Path
import sys
import tempfile
import time

from pty_terminal import session

ROOT = Path(__file__).resolve().parents[1]
ORIGINAL = b"-- original"
USERS_PREVIEW = b"SELECT TOP (100) *\nFROM [dbo].[Users]\nORDER BY [Id] ASC;"
ESC = b"\x1b"
F5 = ESC + b"[15~"
F6 = ESC + b"[17~"
# Match ESCAPE_WAIT in vendor/crossterm/src/event/source/unix/tty.rs.
ESCAPE_WAIT_NS = 25_000_000


def paste(data):
    return ESC + b"[200~" + data + ESC + b"[201~"


def expect(terminal, marker, timeout=3):
    deadline = time.monotonic() + timeout
    while marker not in terminal.capture():
        if time.monotonic() >= deadline or terminal.poll() is not None:
            raise TimeoutError(f"Missing terminal output {marker!r}")


def send(fd, data):
    if os.write(fd, data) != len(data):
        raise RuntimeError("Short PTY write")


def check(binary, root, chunks, expected, name):
    """Return the write duration only if the ESC timing precondition was missed."""
    path = root / "input.sql"
    path.write_bytes(ORIGINAL)
    args = ["--cwd", root, "--env", f"HOME={root}", "--env", f"RADVERK_CONFIG_DIR={root}/config",
            "--", binary, "--file", path]
    with session(args, wait_for_cleanup=False) as (terminal, _):
        fd = terminal.process.child_fd
        expect(terminal, "-- original")
        send(fd, b"\r")
        expect(terminal, "INSERT")
        # Bypass pexpect's per-send delay. Keep each chunk in a single write.
        timing = ""
        started = time.monotonic_ns()
        send(fd, chunks[0])
        if len(chunks) > 1:
            # The first chunk ends in a bare ESC. A descheduled writer can
            # accidentally send standalone Escape instead of a split sequence.
            # With a 5 ms sleep these writes spanned 38-52 ms on hosted macOS.
            # Spin only for this short gap and still check for overruns.
            resume = time.monotonic_ns() + 5_000_000
            while time.monotonic_ns() < resume:
                pass
            send(fd, chunks[1])
            elapsed = time.monotonic_ns() - started
            if elapsed >= ESCAPE_WAIT_NS:
                return elapsed
            timing = f", ESC writes took {elapsed / 1e6:.2f} ms"
        for chunk in chunks[2:]:
            # Once the prefix is known, even a longer pause must be safe.
            time.sleep(0.04)
            send(fd, chunk)
        leaves_editor = name in ("Escape", "Escape to Results", "Escape before paste",
                                 "Escape before F5", "Escape before F6")
        if name in ("Escape to Results", "Escape before paste"):
            expect(terminal, "┍━ [5] Results")
            send(fd, b"4")
        elif name == "Escape before F5":
            expect(terminal, "100 rows")
        elif name == "Escape before F6":
            expect(terminal, "Cancelled")
        if leaves_editor:
            expect(terminal, "Enter Edit", timeout=0.5)
            if path.read_bytes() != ORIGINAL:
                raise AssertionError("Navigation saved the draft")
        send(fd, b"\x13")
        expect(terminal, "Saved input.sql")
        saved = path.read_bytes()
        if saved != expected:
            raise AssertionError(f"Saved {len(saved)} bytes, expected {len(expected)}{timing}")
        if not leaves_editor:
            send(fd, ESC)
            expect(terminal, "Enter Edit", timeout=0.5)
        send(fd, b"q")
        if terminal.wait(timeout=3):
            raise RuntimeError("Demo failed to exit")


def cases():
    # Twelve framing bytes and the next ESC fill a multiple of 1022 bytes on macOS.
    # A full Linux read can also end on ESC with no following bytes.
    yield "Escape", [paste(b"a" * 1011) + ESC], b"a" * 1011 + ORIGINAL
    # Legacy terminals can merge Esc and a character into an Alt chord.
    # An unbound chord must leave both a selection and plain text intact.
    for prefix in (b"", b"\x01"):
        for letter in (b"q", b"?"):
            yield "Unbound Alt", [prefix + ESC + letter], ORIGINAL
    draft = b"SELECT 5; "
    for chunks in ([paste(draft) + ESC + b"5"], [paste(draft) + ESC, b"5"]):
        yield "Escape to Results", chunks, draft + ORIGINAL
    # A standalone Escape immediately before another ESC-prefixed event.
    # Split on either side of the second ESC as well as sending both at once.
    wide = b"SELECT * FROM dbo.Wide;"
    for name, prefix, event, expected in [
        # If the paste opens as plain input, these can discard or save a draft.
        # Only the trailing 5 outside the paste should navigate to Results.
        ("Escape before paste", paste(draft), paste(b"qty") + b"5", draft + ORIGINAL),
        ("Escape before paste", paste(draft), paste(b"quantity") + b"5", draft + ORIGINAL),
        # Replace the entire file so the demo receives an unmodified sample.
        ("Escape before F5", b"\x01" + paste(USERS_PREVIEW), F5, USERS_PREVIEW),
        ("Escape before F6", b"\x01" + paste(wide) + F5, F6, wide),
    ]:
        prefix += ESC
        for chunks in ([prefix + event], [prefix, event], [prefix + ESC, event[1:]]):
            yield name, chunks, expected
    for boundary in (1009, 2031, 3053):
        for size in range(boundary - 1, boundary + 2):
            data = b"a" * size
            mixed = "Å🙂\r\nB\n".encode()
            for text in (data, mixed + data[len(mixed):]):
                yield "paste", [paste(text) + paste(b"TAIL")], text + b"TAIL" + ORIGINAL
            line = data + ORIGINAL
            for key, position in [(b"D", size - 1), (b"C", size + 1), (b"H", 0), (b"F", len(line))]:
                yield key, [paste(data) + ESC + b"[" + key + b"K"], line[:position] + b"K" + line[position:]
            yield "Escape", [paste(data) + ESC], line
            yield "Delete", [paste(data) + ESC + b"[3~K"], data + b"K" + ORIGINAL[1:]
            yield "split Left", [paste(data) + ESC, b"[", b"DK"], data[:-1] + b"Ka" + ORIGINAL
            tail = "🙂\r\nÅ\n".encode()
            yield "split paste", [paste(data) + ESC, b"[200~" + tail[:2], tail[2:] + ESC,
                                  b"[201~"], data + tail + ORIGINAL


def check_wheel(binary, root):
    path = root / "wheel.sql"
    path.write_bytes(USERS_PREVIEW)
    args = ["--cwd", root, "--env", f"HOME={root}", "--env", f"RADVERK_CONFIG_DIR={root}/config",
            "--", binary, "--file", path]
    with session(args, wait_for_cleanup=False) as (terminal, _):
        expect(terminal, "[dbo].[Users]")
        terminal.send("\x1b[15~")
        expect(terminal, "100 rows")
        terminal.send("5z")
        expect(terminal, "z Restore")

        def step(start, events, column):
            # Start on row one at Id. Extend back to Id and down one row
            # to measure the final column without relying on terminal styles.
            terminal.send("\x1b[C" * (start - 1) + events + "\x1b[1;2D" * 6 + "\x1b[1;2B")
            expect(terminal, f"2 × {column} selected")
            terminal.send("\x1b[A")
            expect(terminal, "Row 1 of 100")

        # Xterm reports horizontal wheel presses (M) and releases (m).
        right, left = "\x1b[<67;15;9", "\x1b[<66;15;9"
        step(3, right + "M" + right + "m", 4)
        step(3, left + "M" + left + "m", 2)
        step(3, (right + "M") * 2, 5)
        step(4, (left + "M" + left + "m") * 2, 2)
        # A vertical press moves three rows. Include the following key in
        # the expected position so a dropped or repeated step is visible.
        terminal.send("\x1b[<65;15;9M\x1b[<65;15;9m\x1b[B")
        expect(terminal, "Row 5 of 100")
        terminal.send("\x1b[<64;15;9M\x1b[<64;15;9m\x1b[B")
        expect(terminal, "Row 3 of 100")
        terminal.send("q")
        if terminal.wait(timeout=3):
            raise RuntimeError("Demo failed to exit")


def check_selection(binary, root, no_color):
    path = root / "selection.sql"
    path.write_bytes(USERS_PREVIEW)
    args = ["--cwd", root, "--env", f"HOME={root}", "--env", f"RADVERK_CONFIG_DIR={root}/config",
            "--env", f"NO_COLOR={no_color}", "--", binary, "--file", path]
    with session(args, wait_for_cleanup=False) as (terminal, _):
        def verify(active, selected):
            lines = terminal.screen.display
            for name in ("Anna", "Lind", "Johan", "Berg"):
                y = next(i for i, line in enumerate(lines) if name in line)
                cell = terminal.screen.buffer[y][lines[y].index(name)]
                if (cell.bold, cell.underscore) != (name == active, name in selected):
                    raise AssertionError(f"Incorrect selection style for {name} with NO_COLOR={no_color}")
                if no_color and (cell.fg, cell.bg) != ("default", "default"):
                    raise AssertionError(f"Unexpected color on {name}")
                if not no_color and name == active and cell.bg == "default":
                    raise AssertionError("Missing active cell background with color enabled")

        expect(terminal, "[dbo].[Users]")
        terminal.send("\x1b[15~")
        expect(terminal, "100 rows")
        terminal.send("5z\x1b[C\x1b[1;2C\x1b[1;2B")
        expect(terminal, "2 × 2 selected")
        verify("Berg", {"Anna", "Lind", "Johan"})
        terminal.send("\x1b[A")
        expect(terminal, "Row 1 of 100")
        verify("Lind", set())
        terminal.send("q")
        if terminal.wait(timeout=3):
            raise RuntimeError("Demo failed to exit")


def main(binary):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="input-") as home:
        for count, (name, chunks, expected) in enumerate(cases(), 1):
            case = f"Case {count} ({name}, first write {len(chunks[0])} bytes)"
            try:
                for _ in range(3):
                    late = check(binary, Path(home), chunks, expected, name)
                    if late is None:
                        break
                    print(f"{case}: ESC writes took {late / 1e6:.2f} ms, outside the ESC window",
                          file=sys.stderr)
                else:
                    raise TimeoutError("Could not deliver the split sequence within the ESC window")
            except Exception as error:
                raise RuntimeError(case) from error
    print(f"PASS  {count} terminal input and standalone Escape cases")
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="wheel-") as home:
        check_wheel(binary, Path(home))
    print("PASS  SGR wheel presses, releases and consecutive steps")
    for no_color in ("", "1"):
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="selection-") as home:
            check_selection(binary, Path(home), no_color)
    print("PASS  Single cell and range styles with and without color")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
