"""Attach both verified Linux packages to a tagged GitHub draft without publishing it."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import time

from linux_attestation import verification_command, verify_provenance
from linux_targets import TARGETS


def gh(*args):
    return subprocess.check_output(["gh", *args], text=True).strip()


def find_release(repo, tag):
    data = gh("api", "--paginate", f"repos/{repo}/releases?per_page=100", "--jq", ".[] | @json")
    releases = (json.loads(line) for line in data.split("\n") if line)
    matches = [r for r in releases if r["tag_name"] == tag]
    if len(matches) > 1:
        raise ValueError(f"Multiple releases for {tag}")
    return matches[0] if matches else None


def pending_files(release, preview, hashes, *, after_upload=False):
    if not release or not release["draft"] or release["prerelease"] != preview:
        raise ValueError("Expected an unpublished draft in the matching release channel")
    existing = {a["name"]: a for a in release["assets"]}
    missing = []
    for name, digest in hashes.items():
        asset = existing.get(name)
        if asset is None:
            missing.append(name)
        elif asset.get("digest") and asset["digest"] != "sha256:" + digest:
            raise ValueError(f"Refusing to overwrite {name} in the draft")
        elif asset["state"] != "uploaded" or not asset.get("digest"):
            if not after_upload:
                raise ValueError(f"Refusing to overwrite unverified {name} in the draft")
            missing.append(name)
    return missing


def wait_for_draft(repo, tag, preview, *, uploaded=None):
    # GitHub's release list can lag a successful write. Only repeat reads.
    for delay in (0, 1, 2, 4, 8, 16):
        if delay:
            print(f"Waiting {delay}s for GitHub to show the draft changes for {tag}", flush=True)
            time.sleep(delay)
        release = find_release(repo, tag)
        if release is None:
            error = f"GitHub draft for {tag} is not visible after retries"
        elif uploaded is None:
            return release
        else:
            missing = pending_files(release, preview, uploaded, after_upload=True)
            if not missing:
                return release
            error = f"Incomplete Linux upload for {tag} after retries: {', '.join(missing)}"
    raise ValueError(error)


def verify_tag(repo, tag, commit):
    # Resolve annotated and lightweight tags to the commit that was built.
    if gh("api", f"repos/{repo}/commits/refs%2Ftags%2F{tag}", "--jq", ".sha") != commit:
        raise ValueError("The tag no longer points to the built commit")


def package_hashes(folder, version):
    hashes = {}
    for target in TARGETS:
        archive, installer = target.archive(version), target.installer
        for name in (archive, archive + ".sha256", target.recipe, installer + ".sha256", installer):
            path = folder / name
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f"Missing or invalid package file {name}")
            hashes[name] = sha256(path.read_bytes()).hexdigest()
        for name in (archive, installer):
            if (folder / (name + ".sha256")).read_text() != f"{hashes[name]}  {name}\n":
                raise ValueError(f"Checksum mismatch for {name}")
    return hashes


def release_notes(channel, repo, tag, commit, hashes):
    command = f"""sh -c 'script=$(curl -fsSL https://radverk.dev/{channel}) && sh -c "$script"'"""
    notes = ("Install or update on x86-64 or ARM64 Linux with glibc 2.34 or newer. "
             "GitHub Actions verified Sigstore build provenance for all Linux files.\n\n"
             f"```sh\n{command}\n```\n\n"
             "To verify this version locally, choose your architecture and use a recent GitHub CLI.")
    for target in TARGETS:
        installer = target.installer
        verify = " ".join(verification_command(installer, repo, tag, commit))
        notes += (f"\n\n### Linux {target.arch}\n\n"
                  f"```sh\ngh release download {tag} --repo {repo} --pattern {installer} &&\\\n"
                  f"  {verify} &&\\\n  sh {installer} --with-tools\n```\n\n"
                  f"SHA-256 of `{installer}` is `{hashes[installer]}`.")
    return notes


def attach(folder, repo, tag, commit):
    match = re.fullmatch(r"v([0-9]+\.[0-9]+\.[0-9]+)(?:-linux\.([1-9][0-9]*))?", tag)
    if not match:
        raise ValueError("Invalid Linux release tag")
    base, number = match.groups()
    preview = number is not None
    hashes = package_hashes(folder, tag[1:])
    for name in hashes:
        verify_provenance(folder / name, repo, tag, commit)
    verify_tag(repo, tag, commit)
    release = find_release(repo, tag)
    if release is None:
        channel = "preview" if preview else "install"
        title = f"Radverk {base}" + (f" for Linux · Preview {number}" if preview else "")
        notes = release_notes(channel, repo, tag, commit, hashes)
        flags = ["--prerelease"] if preview else []
        gh("release", "create", tag, "--repo", repo, "--verify-tag", "--draft",
           "--target", commit, "--title", title, "--notes", notes, *flags)
        release = wait_for_draft(repo, tag, preview)
        verify_tag(repo, tag, commit)
    missing = pending_files(release, preview, hashes)
    if missing:
        gh("release", "upload", tag, "--repo", repo, *(folder / name for name in missing))
        wait_for_draft(repo, tag, preview, uploaded=hashes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    attach(args.folder, os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_REF_NAME"], os.environ["GITHUB_SHA"])
    print("Verified the Linux files in the release draft. Review and publish it on GitHub.")
