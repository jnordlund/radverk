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
