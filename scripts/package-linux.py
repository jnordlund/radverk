"""Build the standalone Linux installer, portable archive and local Arch recipe."""
import argparse
import base64
from io import BytesIO
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile

from homebrew import build_helpers
from install_archive import check_cli, output, package_binary, package_environment, remap_paths, sha256
from notices import ROOT, write_notices

TARGET = "x86_64-unknown-linux-gnu"


def release_version(base, tag):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", base):
        raise ValueError("Expected a numeric Cargo version")
    if tag is None:
        return base
    if not re.fullmatch(rf"v{re.escape(base)}(?:-linux\.[1-9][0-9]*)?", tag):
        raise ValueError(f"Expected v{base} or v{base}-linux.N with a positive preview number")
    return tag[1:]


def write_installer(folder, package, version):
    template = (ROOT / "scripts/install-linux.sh.in").read_text()
    script = template.replace("@VERSION@", version).replace("@SHA256@", package.digest)
    # Minimal Linux images may have gzip but no tar. Locate the executable at build time.
    with tarfile.open(fileobj=BytesIO(package.data), mode="r:gz") as archive:
        entry = archive.getmember("radverk")
        script = script.replace("@OFFSET@", str(entry.offset_data)).replace("@SIZE@", str(entry.size))
    script = script.replace("@BINARY_SHA256@", package.files["radverk"])
    installer = folder / "radverk-linux.sh"
    installer.write_bytes(script.encode().replace(b"@PAYLOAD@\n", base64.encodebytes(package.data)))
    installer.chmod(0o755)
    return installer


def check_runtime(binary):
    # A distro's libssl soname can change independently of its glibc version.
    dynamic = output("readelf", "-dW", binary)
    needed = set(re.findall(r"\(NEEDED\).*?\[(.*?)\]", dynamic))
    allowed = {"libc.so.6", "libm.so.6", "libgcc_s.so.1", "ld-linux-x86-64.so.2",
               "libpthread.so.0", "libdl.so.2", "librt.so.1"}
    if "libc.so.6" not in needed or needed - allowed or re.search(r"\((?:RUNPATH|RPATH)\)", dynamic):
        raise RuntimeError(f"Unexpected dynamic linking: {dynamic}")
    versions = re.findall(r"Name: GLIBC_([0-9.]+)", output("readelf", "-VW", binary))
    newest = max(tuple(map(int, v.split("."))) for v in versions)
    if newest > (2, 34):
        raise RuntimeError(f"Build against an older glibc. Found GLIBC_{'.'.join(map(str, newest))}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", help="Release tag to embed, e.g. v0.1.1-linux.3")
    parser.add_argument("--test-tools", action="store_true",
                        help="Also download and test the private runtime and both tools")
    parser.add_argument("--link-dir", type=Path, help="Additional native library directory for final linking")
    args = parser.parse_args()
    if f"host: {TARGET}" not in output("rustc", "-vV", cwd=ROOT).splitlines():
        parser.error(f"Build on {TARGET}")
    metadata = json.loads(output("cargo", "metadata", "--locked", "--filter-platform", TARGET,
                                 "--format-version", "1", cwd=ROOT))
    root = next(p for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    try:
        version = release_version(root["version"], args.tag)
    except ValueError as error:
        parser.error(str(error))
    target = Path(metadata["target_directory"])
    dest = target / "linux"
    dest.mkdir(parents=True, exist_ok=True)
    paths = remap_paths(ROOT, target)
    env = package_environment(paths)
    env["RADVERK_LINUX_VERSION"] = version
    # Explicit paths keep openssl-sys from selecting shared libraries via pkg-config.
    for key, var in (("OPENSSL_LIB_DIR", "libdir"), ("OPENSSL_INCLUDE_DIR", "includedir")):
        if key not in env:
            env[key] = output("pkg-config", f"--variable={var}", "openssl")
    env["OPENSSL_STATIC"] = "1"
    for lib in ("libssl.a", "libcrypto.a"):
        if not (Path(env["OPENSSL_LIB_DIR"]) / lib).is_file():
            parser.error(f"Missing {lib} in OPENSSL_LIB_DIR")
    cmd = ["cargo", "rustc", "--locked", "--release", "--bin", "radverk",
           "--message-format=json-render-diagnostics"]
    if args.link_dir:
        cmd.extend(["--", "-L", f"native={args.link_dir.resolve(strict=True)}"])
    messages = subprocess.check_output(cmd, cwd=ROOT, env=env, text=True)
    with tempfile.TemporaryDirectory(dir=target) as directory:
        temp = Path(directory)
        binary = temp / "radverk"
        subprocess.run(["strip", "--strip-unneeded", "-o", binary, target / "release/radverk"], check=True)
        check_runtime(binary)
        docs = write_notices(metadata, messages, temp)
        with docs[1].open("ab") as notices:
            notices.write(b"\n\nStatically linked OpenSSL\n")
            notices.write(Path(env.get("OPENSSL_COPYRIGHT", "/usr/share/doc/libssl-dev/copyright")).read_bytes())
            notices.write(Path("/usr/share/common-licenses/Apache-2.0").read_bytes())
        # Ship just our two assemblies. The online installer fetches the pinned
        # Microsoft runtime and SqlPackage directly, as the Homebrew formula does.
        helpers = build_helpers(temp)
        package = package_binary(temp, binary, version, TARGET, [*docs, *helpers], paths)
        package.unpack(temp / "unpacked")
        home = temp / "home"
        home.mkdir()
        check_cli(temp / "unpacked/radverk", version, home)
        installer = write_installer(temp, package, version)
        env = dict(os.environ, HOME=str(home), RADVERK_INSTALL_TOOLS="0")
        subprocess.run(["sh"], input=installer.read_bytes(), env=env, check=True)
        if (home / ".local/bin/radverk").read_bytes() != binary.read_bytes():
            raise RuntimeError("Installer changed the packaged binary")
        if args.test_tools:
            subprocess.run(["sh", installer, "--with-tools", "--replace"], env=env, check=True)
            tools = home / ".local/libexec/radverk"
            if output(tools / "radverk-bacpac", "--self-test", env=env) != "DacFx ready":
                raise RuntimeError("Installed BACPAC tool failed")
            formatted = output(tools / "radverk-sql", "format", "0", "0", input="select 1 as x;", env=env)
            if json.loads(formatted)["formatted"] != "SELECT 1 AS x;":
                raise RuntimeError("Installed SQL formatter failed")
        recipe = (ROOT / "scripts/PKGBUILD.in").read_text()
        # Arch forbids hyphens in pkgver. Keep the release tag in the source filename.
        pkgver = version.replace("-linux.", "linux")
        (temp / "PKGBUILD").write_text(recipe.replace("@PKGVER@", pkgver).replace("@ARCHIVE@", package.name)
                                      .replace("@SHA256@", package.digest))
        for name, digest in [(installer.name, sha256(installer.read_bytes())), (package.name, package.digest)]:
            (temp / (name + ".sha256")).write_text(f"{digest}  {name}\n")
        for name in (installer.name, installer.name + ".sha256", package.name, package.name + ".sha256", "PKGBUILD"):
            print((temp / name).replace(dest / name))


if __name__ == "__main__":
    main()
