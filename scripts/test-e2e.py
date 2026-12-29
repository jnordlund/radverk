"""Run independent CI suites, preserving each failure without printing child output."""
import os
from pathlib import Path
import runpy
import signal
import subprocess
import sys
import time

from cargo_build import PREBUILT, test_binary
from e2e_diagnostics import record_errors

ROOT = Path(__file__).resolve().parents[1]
BINARY = "target/release/radverk"
# On Linux CI the SQL and terminal groups share the same release test executables.
if PREBUILT:
    SCRIPTDOM = [(test_binary(kind, "radverk"), "scriptdom", "--ignored") for kind in ("lib", "bin")]
else:
    SCRIPTDOM = [("cargo", "test", "--locked", "--lib", "--bin", "radverk", "scriptdom", "--", "--ignored")]


def sql(*modes):
    return [("test-mssql.py", mode) if mode else ("test-mssql.py",) for mode in modes]


SQL_SHARDS = {
    "sql-2022": sql("", "--profiles", "--agent-cli", "--agent-mcp", "--agent-tui"),
    "sql-2025": sql("--server-2025", "--profiles-2025"),
    "sql-packages": sql("--packages"),
}

GROUPS = {
    "terminal": [
        *SCRIPTDOM, ("test-pty.py",), ("test-input.py", BINARY),
        ("test-terminal.py",), ("test-workspace.py",),
        ("test-kerberos.py", BINARY), ("test-entra.py", BINARY),
    ],
    **SQL_SHARDS,
    "sql": [suite for shard in SQL_SHARDS.values() for suite in shard],
    "interactive": [
        ("test-rex.py", "--sql-tools"), ("test-rex.py", "--inspection"), ("test-docker.py", BINARY),
        *sql("--installed", "--trusted-tls", "--scripts", "--profiler",
             "--scripts-2025", "--trusted-tls-2025"),
    ],
    "database": sql("--database-changes", "--backup", "--databases", "--dacpac", "--project"),
    "stress": sql("--store-periods", "--store-periods-2025", "--catalog", "--catalog-2025",
                  "--large-backup", "--large-bacpac"),
    "macos": SCRIPTDOM,
}


def run(group):
    directory = ROOT / "target/e2e"
    directory.mkdir(parents=True, exist_ok=True)
    failed = []
    for index, command in enumerate(GROUPS[group], 1):
        name = " ".join(command)
        log = directory / f"{group}-{index}-{Path(command[0]).stem}.txt"
        log.write_text(f"START  {name}\n")
        print(f"START  {name}", flush=True)
        started = time.monotonic()
        if command in SCRIPTDOM:
            # The offline helper tests have no server, profiles or credentials.
            result = subprocess.run(command, cwd=ROOT)
        else:
            result = subprocess.run([sys.executable, __file__, "--suite", *command], cwd=ROOT,
                                    env=dict(os.environ, RADVERK_E2E_REPORT=str(log)),
                                    stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
        elapsed = time.monotonic() - started
        status = "PASS" if result.returncode == 0 else f"FAIL (exit {result.returncode})"
        with log.open("a") as file:
            print(f"TIMING  {name}  {elapsed:.2f} s  {status}", file=file)
        print(log.read_text().split("\n", 1)[1], flush=True)
        if result.returncode:
            failed.append(name)
    if failed:
        sys.exit("Failed suites: " + ", ".join(failed))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--suite"]:
        def terminate(*_):
            raise SystemExit("Suite interrupted")

        signal.signal(signal.SIGTERM, terminate)
        sys.argv = sys.argv[2:]
        with record_errors():
            runpy.run_path(str(ROOT / "scripts" / sys.argv[0]), run_name="__main__")
    elif len(sys.argv) == 2 and sys.argv[1] in GROUPS:
        run(sys.argv[1])
    else:
        sys.exit("Select one group: " + ", ".join(GROUPS))
