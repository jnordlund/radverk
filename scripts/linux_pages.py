"""Generate both Linux installer URLs from one snapshot of GitHub releases."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from linux_attestation import verify_provenance


def select(releases):
    latest = {}
    for release in releases:
        if release["draft"] or not release["published_at"]:
            continue
        for asset in release["assets"]:
            if asset["name"] != "radverk-linux.sh":
                continue
            if not isinstance(release.get("prerelease"), bool):
                raise ValueError("Missing GitHub prerelease flag")
            channel = "preview" if release["prerelease"] else "install"
            candidate = (release["published_at"], release["tag_name"], asset)
            if channel not in latest or candidate[:2] > latest[channel][:2]:
                latest[channel] = candidate
    if not latest:
        raise ValueError("No published Linux installer")
    return latest


def render(channel, candidate):
    if candidate is None:
        # Return a failing shell script. A 404 piped to sh can appear to succeed.
        message = {
            "install": "No stable Linux release is available. To opt into previews, use https://jnordlund.github.io/radverk/preview",
            "preview": "No Linux preview is available. For stable releases, use https://jnordlund.github.io/radverk/install",
        }[channel]
        return f"#!/bin/sh\n{{\n    echo '{message}' >&2\n    exit 1\n}}\n"

    _, tag, asset = candidate
    # A mislabelled preview must never reach the stable URL.
    pattern = r"v[0-9]+\.[0-9]+\.[0-9]+"
    if channel == "preview":
        pattern += r"(?:-linux\.[1-9][0-9]*)?"
    if not re.fullmatch(pattern, tag):
        raise ValueError(f"Invalid release tag for /{channel}")
    digest = asset.get("digest") or ""
    if asset["state"] != "uploaded" or not re.fullmatch(r"sha256:[a-f0-9]{64}", digest):
        raise ValueError(f"Missing completed upload or SHA-256 for {tag}")
    template = Path(__file__).with_name("install-latest.sh.in").read_text()
    return template.replace("@TAG@", tag).replace("@SHA256@", digest.removeprefix("sha256:"))


def verify_installer(candidate):
    # Verify exactly the bytes whose hash the Pages bootstrap will enforce.
    _, tag, asset = candidate
    repo = "jnordlund/radverk"
    commit = subprocess.check_output(
        ["gh", "api", f"repos/{repo}/commits/refs%2Ftags%2F{tag}", "--jq", ".sha"], text=True).strip()
    if not re.fullmatch("[0-9a-f]{40}", commit):
        raise ValueError(f"Missing commit for {tag}")
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "radverk-linux.sh"
        subprocess.run(["gh", "release", "download", tag, "--repo", repo,
                        "--pattern", path.name, "--dir", tmp], check=True)
        if "sha256:" + sha256(path.read_bytes()).hexdigest() != asset["digest"]:
            raise ValueError(f"Installer changed for {tag}")
        verify_provenance(path, repo, tag, commit)


def build_site(releases, folder, release_tag=None, *, verify=False):
    latest = select(releases)
    tags = {channel: tag for channel, (_, tag, _) in latest.items()}
    if release_tag and release_tag not in tags.values():
        raise ValueError("The published release is not the latest in its channel")
    scripts = {channel: render(channel, latest.get(channel)) for channel in ("install", "preview")}
    if verify:
        for candidate in latest.values():
            verify_installer(candidate)
    folder.mkdir(exist_ok=True)
    for channel, script in scripts.items():
        (folder / channel).write_text(script)
    return tags


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--release-tag", help="Require this release in the generated site")
    parser.add_argument("--verify", action="store_true", help="Require GitHub build provenance for each installer")
    args = parser.parse_args()
    print(json.dumps(build_site(json.load(sys.stdin), args.folder, args.release_tag, verify=args.verify)))
