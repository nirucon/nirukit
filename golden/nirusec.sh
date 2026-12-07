#!/bin/sh
# Golden images of NIRUSEC: every view (--open) with the test-only fixture
# helper of the NIRUSEC checkout (no root, canned answers, fixed host probes,
# a stopped clock), the firewall
# scrolled to its end, the rule drop-down open, in three themes.
#
#   golden/nirusec.sh NIRUSEC_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-187}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache TZ=UTC
export NIRUSEC_HELPER=$SRC/tests/gui/fixture-helper NIRUSEC_TEST_STATE_DIR=$SB/tx NIRU_UI_TRACE=1
# Test-only hooks of the fixture helper mode: the host probes (hostname, ports,
# SSH sessions, updates, firmware, Docker, logs) come from a fixed file and the
# clock is stopped, so the "checked" ages and times never move. NIRUSEC builds
# without these hooks ignore them and show the live machine.
export NIRUSEC_TEST_PROBES=$SRC/tests/gui/golden-probes.json NIRUSEC_TEST_NOW=1764003600
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$SB/tx" "$OUT"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1100x860 -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
at() { awk -v n="$1" -F'|' '/^ui-frame/ {p = ""} $1 == "ui" && $2 == n {p = $3 " " $4} END {print p}' "$SB/err"; }
open() { # VIEW
    : > "$SB/err"
    "$BIN" --open "$1" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do W=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$W" ] && break
        n=$((n + 1)); [ $n -lt 300 ] || { echo "no window for $1" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.1; done
    xdotool windowmove "$W" 0 0 windowsize "$W" 1100 860
    # The checks run through the fixture helper in the background; wait
    # until the frames stop changing (slow CI runners need longer).
    xdotool mousemove 1200 880; sleep 3
    n=0; last=""; while [ $n -lt 20 ]; do cur=$(grep -c '^ui-frame' "$SB/err" || true)
        [ "$cur" = "$last" ] && break; last=$cur; n=$((n + 1)); sleep 0.5; done
}
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    printf '{"schema":2,"id":"soft","label":"Soft","state":"kept","confirmed_at":1764000000,"exceptions":1}\n' > "$SB/tx/state.json"
    for view in overview firewall ports logs updates firmware docker; do
        open "$view"; shot "$view"
        if [ "$view" = firewall ]; then
            xdotool key End; sleep 0.6; shot firewall-end
            xdotool key Home; sleep 0.6
            set -- $(at nirusec-preset)
            if [ $# -eq 2 ]; then xdotool mousemove "$1" "$2" click 1; sleep 0.6; xdotool mousemove 1200 880; sleep 0.3; shot dropdown; fi
        fi
        kill "$A"; wait "$A" 2>/dev/null || true
    done
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
