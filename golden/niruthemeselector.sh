#!/bin/sh
# Golden images of NIRU Theme Selector: a stand-in for niructl serves a fixed
# catalogue (the ten built-in themes, two user themes, a hidden and an
# invalid one) with small fixed test pictures, in a private Xvfb with a fake
# home. The grid, another theme's preview, the Signature pictures, typing to
# filter, the hidden chip, an invalid theme, help, the import form, the
# Browse list, the remove question, the end of the grid and the compact
# layout, in three themes.
#
#   golden/niruthemeselector.sh CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
#
# GOLDEN_ROOT (default /dev/shm/niruthemeselector-golden) is removed and
# made again. GOLDEN_THEME_FILES=1 also writes the three themes as user
# theme files (the releases before NIRUKIT found no built-in palette
# without one and drew their own window in Noir).
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-184}; D=:$N
ROOT=${GOLDEN_ROOT:-/dev/shm/niruthemeselector-golden}
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$ROOT"; }
trap cleanup EXIT INT TERM
rm -rf "$ROOT"; mkdir -p "$ROOT" "$OUT"
export HOME=$ROOT/home XDG_CONFIG_HOME=$ROOT/config XDG_DATA_HOME=$ROOT/data XDG_CACHE_HOME=$ROOT/cache TZ=UTC LC_ALL=C USER=niru
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
FX=$ROOT/fx
mkdir -p "$FX/walls" "$HOME/Downloads/Themes" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME"
printf 'name = "Mine"\nbackground = "101418"\nforeground = "e0e0e0"\nmuted = "909090"\nborder = "303438"\nfocus = "d08770"\n' > "$HOME/Downloads/mine.toml"
printf 'not a theme\n' > "$HOME/Downloads/notes.txt"
# The catalogue: id, name, built-in, hidden, valid, colours (bg fg muted border focus).
cat > "$FX/themes" <<'T'
niru-noir|Niru Noir|true|false|true|0f0f10 e5e5e5 a8a8a8 2a2a2d 5a5a60
niru-nord|Niru Nord|true|false|true|2e3440 eceff4 9aa5b1 3b4252 88c0d0
niru-satie|Niru Satie|true|false|true|141414 dedad4 8f8b86 2a2724 b08d7d
niru-carl-larsson|Niru Carl Larsson|true|false|true|f3ece0 3b3228 7d6f5f d8cdbb a63d2f
niru-forest-vigil|Niru Forest Vigil|true|false|true|0b100c d8ded2 96a292 2b362c 8aa87e
niru-blood-of-urdr|Niru Blood of Urdr|true|false|true|120808 e8d6cf b09a92 3a1d1b c96050
niru-root-and-stone|Niru Root and Stone|true|false|true|17100b eadfd2 b5a08c 3a2a1e c19768
niru-blue-horizon|Niru Blue Horizon|true|true|true|0b1821 dce6eb 93a6b2 243846 86aec8
niru-the-norns|Niru The Norns|true|false|true|111110 ece9e4 a6a19b 3b3936 c9c2b9
niru-winter-nights|Niru Winter Nights|true|false|true|1f232b ead9c3 b9aa9a 4e5157 d8c4aa
godjul|God Jul|false|false|true|1a0f10 f2e6d8 b8a89a 4a2a2c c8463c
niru-carl-larsson-midsommar|Niru Carl Larsson Midsommar|false|false|true|f6f0e2 34302a 7a7062 d6ccb4 3f7a4a
broken|Broken|false|false|false|000000 000000 000000 000000 000000
T
python3 - "$FX" <<'PY'
import sys
from PIL import Image, ImageDraw
fx = sys.argv[1]
for n, line in enumerate(open(fx + '/themes')):
    tid, _, _, _, _, cols = line.strip().split('|')
    c = [tuple(int(h[i:i + 2], 16) for i in (0, 2, 4)) for h in cols.split()]
    for style in ('art', 'signature'):
        im = Image.new('RGB', (128, 72), c[0])
        d = ImageDraw.Draw(im)
        if style == 'art':
            for i in range(0, 128, 16):
                d.rectangle([i, 36 + (i * (n + 3)) % 30, i + 9, 72], fill=c[4])
            d.ellipse([88, 6, 116, 34], fill=c[1])
        else:
            d.rectangle([0, 48, 128, 72], fill=c[3])
            d.polygon([(10, 48), (40, 14 + n), (70, 48)], fill=c[2])
            d.line([0, 0, 127, 71], fill=c[4], width=3)
        im.save('%s/walls/%s-%s.png' % (fx, tid, style))
