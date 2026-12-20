"""Run independent CI suites, preserving each failure without printing child output."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import time

from e2e_diagnostics import record_errors

ROOT = Path(__file__).resolve().parents[1]
BINARY = "target/release/radverk"


def sql(*modes):
    return [("test-mssql.py", mode) if mode else ("test-mssql.py",) for mode in modes]


GROUPS = {
    "terminal": [
        ("test-pty.py",), ("test-terminal.py",), ("test-workspace.py",),
        ("test-kerberos.py", BINARY), ("test-entra.py", BINARY),
    ],
    "sql": sql("", "--profiles", "--packages", "--agent-cli", "--agent-mcp", "--agent-tui"),
    "interactive": [
        ("test-rex.py", "--sql-tools"), ("test-docker.py", BINARY),
        *sql("--installed", "--trusted-tls", "--scripts", "--profiler"),
    ],
    "database": sql("--database-changes", "--backup", "--databases", "--dacpac", "--project"),
    "stress": sql("--catalog", "--large-backup", "--large-bacpac"),
}


def run(group):
    directory = ROOT / "target/e2e"
    directory.mkdir(parents=True, exist_ok=True)
    failed = []
    for command in GROUPS[group]:
        name = " ".join(command)
        log = directory / (Path(command[0]).stem + (command[1] if command[0] == "test-mssql.py"
                                                  and len(command) > 1 else "") + ".txt")
        log.write_text(f"START  {name}\n")
        print(f"START  {name}", flush=True)
        started = time.monotonic()
        result = subprocess.run([sys.executable, __file__, "--suite", *command], cwd=ROOT,
                                env=dict(os.environ, RADVERK_E2E_REPORT=str(log)),
                                stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
        elapsed = time.monotonic() - started
        status = "PASS" if result.returncode == 0 else f"FAIL (exit {result.returncode})"
        with log.open("a") as file:
            print(f"TIMING  {name}  {elapsed:.2f} s  {status}", file=file)
        print(log.read_text(), flush=True)
        if result.returncode:
            failed.append(name)
    if failed:
        sys.exit("Failed suites: " + ", ".join(failed))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--suite"]:
        sys.argv = sys.argv[2:]
        with record_errors():
            runpy.run_path(str(ROOT / "scripts" / sys.argv[0]), run_name="__main__")
    elif len(sys.argv) == 2 and sys.argv[1] in GROUPS:
        run(sys.argv[1])
    else:
        sys.exit("Select one group: " + ", ".join(GROUPS))
