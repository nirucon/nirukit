#!/bin/sh
# Golden images of NIRUGAME: the fake library of its tests/xvfb.sh (Steam
# manifests, empty ROMs, cores, magenta box art for Zelda, a SID tune) in a
# private Xvfb, every view (--open) and the grid, in three themes.
#
#   golden/nirugame.sh NIRUGAME_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-189}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
mkdir -p "$OUT"
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_DATA_HOME=$SB/data XDG_CACHE_HOME=$SB/cache \
    XDG_STATE_HOME=$SB/state XDG_RUNTIME_DIR=$SB/run NIRU_UI_TRACE=1 NIRUGAME_CORE_DIRS=""
unset XDG_DATA_DIRS XDG_CONFIG_DIRS
mkdir -p "$HOME/.local/share/Steam/steamapps" "$XDG_CONFIG_HOME/niruwm" "$XDG_DATA_HOME/nirugame/music" \
    "$SB/bin" "$SB/sid" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME/retroarch/cores" "$XDG_CONFIG_HOME/retroarch/playlists" \
    "$XDG_CONFIG_HOME/nirugame"
chmod 700 "$XDG_RUNTIME_DIR"
echo 'theme = "niru-forest-vigil"' > "$XDG_CONFIG_HOME/niruwm/config.toml"
for g in "100 Alpha Quest" "200 Beta Run"; do
    set -- $g
    printf '"AppState"\n{\n\t"appid"\t\t"%s"\n\t"name"\t\t"%s %s"\n\t"installdir"\t\t"%s"\n}\n' "$1" "$2" "$3" "$2" \
        > "$HOME/.local/share/Steam/steamapps/appmanifest_$1.acf"
done
# Stand-ins that log how they were started.
for p in steam retroarch x64sc; do
    printf '#!/bin/sh\necho "$@" >> %s/%s.log\n' "$SB" "$p" > "$SB/bin/$p"
done
printf '#!/bin/sh\necho "$@" >> %s/sid.log\nexec sleep 300\n' "$SB" > "$SB/bin/sidplayfp"
printf '#!/bin/sh\necho "$@" >> %s/nirusid.log\n' "$SB" > "$SB/sid/nirusid"
chmod +x "$SB/bin/"* "$SB/sid/nirusid"
export PATH="$SB/bin:$SB/sid:$PATH"
# Fake ROMs (empty files), cores and a playlist entry that the scan also finds.
R=$HOME/Games/ROMs
mkdir -p "$R/nes" "$R/snes" "$R/c64" "$R/n64" "$R/megadrive" "$R/bios"
: > "$R/nes/Alter Ego (PD).nes"
: > "$R/snes/Zelda (USA).sfc"
: > "$R/c64/Elite.d64"
: > "$R/n64/Kart.z64"
: > "$R/megadrive/Sonic.zip"
: > "$R/bios/scph1001.bin"
for c in mesen snes9x vice_x64sc; do : > "$XDG_CONFIG_HOME/retroarch/cores/${c}_libretro.so"; done
printf '{"version":"1.5","items":[{"path":"%s","label":"Alter Ego","core_path":"DETECT","core_name":"DETECT"}]}\n' \
    "$R/nes/Alter Ego (PD).nes" > "$XDG_CONFIG_HOME/retroarch/playlists/Nintendo - Nintendo Entertainment System.lpl"
printf 'music = ""\n\n[emulators]\nc64 = "x64sc"\n' > "$XDG_CONFIG_HOME/nirugame/config.toml"
# Magenta box art for Zelda, in RetroArch's thumbnail layout.
ART="$XDG_CONFIG_HOME/retroarch/thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts"
mkdir -p "$ART"
python3 -c '
import struct, sys, zlib
w, h = 200, 150
raw = b"".join(b"\0" + b"\xff\x00\xff" * w for _ in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))' "$ART/Zelda (USA).png"
# A PSID header with the title "Commando".
python3 -c 'import sys; b=bytearray(0x7c); b[0:4]=b"PSID"; b[0x16:0x1e]=b"Commando"; open(sys.argv[1],"wb").write(b)' \
    "$XDG_DATA_HOME/nirugame/music/commando.sid"
export TZ=UTC
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1000x700 -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
for theme in niru-forest-vigil niru-nord niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    for view in all steam retroarch music snes; do
        "$BIN" --open "$view" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
        n=0; while :; do W=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$W" ] && break
            n=$((n + 1)); [ $n -lt 300 ] || { echo "no window for $view" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.1; done
        xdotool windowmove "$W" 0 0 windowsize "$W" 1000 700; sleep 1.5
        xdotool mousemove 1100 800; sleep 0.3
        shot "$view"
        kill "$A"; wait "$A" 2>/dev/null || true
    done
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
