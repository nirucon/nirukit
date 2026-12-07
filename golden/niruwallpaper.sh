#!/bin/sh
# Golden images of NIRU Wallpaper: a stand-in for niructl serves a fixed
# report (theme artwork, Signature pictures and the user's own pictures as
# small fixed test images) with fixed screens, in a private Xvfb with a fake
# home. The grid, a chosen picture with its preview, the controls with
# focus, the end of the grid, help, the "Add pictures" list, two screens and
# a small window, in three themes.
#
#   golden/niruwallpaper.sh CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ROOT (default /dev/shm/niruwallpaper-golden) is removed and made
# again. GOLDEN_THEME_FILES=1 also writes the three themes as user theme
# files (the releases before NIRUKIT found no built-in palette without one
# and drew their own window in Noir).
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-185}; D=:$N
ROOT=${GOLDEN_ROOT:-/dev/shm/niruwallpaper-golden}
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$ROOT"; }
trap cleanup EXIT INT TERM
rm -rf "$ROOT"; mkdir -p "$ROOT" "$OUT"
export HOME=$ROOT/home XDG_CONFIG_HOME=$ROOT/config XDG_DATA_HOME=$ROOT/data XDG_CACHE_HOME=$ROOT/cache TZ=UTC LC_ALL=C USER=niru
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
FX=$ROOT/fx
TD=$HOME/Pictures/Wallpapers/NIRU WD=$HOME/Pictures/Wallpapers
mkdir -p "$FX" "$TD" "$HOME/Downloads" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME"
python3 - "$TD" "$WD" "$HOME" <<'PY'
import sys
from PIL import Image, ImageDraw
td, wd, home = sys.argv[1:4]
themes = [('noir', '0f0f10 e5e5e5 5a5a60'), ('nord', '2e3440 eceff4 88c0d0'),
          ('satie', '141414 dedad4 b08d7d'), ('carl-larsson', 'f3ece0 3b3228 a63d2f'),
          ('forest-vigil', '0b100c d8ded2 8aa87e'), ('blood-of-urdr', '120808 e8d6cf c96050'),
          ('root-and-stone', '17100b eadfd2 c19768'), ('blue-horizon', '0b1821 dce6eb 86aec8'),
          ('the-norns', '111110 ece9e4 c9c2b9'), ('winter-nights', '1f232b ead9c3 d8c4aa')]
def col(h): return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))
for n, (slug, cols) in enumerate(themes):
    bg, fg, ac = map(col, cols.split())
    im = Image.new('RGB', (160, 90), bg)
    d = ImageDraw.Draw(im)
    for i in range(0, 160, 20):
        d.rectangle([i, 45 + (i * (n + 3)) % 40, i + 12, 90], fill=ac)
    d.ellipse([110, 8, 146, 44], fill=fg)
    im.save('%s/nirux-wallpaper-%s-4k.png' % (td, slug))
    if n < 4:
        s = Image.new('RGB', (160, 90), bg)
        d = ImageDraw.Draw(s)
        d.rectangle([0, 60, 160, 90], fill=ac)
        d.polygon([(12, 60), (50, 18 + n * 4), (88, 60)], fill=fg)
        s.save('%s/nirux-wallpaper-signature-%s-4k.png' % (td, slug))
