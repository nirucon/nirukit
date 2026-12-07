#!/bin/sh
# Golden images of NIRUFLOW: every page, a storage scan of a fake home
# (fixed sizes and dates), a selected row, an open drop-down and a
# confirmation dialog, in three desktop themes ("NIRUX desktop" follows
# them). Nothing real is read or written: a fixed sandbox under /dev/shm
# (a fixed path, so the paths on screen match between runs; tmpfs, so the
# disk line of the overview stays still), no docker or systemctl on PATH.
#
#   golden/niruflow.sh NIRUFLOW_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-188}; D=:$N
SB=${GOLDEN_ROOT:-${NIRUFLOW_GOLDEN_SB:-/dev/shm/niruflow-golden}}
rm -rf "$SB"; mkdir -p "$SB"; PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache XDG_DATA_HOME=$SB/data TZ=UTC LC_ALL=C
mkdir -p "$HOME/Downloads" "$HOME/media/deep" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/niruflow" "$SB/bin" "$OUT"
# Only fc-match on the PATH of the app (no docker, no systemctl).
FC=$(command -v fc-match || true); [ -z "$FC" ] || ln -s "$FC" "$SB/bin/fc-match"
fixture() { # PATH BYTES
    head -c "$2" /dev/zero > "$1"; touch -d '2025-03-04 05:06:07' "$1"
}
fixture "$HOME/media/deep/film.mkv" 5242880
fixture "$HOME/media/song.flac" 2097152
fixture "$HOME/Downloads/old.zip" 716800
fixture "$HOME/Downloads/note.txt" 1200
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
ERR=$SB/err
shot() { xdotool mousemove 1260 880; sleep 0.3; settle
    ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1180x760 -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
# Wait until no new frame has come for a while (background work done).
settle() { n=0; last=""; while [ $n -lt 30 ]; do cur=$(grep -c '^hits-end' "$ERR" || true)
    [ "$cur" = "$last" ] && break; last=$cur; n=$((n + 1)); sleep 0.4; done; }
hit() { tac "$ERR" | awk -v n="hit $1 " 'NR > 1 && /^hits-end/ {exit} index($0, n) == 1 {print $3, $4; exit}'; }
# No window manager: the keyboard follows the pointer, so keys go in over
# the status line.
key() { xdotool mousemove 600 748 key "$1"; sleep 0.4; settle; }
click() { xy=$(hit "$1"); [ -n "$xy" ] || { echo "no $1 on screen" >&2; exit 1; }
    # shellcheck disable=SC2086
    xdotool mousemove $xy click 1; sleep 0.4; settle; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    printf '{"rules":[{"id":"downloads","name":"Downloads","path":"%s/Downloads","hours":720,"enabled":true,"recursive":false,"automatic":false},{"id":"media","name":"Old media","path":"%s/media","hours":8760,"enabled":false,"recursive":true,"automatic":false}],"theme":"NIRUX desktop","media_roots":["%s/media"]}\n' \
        "$HOME" "$HOME" "$HOME" > "$XDG_CONFIG_HOME/niruflow/config.json"
    rm -rf "$XDG_STATE_HOME"
    : > "$ERR"
    env PATH="$SB/bin" NIRUFLOW_HITS=1 "$BIN" 2>"$ERR" & A=$!; PIDS="$PIDS $A"
    n=0; while ! grep -q '^hits-end' "$ERR"; do n=$((n + 1))
        [ $n -lt 300 ] || { echo "no frame" >&2; cat "$ERR" >&2; exit 1; }; sleep 0.1; done
    sleep 1; shot overview
    for p in Automations File_Cleanup Projects Docker Storage Media_Library History Settings; do
        click "nav:$p"; shot "$(echo "$p" | tr 'A-Z_' 'a-z-')"
        # Without docker or systemctl the page reports it in a dialog.
        [ -z "$(hit dlg:Ok)" ] || click dlg:Ok
    done
    click nav:Storage
    click btn:StorageLargest; sleep 1; settle; shot storage-largest
    click row:Storage:0; shot storage-selected
    click btn:StorageDelete; shot confirm
    key Escape
    click combo:Theme; shot theme-list
    key Escape
    kill "$A"; wait "$A" 2>/dev/null || true
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
