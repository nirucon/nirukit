#!/bin/sh
# Golden images of NIRULAUNCHER: the launcher views and NIRUPANEL in a
# private Xvfb with a fake home, still stand-ins for niructl, tailscale and
# the other providers, TZ=UTC and three themes (45 images). The monospace
# font is what fc-match finds in the fake home, or GOLDEN_FONT. NIRUPANEL
# shows the live clock and the SYSTEM card (CPU, memory, disk, uptime) and
# the file search its time: only those may differ between two runs.
#
#   golden/nirulauncher.sh NIRULAUNCHER_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
# The checkout is not read: the fixtures are made here.
[ -d "$1" ]; BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-182}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME="$SB/home" XDG_CONFIG_HOME="$SB/config" XDG_DATA_HOME="$SB/data" \
    XDG_DATA_DIRS="$SB/sysdata" XDG_CACHE_HOME="$SB/cache" XDG_STATE_HOME="$SB/state" \
    XDG_RUNTIME_DIR="$SB/run" NIRU_UI_SCALE=1 TZ=UTC LC_ALL=C.UTF-8
mkdir -p "$HOME/Documents" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/nirulauncher" \
    "$XDG_DATA_HOME/applications" "$SB/sysdata" "$XDG_CACHE_HOME" "$XDG_STATE_HOME/niru" \
    "$XDG_RUNTIME_DIR" "$SB/bin" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
for app in "Text Editor" "Terminal" "Web Browser" "Layout fixture one" "Layout fixture two" \
    "A rather long application name that wraps"; do
    f=$(printf '%s' "$app" | tr ' A-Z' '-a-z')
    printf '[Desktop Entry]\nType=Application\nName=%s\nComment=The %s\nExec=true\n' \
        "$app" "$app" > "$XDG_DATA_HOME/applications/$f.desktop"
done
: > "$HOME/Documents/zebra-report.txt"
# Every provider answers at once with nothing, except the fixtures below.
for name in niructl nirux niruclip nirushare tailscale wpctl xrandr bluetoothctl \
    powerprofilesctl nmcli xinput nirunotify niruclipboard xdg-open xclip pactl \
    systemctl loginctl iwctl ip; do
    printf '#!/bin/sh\nexit 0\n' > "$SB/bin/$name"
done
cat > "$SB/keys.json" <<'JSON'
{"version":1,"entries":[
 {"keys":"super+Return","label":"Super+Enter","mods":64,"keysym":65293,"action":"terminal","run":null,
  "description":"Open a terminal","group":"Apps and launchers","source":"niruwm","app":null,"conflicts":[]},
 {"keys":"super+q","label":"Super+Q","mods":64,"keysym":113,"action":"close","run":null,
  "description":"Close the focused window","group":"Focus and windows","source":"niruwm","app":null,"conflicts":[]},
 {"keys":"super+shift+s","label":"Super+Shift+S","mods":65,"keysym":115,"action":"screenshot region","run":null,
  "description":"Take a screenshot of a region that you choose with the pointer and save it in the Pictures folder","group":"Screenshots and color","source":"niruwm","app":null,"conflicts":[]}],
 "problems":[]}
JSON
cat > "$SB/status.json" <<'JSON'
{"BackendState":"Running","MagicDNSSuffix":"ex.ts.net",
 "Self":{"HostName":"box","DNSName":"box.ex.ts.net.","OS":"linux","UserID":7,
   "TailscaleIPs":["100.64.0.1"],"Online":true,"CurAddr":"","Relay":"ams","LastSeen":"0001-01-01T00:00:00Z"},
 "Peer":{
  "k2":{"HostName":"othala","DNSName":"othala.ex.ts.net.","OS":"linux","UserID":7,
    "TailscaleIPs":["100.64.0.2"],"Online":true,"CurAddr":"1.2.3.4:41641","Relay":"ams"},
  "k4":{"HostName":"alpha","DNSName":"alpha.ex.ts.net.","OS":"linux","UserID":7,
    "TailscaleIPs":["100.64.0.4"],"Online":true,"CurAddr":"","Relay":"ams"}}}
JSON
printf '#!/bin/sh\ncase "$1 $2" in "keys --json") cat "%s/keys.json";; *) exit 0;; esac\n' "$SB" > "$SB/bin/niructl"
printf '#!/bin/sh\ncat "%s/status.json"\n' "$SB" > "$SB/bin/tailscale"
chmod +x "$SB/bin/"*
printf 'terminal = ["true"]\n' > "$XDG_CONFIG_HOME/nirulauncher/config.toml"
# GOLDEN_FONT: a font file instead of what fc-match finds (font_path).
[ -z "${GOLDEN_FONT:-}" ] || printf 'font_path = "%s"\n' "$GOLDEN_FONT" >> "$XDG_CONFIG_HOME/nirulauncher/config.toml"
export PATH="$SB/bin:/usr/bin:/bin"
Xvfb "$D" -screen 0 1920x1080x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
i=0; while [ ! -S "/tmp/.X11-unix/X$N" ]; do i=$((i + 1)); [ $i -lt 100 ] || exit 1; sleep 0.05; done
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1920x1080 -i "$D" -frames:v 1 "$1"; }
win() { n=0; until xdotool search --name "$1" >/dev/null 2>&1; do n=$((n + 1)); [ $n -lt 100 ] || { echo "no window $1" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.05; done; }
gone() { n=0; while kill -0 "$1" 2>/dev/null; do n=$((n + 1)); [ $n -lt 60 ] || { kill "$1"; break; }; sleep 0.05; done; wait "$1" 2>/dev/null || true; }
view() { # NAME THEME TYPED ARGS...
    name=$1 theme=$2 typed=$3; shift 3
    "$BIN" "$@" >/dev/null 2>>"$SB/err" & P=$!; PIDS="$PIDS $P"
    win '^NIRULANCHER$'; sleep 0.8
    [ -z "$typed" ] || { xdotool type --delay 15 "$typed"; sleep 0.6; }
    shot "$OUT/$name-$theme.png"
    xdotool key Escape; gone "$P"
    # A query typed into the field: Escape first clears it.
    kill -0 "$P" 2>/dev/null && { xdotool key Escape; gone "$P"; }
    sleep 0.1
}
for theme in niru-forest-vigil niru-nord niru-carl-larsson; do
    printf 'theme = "%s"\n' "$theme" > "$XDG_CONFIG_HOME/niruwm/config.toml"
    view apps "$theme" "" --apps
    view apps-query "$theme" "layout" --apps
    view actions "$theme" "" --actions
    view actions-query "$theme" "theme" --actions
    view keys "$theme" "" --keys
    view themes "$theme" "" --themes
    view emoji "$theme" "hand" --emoji
    view colors "$theme" "" --colors
    view settings "$theme" "" --settings
    view manual "$theme" "" --manual
    view power "$theme" "" --power
    view bar "$theme" "" --bar
    view screensaver "$theme" "" --screensaver
    "$BIN" --panel >/dev/null 2>>"$SB/err" & P=$!; PIDS="$PIDS $P"
    win '^NIRUPANEL$'; sleep 1.2
    shot "$OUT/panel-$theme.png"
    xdotool type --delay 15 "zebra"; sleep 0.8
    shot "$OUT/panel-search-$theme.png"
    kill "$P"; wait "$P" 2>/dev/null || true; sleep 0.1
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
