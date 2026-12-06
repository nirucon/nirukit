#!/bin/sh
# Check a NIRUKIT change against the apps that use it: each app is built
# twice, with the NIRUKIT its Cargo.lock pins and with this checkout, both
# builds pass the app's own tests, and their golden images must match within
# the app's tolerance (live clocks, anti-aliasing).
#
#   tools/downstream.sh APPS_DIR [APP...]
#
# APPS_DIR holds the app checkouts (nirusettings/, nirustore/, nirusys/,
# nirusid/, nirusec/, nirugame/; the file manager family by name).
set -eu
KIT=$(cd "$(dirname "$0")/.." && pwd)
DIR=$(cd "$1" && pwd); shift
[ $# -gt 0 ] || set -- nirusettings nirustore nirusys nirusid nirusec nirugame
WORK=${DOWNSTREAM_WORK:-$(mktemp -d)}
mkdir -p "$WORK"
PATCH="patch.'https://github.com/nirucon/nirukit'.nirukit.path='$KIT'"
n=90 bad=0
for app in "$@"; do
    src=$DIR/$app
    case $app in nirusys) frac=0.003 ;; *) frac=0.0005 ;; esac
    echo "== $app"
    (cd "$src" && cargo build --release --locked -q) || { bad=1; continue; }
    cp "$src/target/release/$app" "$WORK/$app-pinned"
    (cd "$src" && cargo build --release -q --config "$PATCH" && cargo test -q --config "$PATCH" >/dev/null) || { echo "FAIL: $app does not build or test with this NIRUKIT"; bad=1; continue; }
    cp "$src/target/release/$app" "$WORK/$app-new"
    n=$((n + 1)); sh "$KIT/tools/golden.sh" "$app" "$src" "$WORK/$app-pinned" "$WORK/$app-pinned.golden" $n || { bad=1; continue; }
    n=$((n + 1)); sh "$KIT/tools/golden.sh" "$app" "$src" "$WORK/$app-new" "$WORK/$app-new.golden" $n || { bad=1; continue; }
    python3 "$KIT/tools/golden-compare.py" "$WORK/$app-pinned.golden" "$WORK/$app-new.golden" \
        --max-frac "$frac" --diff "$WORK/$app.diff" || { echo "FAIL: $app looks different (diffs in $WORK/$app.diff)"; bad=1; }
    old=$(stat -c %s "$WORK/$app-pinned") new=$(stat -c %s "$WORK/$app-new")
    echo "size $old -> $new"
    [ $((new * 100)) -le $((old * 110)) ] || { echo "FAIL: $app binary grew more than 10 %"; bad=1; }
done
exit $bad
