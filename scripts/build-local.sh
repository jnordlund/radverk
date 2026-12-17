#!/bin/sh
# Keep development signatures out of Cargo's artifacts and release packages.
set -eu
cd "$(dirname "$0")/.."
out=target/local
id=local.radverk.cli
cargo build --locked --release --bin radverk --target-dir "$out"

stage=$(mktemp -d "$out/.sign.XXXXXXXX")
trap 'rm -f "$stage/radverk"; rmdir "$stage"' EXIT
cp "$out/release/radverk" "$stage/radverk"
/usr/bin/codesign --force --sign "${RADVERK_SIGN_IDENTITY:-Apple Development:}" \
    --identifier "$id" --options runtime --timestamp=none "$stage/radverk"
/usr/bin/codesign --verify --strict -R="identifier \"$id\" and anchor apple generic" "$stage/radverk"

# Fail before replacing the working copy if the previous build would not
# recognize this one as the same program.
if [ -f "$out/radverk" ]; then
    previous=$(/usr/bin/codesign -d -r- "$out/radverk" 2>&1 | sed -n 's/^designated => //p')
    if [ -z "$previous" ] || ! /usr/bin/codesign --verify --strict -R="$previous" "$stage/radverk"; then
        echo "Signing identity changed. Kept the previous local build." >&2
        exit 1
    fi
fi
"$stage/radverk" --version
mv -f "$stage/radverk" "$out/radverk"
echo "Signed local build ready at $out/radverk"
