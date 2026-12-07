#!/bin/sh
# Golden images of NIRUSID: the test tunes of tests/make-sid.py (NIRUSID
# checkout) in a private Xvfb, nothing playing, three themes: the library,
# a folder, a search, help, settings and the other views.
#
#   golden/nirusid.sh NIRUSID_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-185}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME="$SB/home" XDG_CONFIG_HOME="$SB/config" XDG_DATA_HOME="$SB/data" \
    XDG_CACHE_HOME="$SB/cache" XDG_STATE_HOME="$SB/state" XDG_RUNTIME_DIR="$SB/run" TZ=UTC
mkdir -p "$HOME/Music/SID" "$XDG_CONFIG_HOME/nirusid" "$XDG_CONFIG_HOME/niruwm" \
    "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR" "$SB/bin" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
python3 "$SRC/tests/make-sid.py" "$HOME/Music/SID"
printf 'audio = "cat > /dev/null"\n' > "$XDG_CONFIG_HOME/nirusid/config.toml"
printf '#!/bin/sh\nexit 0\n' > "$SB/bin/nirudemo"; chmod +x "$SB/bin/nirudemo"
export PATH="$SB/bin:$PATH"
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
wait_for() { n=0; while ! grep -q -- "$1" "$SB/err" 2>/dev/null; do n=$((n + 1)); [ $n -lt 300 ] || { echo "no '$1'" >&2; tail -5 "$SB/err" >&2; exit 1; }; sleep 0.1; done; }
k() { xdotool key --delay 40 "$@"; sleep 0.5; }
shot() { # NAME
    eval "$(xwininfo -id "$W" | awk '/Absolute upper-left X:/ {print "X=" $4} /Absolute upper-left Y:/ {print "Y=" $4} /Width:/ {print "WW=" $2} /Height:/ {print "HH=" $2}')"
    ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "${WW}x${HH}" -i "$D+$X,$Y" -frames:v 1 "$OUT/$1-$theme.png"
}
for theme in niru-forest-vigil niru-nord niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    rm -rf "$XDG_STATE_HOME/nirusid"
    : > "$SB/err"
    NIRUSID_TRACE=1 "$BIN" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
    wait_for 'trace|library|5|ready'
    wait_for 'trace|stil|2'
    W=$(xdotool search --pid "$A" | head -1)
    xdotool windowmove "$W" 0 0; xdotool windowfocus --sync "$W"; sleep 0.8
    shot library
    k Down Down Return; shot folder
    k BackSpace slash; xdotool type --delay 40 'tiny'; sleep 0.5; shot search; k Escape
    k F1; shot help; k Escape
    k F2; shot settings; k Escape
    k Tab; shot view2; k Tab; shot view3; k Tab; shot view4
    kill "$A"; wait "$A" 2>/dev/null || true
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
