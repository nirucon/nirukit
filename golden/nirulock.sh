#!/bin/sh
# Golden images of NIRULOCK: the lock screen layouts that draw with the
# retro parts (text renderer, quote panel, CAVA, pixel font), a typed
# password, in three palettes, in a private Xvfb with a fake home: no sound
# server (PULSE_SERVER points nowhere), reduced motion from the appearance
# contract, one fixed quote, a fixture `cava` with a constant spectrum, and
# a fixed clock face: TZ is set per shot so the local time reads 12:00
# (the date is the day of the run). The lock is killed, never unlocked.
#
#   golden/nirulock.sh NIRULOCK_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ONLY=REGEX limits the shots by name (for interleaved runs).
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-182}; D=:$N
SB=$(mktemp -d); XPID=""; LPID=""
stop_lock() { [ -n "$LPID" ] && { kill -KILL "-$LPID" 2>/dev/null || kill -KILL "$LPID" 2>/dev/null || true; wait "$LPID" 2>/dev/null || true; }; LPID=""; }
cleanup() { stop_lock; [ -n "$XPID" ] && { kill "$XPID" 2>/dev/null || true; wait "$XPID" 2>/dev/null || true; }; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_DATA_HOME=$SB/data
export XDG_CACHE_HOME=$SB/cache XDG_RUNTIME_DIR=$SB/run PULSE_SERVER=unix:$SB/no-server
export PATH="$SB/bin:$PATH" LANG=C.UTF-8 HOSTNAME=golden
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY NIRU_CAVA_TRACE || true
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruui" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/niru/quotes" \
    "$XDG_STATE_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$SB/bin" "$OUT"
mkdir -m 700 "$XDG_RUNTIME_DIR"
printf 'schema = 1\n[motion]\nreduced = true\n' > "$XDG_CONFIG_HOME/niruwm/appearance.toml"
printf '# golden\n\nCattle die, kinsmen die,\nyou yourself will also die.\n-- Havamal 77\n' > "$XDG_CONFIG_HOME/niru/quotes/golden.txt"
# A constant spectrum: 48 bars of 16 bits, a ramp, 30 frames a second.
python3 -I -c 'import struct,sys; sys.stdout.buffer.write(b"".join(struct.pack("<H", (i * 1300) % 65000) for i in range(48)))' > "$SB/ramp"
cat > "$SB/bin/cava" <<C
#!/bin/sh
while :; do cat "$SB/ramp" || exit; sleep 0.033; done
C
chmod +x "$SB/bin/cava"
FONT=${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}
Xvfb "$D" -screen 0 1024x640x24 -nolisten tcp -noreset >/dev/null 2>&1 & XPID=$!
export DISPLAY=$D
i=0; while ! xdpyinfo >/dev/null 2>&1; do i=$((i + 1)); [ $i -lt 50 ] || { echo "no Xvfb on $D" >&2; exit 1; }; sleep 0.1; done
# Local time 12:00:05 now (POSIX TZ: local = UTC - offset).
noon() {
    off=$(( ( $(date -u +%s) % 86400 - 43205 + 86400 ) % 86400 ))
    printf 'GLD+%02d:%02d:%02d' $((off / 3600)) $((off / 60 % 60)) $((off % 60))
}
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1024x640 -i "$D+0,0" -frames:v 1 "$OUT/$1.png"; }
# NAME LAYOUT VISUAL SETTLE [TYPE]
state() {
    name=$1-$theme
    if [ -n "${GOLDEN_ONLY:-}" ] && ! printf '%s\n' "$name" | grep -Eq "$GOLDEN_ONLY"; then return 0; fi
    { printf 'layout = "%s"\nvisual = "%s"\nquotes = ["golden"]\nfont_path = "%s"\nshow_hostname = true\n' "$2" "$3" "$FONT"
      printf '[pause_music]\nenabled = false\n%s\n' "$pal"; } > "$XDG_CONFIG_HOME/niruui/lock.toml"
    TZ=$(noon) setsid "$BIN" > "$SB/lock.log" 2>&1 & LPID=$!
    sleep "$4"
    kill -0 "$LPID" 2>/dev/null || { echo "nirulock exited for $name:" >&2; cat "$SB/lock.log" >&2; exit 1; }
    if [ -n "${5:-}" ]; then xdotool type --delay 30 "$5"; sleep 0.8; fi
    shot "$name"
    stop_lock
}
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    case $theme in
    niru-nord) pal='[palette]
background = "2e3440"
foreground = "eceff4"
muted = "9aa5b1"
border = "3b4252"
focus = "88c0d0"' ;;
    niru-forest-vigil) pal='[palette]
background = "1a221b"
foreground = "d8ded2"
muted = "96a292"
border = "2b362c"
focus = "8aa87e"' ;;
    niru-carl-larsson) pal='[palette]
background = "f3ead8"
foreground = "3a3226"
muted = "7a6a55"
border = "d8c9a8"
focus = "b5452b"' ;;
    esac
    state minimal minimal none 2
    state typed minimal none 2 "secret"
    state terminal terminal none 2
    state corner corner none 2
    state quotes cava quotes 3
    state cava cava cava 4
    # ascii and ascii-cava (the banner types for about 6 s from the lock's
    # start, then the cursor blinks), demo, attract and hacker (from a
    # random seed) animate even with reduced motion, so they are not golden.
    for l in satie jussi bbs; do state "$l" "$l" none 4; done
    # The rack, the board (no calendar, no music) and the film's still
    # frame: reduced motion draws them once.
    for l in hifi board noir; do state "$l" "$l" none 3; done
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
