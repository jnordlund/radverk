#!/bin/sh
# Keep this runner usable on a Mac without Cargo, Python or a database.
set -eu
cd "$(dirname "$0")"
test_name=tests::mouse_guide::guided
./mouse-test --ignored --exact "$test_name" --list | grep -qxF "$test_name: test"
echo "Offline mouse check: $(date +%F) | macOS $(sw_vers -productVersion) | $(uname -m)"
echo "Build: $(shasum -a 256 mouse-test | cut -c1-12)"
before=$(stty -g)
status=0
./mouse-test --ignored --exact "$test_name" --nocapture || status=$?
if [ "$(stty -g)" != "$before" ]; then
    stty "$before"
    echo "FAIL  Terminal settings changed on exit" >&2
    exit 1
fi
if [ "$status" -ne 0 ]; then
    echo "Mouse check incomplete" >&2
    exit "$status"
fi
echo "PASS  Offline mouse steps and stty"
echo "Check the cursor, type in the shell and select this line with the mouse."
