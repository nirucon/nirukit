#!/bin/sh
# Golden images of NIRUPRODRIVE: a stand-in for the Proton Drive CLI (the
# tests/fake-proton-drive of the NIRUPRODRIVE checkout, "the Drive" a folder
# with fixed dates), a fake home and a still backup record, in three themes:
# sign-in, waiting for the browser, the Drive (top and a folder with a
# public link), the unlink question, a row's menu, Transfers, Backup and
# the add-a-folder field. Nothing real is read or written.
#
#   golden/niruprodrive.sh NIRUPRODRIVE_CHECKOUT BINARY OUT_DIR [DISPLAY_NUMBER]
set -eu
SRC=$(cd "$1" && pwd); BIN=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); OUT=$3
N=${4:-191}; D=:$N
SB=$(mktemp -d); PIDS=""; A=""
cleanup() {
    [ -n "$A" ] && "$BIN" quit >/dev/null 2>&1 || true
    for p in $PIDS; do kill "$p" 2>/dev/null || true; done
    rm -rf "$SB"
}
trap cleanup EXIT INT TERM
mkdir -p "$OUT"
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY || true
Xvfb "$D" -screen 0 1280x900x24 -nolisten tcp -noreset >/dev/null 2>&1 &
PIDS="$PIDS $!"
export DISPLAY="$D" TZ=UTC NIRUPRODRIVE_CLI="$SRC/tests/fake-proton-drive"
sleep 1
# Fixed dates for everything the window shows.
STAMP=202611241200
shot() { ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -video_size 1000x700 -i "$D+0,0" -frames:v 1 "$OUT/$1-$theme.png"; }
state() { "$BIN" status 2>/dev/null || true; }
wait_for() { # SECONDS COMMAND...
    n=$(($1 * 10)); shift
    while [ $n -gt 0 ]; do "$@" && return 0; sleep 0.1; n=$((n - 1)); done
    echo "golden: timed out: $*" >&2; state >&2; exit 1
}
signed() { state | grep -q "\"signed\": \"$1\""; }
key() { xdotool windowfocus --sync "$W" key "$@"; }
settle() { sleep "${1:-0.8}"; }
for theme in niru-nord niru-forest-vigil niru-carl-larsson; do
    S=$SB/$theme
    export HOME=$S/home XDG_CONFIG_HOME=$S/home/.config XDG_STATE_HOME=$S/home/.local/state \
        XDG_CACHE_HOME=$S/home/.cache XDG_RUNTIME_DIR=$S/run FAKE_DRIVE=$S/fake
    mkdir -p "$HOME/Documents/work" "$HOME/Pictures" "$XDG_RUNTIME_DIR" "$S/bin" \
        "$XDG_CONFIG_HOME/niruwm" "$XDG_CONFIG_HOME/niruprodrive" "$XDG_STATE_HOME/niruprodrive"
    chmod 700 "$XDG_RUNTIME_DIR"
    printf '#!/bin/sh\necho "$@" >> %s/opened\n' "$S" > "$S/bin/xdg-open"
    printf '#!/bin/sh\nexit 0\n' > "$S/bin/notify-send"
    chmod +x "$S/bin/xdg-open" "$S/bin/notify-send"
    export PATH="$S/bin:$PATH"
    printf 'theme = "%s"\nfont_path = "%s"\n' "$theme" "${GOLDEN_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf}" \
        > "$XDG_CONFIG_HOME/niruwm/config.toml"
    cat > "$XDG_CONFIG_HOME/niruprodrive/config.toml" <<EOF
[backup]
folders = ["~/Documents", "~/Pictures"]
every = "manual"
[drive]
computer = "testhost"
EOF
    printf '{"files":{},"folders":[],"last_run":1764000000,"last_ok":1764000000,"last_error":"","last_files":12,"last_bytes":3456789}\n' \
        > "$XDG_STATE_HOME/niruprodrive/backup.json"
    # The Drive: this computer's backup and the uploads, with fixed dates.
    R=$FAKE_DRIVE/drive/my-files/NIRUX
    mkdir -p "$R/testhost/Documents/work" "$R/testhost/Pictures" "$R/Uploads"
    printf 'first\n' > "$R/testhost/Documents/notes.txt"
    printf 'a\n' > "$R/testhost/Documents/work/a.txt"
    head -c 123456 /dev/zero > "$R/testhost/Documents/report.pdf"
    head -c 2400000 /dev/zero > "$R/testhost/Pictures/photo.jpg"
    printf 'report\n' > "$R/Uploads/report.txt"
    printf '{"/my-files/NIRUX/testhost/Documents/report.pdf": {"url": "https://drive.proton.me/urls/FAKE1#k", "expires": null}}' \
        > "$FAKE_DRIVE/links.json"
    find "$FAKE_DRIVE/drive" -exec touch -t "$STAMP" {} +

    # Signed out: the sign-in page, then waiting for the browser.
    "$BIN" >"$S/out.log" 2>&1 &
    A=$!; PIDS="$PIDS $A"
    wait_for 10 signed Out
    W=$(xdotool search --sync --onlyvisible --class niruprodrive | head -1)
    xdotool windowmove "$W" 0 0 windowsize "$W" 820 540
    xdotool mousemove 1200 880; settle
    shot signin
    key Return
    wait_for 5 test -s "$S/opened"
    settle; shot waiting
    touch "$FAKE_DRIVE/approve"
    wait_for 10 signed In
    # The listing and the usage come from the CLI in the background.
    wait_for 10 grep -qs "filesystem size" "$FAKE_DRIVE/calls.log"
    settle 1.5; shot drive
    # Into testhost/Documents: the folder with a public link.
    key Return; settle 1.2
    key Return; settle 1.2
    shot folder
    # The file with a link (the last row): the question before unlinking.
    key End; settle 0.3
    key x; settle; shot unlink
    key n; settle 0.3
    # A row's menu, opened with the right button on the selected row.
    xdotool mousemove 300 97 click 3; settle
    xdotool mousemove 1200 880; settle 0.3
    shot menu
    xdotool key Escape; settle 0.3
    key 2; settle; shot transfers
    key 3; settle; shot backup
    key a; settle; shot add
    key Escape; settle 0.3
    "$BIN" quit
    wait_for 10 sh -c "! kill -0 $A 2>/dev/null"
    A=""
done
echo "golden: $(ls "$OUT" | wc -l) images in $OUT"
