"""Test release selection and the one-command installer without network access."""
from hashlib import sha256
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from linux_pages import build_site


def release(tag, date, data=b"", *, preview=False):
    asset = dict(name="radverk-linux.sh", state="uploaded", digest="sha256:" + sha256(data).hexdigest())
    return dict(tag_name=tag, published_at=date, draft=False, prerelease=preview, assets=[asset])


class PagesTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.site = self.root / "_site"
        self.stable = release("v1.1.0", "2026-03-01", b"stable")
        self.preview = release("v1.2.0-linux.1", "2026-04-01", b"preview", preview=True)

    def test_latest_by_publication_time_within_each_channel(self):
        mac = release("v1.3.0", "2026-05-01")
        mac["assets"][0]["name"] = "mac.tar.gz"
        draft = release("v1.4.0", "2026-06-01")
        draft["draft"] = True
        older = release("v1.0.0", "2026-02-01")
        older_preview = release("v1.0.0-linux.9", "2026-01-01", preview=True)
        releases = [mac, self.preview, draft, self.stable, older, older_preview]
        for tag in (self.stable["tag_name"], self.preview["tag_name"]):
            tags = build_site(releases, self.site, tag)
            self.assertEqual(tags, {"install": "v1.1.0", "preview": "v1.2.0-linux.1"})
        for channel, data in [("install", b"stable"), ("preview", b"preview")]:
            script = (self.site / channel).read_text()
            self.assertIn(f"/{tags[channel]}/radverk-linux.sh", script)
            self.assertIn(sha256(data).hexdigest(), script)
        with self.assertRaises(ValueError):
            build_site(releases, self.site, older["tag_name"])
        with self.assertRaises(ValueError):
            build_site([mac, draft], self.site)

    def test_channel_updates_are_independent(self):
        build_site([self.preview], self.site)
        preview = (self.site / "preview").read_bytes()
        newer = release("v1.2.0", "2026-05-01")
        tags = build_site([self.stable, newer, self.preview], self.site)
        self.assertEqual(tags["install"], "v1.2.0")
        self.assertEqual((self.site / "preview").read_bytes(), preview)

        stable = (self.site / "install").read_bytes()
        next_preview = release("v1.3.0-linux.1", "2026-06-01", preview=True)
        tags = build_site([newer, self.preview, next_preview], self.site)
        self.assertEqual(tags["preview"], "v1.3.0-linux.1")
        self.assertEqual((self.site / "install").read_bytes(), stable)

    def test_empty_channel_fails_without_installing_the_other_channel(self):
        for available, missing, other in [(self.preview, "install", "preview"),
                                          (self.stable, "preview", "install")]:
            tags = build_site([available], self.site)
            self.assertEqual(tags, {other: available["tag_name"]})
            home = self.root / "empty"
            result = subprocess.run(["/bin/sh"], input=(self.site / missing).read_text(), text=True,
                                    env=dict(HOME=str(home), PATH=""), capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 1)
            self.assertIn(f"https://jnordlund.github.io/radverk/{other}", result.stderr)
            self.assertFalse(home.exists())

    def test_invalid_metadata_blocks_publication(self):
        for preview in (False, True):
            for field in [dict(digest=None), dict(digest="sha256:bad"), dict(state="open")]:
                newer = release("v2.0.0", "2026-05-01", preview=preview)
                newer["assets"][0].update(field)
                with self.assertRaises(ValueError):
                    build_site([self.stable, self.preview, newer], self.site)
        for tag in ("v1' invalid", "v2.0.0-linux.1"):
            with self.assertRaises(ValueError):
                build_site([release(tag, "2026-01-01")], self.site)
        del self.preview["prerelease"]
        with self.assertRaises(ValueError):
            build_site([self.preview], self.site)
        self.assertFalse(self.site.exists())

    @patch("linux_pages.subprocess.check_output", return_value="a" * 40)
    @patch("linux_pages.subprocess.run")
    @patch("linux_pages.verify_provenance")
    def test_provenance_required_for_both_channels(self, verify, download, resolve):
        def fetch(args, check):
            self.assertTrue(check)
            folder = Path(args[args.index("--dir") + 1])
            (folder / "radverk-linux.sh").write_bytes(
                b"preview" if args[3] == self.preview["tag_name"] else b"stable")

        download.side_effect = fetch
        releases = [self.stable, self.preview]
        verify.side_effect = [None, subprocess.CalledProcessError(1, "gh")]
        with self.assertRaises(subprocess.CalledProcessError):
            build_site(releases, self.site, verify=True)
        self.assertFalse(self.site.exists())
        self.assertEqual([c.args[1:] for c in verify.call_args_list],
                         [("jnordlund/radverk", r["tag_name"], "a" * 40) for r in releases])

        verify.side_effect = None
        build_site(releases, self.site, verify=True)
        previous = (self.site / "preview").read_bytes()
        self.preview["assets"][0]["digest"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(ValueError, "Installer changed"):
            build_site(releases, self.site, verify=True)
        self.assertEqual((self.site / "preview").read_bytes(), previous)

    def test_install_update_and_failed_download(self):
        root = self.root
        dest = root / "home dir/.local/bin/radverk"
        curl = root / "curl"
        curl.write_text("""#!/bin/sh
set -eu
while [ "$1" != -o ]; do shift; done
dir=${3%/radverk-linux.sh}
cp "$DOWNLOADS/${dir##*/}" "$2"
""")
        curl.chmod(0o755)
        env = dict(PATH=f"{root}:/usr/bin:/bin", HOME=str(root / "home dir"), DOWNLOADS=str(root))

        def install(channel, success=True, minimal=False):
            script = (self.site / channel).read_text()
            command = ["sh", "-s", "--", "--minimal"] if minimal else ["sh"]
            result = subprocess.run(command, input=script, text=True, capture_output=True, env=env, timeout=5)
            self.assertEqual(result.returncode == 0, success, result.stderr)

        installer = b"""set -eu
dest="$HOME/.local/bin/radverk"
mkdir -p "$HOME/.local/bin"
[ ! -f "$dest" ] || [ "${1-}" = --replace ] || exit 1
echo first > "$dest"
echo "$RADVERK_INSTALL_TOOLS" > "$HOME/tools"
"""
        updated = installer.replace(b"first", b"second")
        preview = release("v1.0.0-linux.1", "2026-01-01", installer, preview=True)
        stable = release("v1.0.0", "2026-02-01", updated)
        (root / preview["tag_name"]).write_bytes(installer)
        build_site([preview], self.site)
        install("preview")
        self.assertEqual(dest.read_text(), "first\n")
        self.assertEqual((root / "home dir/tools").read_text(), "1\n")

        build_site([stable, preview], self.site)
        download = root / stable["tag_name"]
        download.write_bytes(b"corrupt")
        install("install", success=False)
        self.assertEqual(dest.read_text(), "first\n")
        download.write_bytes(updated)
        install("install", minimal=True)
        self.assertEqual((root / "home dir/tools").read_text(), "0\n")
        self.assertEqual(dest.read_text(), "second\n")
        install("preview")
        self.assertEqual(dest.read_text(), "first\n")
        dest.write_text("custom")
        install("install", success=False)
        self.assertEqual(dest.read_text(), "custom")


if __name__ == "__main__":
    unittest.main()
