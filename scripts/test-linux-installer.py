"""Exercise the standalone installer without compiling Radverk or touching the user's home."""
from hashlib import sha256
import os
from pathlib import Path
import re
import runpy
import subprocess
import tarfile
import tempfile
import unittest
import zipfile

from homebrew import HELPERS
from install_archive import DOCUMENTS, package_binary

builder = runpy.run_path(str(Path(__file__).with_name("package-linux.py")))


class ReleaseVersionTests(unittest.TestCase):
    def test_release_and_preview_tags(self):
        version = builder["release_version"]
        self.assertEqual(version("1.2.3", None), "1.2.3")
        self.assertEqual(version("1.2.3", "v1.2.3"), "1.2.3")
        self.assertEqual(version("1.2.3", "v1.2.3-linux.12"), "1.2.3-linux.12")
        for tag in ("v1.2.4-linux.1", "v1.2.3-linux.0", "v1.2.3-linux.01", "v1.2.3-linux.x"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                version("1.2.3", tag)


class InstallerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.home = self.root / "test home"
        self.dest = self.home / ".local/bin/radverk"
        self.tools = self.home / ".local/libexec/radverk"
        self.binary = self.root / "radverk"
        version = builder["release_version"]("1.2.3", "v1.2.3-linux.3")
        self.binary.write_text(f"#!/bin/sh\necho 'radverk {version}'\n")
        self.binary.chmod(0o755)
        docs = [self.root / name for name in (*DOCUMENTS, *HELPERS)]
        for doc in docs:
            doc.write_text("test")
        package = package_binary(self.root, self.binary, version, builder["TARGET"], docs, {})
        self.installer = builder["write_installer"](self.root, package, version)
        (self.root / package.name).unlink()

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
        return result.stdout

    def fake_downloads(self):
        # Test the real extraction, launchers and checksums with small local fixtures.
        commands = self.root / "bin"
        commands.mkdir()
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


if __name__ == "__main__":
    unittest.main()
