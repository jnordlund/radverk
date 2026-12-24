"""Build and inspect Radverk archives and compare them with an installed keg."""
from dataclasses import dataclass
import hashlib
import json
from io import BytesIO
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile

from homebrew import HELPERS


REX_PLUGIN = "radverk.lua"
DOCUMENTS = ("LICENSE", "THIRD-PARTY-NOTICES.txt", "COPYRIGHT-library.html")


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, timeout=60, **kwargs).strip()


def check_cli(binary, version, home):
    env = dict(os.environ, HOME=str(home))
    env.pop("RADVERK_CONFIG_DIR", None)
    env.pop("XDG_CONFIG_HOME", None)

    def cli(*args):
        return output(binary, *args, cwd=home, env=env,
                      stdin=subprocess.DEVNULL, stderr=subprocess.STDOUT)

    for flag in ("--version", "-V"):
        if cli(flag) != f"radverk {version}":
            raise RuntimeError(f"Unexpected version from {binary} {flag}")
    if "--version" not in cli("--help") or cli("profile", "list") or any(home.iterdir()):
        raise RuntimeError("Expected help, an empty profile list and no files in HOME")
    print(f"PASS  radverk {version} in {binary.parent}", flush=True)


def check_skills(binary, parent, *, source=None):
    """Check managed copies without starting a real agent or Rex."""
    with tempfile.TemporaryDirectory(dir=parent) as tmp:
        home = Path(tmp)
        local = home / "bin"
        local.mkdir()
        trap = local / "rex"
        trap.write_text("#!/bin/sh\n: > rex-called\nexit 1\n")
        trap.chmod(0o755)
        env = dict(HOME=tmp, PATH=str(local), RADVERK_BLOCK="stale")
        for harness in ("agents", "claude"):
            args = ("--harness", harness)
            output(binary, "skill", "install", *args, cwd=home, env=env)
            copy = home / f".{harness}/skills/radverk"
            if source:
                bundle = source / ".agents/skills/radverk"
                for name in ("SKILL.md", "agents/openai.yaml", "references/mcp-cli.md", "references/rex.md"):
                    if (copy / name).read_bytes() != (bundle / name).read_bytes():
                        raise RuntimeError(f"Incorrect packaged skill file: {name}")
            # A candidate under test can come from a different checkout.
            # Compare the installed references with its own guide commands.
            on_path = dict(env, PATH=os.pathsep.join((str(local), str(binary.parent))))
            for name, flags in (("rex", ["--blocks"]), ("mcp-cli", [])):
                reference = copy / f"references/{name}.md"
                guide = output("radverk", "skill", "guide", *flags, cwd=home, env=on_path)
                if reference.read_text(encoding="utf-8").strip() != guide:
                    raise RuntimeError(f"Guide mismatch for {harness}: {name}")
            output(binary, "skill", "remove", *args, cwd=home, env=env)
            if copy.exists() or (home / "rex-called").exists():
                raise RuntimeError(f"Unexpected Rex discovery or incomplete removal for {harness}")
    print("PASS  Packaged Codex and Claude skills and both offline guides", flush=True)


