#!/bin/sh
# Golden images of NIRUBAR: the bar with a fixed set of modules (workspaces,
# battery, network, headset, drives, timer, volume, microphone, Bluetooth,
# a stopped clock) in text and in icons, with the given font and with the
# font fontconfig picks, the battery, drives and Bluetooth panels, and a
# theme changed while the bar runs, in three themes. Fixtures stand in for
# the battery, UDisks2, BlueZ, PipeWire and the suite's CLI; nothing real is
# read but the network state, nothing is written outside a temporary home.
#
#   golden/nirubar.sh NIRUBAR_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-94}; D=:$N
SB=$(mktemp -d); PIDS="" BAR=""
stop() { [ -z "$BAR" ] || { kill "$BAR" 2>/dev/null || :; wait "$BAR" 2>/dev/null || :; }; BAR=""
    [ ! -f "$SB/pw.pids" ] || { kill $(cat "$SB/pw.pids") 2>/dev/null || :; : > "$SB/pw.pids"; }; }
cleanup() { stop; for p in $PIDS; do kill "$p" 2>/dev/null || :; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache
export XDG_DATA_HOME=$SB/data XDG_RUNTIME_DIR=$SB/run TZ=UTC NIRU_UI_SCALE=1 LC_ALL=C.UTF-8
export NIRUBAR_NO_UPDATE_CHECK=1 NIRUBAR_NO_SHARE=1 NIRUBAR_BLUETOOTH_CLI=1
export NIRUBAR_POWER_SUPPLY=$SB/power NIRUBAR_DRIVES_FIXTURE=$SB/drives NIRUBAR_BLUEZ_FIXTURE=$SB/bluez
export FIX=$SB PATH=$SB/bin:$PATH
unset WAYLAND_DISPLAY || true
export DBUS_SESSION_BUS_ADDRESS=disabled:
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/nirubar" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" \
    "$XDG_DATA_HOME" "$XDG_RUNTIME_DIR" "$SB/bin" "$SB/power/BAT0" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
OUT=$(cd "$OUT" && pwd)
# A battery at 64 %, discharging at 7.5 W.
for kv in type=Battery status=Discharging capacity=64 energy_now=32000000 energy_full=50000000 \
    energy_full_design=52000000 power_now=7500000 cycle_count=211 present=1; do
    printf '%s\n' "${kv#*=}" > "$SB/power/BAT0/${kv%%=*}"
done
printf '/b/sdb1\torg.freedesktop.UDisks2.Block\tDrive\ts:/d/stick\n/b/sdb1\torg.freedesktop.UDisks2.Block\tPreferredDevice\ty:/dev/sdb1\n/b/sdb1\torg.freedesktop.UDisks2.Block\tIdLabel\ts:KINGSTON\n/b/sdb1\torg.freedesktop.UDisks2.Block\tSize\tn:16000000000\n/b/sdb1\torg.freedesktop.UDisks2.Filesystem\tMountPoints\ty:\n/d/stick\torg.freedesktop.UDisks2.Drive\tRemovable\tb:true\n' > "$SB/drives"
printf '/d/a\torg.bluez.Device1\tConnected\tb:true\n/d/a\torg.bluez.Device1\tAddress\ts:AA:BB\n/d/a\torg.bluez.Device1\tAlias\ts:Headphones\n/d/a\torg.bluez.Battery1\tPercentage\tn:64\n' > "$SB/bluez"
printf 'state=ready\nadapter=AA:BB:CC\npowered=true\ndevice=CC:DD:EE\tHeadphones\ttrue\t75\n' > "$SB/bt-status"
printf 'state=ready\nname=USB microphone\npercent=45\nmuted=false\n' > "$SB/mic-status"
printf '[timer]\nminutes = 10\n' > "$XDG_CONFIG_HOME/nirubar/config.toml"
cat > "$SB/graph.json" <<'JSON'
[
 {"id": 40, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
  "metadata": [{"subject": 0, "key": "default.audio.sink", "value": {"name": "speaker"}},
               {"subject": 0, "key": "default.audio.source", "value": {"name": "mic"}}]},
 {"id": 66, "type": "PipeWire:Interface:Node", "info": {"state": "suspended",
  "props": {"media.class": "Audio/Sink", "node.name": "speaker", "node.description": "Test speaker"},
  "params": {"Props": [{"mute": false, "channelVolumes": [0.064, 0.064]}]}}},
 {"id": 65, "type": "PipeWire:Interface:Node", "info": {"state": "suspended",
  "props": {"media.class": "Audio/Source", "node.name": "mic", "node.description": "Test mic"},
  "params": {"Props": [{"mute": false, "channelVolumes": [0.729, 0.729]}]}}}
]
JSON
cat > "$SB/bin/pw-dump" <<'SH'
#!/bin/sh
[ "$1" = --monitor ] || exit 1
printf '%s\n' "$$" >> "$FIX/pw.pids"
cat "$FIX/graph.json"
exec sleep 600
SH
cat > "$SB/bin/niructl" <<'SH'
#!/bin/sh
case "$*" in
  'bluetooth status') cat "$FIX/bt-status" ;;
  'audio mic-status') cat "$FIX/mic-status" ;;
  'audio sources') printf '*37\tUSB microphone\n' ;;
  *) exit 1 ;;
