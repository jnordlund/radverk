"""Install the current checkout in a temporary prefix and test its CLI."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import re
import shutil
import sys
import subprocess
import tempfile
from threading import Thread

from install_archive import (Package, check_candidate, check_cli, output, package_binary,
                             package_environment, read_candidate, remap_paths, sha256)
from notices import write_notices
from release_macos import verify_signature

ROOT = Path(__file__).resolve().parents[1]


@contextmanager
def downloads(previous, current):
    # Only these three exact paths are available, never the checkout or HOME.
    routes = {
        f"/install/{previous.name}": previous.data,
        f"/corrupt/{current.name}": current.data[:-1],
        f"/upgrade/{current.name}": current.data,
    }
    fetched = set()

    class Handler(BaseHTTPRequestHandler):
        def serve(self):
            payload = routes.get(self.path)
            if payload is None:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", "application/gzip")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            if self.command == "GET":
                fetched.add(self.path)
                self.wfile.write(payload)

        do_HEAD = do_GET = serve

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}", fetched
        finally:
            server.shutdown()
            thread.join()


def prepare_homebrew(temp):
    # Use a disposable Homebrew checkout, including its own tap, cache and Cellar.
    source = Path(output("brew", "--repository"))
    prefix = temp / "brew"
    subprocess.run(["git", "clone", "--quiet", "--no-hardlinks", source, prefix], check=True)
    ruby = Path("Library/Homebrew/vendor/portable-ruby")
    shutil.copytree(source / ruby, prefix / ruby, symlinks=True)
    brew_home = temp / "brew-home"
    brew_home.mkdir()
    env = dict(HOME=str(brew_home), PATH="/usr/bin:/bin:/usr/sbin:/sbin", GIT_ALLOW_PROTOCOL="file",
               HOMEBREW_NO_AUTO_UPDATE="1", HOMEBREW_NO_ANALYTICS="1",
               HOMEBREW_NO_INSTALL_FROM_API="1", HOMEBREW_NO_INSTALL_CLEANUP="1",
               HOMEBREW_CACHE=str(temp / "cache"), HOMEBREW_LOGS=str(temp / "logs"))

    def brew(*args, **kwargs):
        brew_env = env
        if args[0] == "tap":
            brew_env = dict(env, GIT_ALLOW_PROTOCOL="https", GIT_TERMINAL_PROMPT="0")
        return subprocess.check_output([prefix / "bin/brew", *args], env=brew_env, cwd=temp,
                                       text=True, timeout=420 if args[0] == "test" else 180, **kwargs).strip()

    if Path(brew("--prefix")) != prefix or Path(brew("--cellar")) != prefix / "Cellar":
        raise RuntimeError("Expected an isolated Homebrew prefix and Cellar")

    # An upgrade with the API disabled would otherwise clone all of homebrew-core.
    (prefix / "Library/Taps/homebrew/homebrew-core/Formula").mkdir(parents=True)
    tap = prefix / "Library/Taps/radverk/homebrew-local"
    (tap / "Formula").mkdir(parents=True)
    subprocess.run(["git", "init", "--quiet", tap], check=True)
    return brew, prefix, env, tap / "Formula/radverk.rb"


SETTINGS = b'''[[profiles]]
id = "6c5230a2-66a2-4aa7-b148-e19c83f7fb0a"
name = "upgrade-test"
environment = "DEV"
group = "Test"
host = "sql.example.invalid"
port = 1433
database = "Sample"
user = "reader"
'''


def write_formula(recipe, version, url, revision, digest):
    recipe.write_text(f'''class Radverk < Formula
  desc "SQL Server workspace for the terminal"
  homepage "https://github.com/jnordlund/radverk"
  url "{url}"
  version "{version}"
  sha256 "{digest}"
  license "MIT"
  revision {revision}
  depends_on :macos
  depends_on arch: :arm64

  def install
    bin.install "radverk"
    doc.install "LICENSE", "THIRD-PARTY-NOTICES.txt", "COPYRIGHT-library.html"
  end

  test do
    assert_equal "radverk #{{version}}", shell_output("#{{bin}}/radverk --version").strip
  end
end
''', encoding="utf-8")


def uninstall(brew, formula, prefix, config):
    binary = prefix / "bin/radverk"
    rack = prefix / "Cellar/radverk"
    print(brew("uninstall", formula))
    for path in (binary, rack, prefix / "opt/radverk", prefix / "share/doc/radverk"):
        if os.path.lexists(path):
            raise RuntimeError(f"Homebrew left {path} after uninstall")
    if config.read_bytes() != SETTINGS:
        raise RuntimeError("Uninstall changed the synthetic profile")
    print("PASS  Homebrew removed Radverk and kept the synthetic profile", flush=True)


def candidate_install(temp, home, record_path, tap):
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise RuntimeError("Run the Homebrew candidate check on Apple Silicon")
    record = read_candidate(record_path, distribution=bool(tap))
    version = record["version"]
    brew, prefix, env, recipe = prepare_homebrew(temp)
    print(f"{datetime.now(timezone.utc).isoformat()} macOS {platform.mac_ver()[0]} "
          f"arm64 {brew('--version').splitlines()[0]}", flush=True)
    print(f"Candidate {record['revision']} ({record['signing']})", flush=True)

    if tap:
        print(f"Distribution tap {tap}", flush=True)
        print(brew("tap", tap))
        repo = Path(brew("--repository", tap))
        install_from_tap(temp, home, record, brew, prefix, env, tap, repo)
    else:
        print("Local rehearsal with a loopback download", flush=True)
        package = check_candidate(record_path.parent / record["archive"], record)
        with downloads(package, package) as (base, fetched):
            route = f"/install/{package.name}"
            write_formula(recipe, version, base + route, 0, package.digest)
            repo = recipe.parent.parent
            subprocess.run(["git", "add", "Formula/radverk.rb"], cwd=repo, env=env, check=True)
            subprocess.run(["git", "-c", "user.name=Radverk Test", "-c", "user.email=test@example.invalid",
                            "commit", "-qm", "Install the local candidate"], cwd=repo, env=env, check=True)
            install_from_tap(temp, home, record, brew, prefix, env, "radverk/local", repo, local=True)
            if route not in fetched:
                raise RuntimeError("Homebrew did not download the local candidate")


def install_from_tap(temp, home, record, brew, prefix, env, tap, repo, *, local=False):
    formula = f"{tap}/radverk"
    binary = prefix / "bin/radverk"
    rack = prefix / "Cellar/radverk"
    config = Path(env["HOME"]) / ".config/radverk/config.toml"
    if any(os.path.lexists(p) for p in (binary, rack, prefix / "opt/radverk", config)):
        raise RuntimeError("Expected an empty Radverk installation")
    revision = output("git", "rev-parse", "HEAD", cwd=repo)
    # Homebrew stores this one formula's trust in the disposable HOME.
    if (prefix / "Library/Homebrew/cmd/trust.rb").is_file():
        print(brew("trust", "--formula", formula))
    info, = json.loads(brew("info", "--json=v2", "--formula", formula))["formulae"]
    stable = info["urls"]["stable"]
    if (info["versions"]["stable"] != record["version"]
            or stable["checksum"] != record["sha256"]):
        raise RuntimeError("Tap version or SHA-256 differs from the build record")
    if not local and not stable["url"].startswith("https://"):
        raise RuntimeError("Expected an HTTPS distribution URL")
    print(f"Tap revision {revision}, URL {stable['url']}", flush=True)
    print(brew("fetch", "--formula", formula))
    cached = Path(brew("--cache", "--formula", formula))
    if not cached.resolve().is_relative_to(Path(env["HOMEBREW_CACHE"])):
        raise RuntimeError("Download was outside the isolated Homebrew cache")
    package = check_candidate(cached, record)
    print(f"PASS  Download SHA-256 {package.digest}", flush=True)
    print(brew("install", formula))
    keg = (prefix / "opt/radverk").resolve(strict=True)
    if keg.parent != rack or binary.resolve(strict=True) != keg / "bin/radverk":
        raise RuntimeError("Unexpected Homebrew links")
    package.check_keg(keg)
    identity = record["certificate"] if record["signing"] == "developer-id" else None
    verify_signature(keg / "bin/radverk", identity)
    check_cli(binary, record["version"], home)
    print(f"PASS  {binary} -> {keg}, all license files match", flush=True)
    print(brew("test", formula))
    config.parent.mkdir(parents=True, exist_ok=True)
    config.write_bytes(SETTINGS)
    if "upgrade-test" not in output(binary, "profile", "list", env=env, cwd=temp):
        raise RuntimeError("The synthetic profile is not readable")
    subprocess.run([sys.executable, ROOT / "scripts/test-terminal.py",
                    "--installed-demo", binary], check=True)
    uninstall(brew, formula, prefix, config)


def check_homebrew(temp, previous, current, version, home):
    brew, prefix, env, recipe = prepare_homebrew(temp)
    formula = "radverk/local/radverk"
    binary = prefix / "bin/radverk"
    rack = prefix / "Cellar/radverk"
    config = Path(env["HOME"]) / ".config/radverk/config.toml"

    def check_install(keg, expected):
        if binary.resolve(strict=True) != rack / keg / "bin/radverk":
            raise RuntimeError(f"Homebrew did not link {keg}")
        expected.check_keg(rack / keg)
        check_cli(binary, version, home)
        if config.read_bytes() != SETTINGS or "upgrade-test" not in output(
                binary, "profile", "list", env=env, cwd=temp):
            raise RuntimeError("Expected the original synthetic profile")
        print(f"PASS  Homebrew {keg} link, documents and profile, binary SHA-256 "
              f"{expected.files['radverk']}", flush=True)

    def reject_upgrade(corrupt_digest):
        try:
            brew("upgrade", formula, stderr=subprocess.STDOUT)
        except subprocess.CalledProcessError as error:
            if current.digest not in error.output or corrupt_digest not in error.output:
                print(error.output)
                raise
        else:
            raise RuntimeError("Homebrew accepted a truncated archive")
        if (rack / f"{version}_1").exists():
            raise RuntimeError("Failed upgrade left a new keg")
        print("PASS  Homebrew rejected the corrupt download", flush=True)

    with downloads(previous, current) as (base, fetched):
        for stage in ("install", "corrupt", "upgrade"):
            package = previous if stage == "install" else current
            route = f"/{stage}/{package.name}"
            write_formula(recipe, version, base + route, 0 if stage == "install" else 1, package.digest)
            if stage == "corrupt":
                reject_upgrade(sha256(current.data[:-1]))
            else:
                print(brew(stage, formula))
                print(brew("test", formula))
            if route not in fetched:
                raise RuntimeError(f"Homebrew did not download {route}")
            if stage == "install":
                config.parent.mkdir(parents=True, exist_ok=True)
                config.write_bytes(SETTINGS)
            if stage == "upgrade":
                check_install(f"{version}_1", current)
            else:
                check_install(version, previous)

    print(brew("cleanup", formula))
    if (rack / version).exists():
        raise RuntimeError("Homebrew cleanup left the old revision installed")
    check_install(f"{version}_1", current)
    uninstall(brew, formula, prefix, config)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--homebrew", action="store_true", help="also test a local Apple Silicon tap")
    parser.add_argument("--upgrade-from", type=Path, metavar="ARCHIVE",
                        help="install a trusted earlier local build of the same version first")
    parser.add_argument("--archive", action="store_true", help="keep the archive and SHA-256 under target")
    parser.add_argument("--candidate", type=Path, metavar="BUILD_JSON",
                        help="test a trusted candidate via isolated Homebrew and Rex without rebuilding")
    parser.add_argument("--tap", metavar="OWNER/NAME", help="use a trusted distribution tap for --candidate")
    args = parser.parse_args()
    if args.tap is not None and (not args.candidate or not re.fullmatch(
            r"[a-zA-Z0-9][a-zA-Z0-9-]*/[a-zA-Z0-9][a-zA-Z0-9_-]*", args.tap)):
        parser.error("--tap requires --candidate and a GitHub tap name OWNER/NAME")
    if args.candidate:
        if args.homebrew or args.archive or args.upgrade_from:
            parser.error("--candidate is a standalone installation test")
        target = ROOT / "target"
        target.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="radverk-candidate-", dir=target) as directory:
            temp = Path(directory).resolve()
            home = temp / "home"
            home.mkdir()
            candidate_install(temp, home, args.candidate, args.tap)
        return
    if args.upgrade_from and not args.homebrew:
        parser.error("--upgrade-from requires --homebrew")
    host = next(line.split()[1] for line in output("rustc", "-vV", cwd=ROOT).splitlines()
                if line.startswith("host:"))
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--filter-platform", host, "--format-version", "1"],
        cwd=ROOT))
    version = next(p["version"] for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    # Homebrew refuses to run if its own executable is in a sandbox-writable TMPDIR.
    target = Path(metadata["target_directory"])
    target.mkdir(parents=True, exist_ok=True)
    previous = None
    if args.upgrade_from:
        if args.archive and args.upgrade_from.resolve() == (target / args.upgrade_from.name).resolve():
            parser.error("Saving the new archive would overwrite the previous build")
        previous = Package.read(args.upgrade_from, previous=True)
    with tempfile.TemporaryDirectory(prefix="radverk-install-", dir=target) as directory:
        temp = Path(directory).resolve()
        home = temp / "home"
        home.mkdir()
        prefix = temp / "cargo"
        paths = remap_paths(ROOT, target)
        messages = subprocess.check_output(
            ["cargo", "install", "--locked", "--path", ".", "--root", prefix,
             "--message-format=json-render-diagnostics"], cwd=ROOT, text=True,
            env=package_environment(paths))
        binary = prefix / "bin/radverk"
        check_cli(binary, version, home)
        documents = write_notices(metadata, messages, temp)
        package = package_binary(temp, binary, version, host, documents, paths)
        print("PASS  No local build paths in the packaged binary or license documents", flush=True)
        # Run the validated archive member from a new directory, as a user would.
        unpacked = temp / "unpacked"
        package.unpack(unpacked)
        check_cli(unpacked / "radverk", version, home)
        if previous:
            package.check_upgrade_from(previous)
        if args.homebrew:
            check_homebrew(temp, previous or package, package, version, home)
        if args.archive:
            archive = temp / package.name
            checksum = temp / (archive.name + ".sha256")
            checksum.write_text(f"{package.digest}  {archive.name}\n", encoding="ascii")
            print(f"Checked local archive at {archive.replace(target / archive.name)}")
            print(f"SHA-256 at {checksum.replace(target / checksum.name)}")


if __name__ == "__main__":
    main()