PY
cat > "$FX/niructl" <<'SH'
#!/bin/sh
FX=${NTS_FX:?}
active=$(cat "$FX/active")
style=$(cat "$FX/style" 2>/dev/null || echo art)
case "$1" in
theme-catalog)
  printf '{"schema":1,"active":"%s","themes":[' "$active"
  sep=
  while IFS='|' read -r id name builtin hidden valid cols; do
    set -- $cols
    if [ "$valid" = true ]; then err=null; else err='"missing key: background"'; fi
    if [ "$id" = broken ]; then colors=null; wp=null; av=false; else
      colors=$(printf '{"name":"%s","background":"%s","foreground":"%s","muted":"%s","border":"%s","focus":"%s"}' "$name" "$1" "$2" "$3" "$4" "$5")
      wp="\"$FX/walls/$id-$style.png\""; av=true; fi
    printf '%s{"id":"%s","name":"%s","builtin":%s,"overridden":false,"hidden":%s,"valid":%s,"error":%s,"colors":%s,"wallpaper":%s,"wallpaper_available":%s}' \
      "$sep" "$id" "$name" "$builtin" "$hidden" "$valid" "$err" "$colors" "$wp" "$av"
    sep=,
  done < "$FX/themes"
  printf '],"hidden":["niru-blue-horizon"],"appearance_overrides":false,"follow_theme":true,"theme_dir":"%s/walls","theme_style":"%s"}\n' "$FX" "$style" ;;
wallpaper)
  if [ "$style" = art ]; then style=signature; else style=art; fi
  printf '%s' "$style" > "$FX/style"; echo "theme_style=$style" ;;
*) echo ok ;;
esac
SH
chmod 755 "$FX/niructl"
export NTS_FX=$FX NIRUTHEMESELECTOR_NIRUCTL=$FX/niructl
find "$ROOT" -exec touch -h -m -d '2026-03-14 09:26:53' {} +

Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
W=1120 H=760
shot() { xdotool mousemove 1270 890; sleep "${1:-1}"; ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "${W}x$H" -i "$D+0,0" -frames:v 1 "$OUT/$name-$theme.png"; }
k() { xdotool key --delay 80 "$@"; sleep 0.4; }
launch() {
    "$BIN" 2>"$ROOT/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do WIN=$(xdotool search --classname "^niruthemeselector$" 2>/dev/null | head -1); [ -n "$WIN" ] && return 0
        n=$((n + 1)); [ $n -lt 150 ] && kill -0 "$A" 2>/dev/null || break; sleep 0.1; done
    kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; return 1
}
start() { # NAME [W H]
    name=$1 W=${2:-1120} H=${3:-760}
    printf '%s' "$theme" > "$FX/active"; printf art > "$FX/style"
    rm -rf "$XDG_CACHE_HOME"; mkdir -p "$XDG_CACHE_HOME"
    launch || launch || { echo "no window for $name" >&2; cat "$ROOT/err" >&2; exit 1; }
    xdotool windowmove "$WIN" 0 0 windowsize "$WIN" "$W" "$H"
    sleep 1.5; xdotool windowfocus --sync "$WIN" 2>/dev/null || true; sleep 0.3
}
stop() { kill "$A" 2>/dev/null || true; wait "$A" 2>/dev/null || true; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    if [ -n "${GOLDEN_THEME_FILES:-}" ]; then
        mkdir -p "$XDG_CONFIG_HOME/niruwm/themes"
        grep "^$theme|" "$FX/themes" | { IFS='|' read -r _ _ _ _ _ cols; set -- $cols
            printf 'background = "%s"\nforeground = "%s"\nmuted = "%s"\nborder = "%s"\nfocus = "%s"\n' "$1" "$2" "$3" "$4" "$5"; } \
            > "$XDG_CONFIG_HOME/niruwm/themes/$theme.toml"
    fi
    start grid; shot; stop
    start other; k Right Down; shot; stop
    start signature; k alt+s; shot 2; stop
    start filter; k l a r s; shot; stop
    start hidden; k alt+v; shot; stop
    start invalid; k End; shot; stop
    start help; k F1; shot; stop
    start import; k alt+i; shot; stop
    start browse; k alt+i ctrl+b; shot; stop
    start remove; k End Left alt+d; shot; stop
    start focus; k Tab Tab; shot; stop
    start compact 700 520; k Right; shot; stop
    start small 420 320; shot; stop
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
