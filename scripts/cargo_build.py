"""Build local release executables or use this workflow run's Linux binaries."""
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
    # Stage the normal CLI before Cargo builds the integration test targets.
    stage = ROOT / "target/e2e-bin"
    stage.mkdir(parents=True, exist_ok=True)
    shutil.copy(build_release(), stage / "radverk")
    targets = [("lib", "radverk"), ("bin", "radverk"), ("test", "mssql"), ("test", "packages")]
    for (kind, name), exe in zip(targets, build_tests(targets)):
        shutil.copy(exe, stage / f"{kind}-{name}")
