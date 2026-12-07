#!/bin/sh
# Golden images of one NIRUX GUI app, taken in a private Xvfb with a fake
# home (nothing real is read or written):
#
#   tools/golden.sh APP CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# APP is nirusettings, nirustore, nirusys, nirusid, nirusec, nirugame,
# niruprodrive, nirutoday, nirufm, niruflow, nirueditview, nirulock,
# niruscreensaver, nirudisplay, nirudictate, niruthemeselector,
# niruwallpaper, nirubar, nirunotify, nirulauncher or nirulogin.
# DISPLAY_NUMBER is the private Xvfb's display; the recipes in golden/
# start it with -noreset.
# GOLDEN_ROOT, when set, is the sandbox of the recipes that need a fixed
# path (it shows on screen): give two runs that are compared the same one,
# and parallel runs different ones.
# The first two use the screenshot runs of their own tests/xvfb.sh
# (fixtures, offline); the others have recipes in golden/ (a still fake
# computer, the test tunes, the fixture helper, a fake game library, a
# stand-in for the Proton Drive CLI, saved answers with a stopped clock, a
# fixed fake home), each in three themes. Compare two runs
# with tools/golden-compare.py; tools/downstream.sh does both for a change.
set -eu
HERE=$(cd "$(dirname "$0")/.." && pwd)
APP=$1 SRC=$(cd "$2" && pwd) BIN=$(cd "$(dirname "$3")" && pwd)/$(basename "$3") OUT=$4 N=${5:-}
rm -rf "$OUT"; mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
case $APP in
nirusettings) cd "$SRC" && NIRUSETTINGS_SHOTS=$OUT sh tests/xvfb.sh "$BIN" $N >"$OUT.log" 2>&1 ;;
nirustore) cd "$SRC" && NIRUSTORE_SHOTS=$OUT sh tests/xvfb.sh "$BIN" $N >"$OUT.log" 2>&1 ;;
nirusid) sh "$HERE/golden/nirusid.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirugame) sh "$HERE/golden/nirugame.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirusec) sh "$HERE/golden/nirusec.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirufm) sh "$HERE/golden/nirufm.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
niruprodrive) sh "$HERE/golden/niruprodrive.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
niruflow) sh "$HERE/golden/niruflow.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirusys) sh "$HERE/golden/nirusys.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirutoday) sh "$HERE/golden/nirutoday.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirudictate) sh "$HERE/golden/nirudictate.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirueditview) sh "$HERE/golden/nirueditview.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirulock) sh "$HERE/golden/nirulock.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
niruscreensaver) sh "$HERE/golden/niruscreensaver.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirudisplay) sh "$HERE/golden/nirudisplay.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
niruthemeselector) sh "$HERE/golden/niruthemeselector.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
niruwallpaper) sh "$HERE/golden/niruwallpaper.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirubar) sh "$HERE/golden/nirubar.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirunotify) sh "$HERE/golden/nirunotify.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirulauncher) sh "$HERE/golden/nirulauncher.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
nirulogin) sh "$HERE/golden/nirulogin.sh" "$SRC" "$BIN" "$OUT" $N >"$OUT.log" 2>&1 ;;
*) echo "golden: no recipe for $APP" >&2; exit 2 ;;
esac || { echo "golden: $APP run failed:" >&2; tail -20 "$OUT.log" >&2; exit 1; }
echo "golden: $APP $(ls "$OUT" | wc -l) images"
