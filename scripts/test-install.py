"""Install the current checkout in a temporary prefix and test its CLI."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
from threading import Thread

from install_archive import Package, package_environment, remap_paths, sha256
from notices import write_notices

ROOT = Path(__file__).resolve().parents[1]


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, timeout=60, **kwargs).strip()


def check_cli(binary, version, home):
    env = dict(os.environ, HOME=str(home))
    env.pop("RADVERK_CONFIG_DIR", None)

    def cli(*args):
        return output(binary, *args, cwd=home, env=env,
                      stdin=subprocess.DEVNULL, stderr=subprocess.STDOUT)

    for flag in ("--version", "-V"):
        if cli(flag) != f"radverk {version}":
            raise RuntimeError(f"Unexpected version from {binary} {flag}")
    if "--version" not in cli("--help") or cli("profile", "list") or any(home.iterdir()):
        raise RuntimeError("Expected help, an empty profile list and no files in HOME")
    print(f"PASS  radverk {version} in {binary.parent}", flush=True)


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
    result = Package.read(archive, build_paths=paths)
    for path in files:
        if result.files[path.name] != sha256(path.read_bytes()):
            raise RuntimeError(f"Archive mismatch for {path.name}")
    return result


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
        return subprocess.check_output([prefix / "bin/brew", *args], env=env, cwd=temp,
                                       text=True, timeout=180, **kwargs).strip()

    if Path(brew("--prefix")) != prefix or Path(brew("--cellar")) != prefix / "Cellar":
        raise RuntimeError("Expected an isolated Homebrew prefix and Cellar")

    # An upgrade with the API disabled would otherwise clone all of homebrew-core.
    (prefix / "Library/Taps/homebrew/homebrew-core/Formula").mkdir(parents=True)
    tap = prefix / "Library/Taps/radverk/homebrew-local"
    (tap / "Formula").mkdir(parents=True)
    subprocess.run(["git", "init", "--quiet", tap], check=True)
    return brew, prefix, env, tap / "Formula/radverk.rb"


def check_homebrew(temp, previous, current, version, home):
    brew, prefix, env, recipe = prepare_homebrew(temp)
    formula = "radverk/local/radverk"
    binary = prefix / "bin/radverk"
    rack = prefix / "Cellar/radverk"
    config = Path(env["HOME"]) / ".config/radverk/config.toml"
    settings = b'''[[profiles]]
id = "6c5230a2-66a2-4aa7-b148-e19c83f7fb0a"
name = "upgrade-test"
environment = "DEV"
group = "Test"
host = "sql.example.invalid"
port = 1433
database = "Sample"
user = "reader"
'''

    def write_formula(url, revision, digest):
        recipe.write_text(f'''class Radverk < Formula
  desc "SQL Server workspace for the terminal"
  homepage "https://radverk.invalid/"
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

    def check_install(keg, expected):
        if binary.resolve(strict=True) != rack / keg / "bin/radverk":
            raise RuntimeError(f"Homebrew did not link {keg}")
        expected.check_keg(rack / keg)
        check_cli(binary, version, home)
        if config.read_bytes() != settings or "upgrade-test" not in output(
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
            write_formula(base + route, 0 if stage == "install" else 1, package.digest)
            if stage == "corrupt":
                reject_upgrade(sha256(current.data[:-1]))
            else:
                print(brew(stage, formula))
                print(brew("test", formula))
            if route not in fetched:
                raise RuntimeError(f"Homebrew did not download {route}")
            if stage == "install":
                config.parent.mkdir(parents=True, exist_ok=True)
                config.write_bytes(settings)
            if stage == "upgrade":
                check_install(f"{version}_1", current)
            else:
                check_install(version, previous)

    print(brew("cleanup", formula))
    if (rack / version).exists():
        raise RuntimeError("Homebrew cleanup left the old revision installed")
    check_install(f"{version}_1", current)
    print(brew("uninstall", formula))
    for path in (binary, rack, prefix / "opt/radverk", prefix / "share/doc/radverk"):
        if os.path.lexists(path):
            raise RuntimeError(f"Homebrew left {path} after uninstall")
    if config.read_bytes() != settings:
        raise RuntimeError("Uninstall changed the synthetic profile")
    print("PASS  Homebrew removed Radverk and kept the synthetic profile", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--homebrew", action="store_true", help="also test a local Apple Silicon tap")
    parser.add_argument("--upgrade-from", type=Path, metavar="ARCHIVE",
                        help="install a trusted earlier local build of the same version first")
    parser.add_argument("--archive", action="store_true", help="keep the archive and SHA-256 under target")
    args = parser.parse_args()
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
        unpacked = temp / "unpacked" / "radverk"
        unpacked.parent.mkdir()
        with tarfile.open(fileobj=BytesIO(package.data), mode="r:gz") as archive:
            unpacked.write_bytes(archive.extractfile("radverk").read())
        unpacked.chmod(0o755)
        check_cli(unpacked, version, home)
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
