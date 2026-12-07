#!/bin/sh
# Run the X layer's integration tests (tests/x_layer.rs) in a private Xvfb:
# drag and drop between two windows, selections with INCR (also with xclip
# when it is installed), a fake system tray, and the shell's further
# windows.
#
#   tools/xvfb-tests.sh [DISPLAY_NUMBER]     (default 80)
set -eu
cd "$(dirname "$0")/.."
n=${1:-80}
# A server of an earlier run may still be going away.
i=0
while [ -e "/tmp/.X$n-lock" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
[ ! -e "/tmp/.X$n-lock" ] || { echo "display :$n is in use" >&2; exit 1; }
Xvfb ":$n" -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
trap 'kill $xvfb 2>/dev/null; wait $xvfb 2>/dev/null || true' EXIT INT TERM
i=0
until xdpyinfo -display ":$n" >/dev/null 2>&1 || [ $i -ge 100 ]; do sleep 0.1; i=$((i + 1)); done
DISPLAY=":$n" NIRUKIT_XVFB=1 cargo test --test x_layer -- --test-threads=1 --nocapture
