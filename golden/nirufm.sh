#!/bin/sh
# Golden images of NIRUFM: a still fake home (fixed names, sizes, times and
# pictures) on a fixed path, so the path bar, the dates and the free space
# read the same in every run. The icon, thumbnail, compact and list views,
# two panes, the context menu, renaming, the keys, properties, the preview,
# typing to filter and the gallery, in three themes.
#
#   golden/nirufm.sh NIRUFM_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ROOT (default /dev/shm/nirufm-golden) is removed and made again: a
# tmpfs keeps the "free" figure of the status bar still.
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-188}; D=:$N
ROOT=${GOLDEN_ROOT:-/dev/shm/nirufm-golden}
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$ROOT"; }
trap cleanup EXIT INT TERM
rm -rf "$ROOT"; mkdir -p "$ROOT" "$OUT"
export HOME=$ROOT/home XDG_CONFIG_HOME=$ROOT/config XDG_DATA_HOME=$ROOT/data XDG_CACHE_HOME=$ROOT/cache TZ=UTC LC_ALL=C USER=niru
export XDG_STATE_HOME=$ROOT/state
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
W=$HOME/work
mkdir -p "$W/Documents" "$W/Music" "$W/Pictures" "$W/Projects" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME"
printf 'Shopping\n- bread\n- milk\n- coffee\n\nCall the bank on Monday.\n' > "$W/notes.txt"
printf '#!/bin/sh\necho hello\n' > "$W/run.sh"; chmod 755 "$W/run.sh"
printf '# Plan\n\nA short plan with a list:\n\n1. one\n2. two\n' > "$W/plan.md"
printf 'name,count\napples,3\npears,5\n' > "$W/fruit.csv"
printf 'A file with a long name that has to wrap over two lines\n' > "$W/a file with a long name that has to wrap over two lines.txt"
head -c 123456 /dev/zero > "$W/data.bin"
printf '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#3b6ea5"/><circle cx="32" cy="32" r="20" fill="#f2c14e"/></svg>\n' > "$W/logo.svg"
python3 - "$W" <<'PY'
import sys
from PIL import Image, ImageDraw
w = sys.argv[1]
im = Image.new('RGB', (160, 120), (30, 60, 110))
d = ImageDraw.Draw(im)
for i in range(0, 160, 20):
    d.rectangle([i, 60 + i // 4, i + 10, 120], fill=(200, 120 + i // 2, 40))
d.ellipse([100, 10, 140, 50], fill=(250, 220, 120))
im.save(w + '/sunset.png')
g = Image.new('RGB', (96, 96), (240, 240, 240))
d = ImageDraw.Draw(g)
for i in range(0, 96, 12):
    d.line([i, 0, i, 96], fill=(20, 120, 60)); d.line([0, i, 96, i], fill=(20, 120, 60))
g.save(w + '/Pictures/grid.png')
im.save(w + '/Pictures/sunset copy.png')
PY
(cd "$W" && tar -cf archive.tar notes.txt fruit.csv)
# Fixed times: modified in the past, accessed in the future (relatime then
# leaves the access time alone when the program reads a file).
find "$ROOT/home" -exec touch -h -m -d '2026-03-14 09:26:53' {} +
find "$ROOT/home" -exec touch -h -a -d '2030-01-01 00:00:00' {} +

Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { xdotool mousemove 1250 880; sleep "${1:-1}"; ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1100x760 -i "$D+0,0" -frames:v 1 "$OUT/$name-$theme.png"; }
k() { xdotool key --delay 80 "$@"; sleep 0.4; }
launch() { # FOLDER: 0 when its window is up
    "$BIN" "$1" 2>"$ROOT/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do WIN=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$WIN" ] && return 0
        n=$((n + 1)); [ $n -lt 150 ] && kill -0 "$A" 2>/dev/null || break; sleep 0.1; done
    kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; return 1
}
start() { # NAME [FOLDER]
    name=$1
    rm -rf "$XDG_STATE_HOME" "$XDG_CACHE_HOME"; mkdir -p "$XDG_STATE_HOME" "$XDG_CACHE_HOME"
    launch "${2:-$W}" || launch "${2:-$W}" || { echo "no window for $name" >&2; cat "$ROOT/err" >&2; exit 1; }
    xdotool windowmove "$WIN" 0 0 windowsize "$WIN" 1100 760
    sleep 1; xdotool windowfocus --sync "$WIN" 2>/dev/null || true; sleep 0.3
}
stop() { kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    start icons; k Right Right; shot 1.5; stop
    start thumbs; k ctrl+2; shot 2; stop
    start compact; k ctrl+3 Right; shot; stop
    start list; k ctrl+4 Down Down; shot; stop
    start panes; k F3; shot 1.5; stop
    start menu; k Right Menu; shot; stop
    start rename; k End F2; shot; stop
    start help; k F1; shot; stop
    start props; k End Left Left alt+Return; shot 1.5; stop
    start preview; k End Left Left Left space; shot 1.5; stop
    start filter; k p l; shot; stop
    start gallery "$W/Pictures"; k Right ctrl+g; shot 2; stop
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