esac
SH
for tool in wpctl pactl amixer xrandr tailscale nirux notify-send pw-play paplay nirulauncher udisksctl iw nmcli playerctl nirusec journalctl docker; do
    printf '#!/bin/sh\nexit 1\n' > "$SB/bin/$tool"
done
chmod +x "$SB/bin/"*
Xvfb "$D" -screen 0 1280x360x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
i=0; while ! xdpyinfo >/dev/null 2>&1; do i=$((i + 1)); [ $i -lt 100 ] || { echo "no Xvfb on $D" >&2; exit 1; }; sleep 0.05; done
# Stand in for NIRUWM: workspace 3 of 9 is current.
xprop -root -f _NET_CURRENT_DESKTOP 32c -set _NET_CURRENT_DESKTOP 2
xprop -root -f _NET_CLIENT_LIST 32x -set _NET_CLIENT_LIST 0x0
FONT=${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}
MODULES='"workspaces", "battery", "network", "headset", "drives", "timer", "volume", "microphone", "bluetooth", "clock"'
config() { # THEME ICONS MODULES [FONT]
    { printf 'theme = "%s"\n' "$1"
      [ -z "${4:-}" ] || printf 'font_path = "%s"\n' "$4"
      printf '[bar]\nmodules = [%s]\nicons = %s\ntray = false\nwifi = false\npopup_timeout_seconds = 0\n' "$3" "$2"
      printf 'date_format = "Mon 2026-12-07"\ntime_format = "12:34"\n'
    } > "$XDG_CONFIG_HOME/niruwm/config.toml"
}
start() {
    "$BIN" > "$SB/bar.log" 2>&1 & BAR=$!
    i=0; WIN=""
    while [ -z "$WIN" ]; do
        WIN=$(xwininfo -root -tree 2>/dev/null | awk '/"NIRUBAR"/ {print $1; exit}')
        i=$((i + 1)); [ $i -lt 200 ] || { echo "no bar window" >&2; cat "$SB/bar.log" >&2; exit 1; }
        sleep 0.05
    done
    sleep 2.5
    WIDTH=$(xdotool getwindowgeometry --shell "$WIN" | sed -n 's/^WIDTH=//p')
}
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1280x${2:-28} -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
panel() { # NAME MODULE
    config "$theme" false "\"$2\"" "$FONT"; start
    xdotool mousemove --window "$WIN" $((WIDTH - 20)) 10 click 1; sleep 1
    xdotool mousemove 1270 350; sleep 0.3
    shot "$1" 360; stop
}
serial=1
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    config "$theme" false "$MODULES" "$FONT"; start; shot bar-text; stop
    config "$theme" true "$MODULES" "$FONT"; start; shot bar-icons; stop
    config "$theme" true "$MODULES"; start; shot bar-fontconfig; stop
    panel panel-battery battery
    panel panel-drives drives
    panel panel-bluetooth bluetooth
    # The theme changes while the bar runs (what niructl reload does).
    config niru-noir true "$MODULES" "$FONT"; start
    config "$theme" true "$MODULES" "$FONT"
    serial=$((serial + 1)); xprop -root -f _NIRU_CONFIG_SERIAL 32c -set _NIRU_CONFIG_SERIAL $serial
    sleep 1.5; shot reload; stop
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
