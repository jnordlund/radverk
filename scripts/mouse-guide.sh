#!/bin/sh
# Keep this runner usable on a Mac without Cargo, Python or a database.
set -eu
cd "$(dirname "$0")"
test_name=tests::mouse_guide::guided
./mouse-test --ignored --exact "$test_name" --list | grep -qxF "$test_name: test"
echo "Offline mouse check: $(date +%F) | $(uname -srm)"
echo "Build: $(shasum -a 256 mouse-test | cut -c1-12)"
before=$(stty -g)
status=0
./mouse-test --ignored --exact "$test_name" --nocapture || status=$?
after=$(stty -g)
# macOS may set PENDIN until the next read after leaving raw mode.
# Allow that single bit to be set, and still compare every other setting.
case "$before" in
    gfmt1:*:lflag=*)
        flags=${before#*:lflag=}
        flags=${flags%%:*}
        pending=$(printf '%s:lflag=%x:%s' "${before%%:lflag=*}" \
            "$((0x$flags | 0x20000000))" "${before#*:lflag=*:}")
        ;;
    *) pending=$before ;;
esac
if [ "$after" != "$before" ] && [ "$after" != "$pending" ]; then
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
