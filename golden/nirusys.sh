#!/bin/sh
# Golden images of NIRUSYS: a still fake computer (tests/fake-root.py of the
# NIRUSYS checkout, counters never move) in a private Xvfb, three themes,
# the main window, the help screen, the widget and the mini strip.
#
#   golden/nirusys.sh NIRUSYS_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-181}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME="$SB/home" XDG_CONFIG_HOME="$SB/config" XDG_DATA_HOME="$SB/data" \
    XDG_CACHE_HOME="$SB/cache" XDG_STATE_HOME="$SB/state" XDG_RUNTIME_DIR="$SB/run"
mkdir -p "$HOME" "$XDG_CONFIG_HOME/nirusys" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME" \
    "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR" "$SB/bin" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
export NIRUSYS_ROOT="$SB/root" XDG_CURRENT_DESKTOP=NIRUWM PATH="$SB/bin:$PATH" TZ=UTC
python3 "$SRC/tests/fake-root.py" "$NIRUSYS_ROOT" "$HOME" "$SB/bin"
Xvfb "$D" -screen 0 1600x1000x24 -nolisten tcp >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { # WINDOW FILE
    eval "$(xwininfo -id "$1" | awk '/Absolute upper-left X:/ {print "X=" $4} /Absolute upper-left Y:/ {print "Y=" $4} /Width:/ {print "WW=" $2} /Height:/ {print "HH=" $2}')"
    ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "${WW}x${HH}" -i "$D+$X,$Y" -frames:v 1 "$2"
}
win() { n=0; while :; do w=$(xdotool search --pid "$1" 2>/dev/null | head -1); [ -n "$w" ] && { echo "$w"; return; }; n=$((n + 1)); [ $n -lt 300 ] || { echo "no window for $1" >&2; cat "$SB/err" >&2; ps -o pid,stat,args -p "$1" >&2; exit 1; }; sleep 0.1; done; }
for theme in niru-forest-vigil niru-nord niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    rm -f "$XDG_STATE_HOME/nirusys/ui.toml"
    "$BIN" 2>>"$SB/err" & S=$!; PIDS="$PIDS $S"
    W=$(win "$S"); xdotool windowmove "$W" 0 0; sleep 2.5
    shot "$W" "$OUT/main-$theme.png"
    xdotool windowfocus "$W" 2>/dev/null || true; sleep 0.2; xdotool key question; sleep 0.6
    shot "$W" "$OUT/help-$theme.png"
    kill "$S"
    "$BIN" --widget 2>>"$SB/err" & S=$!; PIDS="$PIDS $S"
    "$BIN" --mini 2>>"$SB/err" & S2=$!; PIDS="$PIDS $S2"
    W=$(win "$S"); W2=$(win "$S2"); sleep 1
    # Where they open depends on the screen and the runner; the picture
    # does not. Bring both fully into view.
    xdotool windowmove "$W" 0 0; xdotool windowmove "$W2" 400 900; sleep 1.5
    shot "$W" "$OUT/widget-$theme.png"; shot "$W2" "$OUT/mini-$theme.png"
    kill "$S" "$S2"
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
