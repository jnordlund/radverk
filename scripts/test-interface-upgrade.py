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
    active = home / "active"
    active.mkdir(mode=0o700)
    backup = home / "before-upgrade"
    newer = home / "before-rollback"
    config = active / "config.toml"
    preferences = active / "interface.json"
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

    def snapshot(directory):
        return {str(p.relative_to(directory)): p.read_bytes()
                for p in directory.rglob("*") if p.is_file()}

    original = snapshot(active)
    shutil.copytree(active, backup)

    env = dict(HOME=str(home), RADVERK_CONFIG_DIR=str(active), PATH=str(home),
               REX_BLOCK="isolated-secret-marker")

    def invoke(*args):
        return subprocess.check_output([executable, *args], env=env, cwd=home, timeout=15,
                                       stdin=subprocess.DEVNULL, text=True)

    def install(binary):
        shutil.copy2(binary, home / "stage")
        os.replace(home / "stage", executable)
        assert invoke("--version") == invoke("-V")

    def verify(expected):
        assert "fixture" in invoke("profile", "list")
        assert snapshot(active) == expected

    def reject_downgrade():
        before = snapshot(active)
        refused = subprocess.run([executable, "profile", "list"], cwd=home, env=env,
                                 capture_output=True, timeout=15, stdin=subprocess.DEVNULL)
        assert refused.returncode != 0 and b"Invalid Radverk config" in refused.stderr
        assert snapshot(active) == before

    install(previous)
    verify(original)
    print("PASS original", invoke("--version").strip())
    install(candidate)
    verify(original)
    plain = invoke("doctor")
    data = json.loads(invoke("doctor", "--json"))
    assert "Radverk" in data and "Radverk" in plain
    for forbidden in ("isolated-secret-marker", str(home), "fixture", "127.0.0.1", "Lab"):
        assert forbidden not in plain and forbidden not in json.dumps(data)
    assert snapshot(active) == original

    # Check each incompatible field independently, including an explicit false
    # that the current serializer normally omits.
    editor = b"[profiles.editor]\nread_only = true\n"
    session = b""
    variants = [editor]
    if sys.platform == "darwin":
        session = b"session_only = true\n"
        variants.extend([session, b"session_only = false\n"])
    for fields in variants:
        config.write_bytes(original[config.name] + fields)
        verify(snapshot(active))
        install(previous)
        reject_downgrade()
        install(candidate)
    print("PASS previous binary rejected incompatible settings without modifying them")

    config.write_bytes(original[config.name] + session + editor)
    preferences.write_bytes(original[preferences.name].replace(b"60", b"30"))
    invoke("profile", "color", "fixture", "A78BFA")
    changed = snapshot(active)
    assert b"read_only = true" in changed[config.name]
    if session:
        assert session in changed[config.name]
    assert changed[preferences.name] != original[preferences.name]
    install(previous)
    reject_downgrade()

    # Keep both versions. Restore into an empty location, never merge directories.
    active.rename(newer)
    shutil.copytree(backup, active)
    verify(original)
    assert snapshot(newer) == changed
    print("PASS restored the old configuration and preserved newer files")

    install(candidate)
    active.rename(home / "after-rollback")
    shutil.copytree(newer, active)
    verify(changed)
    assert snapshot(backup) == original and snapshot(newer) == changed
    print("PASS reopened the newer configuration with its original policies")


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
