"""Rehearse a local CLI upgrade and rollback using disposable synthetic files."""
from pathlib import Path
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import uuid

from install_archive import check_cli, check_skills


def exercise(previous, candidate, home):
    executable = home / "radverk"
    config = home / "config.toml"
    preferences = home / "interface.json"
    config.write_text(f'''[[profiles]]
id = "{uuid.uuid4()}"
name = "fixture"
environment = "DEV"
host = "127.0.0.1"
port = 1433
database = "Lab"
user = "probe"
group = ""
''')
    preferences.write_text('{"version":1,"settings":{"global":{"warn_seconds":60}}}')
    snapshot = {p: p.read_bytes() for p in (config, preferences)}
    env = dict(HOME=str(home), RADVERK_CONFIG_DIR=str(home), PATH=str(home),
               REX_BLOCK="isolated-secret-marker")

    def invoke(*args):
        return subprocess.check_output([executable, *args], env=env, cwd=home, timeout=15,
                                       stdin=subprocess.DEVNULL, text=True)

    # The reference executable must be built from v0.8.0.
    for step, binary in (("original", previous), ("candidate", candidate), ("rollback", previous)):
        shutil.copy2(binary, home / "stage")
        os.replace(home / "stage", executable)
        if step == "rollback":
            # Never silently ignore a read-only restriction on downgrade.
            refused = subprocess.run([executable, "profile", "list"], cwd=home, env=env,
                                     capture_output=True, timeout=15, check=False)
            assert refused.returncode != 0 and b"Invalid Radverk config" in refused.stderr
            assert config.read_bytes() == changed and preferences.read_bytes() == snapshot[preferences]
            config.write_bytes(snapshot[config])
        assert "fixture" in invoke("profile", "list")
        assert invoke("--version") == invoke("-V")
        if step == "candidate":
            plain = invoke("doctor")
            data = json.loads(invoke("doctor", "--json"))
            assert "Radverk" in data and "Radverk" in plain
            for forbidden in ("isolated-secret-marker", str(home), "fixture", "127.0.0.1", "Lab"):
                assert forbidden not in plain and forbidden not in json.dumps(data)
        assert all(p.read_bytes() == value for p, value in snapshot.items())
        print("PASS", step, invoke("--version").strip(), "preserved both settings files")
        if step == "candidate":
            profile_setting = b"session_only = true\n" if sys.platform == "darwin" else b""
            changed = snapshot[config] + profile_setting + b"[profiles.editor]\nread_only = true\n"
            config.write_bytes(changed)
            assert "fixture" in invoke("profile", "list")
            assert config.read_bytes() == changed


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    candidate = args.candidate.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=root / "target") as folder:
        home = Path(folder)
        version = subprocess.check_output([candidate, "--version"], text=True).strip().split()[1]
        check_cli(candidate, version, home)
        check_skills(candidate, home, source=root)
        exercise(args.previous.resolve(strict=True), candidate, home)
