"""Generate the GitHub Pages installer from published GitHub release metadata."""
import json
from pathlib import Path
import re
import sys


def render(releases):
    candidates = [
        (release["published_at"], release["tag_name"], asset)
        for release in releases
        if not release["draft"] and release["published_at"]
        for asset in release["assets"]
        if asset["name"] == "radverk-linux.sh"
    ]
    if not candidates:
        raise ValueError("No published Linux installer")
    _, tag, asset = max(candidates, key=lambda item: item[:2])
    if not re.fullmatch(r"v[0-9][A-Za-z0-9.-]*", tag):
        raise ValueError("Invalid release tag")
    digest = asset.get("digest") or ""
    if asset["state"] != "uploaded" or not re.fullmatch(r"sha256:[a-f0-9]{64}", digest):
        raise ValueError(f"Missing completed upload or SHA-256 for {tag}")
    template = Path(__file__).with_name("install-latest.sh.in").read_text()
    return template.replace("@TAG@", tag).replace("@SHA256@", digest.removeprefix("sha256:"))


if __name__ == "__main__":
    sys.stdout.write(render(json.load(sys.stdin)))
