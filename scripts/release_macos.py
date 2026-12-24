"""Build a macOS candidate from a trusted commit. Never upload or publish it."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from homebrew import HELPERS, write_formula
from install_archive import DOCUMENTS, REX_PLUGIN, Package, check_cli, check_skills, output, package_binary, remap_paths

ROOT = Path(__file__).resolve().parents[1]
TARGET = "aarch64-apple-darwin"
IDENTIFIER = "io.github.jnordlund.radverk"


def developer_id(fingerprint):
    if not re.fullmatch(r"[a-fA-F0-9]{40}", fingerprint):
        raise ValueError("Supply a Developer ID Application certificate SHA-1 fingerprint")
    identities = output("/usr/bin/security", "find-identity", "-v", "-p", "codesigning")
    if not re.search(r'^\s*\d+\)\s+' + fingerprint.upper() + r'\s+"Developer ID Application: ',
                     identities, re.MULTILINE):
        raise ValueError("No matching valid Developer ID Application identity")
    return fingerprint.upper()


def sign(binary, identity):
    # Sign only the copy extracted from the test archive, never a Cargo artifact.
    subprocess.run(["/usr/bin/codesign", "--force", "--options", "runtime",
                    "--identifier", IDENTIFIER, "--sign", identity or "-",
                    "--timestamp" if identity else "--timestamp=none", binary], check=True)


def verify_binary(binary, sdk, identity):
    if output("xcrun", "lipo", "-archs", binary) != "arm64":
        raise ValueError("Expected an arm64-only executable")
    info = output("xcrun", "vtool", "-show-build", binary)
    if not re.search(r"^\s*platform MACOS$", info, re.MULTILINE) or not re.search(
            r"^\s*sdk " + re.escape(sdk) + r"(?:\.0)?$", info, re.MULTILINE):
        raise ValueError("Binary does not match the selected macOS SDK")
    verify_signature(binary, identity)


def verify_signature(binary, identity):
    requirement = f'identifier "{IDENTIFIER}"'
    if identity:
        # Apple's Developer ID Application issuer and leaf extensions (TN3127).
        requirement += (' and anchor apple generic'
                        ' and certificate 1[field.1.2.840.113635.100.6.2.6] exists'
                        ' and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
                        f' and certificate leaf = H"{identity}"')
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "-R=" + requirement,
                    binary], check=True)
    details = output("/usr/bin/codesign", "-dvvv", binary, stderr=subprocess.STDOUT)
    if not re.search(r"flags=.*\bruntime\b", details):
        raise ValueError("Missing hardened runtime")
    if identity:
        if not re.search(r"^Timestamp=.+", details, re.MULTILINE):
            raise ValueError("Missing secure timestamp")
    elif "Signature=adhoc" not in details:
        raise ValueError("Expected an ad hoc signature for local testing")


def build(revision, identity, xcode):
    commit = output("git", "rev-parse", "--verify", "--end-of-options",
                    revision + "^{commit}", cwd=ROOT)
    if identity is not None:
        identity = developer_id(identity)
    mode = "developer-id" if identity else "local"
    destination = ROOT / "target" / "candidates" / commit / mode
    if destination.exists():
        raise FileExistsError(f"Candidate already exists at {destination}")
    os.environ["DEVELOPER_DIR"] = str(xcode.resolve() / "Contents/Developer")
    os.environ["SDKROOT"] = output("xcrun", "--sdk", "macosx", "--show-sdk-path")
    sdk = output("xcrun", "--sdk", "macosx", "--show-sdk-version")
    record = dict(revision=commit, target=TARGET, signing=mode, certificate=identity,
                  xcode=output("xcodebuild", "-version").splitlines(), sdk=sdk,
                  sdk_build=output("xcrun", "--sdk", "macosx", "--show-sdk-build-version"),
                  rustc=output("rustc", "--version"), cargo=output("cargo", "--version"))
    if f"host: {TARGET}" not in output("rustc", "-vV").splitlines():
        raise ValueError("Use an Apple Silicon Mac with a native Rust toolchain")

    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
        work = Path(directory)
        source = work / "source"
        source.mkdir()
        snapshot = subprocess.check_output(["git", "archive", "--format=tar", commit], cwd=ROOT)
        subprocess.run(["/usr/bin/tar", "-xf", "-"], input=snapshot, cwd=source, check=True)
        target = work / "build"
        subprocess.run([sys.executable, "scripts/test-install.py", "--archive"], cwd=source,
                       env=dict(os.environ, CARGO_TARGET_DIR=str(target)), check=True)
        archive, = target.glob(f"radverk-*-{TARGET}.tar.gz")
        version = archive.name[len("radverk-"):-len(f"-{TARGET}.tar.gz")]
        paths = remap_paths(source, target)
        original = Package.read(archive, build_paths=paths, plugin=True)
        staged = work / "staged"
        original.unpack(staged)
        sign(staged / "radverk", identity)

        out = work / "candidate"
        out.mkdir()
        package = package_binary(out, staged / "radverk", version, TARGET,
                                 [staged / name for name in (*DOCUMENTS, *HELPERS, REX_PLUGIN)], paths)
        checksum = package.name + ".sha256"
        (out / checksum).write_text(f"{package.digest}  {package.name}\n", encoding="ascii")
        subprocess.run(["/usr/bin/shasum", "-a", "256", "-c", checksum], cwd=out, check=True)
        # Verify what the user would unpack, including the signature after archiving.
        unpacked = work / "unpacked"
        package.unpack(unpacked)
        binary = unpacked / "radverk"
        verify_binary(binary, sdk, identity)
        home = work / "home"
        home.mkdir()
        check_cli(binary, version, home)
        check_skills(binary, home, source=source)
        if any(package.files[name] != original.files[name] for name in (*DOCUMENTS, *HELPERS, REX_PLUGIN)):
            raise ValueError("License files, helpers or Rex plugin changed during signing")
        url = f"https://github.com/jnordlund/radverk/releases/download/v{version}/{package.name}"
        write_formula(out / "radverk.rb", version, url, 0, package.digest)
        record["dotnet_sdk"] = output("dotnet", "--version")
        record.update(version=version, archive=package.name, sha256=package.digest,
                      files=package.files)
        (out / "build.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
        out.rename(destination)
    print(f"Verified {mode} candidate at {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision", help="trusted Git commit or tag to build")
    parser.add_argument("--developer-id", metavar="SHA1",
                        help="sign with this Developer ID Application identity (default: ad hoc)")
    parser.add_argument("--xcode", type=Path, default=Path("/Applications/Xcode.app"))
    args = parser.parse_args()
    build(args.revision, args.developer_id, args.xcode)
