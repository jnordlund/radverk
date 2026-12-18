"""Test release selection and the one-command installer without network access."""
from hashlib import sha256
from pathlib import Path
import subprocess
import tempfile
import unittest

from linux_pages import render


def release(tag, date, data=b""):
    asset = dict(name="radverk-linux.sh", state="uploaded", digest="sha256:" + sha256(data).hexdigest())
    return dict(tag_name=tag, published_at=date, draft=False, assets=[asset])


class PagesTests(unittest.TestCase):
    def test_select_latest_linux_by_publication_time(self):
        newest = release("v1.2.0-linux.1", "2026-03-01")
        newest["prerelease"] = True
        mac = release("v1.3.0", "2026-04-01")
        mac["assets"][0]["name"] = "mac.tar.gz"
        draft = release("v1.4.0", "2026-05-01")
        draft["draft"] = True
        older = release("v1.1.0", "2026-02-01")
        self.assertIn("/v1.2.0-linux.1/radverk-linux.sh", render([mac, newest, draft, older]))
        with self.assertRaises(ValueError):
            render([mac, draft])

    def test_invalid_metadata_blocks_publication(self):
        older = release("v1", "2026-01-01")
        for field in [dict(digest=None), dict(digest="sha256:bad"), dict(state="open")]:
            newer = release("v2", "2026-02-01")
            newer["assets"][0].update(field)
            with self.assertRaises(ValueError):
                render([older, newer])
        with self.assertRaises(ValueError):
            render([release("v1' invalid", "2026-01-01")])

    def test_install_update_and_failed_download(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            dest = root / "home dir/.local/bin/radverk"
            download = root / "download"
            curl = root / "curl"
            curl.write_text("""#!/bin/sh
while [ "$1" != -o ]; do shift; done
cp "$DOWNLOAD" "$2"
""")
            curl.chmod(0o755)
            env = dict(PATH=f"{root}:/usr/bin:/bin", HOME=str(root / "home dir"), DOWNLOAD=str(download))

            def install(data, success=True, minimal=False):
                script = render([release("v1", "2026-01-01", data)])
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
            download.write_bytes(installer)
            install(installer)
            self.assertEqual(dest.read_text(), "first\n")
            self.assertEqual((root / "home dir/tools").read_text(), "1\n")
            updated = installer.replace(b"first", b"second")
            download.write_bytes(updated)
            install(installer, success=False)
            self.assertEqual(dest.read_text(), "first\n")
            install(updated, minimal=True)
            self.assertEqual((root / "home dir/tools").read_text(), "0\n")
            self.assertEqual(dest.read_text(), "second\n")
            dest.write_text("custom")
            install(updated, success=False)
            self.assertEqual(dest.read_text(), "custom")


if __name__ == "__main__":
    unittest.main()
