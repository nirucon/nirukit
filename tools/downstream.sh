#!/bin/sh
# Check a NIRUKIT change against the apps that use it: each app is built
# twice, with the NIRUKIT its Cargo.lock pins and with this checkout, both
# builds pass the app's own tests, and their golden images must match within
# the app's tolerance (live clocks, anti-aliasing).
#
#   tools/downstream.sh APPS_DIR [APP...]
#
# APPS_DIR holds the app checkouts, one folder per app, named after it.
# Without APPs every app with a golden recipe is checked.
#
# The pinned build is the checkout as it is (`--locked`). For the second
# build the lock is moved to this checkout (`cargo update -p nirukit` with a
# path patch), whatever tag the app pins; the run fails when cargo does not
# use this NIRUKIT after all. The app's Cargo.lock is put back afterwards,
# also when a step fails.
#
# Environment:
#   DOWNSTREAM_DISPLAY    Xvfb display for the pinned build's images
#                         (default 90); the next number is for this
#                         NIRUKIT. Both are always used: a display that
#                         stays busy fails the app, no other is picked.
#   DOWNSTREAM_WORK       folder for binaries, images and diffs (default:
#                         a new temporary folder).
#   DOWNSTREAM_UNMIGRATED apps that may still be off NIRUKIT: such an app
#                         whose checkout does not depend on NIRUKIT is
#                         reported as SKIP instead of failing. Once its
#                         main depends on NIRUKIT it is checked like any.
#
# Recipes that need a fixed sandbox path (it shows on screen) get their own
# GOLDEN_ROOT per app and run, the same for both builds, so parallel runs do
# not share one.
set -eu
KIT=$(cd "$(dirname "$0")/.." && pwd)
DIR=$(cd "$1" && pwd); shift
[ $# -gt 0 ] || set -- nirusettings nirustore nirusys nirusid nirusec nirugame \
    nirufm nirueditview niruprodrive nirutoday niruflow \
    nirulock niruscreensaver nirudisplay nirudictate niruthemeselector niruwallpaper \
    nirubar nirunotify nirulauncher nirulogin
WORK=${DOWNSTREAM_WORK:-$(mktemp -d)}
mkdir -p "$WORK"
PATCH="patch.'https://github.com/nirucon/nirukit'.nirukit.path='$KIT'"
KITVER=$(sed -n 's/^version = "\(.*\)"/\1/p' "$KIT/Cargo.toml" | head -1)
N0=${DOWNSTREAM_DISPLAY:-90} bad=0 skipped=""
# Wait until display $1 is free (the Xvfb of the run before lets go); fail
# rather than use another number.
free() {
    i=0
    while [ -e "/tmp/.X$1-lock" ] && kill -0 "$(tr -d ' ' <"/tmp/.X$1-lock" 2>/dev/null)" 2>/dev/null; do
        i=$((i + 1))
        [ $i -lt 100 ] || { echo "FAIL: display :$1 stays busy (set DOWNSTREAM_DISPLAY to a free pair)"; return 1; }
        sleep 0.2
    done
}
# The nirukit entry of a Cargo.lock: "VERSION SOURCE" (SOURCE "-" for a path).
locked() {
    awk '/^\[\[package\]\]/ { if (n == "nirukit") exit; n = ""; v = ""; s = "-" }
         /^name = / { gsub(/"/, "", $3); n = $3 }
         /^version = / { gsub(/"/, "", $3); v = $3 }
         /^source = / { s = $3 }
         END { if (n == "nirukit") print v, s }' "$1"
}
# The patched build, test and golden run of one app, in a subshell so its
# Cargo.lock is restored however it ends.
patched() (
    app=$1 src=$DIR/$1
    cp "$src/Cargo.lock" "$WORK/$app.Cargo.lock"
    trap 'cp "$WORK/$app.Cargo.lock" "$src/Cargo.lock"' EXIT
    cd "$src"
    cargo update -q -p nirukit --config "$PATCH" 2>"$WORK/$app.update.log" || {
        echo "FAIL: $app: cargo could not move nirukit to this checkout:"; cat "$WORK/$app.update.log"; exit 1
    }
    set -- $(locked Cargo.lock)
    if [ "${1:-}" != "$KITVER" ] || [ "${2:-}" != "-" ] || grep -q '^\[\[patch.unused\]\]' Cargo.lock; then
        echo "FAIL: $app: cargo did not use this NIRUKIT $KITVER (Cargo.lock has nirukit ${1:-none} from ${2:-nowhere})"
        exit 1
    fi
    cargo build --release -q --config "$PATCH" && cargo test -q --config "$PATCH" >"$WORK/$app.test.log" 2>&1 || {
        echo "FAIL: $app does not build or test with this NIRUKIT"; tail -30 "$WORK/$app.test.log" 2>/dev/null; exit 1
    }
    cp "target/release/$app" "$WORK/$app-new"
)
for app in "$@"; do
    src=$DIR/$app
    case $app in nirusys) frac=0.003 ;; *) frac=0.0005 ;; esac
    echo "== $app"
    [ -d "$src" ] || { echo "FAIL: no checkout $src"; bad=1; continue; }
    if ! grep -q '^nirukit *=' "$src/Cargo.toml"; then
        case " ${DOWNSTREAM_UNMIGRATED:-} " in
        *" $app "*) echo "SKIP: $app does not depend on NIRUKIT yet (migration not on its main)"; skipped="$skipped $app"; continue ;;
        *) echo "FAIL: $app does not depend on NIRUKIT"; bad=1; continue ;;
        esac
    fi
    (cd "$src" && cargo build --release --locked -q) || { echo "FAIL: $app does not build as pinned"; bad=1; continue; }
    cp "$src/target/release/$app" "$WORK/$app-pinned"
    patched "$app" || { bad=1; continue; }
    root=$(mktemp -d /dev/shm/golden-XXXXXX 2>/dev/null || mktemp -d)
    free "$N0" && GOLDEN_ROOT=$root sh "$KIT/tools/golden.sh" "$app" "$src" "$WORK/$app-pinned" "$WORK/$app-pinned.golden" "$N0" \
        && free $((N0 + 1)) && GOLDEN_ROOT=$root sh "$KIT/tools/golden.sh" "$app" "$src" "$WORK/$app-new" "$WORK/$app-new.golden" $((N0 + 1)) \
        || { rm -rf "$root"; bad=1; continue; }
    rm -rf "$root"
    python3 "$KIT/tools/golden-compare.py" "$WORK/$app-pinned.golden" "$WORK/$app-new.golden" \
        --max-frac "$frac" --diff "$WORK/$app.diff" || { echo "FAIL: $app looks different (diffs in $WORK/$app.diff)"; bad=1; }
    old=$(stat -c %s "$WORK/$app-pinned") new=$(stat -c %s "$WORK/$app-new")
    echo "size $old -> $new"
    [ $((new * 100)) -le $((old * 110)) ] || { echo "FAIL: $app binary grew more than 10 %"; bad=1; }
done
[ -z "$skipped" ] || echo "skipped (not on NIRUKIT yet):$skipped"
exit $bad
