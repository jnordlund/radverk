"""Write only structural, synthetic diagnostics. Never forward a child transcript."""
from contextlib import contextmanager
import os
from pathlib import Path
import traceback


def report(message):
    path = os.getenv("RADVERK_E2E_REPORT")
    if path:
        with open(path, "a", encoding="utf-8") as file:
            print(message, file=file)


def masked_screen(lines):
    # Even wrapped credentials, pairing invitations and device codes lose their text.
    borders = " ┌─┐│└┘├┤┬┴┼╭╮╰╯┃━"
    return "\n".join("".join(c if c in borders else "#" for c in line).rstrip()
                     for line in lines)


@contextmanager
def snapshot_on_error(screen):
    try:
        yield
    except BaseException:
        if os.getenv("RADVERK_E2E_REPORT"):
            report("Terminal (text masked)\n" + masked_screen(screen.display))
        raise


@contextmanager
def record_errors():
    try:
        yield
    except BaseException as error:
        if isinstance(error, SystemExit) and not error.code:
            raise
        # Keep source locations, never exception values, argv, source text or locals.
        if os.getenv("RADVERK_E2E_REPORT"):
            # Cleanup may fail after the original assertion. Preserve both locations.
            seen = set()
            while error is not None and id(error) not in seen:
                seen.add(id(error))
                for frame in traceback.extract_tb(error.__traceback__):
                    source = Path(frame.filename)
                    if source.parent == Path(__file__).parent and source.name != "e2e_diagnostics.py":
                        report(f"  {source.name}:{frame.lineno} {frame.name}")
                error = error.__context__
        raise
