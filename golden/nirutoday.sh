#!/bin/sh
# Golden images of NIRUTODAY: the saved answers of the NIRUTODAY checkout
# (tests/fixtures, no network), a calendar, and a clock stopped at
# 2026-11-24 21:10 UTC (NIRUTODAY_NOW), in three themes: the page in three
# window sizes (three, two and one column), the narrow page scrolled,
# tomorrow's prices, a news tab with a story selected, help and zoom.
#
#   golden/nirutoday.sh NIRUTODAY_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-193}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME=$SB/home XDG_CONFIG_HOME=$SB/config XDG_CACHE_HOME=$SB/cache \
    XDG_STATE_HOME=$SB/state XDG_RUNTIME_DIR=$SB/run TZ=UTC
mkdir -p "$HOME" "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/nirubar" "$XDG_RUNTIME_DIR" \
    "$SB/bin" "$SB/fx" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
# Nothing leaves the sandbox: no browser, no notices, no player.
for b in xdg-open notify-send niruamp; do printf '#!/bin/sh\nexit 0\n' > "$SB/bin/$b"; done
chmod +x "$SB/bin/"*
export PATH="$SB/bin:$PATH" NPLAY_SERVICE_SOCKET=$SB/run/none.sock
export NIRUTODAY_NOW=1795554600 NIRUTODAY_FIXTURES=$SB/fx NIRUTODAY_TRACE=1
F=$SRC/tests/fixtures
for f in smhi-forecast.json smhi-warnings.json vma-14.json krisinformation.json sr-125.xml sr-83.xml traffic.json; do
    cp "$F/$f" "$SB/fx/$f"
done
cp "$F/day.json" "$SB/fx/day-2026-11-24.json"
cp "$F/prices.json" "$SB/fx/prices-2026-11-24-SE3.json"
cp "$F/prices.json" "$SB/fx/prices-2026-11-25-SE3.json"
# One calendar with events today and tomorrow, answered from the fixtures.
URL=https://calendar.example.invalid/golden.ics
printf '[[calendar]]\nname = "Golden"\nurl = "%s"\ncolour = "#c07040"\n' "$URL" > "$XDG_CONFIG_HOME/nirubar/calendars.toml"
chmod 600 "$XDG_CONFIG_HOME/nirubar/calendars.toml"
KEY=$(python3 -c 'import sys
h = 0xcbf29ce484222325
for b in sys.argv[1].encode(): h = ((h ^ b) * 0x100000001b3) & 0xffffffffffffffff
print("calendar-0-%016x.ics" % h)' "$URL")
cat > "$SB/fx/$KEY" <<'EOF'
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//NIRUKIT//Golden//EN
BEGIN:VEVENT
UID:g1@example.invalid
DTSTART;VALUE=DATE:20261124
DTEND;VALUE=DATE:20261125
SUMMARY:Flag day
END:VEVENT
BEGIN:VEVENT
UID:g2@example.invalid
DTSTART:20261124T080000Z
DTEND:20261124T083000Z
SUMMARY:Standup
END:VEVENT
BEGIN:VEVENT
UID:g3@example.invalid
DTSTART:20261124T220000Z
DTEND:20261124T230000Z
SUMMARY:Night walk
LOCATION:Ljungskile
END:VEVENT
BEGIN:VEVENT
UID:g4@example.invalid
DTSTART:20261125T090000Z
DTEND:20261125T100000Z
SUMMARY:Dentist
END:VEVENT
END:VCALENDAR
EOF
Xvfb "$D" -screen 0 1920x1080x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
sleep 1
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size "$GEO" -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
size() { GEO=$1; xdotool windowmove "$W" 0 0 windowsize "$W" "${1%x*}" "${1#*x}"; settle; }
key() { xdotool key --window "$W" "$@"; settle; }
# Wait until the window has drawn what it was asked to (the page is still:
# the clock is stopped and every answer is a file).
settle() { sleep 0.8; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    rm -rf "$XDG_CACHE_HOME/nirutoday"
    "$BIN" 2>"$SB/err" & A=$!; PIDS="$PIDS $A"
    n=0; while :; do W=$(xdotool search --pid "$A" 2>/dev/null | head -1); [ -n "$W" ] && break
        n=$((n + 1)); [ $n -lt 300 ] || { echo "no window" >&2; cat "$SB/err" >&2; exit 1; }; sleep 0.1; done
    xdotool mousemove 1910 1070
    sleep 1
    size 1920x1080; shot wide
    size 1280x800; shot laptop
    size 640x900; shot narrow
    key Next; shot narrow-scrolled
    key Home
    size 1280x800
    key t; shot tomorrow
    key t; key Tab; key Tab; key Down; shot news
    key question; shot help
    key Escape; key plus; key plus; shot zoom
    kill "$A"; wait "$A" 2>/dev/null || true
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
