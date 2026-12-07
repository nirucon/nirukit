#!/bin/sh
# Golden images of NIRUDICTATE in three themes, in a private Xvfb with a
# fake home: no microphone, no model, no download, nothing real is read.
#
# - The overlay in every state through the test hook `nirudictate --golden
#   STATE` (a still level meter, a stopped clock), once shaped without a
#   compositor and once translucent over picom (xrender, no shadows or
#   fading); the bottom centre of the screen is taken.
# - The control panel (`nirudictate settings TAB`): every tab with the
#   service stopped, the overview with the service running and idle, the
#   theme drop-down open, and the narrow layout. History comes from a
#   fixture with fixed times (TZ=UTC).
#
#   golden/nirudictate.sh NIRUDICTATE_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ROOT (default /dev/shm/nirudictate-golden) is removed and made
# again: the History tab shows the history file's path, so it must not move.
# With GOLDEN_TIMING=FILE the overlay's and the panel's first-frame times
# (NIRUDICTATE_TIMING) are appended to FILE.
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-189}; D=:$N
SB=${GOLDEN_ROOT:-/dev/shm/nirudictate-golden}; PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
rm -rf "$SB"; mkdir -p "$SB"
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_DATA_HOME=$SB/data XDG_STATE_HOME=$SB/state \
    XDG_CACHE_HOME=$SB/cache XDG_RUNTIME_DIR=$SB/run TZ=UTC LC_ALL=C.UTF-8
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY XDG_SESSION_DESKTOP XDG_CURRENT_DESKTOP DESKTOP_SESSION NIRU_SESSION NIRUX_SESSION || true
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME" "$XDG_STATE_HOME/nirudictate" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
H=$XDG_STATE_HOME/nirudictate/history.jsonl
printf '%s\n' \
  '{"time":1764000000,"text":"Hej, det här är ett test av diktering på svenska.","language":"sv","model":"kb-whisper-small","audio_seconds":4.2,"seconds":0.9}' \
  '{"time":1764003600,"text":"Köp mjölk, bröd och kaffe på vägen hem.","language":"sv","model":"kb-whisper-small","audio_seconds":3.1,"seconds":0.7}' \
  '{"time":1764090000,"text":"This is an English dictation with a longer sentence that has to be shortened somewhere along the way in the list.","language":"en","model":"whisper-base","audio_seconds":7.8,"seconds":1.4}' > "$H"
chmod 600 "$H"
Xvfb "$D" -screen 0 1600x900x24 -br -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
xdotool mousemove 1590 890
log() { [ -z "${GOLDEN_TIMING:-}" ] || grep 'first frame' "$SB/err" | sed "s/^/$1 /" >> "$GOLDEN_TIMING"; }
grab() { # NAME X Y W H
    ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "$4x$5" -i "$D+$2,$3" -frames:v 1 "$OUT/$1-$theme.png"; }
wait_for() { # PATTERN
    n=0; until grep -q "$1" "$SB/err" 2>/dev/null; do n=$((n + 1))
        [ $n -lt 100 ] || { echo "timeout waiting for '$1'" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.1; done; }
overlays() { # SUFFIX
    for st in recording recording-hold recording-agent recording-command transcribing sending confirm confirm-warning result error; do
        : > "$SB/err"
        NIRUDICTATE_TIMING=1 "$BIN" --golden "$st" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
        wait_for 'overlay first frame'; sleep 0.4
        grab "overlay-$st$1" 500 560 600 340
        log "overlay$1"
        kill "$A"; wait "$A" 2>/dev/null || true
    done
}
HITS=$SB/hits
at() { awk -F'\t' -v l="$1" '$1 == l {print $2, $3; exit}' "$HITS"; }
panel() { # TAB
    : > "$SB/err"; rm -f "$HITS"
    NIRUDICTATE_TIMING=1 NIRUDICTATE_HITS="$HITS" "$BIN" settings "$1" 2>"$SB/err" & P=$!; PIDS="$PIDS $P"
    wait_for 'first frame after'; sleep 1.2
    log panel
}
close_panel() { kill "$P"; wait "$P" 2>/dev/null || true; sleep 0.2; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\n' "$theme" > "$XDG_CONFIG_HOME/niruwm/config.toml"
    overlays ""
    for tab in overview models shortcut agent commands output vocabulary history advanced; do
        panel "$tab"; grab "panel-$tab" 0 0 980 680
        if [ "$tab" = advanced ]; then
            set -- $(at combo:theme)
            [ $# -eq 2 ] || { echo "no theme drop-down" >&2; exit 1; }
            xdotool mousemove "$1" "$2" click 1; sleep 0.5; xdotool mousemove 1590 890; sleep 0.5
            grab panel-dropdown 0 0 980 680
        fi
        if [ "$tab" = overview ]; then
            W=$(xdotool search --pid "$P" | head -1)
            xdotool windowsize "$W" 560 680; sleep 0.8
            grab panel-narrow 0 0 560 680
        fi
        close_panel
    done
    # The service running and idle: the overview follows it.
    "$BIN" daemon >"$SB/daemon.log" 2>&1 & S=$!; PIDS="$PIDS $S"
    sleep 1.5
    panel overview; sleep 0.5; grab panel-overview-idle 0 0 980 680; close_panel
    kill "$S"; wait "$S" 2>/dev/null || true
    # Translucent over a compositor.
    picom --config /dev/null --backend xrender --no-fading-openclose --no-fading-destroyed-argb \
        --shadow-opacity 0 --inactive-opacity 1 >/dev/null 2>&1 & C=$!; PIDS="$PIDS $C"
    sleep 1
    overlays "-composited"
    kill "$C"; wait "$C" 2>/dev/null || true; sleep 0.3
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
