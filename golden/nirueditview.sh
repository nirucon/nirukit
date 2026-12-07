#!/bin/sh
# Golden images of NIRUEDITVIEW: a picture (with help, info, the gallery,
# the slideshow, light, straighten, crop and the pen), the empty window, a
# PDF (find, the pages view) and a PDF form being filled in, in three
# themes. The test pictures and PDFs come from the NIRUEDITVIEW checkout's
# own test helpers (ffmpeg test patterns, tests/make-pdf.py and
# tests/make-form.py) with a fixed date, so every run sees the same files.
#
#   golden/nirueditview.sh NIRUEDITVIEW_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-188}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_STATE_HOME=$SB/state XDG_CACHE_HOME=$SB/cache \
    XDG_DATA_HOME=$SB/data XDG_RUNTIME_DIR=$SB/run TZ=UTC LC_ALL=C
export NIRUEDITVIEW_NIRUWALLPAPER=/bin/true
P=$HOME/Pictures DOCS=$HOME/Documents
mkdir -p "$P" "$DOCS" "$XDG_CONFIG_HOME/niruwm" "$XDG_RUNTIME_DIR" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
ffmpeg -loglevel error -f lavfi -i testsrc=size=1200x800 -frames:v 1 "$P/a1.jpg"
ffmpeg -loglevel error -f lavfi -i testsrc2=size=640x480 -frames:v 1 "$P/a2.png"
ffmpeg -loglevel error -f lavfi -i "color=c=blue:size=300x200" -frames:v 1 "$P/a10.jpg"
python3 "$SRC/tests/make-pdf.py" "$DOCS/text.pdf"
python3 "$SRC/tests/make-form.py" "$DOCS/apply.pdf"
touch -d '2025-06-01 12:00:00' "$P"/* "$DOCS"/*
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
# A shot once two grabs in a row are the same (pictures, pages and
# thumbnails are made in the background).
grab() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1100x860 -i "$D+0,0" -frames:v 1 "$1"; }
shot() {
    sleep 0.4; grab "$SB/a.png"; n=0
    while [ $n -lt 20 ]; do sleep 0.4; grab "$SB/b.png"
        cmp -s "$SB/a.png" "$SB/b.png" && break; mv "$SB/b.png" "$SB/a.png"; n=$((n + 1)); done
    mv "$SB/a.png" "$OUT/$1-$theme.png"
}
key() { xdotool key "$@"; sleep 0.3; }
open() { # ARGS...
    "$BIN" "$@" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do W=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$W" ] && break
        n=$((n + 1)); [ $n -lt 300 ] || { echo "no window for $*" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.1; done
    xdotool windowmove "$W" 0 0 windowsize "$W" 1100 860
    xdotool windowfocus --sync "$W" 2>/dev/null || xdotool windowfocus "$W"
    xdotool mousemove 1200 880; sleep 1.5
}
close() { kill "$A"; wait "$A" 2>/dev/null || true; sleep 0.3; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    open; shot empty; close
    open "$P/a1.jpg"; shot picture
    key question; shot help; key Escape
    key i; shot info; key i
    key g; shot gallery; key Escape
    key l; key Up; key Up; shot light; key Escape
    key z; key Right; key Right; shot straighten; key Escape
    key c; xdotool mousemove 300 250; sleep 0.2; xdotool mousedown 1; sleep 0.2
    xdotool mousemove 500 400; sleep 0.2; xdotool mousemove 700 500; sleep 0.3; xdotool mouseup 1; sleep 0.2
    xdotool mousemove 1200 880; shot crop; key Escape
    key s; shot slideshow; key Escape
    close
    open "$DOCS/text.pdf"; shot pdf
    key ctrl+f; xdotool type --delay 40 "page two"; sleep 0.5; shot find; key Escape
    key p; shot pages; key Escape
    close
    open "$DOCS/apply.pdf"; shot form-pdf
    key e; key Tab; key Return; xdotool type --delay 40 "Ada"; key Return; key Tab; key space
    shot form
    close
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