for i, (w, h) in enumerate([(120, 80), (90, 120), (200, 60)]):
    im = Image.new('RGB', (w, h), (40 + i * 60, 90, 160 - i * 40))
    d = ImageDraw.Draw(im)
    d.line([0, 0, w, h], fill=(240, 220, 120), width=5)
    d.ellipse([w // 3, h // 3, w // 3 + 20, h // 3 + 20], fill=(250, 250, 250))
    im.save('%s/own-%d.png' % (wd, i + 1))
Image.new('RGB', (64, 48), (200, 80, 60)).save(home + '/Downloads/holiday.png')
Image.new('RGB', (48, 64), (60, 160, 90)).save(home + '/Pictures/forest.jpg')
PY
cat > "$FX/niructl" <<'SH'
#!/bin/sh
FX=${NW_FX:?}
TD=$HOME/Pictures/Wallpapers/NIRU WD=$HOME/Pictures/Wallpapers
theme=$(cat "$FX/theme"); style=$(cat "$FX/style")
slug=${theme#niru-}
case "$1 $2" in
"wallpaper list")
  for f in "$TD"/*.png; do n=$(basename "$f" .png); printf '%s\t%s\n' "$n" "$f"; done
  for f in "$WD"/*.png; do n=$(basename "$f" .png); printf '%s\t%s\n' "$n" "$f"; done ;;
"wallpaper status-json")
  if [ "$style" = signature ] && [ -f "$TD/nirux-wallpaper-signature-$slug-4k.png" ]; then
    img="$TD/nirux-wallpaper-signature-$slug-4k.png"; else img="$TD/nirux-wallpaper-$slug-4k.png"; fi
  planned=$(cat "$FX/planned")
  printf '{"theme":"%s","enabled":true,"mode":"theme","rotation_minutes":10,"scale":"smart","follow_theme":true,"theme_style":"%s","file":"","dir":"%s","theme_dir":"%s","theme_image":"%s","outputs":[],"planned":[%s],"rendered":null}\n' \
    "$theme" "$style" "$WD" "$TD" "$img" "$(printf "$planned" "$img" "$img")" ;;
"wallpaper style")
  if [ "$style" = art ]; then style=signature; else style=art; fi
  printf '%s' "$style" > "$FX/style"; echo "theme_style=$style" ;;
*) echo ok ;;
esac
SH
chmod 755 "$FX/niructl"
export NW_FX=$FX NIRUWALLPAPER_NIRUCTL=$FX/niructl NIRU_RANDR_EMU=$FX/screens
find "$ROOT" -exec touch -h -m -d '2026-03-14 09:26:53' {} +
touch -h -m -d '2026-03-15 10:00:00' "$HOME/Downloads/holiday.png"

Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { sleep "${1:-1}"; ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "${W}x$H" -i "$D+0,0" -frames:v 1 "$OUT/$name-$theme.png"; }
k() { xdotool key --delay 80 "$@"; sleep 0.4; }
launch() {
    "$BIN" 2>"$ROOT/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do WIN=$(xdotool search --classname "^niruwallpaper$" 2>/dev/null | head -1); [ -n "$WIN" ] && return 0
        n=$((n + 1)); [ $n -lt 150 ] && kill -0 "$A" 2>/dev/null || break; sleep 0.1; done
    kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; return 1
}
start() { # NAME [W H [SCREENS]]
    name=$1 W=${2:-1000} H=${3:-720}
    printf '%s' "$theme" > "$FX/theme"; printf art > "$FX/style"
    if [ -n "${4:-}" ]; then
        printf 'DP-1 1920x1080+0+0\nHDMI-1 1280x1024+1920+0\n' > "$FX/screens"
        printf '{"output":"DP-1","source":"inherit","mode":"theme","scale":"smart","image":"%%s"},{"output":"HDMI-1","source":"inherit","mode":"theme","scale":"smart","image":"%%s"}' > "$FX/planned"
    else
        printf 'DP-1 1920x1080+0+0\n' > "$FX/screens"
        printf '{"output":"DP-1","source":"inherit","mode":"theme","scale":"smart","image":"%%s"}%%.0s' > "$FX/planned"
    fi
    rm -rf "$XDG_CACHE_HOME"; mkdir -p "$XDG_CACHE_HOME"
    launch || launch || { echo "no window for $name" >&2; cat "$ROOT/err" >&2; exit 1; }
    xdotool windowmove "$WIN" 0 0 windowsize "$WIN" "$W" "$H"
    sleep 1.5; xdotool windowfocus --sync "$WIN" 2>/dev/null || true; sleep 0.3
}
stop() { kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n[wallpaper]\nenabled = true\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    if [ -n "${GOLDEN_THEME_FILES:-}" ]; then
        mkdir -p "$XDG_CONFIG_HOME/niruwm/themes"
        case $theme in
        niru-nord) c="2e3440 eceff4 9aa5b1 3b4252 88c0d0" ;;
        niru-forest-vigil) c="0b100c d8ded2 96a292 2b362c 8aa87e" ;;
        niru-carl-larsson) c="f3ece0 3b3228 7d6f5f d8cdbb a63d2f" ;;
        esac
        set -- $c
        printf 'background = "%s"\nforeground = "%s"\nmuted = "%s"\nborder = "%s"\nfocus = "%s"\n' "$1" "$2" "$3" "$4" "$5" \
            > "$XDG_CONFIG_HOME/niruwm/themes/$theme.toml"
    fi
    start grid; shot; stop
    start chosen; k Right Right space; shot; stop
    start focus; k Tab Tab Tab; shot; stop
    start end; k End; shot; stop
    start signature; k s; shot 2; stop
    start help; k F1; shot; stop
    start mine; k Tab Tab space; shot; stop
    start import; k Tab Tab space Tab space; shot; stop
    start screens 1000 720 two; shot; stop
    start small 700 560; k Down; shot; stop
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
