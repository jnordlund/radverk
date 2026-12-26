"""Start the Radverk TUI and a local Codex in Rex, with a separate API block."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", help="open this local Radverk profile instead of the demo")
    parser.add_argument("--binary", type=Path, help="use this Radverk build instead of building")
    parser.add_argument("--server", help="explicit local Rex unix:// endpoint for isolated tests")
    args = parser.parse_args()
    anchor = os.environ.get("REX_BLOCK")
    if sys.platform not in ("darwin", "linux") or not anchor:
        parser.error("Run inside a local Rex terminal on macOS or Linux.")
    rex_bin = Path(os.environ.get("REX_BIN_DIR", "/nonexistent")) / "rex"
    if not rex_bin.is_absolute() or not rex_bin.is_file():
        parser.error("Use a local Rex terminal with REX_BIN_DIR set.")
    if args.server and not (args.server.startswith("unix:///") or
                            args.server.startswith("unix:/") and not args.server.startswith("unix://")):
        parser.error("Use a local Unix socket.")
    binary = args.binary
    if not binary:
        subprocess.run(["cargo", "build", "--locked"], cwd=ROOT, check=True)
        binary = ROOT / "target/debug/radverk"
    binary = binary.resolve(strict=True)
    # A cargo build normally cannot see the SQL helper in a Homebrew installation.
    installed = shutil.which("radverk")
    if installed and not args.binary:
        helpers = Path(installed).resolve().parent.parent / "libexec/radverk"
        if (helpers / "radverk-sql").is_file():
            prefix = Path(tempfile.mkdtemp(prefix="rex-build-", dir=ROOT / "target"))
            (prefix / "bin").mkdir()
            (prefix / "libexec").mkdir()
            (prefix / "libexec/radverk").symlink_to(helpers, target_is_directory=True)
            os.link(binary, prefix / "bin/radverk")
            binary = prefix / "bin/radverk"
    env = os.environ.copy()
    launch = [str(binary)]
    if args.profile:
        launch.extend(["--profile", args.profile])
    else:
        (ROOT / "target").mkdir(exist_ok=True)
        env["RADVERK_CONFIG_DIR"] = tempfile.mkdtemp(prefix="sharing-demo-", dir=ROOT / "target")

    # Use the same picker, process checks and access review as the n shortcut.
    # The launcher never creates a block, receives a link key or grants rights.
    env["PATH"] = str(rex_bin.parent) + os.pathsep + env["PATH"]
    if args.server:
        env["REX_SERVER"] = args.server
    env["RADVERK_REX_DEMO"] = "1"
    os.execve(binary, launch, env)


if __name__ == "__main__":
    main()
