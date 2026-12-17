"""Exercise Homebrew package checks without running any bundled executable."""
from io import BytesIO
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from install_archive import DOCUMENTS, Package, package_environment, remap_paths, sha256


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.archive = self.root / "radverk-test.tar.gz"
        self.checksum = self.root / (self.archive.name + ".sha256")
        self.files = {"radverk": b"old", **{name: name.encode() for name in DOCUMENTS}}

    def write_archive(self, extra=None):
        with tarfile.open(self.archive, "w:gz") as package:
            for name, data in self.files.items():
                entry = tarfile.TarInfo(name)
                entry.mode = 0o755 if name == "radverk" else 0o644
                entry.size = len(data)
                package.addfile(entry, BytesIO(data))
            if extra:
                package.addfile(extra, BytesIO(b"x"))
        self.checksum.write_text(f"{sha256(self.archive.read_bytes())}  {self.archive.name}\n")

    def test_local_paths_are_rejected_in_every_new_archive_member(self):
        for name in self.files:
            with self.subTest(name=name):
                original = self.files[name]
                self.files[name] = b"\x00\xff/Users/example/.cargo/registry/src/lib.rs"
                self.write_archive()
                with self.assertRaisesRegex(ValueError, f"Local build path in archived {name}"):
                    Package.read(self.archive)
                # A known older archive can still be used to test an upgrade.
                Package.read(self.archive, previous=True)
                self.files[name] = original

    def test_custom_build_paths_and_remapped_names(self):
        paths = {"/Volumes/Build Disk/project": "/radverk-build/source"}
        for prefix in (b"/Volumes/Build Disk/project", b"/private/var/folders/tmp", b"/home/test"):
            with self.subTest(prefix=prefix):
                self.files["radverk"] = prefix + b"/src/main.rs"
                self.write_archive()
                with self.assertRaisesRegex(ValueError, "Local build path"):
                    Package.read(self.archive, build_paths=paths)
        self.files["radverk"] = b"/radverk-build/source/src/main.rs"
        self.write_archive()
        Package.read(self.archive, build_paths=paths)

    def test_package_flags_keep_spaces_and_specific_mappings(self):
        with patch.dict(os.environ, {"HOME": "/Users/test", "CARGO_HOME": "local cache",
                                     "RUSTFLAGS": "-C debuginfo=1"}, clear=True):
            root = Path("/Users/test/My Project")
            paths = remap_paths(root, root / "target")
            env = package_environment(paths)
            flags = env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
            self.assertEqual(flags[:2], ["-C", "debuginfo=1"])
            self.assertNotIn("RUSTFLAGS", env)
            self.assertNotIn("CARGO_ENCODED_RUSTFLAGS", os.environ)
            self.assertIn(f"--remap-path-prefix={root}/local cache=/radverk-build/cargo", flags)
            source = flags.index(f"--remap-path-prefix={root}=/radverk-build/source")
            target = flags.index(f"--remap-path-prefix={root}/target=/radverk-build/target")
            self.assertLess(source, target)
            os.environ["CARGO_ENCODED_RUSTFLAGS"] = "--cfg\x1fexample=\"two words\""
            flags = package_environment(paths)["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
            self.assertEqual(flags[:2], ["--cfg", 'example="two words"'])
            self.assertNotIn("debuginfo=1", flags)
            os.environ["CARGO_ENCODED_RUSTFLAGS"] = ""
            self.assertTrue(package_environment(paths)["CARGO_ENCODED_RUSTFLAGS"].startswith(
                "--remap-path-prefix="))

    def test_previous_archive_requires_matching_checksum(self):
        self.write_archive()
        self.archive.write_bytes(self.archive.read_bytes()[:-1])
        with self.assertRaisesRegex(ValueError, "sha256"):
            Package.read(self.archive, previous=True)

    def test_missing_duplicate_and_linked_entries(self):
        for name in ("radverk", "../other", "LICENSE"):
            entry = tarfile.TarInfo(name)
            entry.size = 1
            if name == "LICENSE":
                del self.files[name]
                entry.type = tarfile.SYMTYPE
                entry.linkname = "radverk"
            with self.subTest(name=name):
                self.write_archive(entry)
                with self.assertRaisesRegex(ValueError, "Unexpected"):
                    Package.read(self.archive)
        self.write_archive()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            Package.read(self.archive)

    def test_new_documents_alone_do_not_make_a_different_binary(self):
        self.write_archive()
        previous = Package.read(self.archive, previous=True)
        self.files["LICENSE"] = b"new text"
        self.write_archive()
        with self.assertRaisesRegex(ValueError, "same binary"):
            Package.read(self.archive).check_upgrade_from(previous)

    def test_revision_must_match_the_installed_binary_and_documents(self):
        self.write_archive()
        previous = Package.read(self.archive, previous=True)
        (self.root / "bin").mkdir()
        docs = self.root / "share/doc/radverk"
        docs.mkdir(parents=True)
        for name in DOCUMENTS:
            (docs / name).write_bytes(self.files[name])
        binary = self.root / "bin/radverk"
        binary.write_bytes(b"old")
        previous.check_keg(self.root)
        self.files["radverk"] = b"new"
        self.write_archive()
        current = Package.read(self.archive)
        current.check_upgrade_from(previous)
        with self.assertRaisesRegex(RuntimeError, "radverk"):
            current.check_keg(self.root)
        binary.write_bytes(b"new")
        current.check_keg(self.root)
        (docs / "LICENSE").write_bytes(b"unexpected")
        with self.assertRaisesRegex(RuntimeError, "LICENSE"):
            current.check_keg(self.root)


if __name__ == "__main__":
    unittest.main()
