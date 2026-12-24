"""Locate the release test executable from Cargo's build output."""
import json
from pathlib import Path
import subprocess


def test_binary(kind, name):
    root = Path(__file__).resolve().parents[1]
    result = subprocess.check_output(
        ["cargo", "test", "--locked", "--release", f"--{kind}", *([] if kind == "lib" else [name]),
         "--no-run", "--message-format=json-render-diagnostics"], cwd=root, text=True)
    (exe,) = (m["executable"] for m in map(json.loads, result.splitlines())
              if m.get("executable") and m["target"]["name"] == name and m["profile"]["test"]
              and kind in m["target"]["kind"])
    return exe
