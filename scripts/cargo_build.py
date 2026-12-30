"""Build local release executables or use this workflow run's Linux binaries."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "target/release"
PREBUILT = os.environ.get("RADVERK_E2E_PREBUILT") == "1"


def build_release():
    if not PREBUILT:
        subprocess.run(["cargo", "build", "--locked", "--release"], cwd=ROOT, check=True)
    return (RELEASE / "radverk").resolve(strict=True)


def build_tests(targets):
    args = ["cargo", "test", "--locked", "--release", "--no-run",
            "--message-format=json-render-diagnostics"]
    for kind, name in targets:
        args.append(f"--{kind}")
        if kind != "lib":
            args.append(name)
    result = subprocess.check_output(args, cwd=ROOT, text=True)
    messages = [m for m in map(json.loads, result.splitlines())
                if m.get("executable") and m["profile"]["test"]]
    for kind, name in targets:
        (exe,) = (m["executable"] for m in messages if m["target"]["name"] == name
                  and kind in m["target"]["kind"])
        yield exe


def test_binary(kind, name):
    if PREBUILT:
        return str((RELEASE / f"{kind}-{name}").resolve(strict=True))
    return next(build_tests([(kind, name)]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("group", choices=("all", "cli", "unit", "integration"), nargs="?", default="all")
    group = parser.parse_args().group
    stage = ROOT / "target/e2e-bin"
    stage.mkdir(parents=True, exist_ok=True)
    # Integration targets can rebuild the CLI with dev features. Only publish
    # the normal cargo build output, also when staging everything locally.
    if group in ("all", "cli"):
        shutil.copy(build_release(), stage / "radverk")
    targets = []
    if group in ("all", "unit"):
        targets.extend([("lib", "radverk"), ("bin", "radverk")])
    if group in ("all", "integration"):
        targets.extend([("test", "mssql"), ("test", "packages")])
    for (kind, name), exe in zip(targets, build_tests(targets)):
        shutil.copy(exe, stage / f"{kind}-{name}")
