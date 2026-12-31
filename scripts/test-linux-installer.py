"""Exercise the standalone installer without compiling Radverk or touching the user's home."""
from hashlib import sha256
import os
from pathlib import Path
import re
import runpy
import subprocess
import tarfile
import tempfile
import time
import unittest
from unittest.mock import patch
import zipfile

from homebrew import HELPERS
from install_archive import DOCUMENTS, REX_PLUGIN, package_binary

builder = runpy.run_path(str(Path(__file__).with_name("package-linux.py")))
hosts = {t.arch: t for t in builder["TARGETS"]}


class ReleaseVersionTests(unittest.TestCase):
    def test_release_and_preview_tags(self):
        version = builder["release_version"]
        self.assertEqual(version("1.2.3", None), "1.2.3")
        self.assertEqual(version("1.2.3", "v1.2.3"), "1.2.3")
        self.assertEqual(version("1.2.3", "v1.2.3-linux.12"), "1.2.3-linux.12")
        for tag in ("v1.2.4-linux.1", "v1.2.3-linux.0", "v1.2.3-linux.01", "v1.2.3-linux.x"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                version("1.2.3", tag)


class RuntimeTests(unittest.TestCase):
    def check(self, arch, interpreter, dynamic="", version="2.34"):
        headers = f"[Requesting program interpreter: {interpreter}]" if interpreter else ""
        with patch("subprocess.check_output", side_effect=[
                headers, "(NEEDED) Shared library: [libc.so.6]\n" + dynamic, f"Name: GLIBC_{version}"]):
            builder["check_runtime"]("radverk", hosts[arch])

    def test_native_loader_required_and_optional_loader_dependency(self):
        x64 = "/lib64/ld-linux-x86-64.so.2"
        arm = "/lib/ld-linux-aarch64.so.1"
        for arch, native, other in [("aarch64", arm, x64), ("x86_64", x64, arm)]:
            with self.subTest(arch=arch):
                self.check(arch, native)
                self.check(arch, native, f"(NEEDED) Shared library: [{Path(native).name}]")
                for wrong in ("", other, f"/tmp/{Path(native).name}"):
                    with self.assertRaisesRegex(RuntimeError, "ELF interpreter"):
                        self.check(arch, wrong)
                with self.assertRaisesRegex(RuntimeError, "dynamic linking"):
                    self.check(arch, native, f"(NEEDED) Shared library: [{Path(other).name}]")

    def test_portability_checks(self):
        for host in hosts.values():
            for entry in ("(NEEDED) [libssl.so.3]", "(NEEDED) [libcrypto.so.3]", "(RUNPATH)", "(RPATH)"):
                with self.subTest(arch=host.arch, entry=entry), self.assertRaisesRegex(RuntimeError, "dynamic"):
                    self.check(host.arch, host.interpreter, entry)
            for version in ("2.35", "ABI_DT_RELR"):
                with self.subTest(arch=host.arch, version=version), self.assertRaisesRegex(RuntimeError, "glibc"):
                    self.check(host.arch, host.interpreter, version=version)


class InstallerTests(unittest.TestCase):
    arch = "x86_64"
    suffix = ""
    runtime = "linux-x64"

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.home = self.root / "test home"
        self.dest = self.home / ".local/bin/radverk"
        self.tools = self.home / ".local/libexec/radverk"
        self.receipt = self.home / ".local/share/radverk/installed.sha256"
        (self.root / "bin").mkdir()
        self.fake_uname("Linux " + self.arch)
        self.binary = self.root / "radverk"
        version = builder["release_version"]("1.2.3", "v1.2.3-linux.3")
        self.binary.write_text(f"#!/bin/sh\necho 'radverk {version}'\n")
        self.binary.chmod(0o755)
        docs = [self.root / name for name in (*DOCUMENTS, *HELPERS, REX_PLUGIN)]
        for doc in docs:
            doc.write_text("test")
        host = hosts[self.arch]
        self.package = package_binary(self.root, self.binary, version, host.triple, docs, {})
        self.installer = builder["write_installer"](self.root, self.package, version, host)
        self.recipe = builder["write_recipe"](self.root, self.package, version, host)
        (self.root / self.package.name).unlink()

    def fake_uname(self, platform):
        uname = self.root / "bin/uname"
        uname.write_text(f"#!/bin/sh\ntest \"$1\" = -sm && echo '{platform}'\n")
        uname.chmod(0o755)

    def install(self, *args, success=True, on_path=False, pipe=False):
        path = f"{self.root}/bin:/usr/bin:/bin"
        if on_path:
            path = str(self.dest.parent) + ":" + path
        command = ["sh", "-s", "--", *args] if pipe else ["sh", self.installer, *args]
        result = subprocess.run(command, input=self.installer.read_text() if pipe else None,
                                env=dict(HOME=str(self.home), PATH=path),
                                cwd=self.root, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode == 0, success, result.stderr)
        self.assertEqual(list(self.dest.parent.glob(".radverk.*")), [])
        self.assertEqual(list(self.tools.parent.glob(".radverk.*")), [])
        self.assertEqual(list(self.receipt.parent.glob(".radverk.*")), [])
        if success:
            self.assertEqual(self.receipt.read_text().strip(), sha256(self.dest.read_bytes()).hexdigest())
        else:
            self.assertNotIn("Installed ", result.stdout)
        return result.stdout

    def fake_downloads(self):
        # Test the real extraction, launchers and checksums with small local fixtures.
        commands = self.root / "bin"
        curl = commands / "curl"
        curl.write_text("""#!/bin/sh
set -eu
while [ "$1" != -o ]; do shift; done
cp "${2##*/}" "$2"
""")
        curl.chmod(0o755)
        dotnet = self.root / "dotnet"
        dotnet.write_text("""#!/bin/sh
set -eu
test "$1" = exec && test -f "$3" && test -f "$5" && test -f "$6" || exit 1
case "${6##*/} $7" in
    'radverk-sql.dll format') echo 'SELECT 1 AS x;' ;;
    'radverk-bacpac.dll --self-test') test ! -f fail-test; echo 'DacFx ready' ;;
    *) exit 1 ;;
esac
""")
        dotnet.chmod(0o755)
        runtime = self.root / "runtime.tar.gz"
        with tarfile.open(runtime, "w:gz") as archive:
            archive.add(dotnet, arcname="dotnet")
        package = self.root / "sqlpackage.nupkg"
        with zipfile.ZipFile(package, "w") as archive:
            archive.writestr("license.txt", "license")
            for name in ("deps", "runtimeconfig"):
                archive.writestr(f"tools/net10.0/any/sqlpackage.{name}.json", "{}")
        downloads = [runtime, package]
        for name, assembly in [("xelite", "Microsoft.SqlServer.XEvent.XELite"), ("hashing", "System.IO.Hashing")]:
            downloads.append(self.root / f"{name}.nupkg")
            with zipfile.ZipFile(downloads[-1], "w") as archive:
                archive.writestr(f"lib/net8.0/{assembly}.dll", "test")
        hashes = iter(sha256(path.read_bytes()).hexdigest() for path in downloads)
        script, count = re.subn(r"(?m)^        '[a-f0-9]{64}'$", lambda _: f"        '{next(hashes)}'",
                                self.installer.read_text())
        self.assertEqual(count, 4)
        self.installer.write_text(script)

    def test_package_names_and_pins(self):
        self.assertEqual(self.package.name, f"radverk-1.2.3-linux.3-{self.arch}-unknown-linux-gnu.tar.gz")
        self.assertEqual(self.installer.name, f"radverk-linux{self.suffix}.sh")
        self.assertEqual(self.recipe.name, f"PKGBUILD{self.suffix}")
        script = self.installer.read_text()
        self.assertIn(f"dotnet-runtime-10.0.16-{self.runtime}.tar.gz", script)
        self.assertIn(hosts[self.arch].runtime_sha256, script)
        self.assertNotRegex(script, r"@[A-Z0-9_]+@")
        recipe = self.recipe.read_text()
        self.assertIn(REX_PLUGIN, self.package.files)
        self.assertIn("/usr/share/radverk/rex/radverk.lua", recipe)
        self.assertIn("pkgver=1.2.3linux3", recipe)
        self.assertIn(f"arch=('{self.arch}')", recipe)
        self.assertIn(f'source=("{self.package.name}")', recipe)
        self.assertIn(f"sha256sums=('{self.package.digest}')", recipe)
        subprocess.run(["bash", "-n", self.recipe], check=True)

    def test_wrong_platform_rejected_before_home_is_touched(self):
        other = "aarch64" if self.arch == "x86_64" else "x86_64"
        for platform in ("Linux " + other, "Linux i686", "Darwin " + self.arch):
            with self.subTest(platform=platform):
                self.fake_uname(platform)
                self.install("--replace", pipe=True, success=False)
                self.assertFalse(self.home.exists())

    def test_tools_and_failed_updates(self):
        self.fake_downloads()
        self.install()
        self.assertFalse(self.tools.exists())
        self.install("--with-tools", pipe=True)
        for name in HELPERS:
            self.assertEqual((self.tools / "sqlpackage" / name).read_text(), "test")
        self.assertTrue((self.tools / "SQLPACKAGE-LICENSE.txt").is_file())
        for dll in ("System.IO.Hashing.dll", "Microsoft.SqlServer.XEvent.XELite.dll"):
            self.assertTrue((self.tools / "sqlpackage/xel" / dll).is_file())
        self.dest.write_text("old")
        previous = self.tools / "old"
        previous.touch()
        failure = self.root / "fail-test"
        failure.touch()
        self.install("--with-tools", "--replace", success=False)
        failure.unlink()
        self.assertTrue(previous.exists())
        self.assertEqual(self.dest.read_text(), "old")
        self.install("--with-tools", "--replace")
        self.assertFalse(previous.exists())
        self.assertEqual(self.dest.read_bytes(), self.binary.read_bytes())
        for file in ("sqlpackage.nupkg", "runtime.tar.gz"):
            (self.root / file).write_bytes(b"corrupt")
            self.install("--with-tools", "--replace", success=False)
            self.assertTrue((self.tools / "radverk-sql").is_file())

    def test_binary_install_failure_restores_old_tools(self):
        self.fake_downloads()
        self.install("--with-tools")
        previous = self.tools / "old"
        previous.touch()
        move = self.root / "bin/mv"
        move.write_text("""#!/bin/sh
if [ "$1" = -fT ]; then exit 1; fi
exec /bin/mv "$@"
""")
        move.chmod(0o755)
        self.install("--with-tools", "--replace", success=False)
        self.assertTrue(previous.exists())

    def test_receipt_failure_restores_binary_and_tools(self):
        self.fake_downloads()
        move = self.root / "bin/mv"
        move.write_text("""#!/bin/sh
if [ "${3-}" = "$HOME/.local/share/radverk/installed.sha256" ]; then exit 1; fi
exec /bin/mv "$@"
""")
        move.chmod(0o755)
        self.install("--with-tools", success=False)
        self.assertFalse(self.dest.exists())
        self.assertFalse(self.tools.exists())
        self.assertFalse(self.receipt.exists())

        self.dest.write_text("old")
        self.receipt.write_text("previous receipt")
        self.tools.mkdir()
        (self.tools / ".radverk-managed").touch()
        (self.tools / "previous").touch()
        for args in [("--replace",), ("--with-tools", "--replace")]:
            self.install(*args, success=False)
            self.assertEqual(self.dest.read_text(), "old")
            self.assertEqual(self.receipt.read_text(), "previous receipt")
            self.assertTrue((self.tools / "previous").exists())

    def test_concurrent_updates_serialize_through_receipt(self):
        self.fake_downloads()
        self.install("--with-tools")
        # Pause the first process immediately before the final receipt rename.
        # Have the second prove it cannot acquire the lock before it waits.
        for command, script in {
            "mv": """
if [ "$ROLE" = first ] && [ "${3-}" = "$HOME/.local/share/radverk/installed.sha256" ]; then
    touch paused
    while [ ! -e resume ]; do sleep 0.02; done
fi
""",
            "flock": """
if [ "$ROLE" = second ]; then
    if /usr/bin/flock -n "$@"; then exit 1; fi
    touch blocked
fi
""",
        }.items():
            path = self.root / "bin" / command
            path.write_text(f'#!/bin/sh\nset -eu\n{script}exec /usr/bin/{command} "$@"\n')
            path.chmod(0o755)

        def start(role):
            env = dict(HOME=str(self.home), PATH=f"{self.root}/bin:/usr/bin:/bin", ROLE=role)
            return subprocess.Popen(["sh", self.installer, "--with-tools", "--replace"], cwd=self.root,
                                    env=env, stdout=subprocess.DEVNULL)

        def wait_for(process, marker):
            deadline = time.monotonic() + 5
            while not (self.root / marker).exists():
                self.assertIsNone(process.poll())
                self.assertLess(time.monotonic(), deadline)
                time.sleep(0.02)

        with start("first") as first:
            try:
                wait_for(first, "paused")
                second = start("second")
                wait_for(second, "blocked")
            finally:
                (self.root / "resume").touch()
            self.assertEqual(first.wait(timeout=5), 0)
            self.assertEqual(second.wait(timeout=5), 0)
        self.assertEqual(self.receipt.read_text().strip(), sha256(self.dest.read_bytes()).hexdigest())
        self.assertTrue((self.tools / ".radverk-managed").is_file())

    def test_interruption_after_binary_rename_restores_previous_installation(self):
        self.fake_downloads()
        self.install("--with-tools")
        self.dest.write_text("original")
        self.receipt.write_text("original receipt")
        (self.tools / "previous").touch()
        move = self.root / "bin/mv"
        move.write_text("""#!/bin/sh
set -eu
/bin/mv "$@"
if [ "${3-}" = "$HOME/.local/bin/radverk" ] && [ "${2##*/}" = radverk ]; then
    kill -TERM "$PPID"
fi
""")
        move.chmod(0o755)
        self.install("--with-tools", "--replace", success=False)
        self.assertEqual(self.dest.read_text(), "original")
        self.assertEqual(self.receipt.read_text(), "original receipt")
        self.assertTrue((self.tools / "previous").exists())

    def test_preserve_unmanaged_tools(self):
        self.tools.mkdir(parents=True)
        custom = self.tools / "radverk-sql"
        custom.write_text("custom")
        self.install("--with-tools", "--replace", success=False)
        self.assertEqual(custom.read_text(), "custom")
        self.assertFalse(self.dest.exists())

    def test_install_and_repeat(self):
        self.assertIn("~/.local/bin/radverk", self.install())
        self.assertTrue(os.access(self.dest, os.X_OK))
        self.assertEqual(self.dest.read_bytes(), self.binary.read_bytes())
        self.assertIn("Run radverk", self.install(on_path=True))

    def test_replace_only_when_requested(self):
        self.dest.parent.mkdir(parents=True)
        self.dest.write_text("old")
        self.install(success=False)
        self.assertEqual(self.dest.read_text(), "old")
        self.install("--replace")
        self.assertEqual(self.dest.read_bytes(), self.binary.read_bytes())

    def test_pipe_install_and_update(self):
        self.assertIn("Installed radverk 1.2.3-linux.3", self.install(pipe=True))
        self.assertEqual(self.dest.read_bytes(), self.binary.read_bytes())
        self.dest.write_text("old")
        self.install(pipe=True, success=False)
        self.assertEqual(self.dest.read_text(), "old")
        self.install("--replace", pipe=True)
        self.assertEqual(self.dest.read_bytes(), self.binary.read_bytes())

    def test_interrupted_pipe_does_not_start_install(self):
        data = self.installer.read_text()
        for partial in (data.split("\nRADVERK_ARCHIVE\n")[0][:-32], data.rstrip()[:-1]):
            self.installer.write_text(partial)
            self.install(pipe=True, success=False)
            self.assertFalse(self.home.exists())

    def test_failed_upgrade_keeps_previous_binary(self):
        self.dest.parent.mkdir(parents=True)
        self.dest.write_text("old")
        data = self.installer.read_bytes()
        damaged = data.replace(b"<<'RADVERK_ARCHIVE'\n", b"<<'RADVERK_ARCHIVE'\nAAAA")
        for broken in (data[:-32], damaged, data.replace(b"1.2.3-linux.3", b"1.2.3-linux.4")):
            self.installer.write_bytes(broken)
            for pipe in (False, True):
                self.install("--replace", success=False, pipe=pipe)
                self.assertEqual(self.dest.read_text(), "old")

    def test_preserve_symlink_even_with_replace(self):
        self.dest.parent.mkdir(parents=True)
        self.dest.symlink_to(self.root / "missing")
        self.install("--replace", success=False)
        self.assertTrue(self.dest.is_symlink())


class ArmInstallerTests(InstallerTests):
    arch = "aarch64"
    suffix = "-aarch64"
    runtime = "linux-arm64"


if __name__ == "__main__":
    unittest.main()
