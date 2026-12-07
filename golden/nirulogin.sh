#!/bin/sh
# Golden images of NIRULOGIN: every look (ascii, classic, chrome, deck,
# studio) in three themes on a 1920x1080 private Xvfb, against the fake
# greetd of the NIRULOGIN checkout (tests/fake-greetd.py; no PAM, no real
# greetd, no session is ever started): the start screen, a wrong password,
# the power-off question and Caps Lock on (60 images). The greeter shows
# the time: each start gets a TZ that makes it 12:00 of today there, so
# two runs show the same clock (unless they straddle midnight UTC).
#
#   golden/nirulogin.sh NIRULOGIN_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-184}; D=:$N
SB=$(mktemp -d); PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$SB"; }
trap cleanup EXIT INT TERM
export HOME="$SB/home" XDG_CONFIG_HOME="$SB/config" XDG_CACHE_HOME="$SB/cache" \
    XDG_RUNTIME_DIR="$SB/run" TZ=UTC LC_ALL=C.UTF-8
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$OUT"
chmod 700 "$XDG_RUNTIME_DIR"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY GREETD_SOCK NIRULOGIN_STYLE || true
Xvfb "$D" -screen 0 1920x1080x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D"
i=0; while [ ! -S "/tmp/.X11-unix/X$N" ]; do i=$((i + 1)); [ $i -lt 100 ] || exit 1; sleep 0.05; done
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1920x1080 -i "$D" -frames:v 1 "$1"; }
key() { xdotool key --clearmodifiers "$@"; sleep 0.5; }
python3 "$SRC/tests/fake-greetd.py" "$SB/greetd.sock" "$SB/greetd.log" & PIDS="$PIDS $!"
i=0; while [ ! -S "$SB/greetd.sock" ]; do i=$((i + 1)); [ $i -lt 100 ] || exit 1; sleep 0.05; done
# The colours NIRUX writes to /etc/nirulogin/theme.toml for a theme.
theme() {
    case $1 in
    niru-nord) set -- 2e3440 eceff4 9aa5b1 3b4252 88c0d0 ;;
    niru-forest-vigil) set -- 0b100c d8ded2 96a292 2b362c 8aa87e ;;
    niru-carl-larsson) set -- f3ece0 3b3228 7d6f5f d8cdbb a63d2f ;;
    esac
    printf 'background = "%s"\nforeground = "%s"\nmuted = "%s"\nborder = "%s"\nfocus = "%s"\n' "$@"
}
for t in niru-forest-vigil niru-nord niru-carl-larsson; do
    for style in ascii classic chrome deck studio; do
        { theme "$t"; printf 'style = "%s"\n' "$style"; } > "$SB/theme.toml"
        # East of UTC by (12:00 - now): the clock reads 12:00 for a minute.
        east=$((43200 - $(date -u +%s) % 86400))
        if [ $east -ge 0 ]; then sign=-; else sign=+; east=$((-east)); fi
        TZ=$(printf 'GLD%s%02d:%02d:%02d' $sign $((east / 3600)) $((east % 3600 / 60)) $((east % 60))) \
        GREETD_SOCK=$SB/greetd.sock NIRULOGIN_THEME=$SB/theme.toml NIRULOGIN_USER=alice \
            NIRULOGIN_LAYOUTS=us NIRULOGIN_SESSION=/bin/true \
            "$BIN" >>"$SB/err" 2>&1 & G=$!; PIDS="$PIDS $G"
        # The ascii look types its banner for about 4.8 s; then only the
        # cursor blinks (its cell may differ between two runs).
        sleep 6.5
        kill -0 "$G" || { cat "$SB/err" >&2; exit 1; }
        shot "$OUT/$style-start-$t.png"
        xdotool type --delay 40 wrong; key Return; sleep 1
        shot "$OUT/$style-failed-$t.png"
        key Tab; key Tab; key Return
        shot "$OUT/$style-poweroff-$t.png"
        key Escape
        key Caps_Lock; shot "$OUT/$style-capslock-$t.png"; key Caps_Lock
        kill "$G"; wait "$G" 2>/dev/null || true
        sleep 0.3
    done
done
if grep -q '"start_session"' "$SB/greetd.log"; then echo "golden: a session was started" >&2; exit 1; fi
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
