#!/bin/sh
# Golden images of NIRUDISPLAY: the window against a still stand-in for
# `niructl display` (three connected screens, one rotated, an internal
# panel, a missing one, three profiles, automatic switching on), with the
# help, the save-as field, a confirmation, a mode list, the keyboard focus,
# a moved screen, the compact and the too-small layouts and the identify
# overlay, in three themes. No real display or profile is read or changed:
# the stand-in only prints a fixed status and logs what it is asked.
#
#   golden/nirudisplay.sh NIRUDISPLAY_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-186}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache TZ=UTC
export NIRUDISPLAY_NIRUCTL=$SB/niructl FX=$SB
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$XDG_STATE_HOME/niruwm" "$OUT"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
cat > "$SB/niructl" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >> "$FX/argv.log"
case "$1 $2" in
"display status")
cat <<'JSON'
{"schema":1,"outputs":[
{"name":"DP-1","identity":{"manufacturer":"DEL","model":"U2720Q","serial":"CN0ABC123456"},"connected":true,"active":true,"primary":true,"geometry":{"x":0,"y":0,"width":2560,"height":1440},"current":{"mode":"2560x1440","rate":59.95,"position":"0x0","rotation":"normal","primary":true},"modes":[{"mode":"3840x2160","rates":[60.0,30.0]},{"mode":"2560x1440","rates":[59.95,143.91],"preferred":true},{"mode":"1920x1080","rates":[60.0,50.0,59.94]},{"mode":"1280x720","rates":[60.0]}]},
{"name":"DP-2","identity":{"manufacturer":"GSM","model":"LG HDR"},"connected":true,"active":true,"primary":false,"geometry":{"x":2560,"y":0,"width":1080,"height":1920},"current":{"mode":"1920x1080","rate":60.0,"position":"2560x0","rotation":"left","primary":false},"modes":[{"mode":"1920x1080","rates":[60.0,74.97],"preferred":true},{"mode":"1280x1024","rates":[60.02]}]},
{"name":"eDP-1","identity":{"manufacturer":"BOE","model":"0x0bca"},"connected":true,"active":true,"primary":false,"internal":true,"geometry":{"x":320,"y":1440,"width":1920,"height":1200},"current":{"mode":"1920x1200","rate":60.0,"position":"320x1440","rotation":"normal","primary":false},"modes":[{"mode":"1920x1200","rates":[60.0,48.0],"preferred":true},{"mode":"1280x800","rates":[60.0]}]},
{"name":"HDMI-1","connected":false,"active":false,"modes":[]}
],"profiles":[
{"name":"Desk","outputs":[{"name":"DP-1","mode":"2560x1440","rate":59.95,"position":"0x0","rotation":"normal","primary":true},{"name":"DP-2","mode":"1920x1080","rate":60.0,"position":"2560x0","rotation":"left","primary":false},{"name":"eDP-1","mode":"1920x1200","rate":60.0,"position":"320x1440","rotation":"normal","primary":false}]},
{"name":"Laptop","outputs":[{"name":"eDP-1","mode":"1920x1200","rate":60.0,"position":"0x0","rotation":"normal","primary":true}]},
{"name":"TV","outputs":[{"name":"HDMI-1","mode":"1920x1080","rate":60.0,"position":"0x0","rotation":"normal","primary":true}]}
],"startup_profile":"Desk","preview":null,
"automatic":{"enabled":true,"lid":"open","last":null,"retry_in":null,"ambiguous":[],"automatic_layout":null,"current_profile":"Desk"}}
JSON
;;
*) exit 0 ;;
esac
EOF
chmod +x "$SB/niructl"
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
n=0; until xdpyinfo >/dev/null 2>&1; do n=$((n + 1)); [ $n -lt 50 ] || { echo "no Xvfb" >&2; exit 1; }; sleep 0.1; done
setxkbmap us
W=""
key() { xdotool key --delay 60 "$@"; sleep 0.5; }
shot() { # NAME [W H]: the window, or the whole screen with "screen"
    xdotool mousemove 1279 899; sleep 0.4
    if [ "${2:-}" = screen ]; then
        ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1280x900 -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"
    else
        ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "${2:-1120}x${3:-760}" -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"
    fi
}
open() { # [W H]
    "$BIN" >"$SB/out" 2>&1 & A=$!; PIDS="$PIDS $A"
    n=0; while :; do W=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$W" ] && break
        n=$((n + 1)); [ $n -lt 300 ] || { echo "no window" >&2; cat "$SB/out" >&2; exit 1; }; sleep 0.1; done
    xdotool windowmove "$W" 0 0 windowsize "$W" "${1:-1120}" "${2:-760}"; sleep 1.2
    xdotool windowfocus --sync "$W"; sleep 0.2
}
click() { xdotool mousemove "$1" "$2" click 1; sleep 0.5; }
close() { kill "$A"; wait "$A" 2>/dev/null || true; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    mkdir -p "$XDG_CONFIG_HOME/niruwm/themes"
    # The theme file as a NIRUX generation ships it (NIRUWM's themes/).
    case $theme in
    niru-nord) c="2e3440 eceff4 9aa5b1 3b4252 88c0d0" ;;
    niru-forest-vigil) c="0b100c d8ded2 96a292 2b362c 8aa87e" ;;
    niru-carl-larsson) c="f3ece0 3b3228 7d6f5f d8cdbb a63d2f" ;;
    esac
    set -- $c
    printf 'background = "%s"\nforeground = "%s"\nmuted = "%s"\nborder = "%s"\nfocus = "%s"\n' "$@" \
        > "$XDG_CONFIG_HOME/niruwm/themes/$theme.toml"
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    open; shot main
    key F1; shot help; key Escape
    key Tab Tab Tab Tab Tab Tab Tab Tab; shot focus
    key space; shot modes; key Escape Escape
    key Tab Tab space; key Escape; shot second
    key shift+Left shift+Left shift+Down; shot moved
    key q; shot confirm; key Escape
    key ctrl+s; key D e n space 2; shot save-as; key Escape
    click 100 640; shot profile
    key i; shot identify screen; sleep 4
    xdotool windowsize "$W" 760 600; sleep 0.8; shot compact 760 600
    xdotool windowsize "$W" 500 380; sleep 0.8; shot small 500 380
    close
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
