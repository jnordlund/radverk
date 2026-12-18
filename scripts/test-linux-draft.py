"""Test draft creation and retries without writing to GitHub."""
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import call, patch

from draft_linux import attach


class DraftTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.tag = "v1.2.3-linux.5"
        self.commit = "a" * 40
        self.release = None
        self.uploads = []
        self.created = []
        self.corrupt_upload = False
        self.hidden_draft_reads = 0
        self.partial_upload_reads = 0
        sleep = patch("draft_linux.time.sleep")
        self.sleep = sleep.start()
        self.addCleanup(sleep.stop)
        fake = patch("draft_linux.gh", self.github)
        fake.start()
        self.addCleanup(fake.stop)

    def package(self):
        (self.folder / "PKGBUILD").write_text("recipe")
        for name in ("radverk-linux.sh", f"radverk-{self.tag[1:]}-x86_64-unknown-linux-gnu.tar.gz"):
            (self.folder / name).write_bytes(b"package")
            (self.folder / (name + ".sha256")).write_text(f"{sha256(b'package').hexdigest()}  {name}\n")

    def github(self, *args):
        if args[0] == "api":
            if "--paginate" in args:
                if self.created and self.hidden_draft_reads:
                    self.hidden_draft_reads -= 1
                    return ""
                if self.uploads and self.partial_upload_reads:
                    self.partial_upload_reads -= 1
                    assets = self.release["assets"][:-1]
                    return json.dumps(dict(self.release, assets=assets))
                return json.dumps(self.release) if self.release else ""
            self.assertIn(f"refs%2Ftags%2F{self.tag}", args[1])
            return self.commit
        self.assertEqual(args[2], self.tag)
        if args[:2] == ("release", "create"):
            self.assertIn("--draft", args)
            self.assertIn("--verify-tag", args)
            self.created.append(args[args.index("--notes") + 1])
            self.release = dict(tag_name=self.tag, draft=True, prerelease="--prerelease" in args, assets=[])
        else:
            self.assertEqual(args[:2], ("release", "upload"))
            self.assertNotIn("--clobber", args)
            for path in args:
                if isinstance(path, Path):
                    self.uploads.append(path.name)
                    data = b"corrupt" if self.corrupt_upload else path.read_bytes()
                    self.release["assets"].append(dict(name=path.name, state="uploaded",
                                                       digest="sha256:" + sha256(data).hexdigest()))

    def run_draft(self):
        attach(self.folder, "owner/repo", self.tag, "a" * 40)

    def test_wait_for_draft_and_assets_without_repeating_writes(self):
        self.package()
        self.hidden_draft_reads = 2
        self.partial_upload_reads = 1
        self.run_draft()
        self.assertEqual(self.sleep.call_args_list, [call(1), call(2), call(1)])
        self.assertEqual(len(self.created), 1)
        self.assertCountEqual(self.uploads, [path.name for path in self.folder.iterdir()])

    def test_stop_if_created_draft_never_appears(self):
        self.package()
        self.hidden_draft_reads = 100
        with self.assertRaisesRegex(ValueError, "draft.*not visible"):
            self.run_draft()
        self.assertEqual(self.sleep.call_count, 5)
        self.assertEqual(len(self.created), 1)
        self.assertFalse(self.uploads)

    def test_stop_if_uploaded_files_never_appear(self):
        self.package()
        self.partial_upload_reads = 100
        with self.assertRaisesRegex(ValueError, "Incomplete Linux upload"):
            self.run_draft()
        self.assertEqual(self.sleep.call_count, 5)
        self.assertEqual(len(self.uploads), 5)

    def test_refuse_tag_moved_while_waiting_for_draft(self):
        self.package()
        self.hidden_draft_reads = 1
        self.sleep.side_effect = lambda _: setattr(self, "commit", "b" * 40)
        with self.assertRaisesRegex(ValueError, "tag no longer"):
            self.run_draft()
        self.assertFalse(self.uploads)

    def test_wait_for_upload_metadata_but_do_not_replace_unverified_files(self):
        self.package()
        self.partial_upload_reads = 1

        def update_metadata(delay):
            asset = self.release["assets"][0]
            asset["state"] = "new" if delay == 1 else "uploaded"
            asset["digest"] = None if delay <= 2 else "sha256:" + sha256(b"package").hexdigest()

        self.sleep.side_effect = update_metadata
        self.run_draft()
        self.assertEqual(self.sleep.call_args_list, [call(1), call(2), call(4)])
        self.assertEqual(len(self.uploads), 5)
        self.release["assets"][0]["digest"] = None
        with self.assertRaisesRegex(ValueError, "unverified"):
            self.run_draft()
        self.assertEqual(len(self.uploads), 5)

    def test_preview_and_idempotent_retry(self):
        self.package()
        self.run_draft()
        self.assertTrue(self.release["prerelease"])
        self.assertIn("/preview | sh", self.created[0])
        self.assertEqual(len(self.uploads), 5)
        self.run_draft()
        self.assertEqual(len(self.uploads), 5)
        self.release["assets"].pop()
        self.run_draft()
        self.assertEqual(self.uploads[5:], ["radverk-linux.sh"])

    def test_stable_and_shared_macos_draft(self):
        self.tag = "v1.2.3"
        self.package()
        self.run_draft()
        self.assertFalse(self.release["prerelease"])
        self.assertIn("/install | sh", self.created[0])
        self.release["assets"] = [dict(name="macos.tar.gz")]
        self.run_draft()
        self.assertEqual(len(self.created), 1)
        self.assertEqual(self.release["assets"][0]["name"], "macos.tar.gz")

    def test_refuse_published_wrong_channel_or_conflicting_assets(self):
        self.package()
        for change in (dict(draft=False), dict(prerelease=False),
                       dict(assets=[dict(name="radverk-linux.sh", state="uploaded", digest="sha256:bad")])):
            self.release = dict(tag_name=self.tag, draft=True, prerelease=True, assets=[])
            self.release.update(change)
            with self.assertRaises(ValueError):
                self.run_draft()
        self.assertFalse(self.created or self.uploads)
        self.sleep.assert_not_called()

    def test_check_uploaded_bytes_against_github_digests(self):
        self.package()
        self.corrupt_upload = True
        with self.assertRaisesRegex(ValueError, "overwrite"):
            self.run_draft()
        self.sleep.assert_not_called()

    def test_refuse_invalid_tags_moved_tags_and_corrupt_downloads(self):
        self.package()
        with self.assertRaises(ValueError):
            attach(self.folder, "owner/repo", "v1.2.3-linux.0", self.commit)
        self.commit = "b" * 40
        with self.assertRaisesRegex(ValueError, "tag no longer"):
            self.run_draft()
        self.commit = "a" * 40
        (self.folder / "radverk-linux.sh").write_bytes(b"damaged")
        with self.assertRaisesRegex(ValueError, "Checksum"):
            self.run_draft()
        self.assertFalse(self.created or self.uploads)


if __name__ == "__main__":
    unittest.main()
