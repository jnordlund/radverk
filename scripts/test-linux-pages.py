"""Test release selection and the one-command installer without network access."""
from hashlib import sha256
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from linux_pages import build_site


def release(tag, date, data=b"", arm_data=b"", *, preview=False):
    assets = [dict(name=name, state="uploaded", digest="sha256:" + sha256(contents).hexdigest())
              for name, contents in [("radverk-linux.sh", data), ("radverk-linux-aarch64.sh", arm_data)]
              if contents is not None]
    return dict(tag_name=tag, published_at=date, draft=False, prerelease=preview, assets=assets)


class PagesTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.site = self.root / "_site"
        self.stable = release("v1.1.0", "2026-03-01", b"stable", b"stable-arm")
        self.preview = release("v1.2.0-linux.1", "2026-04-01", b"preview", b"preview-arm", preview=True)
        uname = self.root / "uname"
        uname.write_text('#!/bin/sh\n[ "$1" = -sm ] && echo "$PLATFORM"\n')
        uname.chmod(0o755)
        self.env = dict(PATH=f"{self.root}:/usr/bin:/bin", HOME=str(self.root / "home dir"),
                        DOWNLOADS=str(self.root))

    def test_latest_by_publication_time_within_each_channel(self):
        mac = release("v1.3.0", "2026-05-01")
        mac["assets"] = [dict(name="mac.tar.gz")]
        draft = release("v1.4.0", "2026-06-01")
        draft["draft"] = True
        older = release("v1.0.0", "2026-02-01")
        older_preview = release("v1.0.0-linux.9", "2026-01-01", preview=True)
        releases = [mac, self.preview, draft, self.stable, older, older_preview]
        expected = {"install": "v1.1.0", "preview": "v1.2.0-linux.1"}
        for tag in (self.stable["tag_name"], self.preview["tag_name"]):
            tags = build_site(releases, self.site, tag)
            self.assertEqual(tags, {"x86_64": expected, "aarch64": expected})
        for channel, data in [("install", b"stable"), ("preview", b"preview")]:
            script = (self.site / channel).read_text()
            self.assertIn(f"/{expected[channel]}/radverk-linux.sh", script)
            self.assertIn(f"/{expected[channel]}/radverk-linux-aarch64.sh", script)
            self.assertIn(sha256(data).hexdigest(), script)
            self.assertIn(sha256(data + b"-arm").hexdigest(), script)
        with self.assertRaises(ValueError):
            build_site(releases, self.site, older["tag_name"])
        with self.assertRaises(ValueError):
            build_site([mac, draft], self.site)

    def test_channel_updates_are_independent(self):
        build_site([self.preview], self.site)
        preview = (self.site / "preview").read_bytes()
        newer = release("v1.2.0", "2026-05-01")
        tags = build_site([self.stable, newer, self.preview], self.site)
        self.assertEqual(tags["aarch64"]["install"], "v1.2.0")
        self.assertEqual((self.site / "preview").read_bytes(), preview)

        stable = (self.site / "install").read_bytes()
        next_preview = release("v1.3.0-linux.1", "2026-06-01", preview=True)
        tags = build_site([newer, self.preview, next_preview], self.site)
        self.assertEqual(tags["aarch64"]["preview"], "v1.3.0-linux.1")
        self.assertEqual((self.site / "install").read_bytes(), stable)

    def test_empty_channel_fails_without_installing_the_other_channel(self):
        for available, missing, other in [(self.preview, "install", "preview"),
                                          (self.stable, "preview", "install")]:
            tags = build_site([available], self.site)
            self.assertEqual(tags, {arch: {other: available["tag_name"]} for arch in ("x86_64", "aarch64")})
            home = self.root / "empty"
            result = subprocess.run(["/bin/sh"], input=(self.site / missing).read_text(), text=True,
                                    env=dict(HOME=str(home), PATH=""), capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 1)
            self.assertIn(f"https://radverk.dev/{other}", result.stderr)
            self.assertFalse(home.exists())

    def test_legacy_channels_and_unsupported_hosts_refuse_before_download(self):
        stable = release("v0.4.1", "2026-01-01", arm_data=None)
        preview = release("v0.1.2-linux.7", "2026-01-02", arm_data=None, preview=True)
        tags = build_site([stable, preview], self.site)
        self.assertEqual(tags, {"x86_64": {"install": "v0.4.1", "preview": "v0.1.2-linux.7"}, "aarch64": {}})
        curl = self.root / "curl"
        curl.write_text('#!/bin/sh\ntouch "$DOWNLOADS/request"\nexit 1\n')
        curl.chmod(0o755)
        for channel in ("install", "preview"):
            script = (self.site / channel).read_text()
            self.assertIn(f"/{tags['x86_64'][channel]}/radverk-linux.sh", script)
            self.assertNotIn("radverk-linux-aarch64.sh", script)
            for platform in ("Linux aarch64", "Linux ppc64le", "Darwin x86_64"):
                result = subprocess.run(["sh", self.site / channel], text=True, capture_output=True,
                                        env=dict(self.env, PLATFORM=platform), timeout=5)
                self.assertEqual(result.returncode, 1)
                self.assertIn("ARM64", result.stderr)
                self.assertFalse((self.root / "request").exists())
        tags = build_site([self.stable, preview], self.site)
        self.assertEqual(tags["aarch64"], {"install": self.stable["tag_name"]})

    def test_invalid_metadata_blocks_publication(self):
        for preview in (False, True):
            for index in (0, 1):
                for field in (None, dict(digest=None), dict(digest="sha256:bad"), dict(state="open")):
                    newer = release("v2.0.0", "2026-05-01", preview=preview)
                    if field is None:
                        newer["assets"].pop(index)
                    else:
                        newer["assets"][index].update(field)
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
    def test_provenance_required_for_both_architectures_and_channels(self, verify, download, resolve):
        def fetch(args, check):
            self.assertTrue(check)
            folder = Path(args[args.index("--dir") + 1])
            name = args[args.index("--pattern") + 1]
            data = b"preview" if args[3] == self.preview["tag_name"] else b"stable"
            (folder / name).write_bytes(data + (b"-arm" if "aarch64" in name else b""))

        download.side_effect = fetch
        releases = [self.stable, self.preview]
        verify.side_effect = [None, None, None, subprocess.CalledProcessError(1, "gh")]
        with self.assertRaises(subprocess.CalledProcessError):
            build_site(releases, self.site, verify=True)
        self.assertFalse(self.site.exists())
        self.assertEqual([(c.args[0].name, *c.args[1:]) for c in verify.call_args_list],
                         [(asset["name"], "jnordlund/radverk", r["tag_name"], "a" * 40)
                          for r in releases for asset in r["assets"]])
        self.assertEqual(resolve.call_count, 2)

        verify.side_effect = None
        build_site(releases, self.site, verify=True)
        previous = (self.site / "preview").read_bytes()
        for asset in self.preview["assets"]:
            with patch.dict(asset, digest="sha256:" + "0" * 64):
                with self.assertRaisesRegex(ValueError, "Installer changed"):
                    build_site(releases, self.site, verify=True)
                self.assertEqual((self.site / "preview").read_bytes(), previous)

    def test_documented_commands_wait_for_the_first_download(self):
        manual = Path(__file__).resolve().parents[1] / "docs/manual"
        stable = (manual / "getting-started.md").read_text().split("## Linux\n", 1)[1]
        options = (manual / "installation.md").read_text()
        # Instructions for adding options must match the new invocation too.
        self.assertNotIn("| sh -s --", options)
        (self.root / "sh").symlink_to("/bin/sh")
        curl = self.root / "curl"
        curl.write_text("""#!/bin/sh
[ "$2" = "$URL" ] || exit 99
if [ "$STATUS" != 6 ]; then
    echo 'echo "$@" > "$DOWNLOADS/ran"'
    echo 'exit "$INSTALL_STATUS"'
fi
exit "$STATUS"
""")
        curl.chmod(0o755)
        marker = self.root / "ran"
        for text, channel, flags in ((stable, "install", ""), (options, "install", "--minimal"),
                                     (options, "preview", "")):
            url = f"https://radverk.dev/{channel}"
            command, = (line for line in text.splitlines() if url in line)
            for download, install in ((6, 0), (18, 0), (0, 0), (0, 17)):
                with self.subTest(command=command, download=download, install=install):
                    env = dict(self.env, PATH=str(self.root), URL=url, STATUS=str(download),
                               INSTALL_STATUS=str(install))
                    result = subprocess.run(["sh", "-c", command], env=env, capture_output=True, timeout=5)
                    self.assertEqual(result.returncode, download or install, result.stderr)
                    if download:
                        self.assertFalse(marker.exists())
                    else:
                        self.assertEqual(marker.read_text(), flags + "\n")
                        marker.unlink()

    def test_install_update_and_failed_download(self):
        for arch, name in (("x86_64", "radverk-linux.sh"), ("aarch64", "radverk-linux-aarch64.sh")):
            with self.subTest(arch=arch):
                self.check_install(arch, name)

    def check_install(self, arch, name):
        root = self.root
        home = root / f"home {arch}"
        dest = home / ".local/bin/radverk"
        curl = root / "curl"
        curl.write_text("""#!/bin/sh
set -eu
while [ "$1" != -o ]; do shift; done
test "${3##*/}" = "$INSTALLER"
dir=${3%/*}
cp "$DOWNLOADS/${dir##*/}" "$2"
""")
        curl.chmod(0o755)
        env = dict(self.env, HOME=str(home), PLATFORM=f"Linux {arch}", INSTALLER=name)

        receipt = home / ".local/share/radverk/installed.sha256"
        tools = home / ".local/libexec/radverk"

        def install(channel, *options, success=True):
            script = (self.site / channel).read_text()
            command = ["sh", "-s", "--", *options]
            result = subprocess.run(command, input=script, text=True, capture_output=True, env=env, timeout=5)
            self.assertEqual(result.returncode == 0, success, result.stderr)
            self.assertEqual(result.stdout.count("Installed "), int(success))
            self.assertEqual(list(home.rglob(".radverk.*")), [])
            if success:
                self.assertEqual(receipt.read_text().strip(), sha256(dest.read_bytes()).hexdigest())
            return result

        # A legacy release script writes directly to HOME and announces success
        # without writing its own receipt. Keep all of that inside staging.
        installer = b"""set -eu
dest="$HOME/.local/bin/radverk"
mkdir -p "$HOME/.local/bin"
[ ! -f "$dest" ] || [ "${1-}" = --replace ] || exit 1
printf '#!/bin/sh\\necho radverk 1.0.0-linux.1\\n' > "$dest"
chmod +x "$dest"
if [ "$RADVERK_INSTALL_TOOLS" = 1 ]; then
    tools="$HOME/.local/libexec/radverk"
    mkdir -p "$tools"
    echo 1.0.0-linux.1 > "$tools/.radverk-managed"
fi
echo 'Installed in temporary home'
"""
        updated = installer.replace(b"1.0.0-linux.1", b"1.0.0")
        other = b"exit 0"

        def assets(data):
            return (data, other) if arch == "x86_64" else (other, data)

        preview = release("v1.0.0-linux.1", "2026-01-01", *assets(installer), preview=True)
        stable = release("v1.0.0", "2026-02-01", *assets(updated))
        (root / preview["tag_name"]).write_bytes(installer)
        build_site([preview], self.site)
        install("preview")
        original = dest.read_bytes()
        marker = tools / ".radverk-managed"
        self.assertEqual(marker.read_text(), "1.0.0-linux.1\n")

        build_site([stable, preview], self.site)
        download = root / stable["tag_name"]
        download.write_bytes(other)
        install("install", success=False)
        self.assertEqual(dest.read_bytes(), original)
        download.write_bytes(updated)
        install("install", "--minimal")
        self.assertEqual(marker.read_text(), "1.0.0-linux.1\n")
        self.assertNotEqual(dest.read_bytes(), original)
        install("install")
        self.assertEqual(marker.read_text(), "1.0.0\n")
        stable_files = (dest.read_bytes(), receipt.read_bytes(), marker.read_bytes())
        for options in [(), ("--minimal",), ("--replace",)]:
            result = install("preview", *options, success=False)
            self.assertIn("--allow-downgrade", result.stderr)
            self.assertEqual((dest.read_bytes(), receipt.read_bytes(), marker.read_bytes()), stable_files)
        install("preview", "--allow-downgrade")
        self.assertEqual(dest.read_bytes(), original)
        self.assertEqual(marker.read_text(), "1.0.0-linux.1\n")
        install("preview")
        newer = installer.replace(b"1.0.0-linux.1", b"1.0.0-linux.10")
        candidate = release("v1.0.0-linux.10", "2026-03-01", *assets(newer), preview=True)
        (root / candidate["tag_name"]).write_bytes(newer)
        build_site([candidate], self.site)
        install("preview")
        self.assertEqual(marker.read_text(), "1.0.0-linux.10\n")
        build_site([stable, preview], self.site)
        install("preview", success=False)
        # A legacy script may ignore RADVERK_INSTALL_TOOLS. Never remove the
        # current tools and executable when the requested replacement is absent.
        legacy = updated.replace(b'if [ "$RADVERK_INSTALL_TOOLS" = 1 ]', b'if false')
        download.write_bytes(legacy)
        build_site([release("v1.0.0", "2026-02-01", *assets(legacy))], self.site)
        old = (dest.read_bytes(), receipt.read_bytes(), marker.read_bytes())
        self.assertIn("minimal", install("install", success=False).stderr)
        self.assertEqual((dest.read_bytes(), receipt.read_bytes(), marker.read_bytes()), old)
        install("install", "--minimal")
        dest.write_text("custom")
        install("install", "--minimal", success=False)
        self.assertEqual(dest.read_text(), "custom")


if __name__ == "__main__":
    unittest.main()
