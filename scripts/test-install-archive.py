"""Exercise Homebrew package checks without running any bundled executable."""
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import release_macos
from homebrew import HELPERS, write_formula
from install_archive import (DOCUMENTS, REX_PLUGIN, Package, check_candidate, check_candidate_upgrade,
                             package_environment,
                             read_candidate, remap_paths, sha256)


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

    def test_candidate_must_match_archive_and_member_checksums(self):
        self.write_archive()
        package = Package.read(self.archive)
        record = {"sha256": package.digest, "files": package.files}
        self.assertEqual(check_candidate(self.archive, record), package)
        for modified in (dict(record, sha256="0" * 64),
                         dict(record, files=dict(package.files, LICENSE="0" * 64))):
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                check_candidate(self.archive, modified)

    def test_candidate_record_cannot_redirect_the_download_or_use_a_local_build_for_release(self):
        path = self.root / "build.json"
        record = dict(version="0.1.0", signing="local", revision="a" * 40,
                      archive="radverk-0.1.0-aarch64-apple-darwin.tar.gz",
                      target="aarch64-apple-darwin", sha256="b" * 64,
                      files={name: "c" * 64 for name in self.files})
        path.write_text(json.dumps(record))
        self.assertEqual(read_candidate(path, previous=True), record)
        with self.assertRaisesRegex(ValueError, "Developer ID"):
            read_candidate(path, distribution=True, previous=True)
        for fields in (dict(archive="../other.tar.gz"), dict(version='1.0"'), dict(files={}),
                       dict(target="x86_64-apple-darwin"), dict(signing="unverified")):
            with self.subTest(fields=fields):
                path.write_text(json.dumps(dict(record, **fields)))
                with self.assertRaises(ValueError):
                    read_candidate(path, previous=True)
        signed = dict(record, signing="developer-id", certificate="A1" * 20)
        path.write_text(json.dumps(signed))
        self.assertEqual(read_candidate(path, distribution=True, previous=True), signed)

    def test_both_managed_helpers_are_required_and_pinned_from_011(self):
        record = dict(version="0.1.1", signing="local", revision="a" * 40,
                      archive="radverk-0.1.1-aarch64-apple-darwin.tar.gz",
                      target="aarch64-apple-darwin", sha256="b" * 64)
        path = self.root / "build.json"
        for name in HELPERS:
            path.write_text(json.dumps(dict(record, files={n: sha256(v) for n, v in self.files.items()})))
            with self.assertRaisesRegex(ValueError, "Invalid"):
                read_candidate(path, previous=True)
            self.files[name] = name.encode()
        self.write_archive()
        package = Package.read(self.archive)
        path.write_text(json.dumps(dict(record, sha256=package.digest, files=package.files)))
        self.assertEqual(check_candidate(self.archive, read_candidate(path, previous=True)), package)
        package.unpack(self.root / "unpacked")
        for name in HELPERS:
            self.assertEqual((self.root / "unpacked" / name).read_bytes(), self.files[name])
        self.files.pop(HELPERS[0])
        self.write_archive()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            Package.read(self.archive)

    def test_mac_plugin_required_for_new_builds_and_verified_in_the_keg(self):
        path = self.root / "build.json"
        self.files.update({name: name.encode() for name in HELPERS})
        record = dict(version="0.7.5", signing="local", revision="a" * 40,
                      archive="radverk-0.7.5-aarch64-apple-darwin.tar.gz",
                      target="aarch64-apple-darwin", sha256="b" * 64,
                      files={name: sha256(data) for name, data in self.files.items()})
        path.write_text(json.dumps(record))
        self.assertEqual(read_candidate(path, previous=True), record)
        with self.assertRaisesRegex(ValueError, "Invalid"):
            read_candidate(path)
        self.write_archive()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            Package.read(self.archive, plugin=True)
        self.files[REX_PLUGIN] = b"fixture"
        self.write_archive()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            Package.read(self.archive)  # Archive declared without a plugin
        record["files"][REX_PLUGIN] = sha256(b"fixture")
        record["sha256"] = sha256(self.archive.read_bytes())
        path.write_text(json.dumps(record))
        package = check_candidate(self.archive, read_candidate(path))
        for name, data in self.files.items():
            folder = "bin" if name == "radverk" else "share/doc/radverk"
            if name in HELPERS:
                folder = "libexec/radverk/sqlpackage"
            if name == REX_PLUGIN:
                folder = "share/radverk/rex"
            dest = self.root / folder / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
        package.check_keg(self.root)
        (self.root / "share/radverk/rex/radverk.lua").write_bytes(b"other")
        with self.assertRaisesRegex(RuntimeError, REX_PLUGIN):
            package.check_keg(self.root)
        record["files"][REX_PLUGIN] = "0" * 64
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            check_candidate(self.archive, record)

    def test_formula_pins_microsoft_resources_and_the_candidate(self):
        recipe = self.root / "radverk.rb"
        url = "https://example.invalid/releases/radverk-0.1.1.tar.gz"
        write_formula(recipe, "0.1.1", url, 0, "a" * 64)
        formula = recipe.read_text()
        self.assertIn(url, formula)
        self.assertIn("a" * 64, formula)
        self.assertEqual(formula.count('sha256 "'), 5)
        self.assertIn("microsoft.sqlpackage/170.6.60/", formula)
        self.assertIn("microsoft.sqlserver.xevent.xelite/2024.2.5.1/", formula)
        self.assertIn("system.io.hashing/8.0.0/", formula)
        self.assertIn("dotnet-runtime-10.0.16-osx-arm64", formula)
        self.assertNotIn("@REVISION@", formula)
        self.assertIn('(pkgshare/"rex").install "radverk.lua"', formula)
        self.assertNotIn("init.lua", formula)

    def test_upgrade_requires_distinct_archives_and_executables(self):
        old = dict(version="0.1.9", sha256="a" * 64, files={"radverk": "b" * 64})
        new = dict(version="0.1.10", sha256="c" * 64, files={"radverk": "d" * 64})
        for key in ("sha256", "files"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "distinct"):
                check_candidate_upgrade(old, {**new, key: old[key]})
        check_candidate_upgrade(old, dict(new, version=old["version"]))
        check_candidate_upgrade(old, new)
        with self.assertRaisesRegex(ValueError, "downgrade"):
            check_candidate_upgrade(new, old)

    def test_upgrade_requires_a_pinned_previous_distribution_tap_only(self):
        script = Path(__file__).with_name("test-install.py")
        previous = ["--previous-candidate", "old.json"]
        pair = [*previous, "--candidate", "new.json"]
        tap = ["--tap", "owner/name"]
        revision = ["--previous-tap-revision", "a" * 40]
        for args in (previous, [*pair, *tap], [*pair, *revision],
                     [*pair, *tap, "--previous-tap-revision", "HEAD"],
                     ["--candidate", "new.json", *tap, *revision]):
            with self.subTest(args=args):
                result = subprocess.run([sys.executable, "-B", script, *args], text=True,
                                        capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertRegex(result.stderr, r"error: .*--previous-")

    def test_unpack_preserves_content_and_only_marks_the_cli_executable(self):
        self.write_archive()
        package = Package.read(self.archive)
        folder = self.root / "unpacked"
        package.unpack(folder)
        for name, data in self.files.items():
            path = folder / name
            self.assertEqual(path.read_bytes(), data)
            self.assertEqual(bool(path.stat().st_mode & 0o111), name == "radverk")
        with self.assertRaises(FileExistsError):
            package.unpack(folder)

    def test_distribution_requires_an_exact_developer_id_application_match(self):
        fingerprint = "A1" * 20
        with patch("release_macos.output") as output:
            for label in ("Apple Development", "Developer ID Installer", "Developer ID Application"):
                output.return_value = f'  1) {fingerprint} "{label}: Example (TEST)"'
                with self.assertRaises(ValueError):
                    release_macos.developer_id("B2" * 20)
                if label == "Developer ID Application":
                    self.assertEqual(release_macos.developer_id(fingerprint.lower()), fingerprint)
                else:
                    with self.assertRaises(ValueError):
                        release_macos.developer_id(fingerprint)
            for invalid in ("", "-", "Apple Development:"):
                with self.assertRaises(ValueError):
                    release_macos.developer_id(invalid)

    def test_verification_checks_sdk_architecture_runtime_and_timestamp(self):
        arch = "arm64"
        sdk = "platform MACOS\nsdk 27.3"
        runtime = "CodeDirectory flags=0x10000(runtime)"
        binary = self.root / "radverk"
        fingerprint = "A1" * 20
        with patch("release_macos.output") as output, patch("release_macos.subprocess.run") as run:
            for info in (["x86_64"], [arch, "platform MACOS\nsdk 27.2"],
                         [arch, sdk, "Timestamp=test"], [arch, sdk, runtime]):
                output.side_effect = info
                with self.assertRaises(ValueError):
                    release_macos.verify_binary(binary, "27.3", fingerprint)
            output.side_effect = [arch, sdk, runtime + "\nTimestamp=test"]
            release_macos.verify_binary(binary, "27.3", fingerprint)
            requirement = run.call_args.args[0][-2]
            self.assertIn("anchor apple generic", requirement)
            self.assertIn(fingerprint, requirement)
            self.assertIn("1.2.840.113635.100.6.1.13", requirement)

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

    def test_short_container_build_directory(self):
        self.files["radverk"] = b"src/workspace.rs\0xl/workbook.xml"
        self.write_archive()
        Package.read(self.archive, build_paths=["/work"])
        for path in (b"/work/src/main.rs", b"/work\0more", b"/work"):
            self.files["radverk"] = path
            self.write_archive()
            with self.assertRaisesRegex(ValueError, "Local build path"):
                Package.read(self.archive, build_paths=["/work"])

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
