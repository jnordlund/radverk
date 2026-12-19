"""Check packaging failures with synthetic crate directories."""
import json
from pathlib import Path
import tempfile
import unittest

from notices import ROOT, package_files, write_notices


class NoticeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.crate = dict(name="sample", version="1.0.0", license="MIT",
                          manifest_path=str(self.root / "Cargo.toml"))

    def test_missing_or_unreviewed_license(self):
        with self.assertRaisesRegex(ValueError, "Missing license"):
            package_files(self.crate)
        (self.root / "LICENSE").write_bytes((ROOT / "LICENSE").read_bytes())
        with self.assertRaisesRegex(ValueError, "Review"):
            package_files(dict(self.crate, license="MIT AND LicenseRef-Extra"))

    def test_secondary_notice_is_required(self):
        (self.root / "LICENSE").write_bytes((ROOT / "LICENSE").read_bytes())
        crate = dict(self.crate, name="tracing-core")
        with self.assertRaisesRegex(ValueError, "src/spin/LICENSE"):
            package_files(crate)
        nested = self.root / "src/spin/LICENSE"
        nested.parent.mkdir(parents=True)
        nested.write_bytes(b"Second notice")
        self.assertEqual(package_files(crate)["src/spin/LICENSE"], nested.read_bytes())

    def test_entra_dependencies_require_matching_license_text(self):
        for declaration, text in [
            ("BSD-3-Clause", b"3. Neither the name of the copyright holder"),
            ("Unicode-3.0", b"UNICODE LICENSE V3"),
            ("ISC", b"Permission to use, copy, modify, and/or distribute"),
            ("Apache-2.0 OR ISC OR MIT", (ROOT / "LICENSE").read_bytes()),
        ]:
            with self.subTest(declaration=declaration):
                crate = dict(self.crate, license=declaration)
                path = self.root / "LICENSE"
                path.write_bytes(b"Unrelated notice")
                with self.assertRaisesRegex(ValueError, "Missing license text"):
                    package_files(crate)
                path.write_bytes(text)
                self.assertEqual(package_files(crate)["LICENSE"], text)

    def test_ring_requires_both_licenses_and_nested_notices(self):
        crate = dict(self.crate, name="ring", license="Apache-2.0 AND ISC")
        texts = {
            "LICENSE": b"See LICENSE-other-bits and LICENSE-BoringSSL",
            "LICENSE-BoringSSL": b"Apache License",
            "LICENSE-other-bits": b"Permission to use, copy, modify, and/or distribute",
            "third_party/fiat/LICENSE": b"Apache License",
            "src/polyfill/once_cell/LICENSE-APACHE": b"Apache License",
            "src/polyfill/once_cell/LICENSE-MIT": (ROOT / "LICENSE").read_bytes(),
        }
        for filename, text in texts.items():
            path = self.root / filename
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(text)
        self.assertEqual(package_files(crate), texts)
        for filename, text in texts.items():
            with self.subTest(filename=filename):
                path = self.root / filename
                path.unlink()
                with self.assertRaisesRegex(ValueError, "Missing"):
                    package_files(crate)
                path.write_bytes(b"Unrelated notice")
                with self.assertRaisesRegex(ValueError, "Missing"):
                    package_files(crate)
                path.write_bytes(text)
        with self.assertRaisesRegex(ValueError, "Review"):
            package_files(dict(crate, name="unreviewed"))

    def test_workspace_text_cannot_follow_a_changed_revision(self):
        (self.root / ".cargo_vcs_info.json").write_text(json.dumps({"git": {"sha1": "changed"}}))
        with self.assertRaisesRegex(ValueError, "Review"):
            package_files(dict(self.crate, name="objc2", version="0.6.5"))

    def test_unmatched_artifact_stops_packaging(self):
        metadata = {"packages": [{"id": "root"}], "resolve": {"root": "root"}}
        messages = "\n".join(json.dumps({"reason": "compiler-artifact", "package_id": key})
                             for key in ("root", "unknown"))
        with self.assertRaisesRegex(ValueError, "Cannot match"):
            write_notices(metadata, messages, self.root)


if __name__ == "__main__":
    unittest.main()
