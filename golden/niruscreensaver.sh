#!/bin/sh
# Golden images of NIRUSCREENSAVER (--preview SCENE): the clock in its
# layouts with the quote panel and a fixture CAVA, and the dark,
# c64, photos and dark-sid scenes, in three palettes, in a private Xvfb
# with a fake home: no sound server, no music, reduced motion, one fixed
# quote, one generated photo, a constant spectrum, and a fixed clock face
# (TZ is set per shot so the local time reads 12:00; the date is the day
# of the run).
#
#   golden/niruscreensaver.sh CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ONLY=REGEX limits the shots by name (for interleaved runs).
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-183}; D=:$N
SB=$(mktemp -d); XPID=""; SPID=""
stop_saver() { [ -n "$SPID" ] && { kill -KILL "-$SPID" 2>/dev/null || kill -KILL "$SPID" 2>/dev/null || true; wait "$SPID" 2>/dev/null || true; }; SPID=""; }
cleanup() { stop_saver; [ -n "$XPID" ] && { kill "$XPID" 2>/dev/null || true; wait "$XPID" 2>/dev/null || true; }; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_DATA_HOME=$SB/data
export XDG_CACHE_HOME=$SB/cache XDG_RUNTIME_DIR=$SB/run PULSE_SERVER=unix:$SB/no-server
export PATH="$SB/bin:$PATH" LANG=C.UTF-8
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY NIRU_CAVA_TRACE || true
mkdir -p "$HOME/photos" "$XDG_CONFIG_HOME/niruui" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/niru/quotes" \
    "$XDG_STATE_HOME" "$XDG_DATA_HOME/nirux/music" "$XDG_CACHE_HOME" "$SB/bin" "$OUT"
mkdir -m 700 "$XDG_RUNTIME_DIR"
printf 'schema = 1\n[motion]\nreduced = true\n' > "$XDG_CONFIG_HOME/niruwm/appearance.toml"
printf '# golden\n\nCattle die, kinsmen die,\nyou yourself will also die.\n-- Havamal 77\n' > "$XDG_CONFIG_HOME/niru/quotes/golden.txt"
# NIRULOCK's [pause_music]: an empty folder, so the -sid scenes stay silent.
printf '[pause_music]\nfolder = "%s"\n' "$XDG_DATA_HOME/nirux/music" > "$XDG_CONFIG_HOME/niruui/lock.toml"
python3 -I -c '
import sys
from PIL import Image
w, h = 640, 400
im = Image.new("RGB", (w, h))
im.putdata([((x * 255) // w, (y * 255) // h, 128) for y in range(h) for x in range(w)])
im.save(sys.argv[1])' "$HOME/photos/gradient.png"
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
noon() {
    off=$(( ( $(date -u +%s) % 86400 - 43205 + 86400 ) % 86400 ))
    printf 'GLD+%02d:%02d:%02d' $((off / 3600)) $((off / 60 % 60)) $((off % 60))
}
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1024x640 -i "$D+0,0" -frames:v 1 "$OUT/$1.png"; }
# Keep only the drawn part (the scenes that drift place it at random).
crop() {
    python3 -I -c '
import sys
from PIL import Image, ImageChops
im = Image.open(sys.argv[1]).convert("RGB")
bg = Image.new("RGB", im.size, im.getpixel((0, 0)))
box = ImageChops.difference(im, bg).getbbox()
if box:
    im.crop(box).save(sys.argv[1])' "$1"
}
# NAME SCENE LAYOUT VISUAL SETTLE [crop]
state() {
    name=$1-$theme
    if [ -n "${GOLDEN_ONLY:-}" ] && ! printf '%s\n' "$name" | grep -Eq "$GOLDEN_ONLY"; then return 0; fi
    { printf 'scene = "%s"\nlayout = "%s"\nvisual = "%s"\nquotes = ["golden"]\nfont_path = "%s"\n' "$2" "$3" "$4" "$FONT"
      printf 'show_hostname = true\nshow_media = false\nshow_away_after_seconds = 86400\nreduced_motion = true\n'
      printf 'photos_folder = "%s"\nphotos_seconds = 600\n%s\n' "$HOME/photos" "$pal"; } > "$XDG_CONFIG_HOME/niruui/screensaver.toml"
    TZ=$(noon) setsid "$BIN" --preview "$2" > "$SB/saver.log" 2>&1 & SPID=$!
    sleep "$5"
    kill -0 "$SPID" 2>/dev/null || { echo "niruscreensaver exited for $name:" >&2; cat "$SB/saver.log" >&2; exit 1; }
    shot "$name"
    [ "${6:-}" = crop ] && crop "$OUT/$name.png"
    stop_saver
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
    state clock-minimal clock minimal none 2
    state clock-terminal clock terminal none 2
    state clock-corner clock corner none 2
    state clock-quotes clock cava quotes 3
    state clock-cava clock cava cava 4
    # dark and dark-sid place their line at random: only the line is kept.
    # ascii (random place, a blinking cursor) is not golden.
    state dark dark cava none 2 crop
    state dark-sid dark-sid cava none 3 crop
    state c64 c64 cava none 4
    state photos photos cava none 3
    for l in hifi board noir; do state "$l" "$l" cava none 3; done
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
