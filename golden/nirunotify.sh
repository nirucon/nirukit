#!/bin/sh
# Golden images of NIRUNOTIFY: a stack of notifications (normal, low,
# critical, one with actions, one wrapped long body, one with characters
# the font lacks), the volume and brightness OSD (shot once the level has
# glided, before it lingers out), and a theme changed while
# the service runs, in three themes. Its own D-Bus session (dbus-run-session)
# and a private Xvfb; the sounds helper is a stand-in, nothing is played.
#
#   golden/nirunotify.sh NIRUNOTIFY_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-95}; D=:$N
SB=$(mktemp -d); XV=""
cleanup() { [ -z "$XV" ] || { kill "$XV" 2>/dev/null || :; wait "$XV" 2>/dev/null || :; }; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache
export XDG_DATA_HOME=$SB/data XDG_RUNTIME_DIR=$SB/run TZ=UTC LC_ALL=C.UTF-8 PATH=$SB/bin:$PATH
export GOLDEN_OUT=$OUT GOLDEN_BIN=$BIN GOLDEN_FONT=${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}
unset WAYLAND_DISPLAY || true
export DBUS_SESSION_BUS_ADDRESS=disabled:
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/nirunotify" "$XDG_RUNTIME_DIR" "$SB/bin"
chmod 700 "$XDG_RUNTIME_DIR"
for tool in niructl pw-play paplay canberra-gtk-play; do printf '#!/bin/sh\nexit 0\n' > "$SB/bin/$tool"; done
chmod +x "$SB/bin/"*
i=0; while [ -e "/tmp/.X$N-lock" ] && [ $i -lt 100 ]; do i=$((i + 1)); sleep 0.1; done
Xvfb "$D" -screen 0 1280x800x24 -nolisten tcp -noreset >/dev/null 2>&1 & XV=$!
export DISPLAY=$D
i=0; while ! xdpyinfo >/dev/null 2>&1; do i=$((i + 1)); [ $i -lt 100 ] || { echo "no Xvfb on $D" >&2; exit 1; }; sleep 0.05; done
cat > "$SB/body.sh" <<'BODY'
#!/bin/sh
set -eu
BIN=$GOLDEN_BIN OUT=$GOLDEN_OUT
count() { xdotool search --class NIRUNOTIFY 2>/dev/null | wc -l | tr -d ' '; }
until_count() { i=0; while [ "$(count)" != "$1" ]; do i=$((i + 1)); [ $i -lt 200 ] || { echo "golden: expected $1 windows, have $(count)" >&2; cat "$HOME/daemon.log" >&2; exit 1; }; sleep 0.05; done; }
send() { # APP SUMMARY BODY ACTIONS HINTS
    gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
        --method org.freedesktop.Notifications.Notify "$1" 0 '' "$2" "$3" "$4" "$5" 600000 >/dev/null
}
clear() { "$BIN" --history | awk '{print $1}' | while read -r id; do [ -z "$id" ] || "$BIN" --dismiss "$id" >/dev/null || :; done; }
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1280x800 -i "$DISPLAY+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
config() { printf 'theme = "%s"\n' "$1" > "$XDG_CONFIG_HOME/niruwm/config.toml"
    printf 'width = 380\nfont_path = "%s"\nfont_size = 14\naway_summary = false\n' "$GOLDEN_FONT" > "$XDG_CONFIG_HOME/nirunotify/config.toml"; }
serial=1
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    config "$theme"
    "$BIN" > "$HOME/daemon.log" 2>&1 & DAEMON=$!
    # Wait for the name itself: a call to it would start another server.
    i=0; until gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner org.freedesktop.Notifications 2>/dev/null | grep -q true; do
        i=$((i + 1)); [ $i -lt 200 ] || { echo "golden: no server" >&2; exit 1; }; sleep 0.05; done
    send Mail 'New message' 'From: Astrid Lindgren' '[]' '{}'
    send Backup 'Backup finished' 'Nightly backup of /home took 4 min 12 s' '[]' "{'urgency': <byte 0>}"
    send Battery 'Battery low' 'Battery at 8 %. Plug in the charger.' '[]' "{'urgency': <byte 2>}"
    send Calendar 'Meeting in 10 minutes' 'Weekly sync, room Valhall' "['default', 'Open', 'snooze', 'Snooze']" '{}'
    send Chat 'Long message' 'This body is long enough to wrap over several lines in the popup so the wrapping and the line height are both part of the picture, with åäö ÅÄÖ and a € sign.' '[]' '{}'
    until_count 5; sleep 1.5; shot stack
    clear; until_count 0
    send Symbols 'Glyphs' 'check ✓ arrow → hexagram ䷀ face 😀' '[]' '{}'
    until_count 1; sleep 1; shot missing
    clear; until_count 0
    "$BIN" --osd volume 45 >/dev/null; until_count 1; sleep 0.6; shot osd-volume
    "$BIN" --osd brightness 80 >/dev/null; sleep 0.6; shot osd-brightness
    until_count 0
    # The theme changes while the service runs (niructl bumps the serial).
    config niru-noir; serial=$((serial + 1)); xprop -root -f _NIRU_CONFIG_SERIAL 32c -set _NIRU_CONFIG_SERIAL $serial; sleep 0.5
    send Mail 'Before the change' 'shown in niru-noir' '[]' '{}'; until_count 1; sleep 0.8
    config "$theme"; serial=$((serial + 1)); xprop -root -f _NIRU_CONFIG_SERIAL 32c -set _NIRU_CONFIG_SERIAL $serial
    sleep 1.5; shot reload
    clear; until_count 0
    kill "$DAEMON"; wait "$DAEMON" 2>/dev/null || :
done
BODY
dbus-run-session -- sh "$SB/body.sh"
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
