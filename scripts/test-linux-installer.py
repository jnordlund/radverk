"""Exercise the standalone installer without compiling Radverk or touching the user's home."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest

from install_archive import DOCUMENTS, package_binary

builder = runpy.run_path(str(Path(__file__).with_name("package-linux.py")))


class InstallerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.home = self.root / "test home"
        self.dest = self.home / ".local/bin/radverk"
        self.binary = self.root / "radverk"
        self.binary.write_text("#!/bin/sh\necho 'radverk 1.2.3'\n")
        self.binary.chmod(0o755)
        docs = [self.root / name for name in DOCUMENTS]
        for doc in docs:
            doc.write_text("test")
        package = package_binary(self.root, self.binary, "1.2.3", builder["TARGET"], docs, {})
        self.installer = builder["write_installer"](self.root, package, "1.2.3")
        (self.root / package.name).unlink()

    def install(self, *args, success=True, on_path=False, pipe=False):
        path = "/usr/bin:/bin"
        if on_path:
            path = str(self.dest.parent) + ":" + path
        command = ["sh", "-s", "--", *args] if pipe else ["sh", self.installer, *args]
        result = subprocess.run(command, input=self.installer.read_text() if pipe else None,
                                env=dict(HOME=str(self.home), PATH=path),
                                cwd=self.root, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode == 0, success, result.stderr)
        self.assertEqual(list(self.dest.parent.glob(".radverk.*")), [])
        return result.stdout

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
        self.install(pipe=True)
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
        for broken in (data[:-32], damaged, data.replace(b"radverk 1.2.3", b"radverk 1.2.4")):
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