def package_binary(temp, binary, version, host, documents, paths):
    def anonymous(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        return info

    archive = temp / f"radverk-{version}-{host}.tar.gz"
    files = [binary, *documents]
    with tarfile.open(archive, "w:gz") as package:
        for path in files:
            package.add(path, arcname=path.name, filter=anonymous)
    result = Package.read(archive, build_paths=paths, plugin=host.endswith("-apple-darwin"))
    for path in files:
        if result.files[path.name] != sha256(path.read_bytes()):
            raise RuntimeError(f"Archive mismatch for {path.name}")
    return result


def read_candidate(path, *, distribution=False, previous=False):
    """A trusted build record pins the expected download before Homebrew runs it."""
    record = json.loads(path.read_text(encoding="utf-8"))
    version = record["version"]
    target = "aarch64-apple-darwin"
    helpers = () if version == "0.1.0" else HELPERS
    required = {"radverk", *DOCUMENTS, *helpers, REX_PLUGIN}
    # Only an explicitly selected upgrade baseline may predate Rex Blocks.
    if previous and REX_PLUGIN not in record["files"]:
        required.remove(REX_PLUGIN)
    if (not re.fullmatch(r"\d+\.\d+\.\d+", version)
            or record["target"] != target
            or record["archive"] != f"radverk-{version}-{target}.tar.gz"
            or not re.fullmatch(r"[0-9a-f]{40}", record["revision"])
            or not re.fullmatch(r"[0-9a-f]{64}", record["sha256"])
            or set(record["files"]) != required
            or not all(re.fullmatch(r"[0-9a-f]{64}", h) for h in record["files"].values())):
        raise ValueError("Invalid Apple Silicon candidate record")
    if record["signing"] not in ("local", "developer-id"):
        raise ValueError("Unknown signing mode")
    if record["signing"] == "developer-id" and not re.fullmatch(
            r"[A-F0-9]{40}", record.get("certificate") or ""):
        raise ValueError("Missing Developer ID fingerprint")
    if distribution and record["signing"] != "developer-id":
        raise ValueError("A distribution tap requires a Developer ID candidate")
    return record


def check_candidate_upgrade(previous, current):
    if previous["sha256"] == current["sha256"] or previous["files"]["radverk"] == current["files"]["radverk"]:
        raise ValueError("An upgrade requires distinct archives and binaries")
    if tuple(map(int, current["version"].split("."))) < tuple(map(int, previous["version"].split("."))):
        raise ValueError("A candidate upgrade cannot downgrade the version")


def check_candidate(path, record):
    package = Package.read(path, plugin=REX_PLUGIN in record["files"])
    if package.digest != record["sha256"] or package.files != record["files"]:
        raise ValueError("Archive or member SHA-256 differs from the build record")
    return package


def remap_paths(root, target):
    """Map the checkout and Cargo inputs only for the packaged build."""
    home = Path.home()
    cargo = root / (os.environ.get("CARGO_HOME") or home / ".cargo")
    paths = {}
    for path, name in ((home, "user"), (cargo, "cargo"), (root, "source"), (target, "target")):
        for source in (path.absolute(), path.resolve()):
            if source != source.parent:
                paths[str(source)] = f"/radverk-build/{name}"
    return paths


def package_environment(paths):
    env = os.environ.copy()
    # Cargo's encoded form keeps paths with spaces intact. Preserve caller flags.
    encoded = env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    flags = env.pop("RUSTFLAGS", "").split()
    if encoded is not None:
        flags = encoded.split("\x1f") if encoded else []
    # rustc uses the last matching prefix, so nested roots must come last.
    for source in sorted(paths, key=len):
        flags.append(f"--remap-path-prefix={source}={paths[source]}")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    return env


def sha256(data):
    return hashlib.sha256(data).hexdigest()


@dataclass
class Package:
    name: str
    data: bytes
    digest: str
    files: dict

    @classmethod
    def read(cls, path, *, previous=False, build_paths=(), plugin=False):
        data = path.read_bytes()
        digest = sha256(data)
        if previous:
            checksum = path.with_name(path.name + ".sha256")
            if checksum.read_text(encoding="ascii") != f"{digest}  {path.name}\n":
                raise ValueError("Previous archive does not match its .sha256 file")
        # A trusted older build may predate path remapping. Only gate new packages.
        # A short container mount such as /work also occurs in src/workspace.rs.
        # Match directory boundaries, including a standalone embedded path.
        build_dirs = [re.compile(re.escape(os.fsencode(p)) + rb"(?=/|\x00|$)") for p in build_paths]
        files = {}
        with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
            for entry in archive:
                if (not entry.isfile() or entry.name in files
                        or entry.name not in ("radverk", *DOCUMENTS, *HELPERS, REX_PLUGIN) or not entry.size):
                    raise ValueError(f"Unexpected archive entry: {entry.name}")
                if entry.name == "radverk" and not entry.mode & 0o111:
                    raise ValueError("The archived binary is not executable")
                payload = archive.extractfile(entry).read()
                if not previous and (any(prefix in payload for prefix in (b"/Users/", b"/home/", b"/var/folders/"))
                                     or any(pattern.search(payload) for pattern in build_dirs)):
                    raise ValueError(f"Local build path in archived {entry.name}")
                files[entry.name] = sha256(payload)
        required = {"radverk", *DOCUMENTS}
        if plugin or (previous and REX_PLUGIN in files):
            required.add(REX_PLUGIN)
        if set(files) not in (required, required.union(HELPERS)):
            raise ValueError("Incomplete Radverk archive")
        return cls(path.name, data, digest, files)

    def unpack(self, folder):
        """Write only the validated regular files with known permissions."""
        folder.mkdir()
        with tarfile.open(fileobj=BytesIO(self.data), mode="r:gz") as archive:
            for name in self.files:
                path = folder / name
                path.write_bytes(archive.extractfile(name).read())
                path.chmod(0o755 if name == "radverk" else 0o644)

    def check_upgrade_from(self, previous):
        if self.name != previous.name:
            raise ValueError(f"Expected an earlier build named {self.name} for this revision test")
        if self.files["radverk"] == previous.files["radverk"]:
            raise ValueError("The previous and current archives contain the same binary")

    def check_keg(self, keg: Path):
        for name, digest in self.files.items():
            folder = "bin" if name == "radverk" else "share/doc/radverk"
            if name in HELPERS:
                folder = "libexec/radverk/sqlpackage"
            if name == REX_PLUGIN:
                folder = "share/radverk/rex"
            path = keg / folder / name
            if sha256(path.read_bytes()) != digest:
                raise RuntimeError(f"Installed {name} does not match its archive")
