#!/bin/bash
# Desktop scenario: runs bentwired on a headless compositor and
# drives show, play, say, ask (answered through org.bentwire.Test1), moveto and hide,
# checking D-Bus signals, the backend snapshot and the screen.
#
# usage: scripts/desktop/scenario.sh sway|kwin [BIN_DIR]
#   sway: WLR_BACKENDS=headless sway, screenshots with grim (pixels are checked).
#   kwin: kwin_wayland --virtual, two outputs, the right one primary, the left one at the
#         fractional scale 1.25 (buffer scale 2 plus viewporter); KWin offers no
#         screenshot without an OpenGL render node, so geometry is checked through KWin
#         scripting (workspace.windowList).
# Needs: dbus-run-session, python3, and sway+grim or kwin_wayland + busctl. Build first:
#   cargo build -p bentwired -p bentwire && cargo build -p bentwired --examples
# (the `vptr` and `kwptr` examples drive a real pointer under sway and KWin).
# Exit status 0 = all checks passed. Artefacts (logs, screenshots, signal log) are kept
# in the printed directory on failure or with BENTWIRE_SCENARIO_KEEP=1.
# BENTWIRE_SCENARIO_FLATPAK=APP_ID starts the daemon through `flatpak run` of that installed
# app instead of BIN_DIR/bentwired (docs/flatpak.md); the CLI stays BIN_DIR/bentwire. KWin
# only: sway hides wlr-layer-shell from sandboxed clients.
set -euo pipefail

COMP=${1:?usage: scenario.sh sway|kwin [BIN_DIR]}
if [ -n "${BENTWIRE_SCENARIO_FLATPAK:-}" ] && [ "$COMP" = sway ]; then
    echo "NOT RUN: sway offers no wlr-layer-shell to Flatpak clients (docs/flatpak.md, sway)"
    exit 1
fi
REPO=$(cd "$(dirname "$0")/../.." && pwd)
BIN=${2:-$REPO/target/debug}
FIXTURES=${BENTWIRE_SCENARIO_CHARACTERS:-$REPO/crates/bentwired/tests/fixtures/characters}

if [ -z "${BENTWIRE_SCENARIO_INNER:-}" ]; then
    T=$(mktemp -d)
    echo "scenario $COMP: artefacts in $T"
    mkdir -m 0700 "$T/run"
    export FLATPAK_USER_DIR=${FLATPAK_USER_DIR:-$HOME/.local/share/flatpak}
    export XDG_RUNTIME_DIR=$T/run HOME=$T/home XDG_CONFIG_HOME=$T/home/cfg
    export XDG_STATE_HOME=$T/home/state XDG_DATA_HOME=$T/home/data XDG_CACHE_HOME=$T/home/cache
    export XDG_DATA_DIRS=$T/nonexistent BENTWIRE_SCENARIO_INNER=1 SCEN_DIR=$T
    mkdir -p "$HOME"
    rc=0
    dbus-run-session -- "$0" "$@" || rc=$?
    if [ "$rc" -eq 0 ] && [ -z "${BENTWIRE_SCENARIO_KEEP:-}" ]; then
        rm -rf "${T:?}"
    fi
    exit "$rc"
fi

T=$SCEN_DIR
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
}
trap cleanup EXIT
trap 'echo "scenario aborted at line $LINENO: $BASH_COMMAND"' ERR

daemon() { # daemon <bentwired args...>; exec, so that $! of `daemon ... &` is the daemon
    if [ -n "${BENTWIRE_SCENARIO_FLATPAK:-}" ]; then
        # The scenario's XDG_DATA_DIRS hides the builtin characters in /app/share too.
        exec flatpak run --filesystem="$FIXTURES":ro --filesystem="$T/extra":ro \
            --env=XDG_DATA_DIRS="$XDG_DATA_DIRS" --command=bentwired "$BENTWIRE_SCENARIO_FLATPAK" "$@"
    fi
    exec "$BIN/bentwired" "$@"
}

FAILS=0
check() { # check <description> <command...>
    local d=$1
    shift
    if "$@"; then echo "  ok   $d"; else echo "  FAIL $d"; FAILS=$((FAILS + 1)); fi
}

wait_for() { # wait_for <seconds> <command...>
    local n=$(($1 * 10))
    shift
    for _ in $(seq "$n"); do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; done
    return 1
}

W=1280
H=720
# KWin: logical width of the left output (scale 1.25), the x of the primary one.
LS=1.25
LW=1024
case "$COMP" in
sway)
    export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
    printf 'output HEADLESS-1 resolution %dx%d position 0 0\n' $W $H >"$T/sway.conf"
    sway -c "$T/sway.conf" >"$T/compositor.log" 2>&1 &
    PIDS+=($!)
    wait_for 10 sh -c 'ls "$XDG_RUNTIME_DIR" | grep -Eq "^wayland-[0-9]+$"' || { echo "sway did not start"; exit 1; }
    WAYLAND_DISPLAY=$(ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | head -1)
    ;;
kwin)
    export XDG_CONFIG_HOME=$T/home/cfg QT_LOGGING_RULES="kwin_scripting.debug=true;js.debug=true"
    mkdir -p "$XDG_CONFIG_HOME"
    # Two outputs side by side, the right one primary (first in kde_output_order_v1), the
    # left one fractionally scaled (W x H / LS logical).
    cat >"$XDG_CONFIG_HOME/kwinoutputconfig.json" <<EOF
[{"name": "outputs", "data": [{"connectorName": "Virtual-0", "scale": $LS}, {"connectorName": "Virtual-1"}]},
 {"name": "setups", "data": [{"lidClosed": false, "outputs": [
   {"enabled": true, "outputIndex": 0, "position": {"x": 0, "y": 0}, "priority": 1},
   {"enabled": true, "outputIndex": 1, "position": {"x": $LW, "y": 0}, "priority": 0}]}]}]
EOF
    # The permission override lets the kwptr example use org_kde_kwin_fake_input.
    KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 KWIN_COMPOSE=Q kwin_wayland --virtual --output-count 2 \
        --socket kw0 --width $W --height $H \
        --no-lockscreen --no-global-shortcuts >"$T/compositor.log" 2>&1 &
    PIDS+=($!)
    wait_for 15 test -S "$XDG_RUNTIME_DIR/kw0" || { echo "kwin did not start"; exit 1; }
    wait_for 15 busctl --user status org.kde.KWin || { echo "KWin D-Bus not ready"; exit 1; }
    WAYLAND_DISPLAY=kw0
    ;;
*)
    echo "unknown compositor $COMP"
    exit 1
    ;;
esac
export WAYLAND_DISPLAY

# Tray (B-TRAY-1): a minimal StatusNotifierWatcher stands in for the panel.
TRAY=0
if python3 -I -c 'import gi' 2>/dev/null; then
    python3 -I -W ignore "$REPO/scripts/desktop/sni-watcher.py" >"$T/sni.log" 2>"$T/sni.err" &
    SNIPID=$!
    PIDS+=($SNIPID)
    wait_for 5 busctl --user status org.kde.StatusNotifierWatcher && TRAY=1
fi
TRAYARG=--no-tray
[ "$TRAY" = 1 ] && TRAYARG=
# One virtual pointer for the whole run (sway): a new device per command would make the
# seat's pointer capability come and go.
if [ "$COMP" = sway ] && [ -x "$BIN/examples/vptr" ]; then
    mkfifo "$T/vptr"
    "$BIN/examples/vptr" $W $H <"$T/vptr" >"$T/vptr.log" 2>&1 &
    PIDS+=($!)
    exec 7>"$T/vptr"
    sleep 0.5
fi
dbus-monitor --session "type='signal',interface='org.bentwire.Character1'" >"$T/signals.log" 2>&1 &
PIDS+=($!)
echo "0. bentwire doctor before the daemon runs (B-DOC-1)"
doctor_has() { # doctor_has <level> <id> <summary regex>
    grep -Eq "^$1 +$2 +$3" "$T/doctor.txt"
}
"$BIN/bentwire" doctor >"$T/doctor.txt" 2>&1 || true
"$BIN/bentwire" doctor --json >"$T/doctor.json" 2>/dev/null || true
check "doctor: layer-shell ok" doctor_has ok layer-shell "zwlr_layer_shell_v1 version [4-9]"
check "doctor: compositor named" doctor_has ok session ".*session.*compositor $( [ "$COMP" = kwin ] && echo kwin_wayland || echo sway)"
check "doctor: an output with its scale" doctor_has ok output ".*scale"
check "doctor: daemon not running yet" doctor_has '(ok|warning)' daemon "daemon not running"
if [ "$TRAY" = 1 ]; then
    check "doctor: tray host answers" doctor_has ok tray "tray host answers"
fi
check "doctor --json parses, checks match the text" python3 -I -c '
import json, sys
j = json.load(open(sys.argv[1]))
n = sum(1 for l in open(sys.argv[2]) if l[:8].strip() in ("ok", "warning", "problem"))
sys.exit(0 if j["checks"] and len(j["checks"]) == n and j["probe"]["wayland"]["globals"] else 1)' "$T/doctor.json" "$T/doctor.txt"
check "doctor: no home path, user or host name" sh -c "! grep -qF -e '$HOME' -e '$(id -un)' -e '$(cat /proc/sys/kernel/hostname)' '$T/doctor.txt' '$T/doctor.json' && grep -q '~/' '$T/doctor.txt'"
# pebble-big: pebble shown at 128 x 128 (a costly picture at buffer scale 2), for the KWin
# drag on the fractional output.
mkdir -p "$T/extra/characters"
cp -r "$FIXTURES/pebble" "$T/extra/characters/pebble-big"
sed -i 's/^canvas = \[32, 32\]$/canvas = [32, 32]\ndisplay = [128, 128]/' "$T/extra/characters/pebble-big/character.toml"
if [ "$TRAY" = 1 ]; then
    # For the daemon, a watcher that owns its name 3 s before it serves the object, as kded6
    # does at the start of a Plasma session until its watcher module is loaded.
    kill "$SNIPID"
    wait_for 5 sh -c '! busctl --user status org.kde.StatusNotifierWatcher'
    python3 -I -W ignore "$REPO/scripts/desktop/sni-watcher.py" --late 3 >"$T/sni.log" 2>"$T/sni.err" &
    PIDS+=($!)
    wait_for 5 busctl --user status org.kde.StatusNotifierWatcher
fi
daemon --test-interface $TRAYARG --no-audio --characters "$FIXTURES" \
    --characters "$T/extra" >"$T/bentwired.log" 2>&1 &
BW=$!
PIDS+=($BW)
wait_for 10 busctl --user status org.bentwire.Agent || { echo "bentwired did not start"; cat "$T/bentwired.log"; exit 1; }

TEST="busctl --user call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1"
# Snapshot JSON (busctl --json wraps the string reply).
snapshot_json() { busctl --user --json=short call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1 Snapshot \
    | python3 -I -c 'import sys, json; print(json.load(sys.stdin)["data"][0])'; }
snap() { # snap <python expression over s>
    snapshot_json | python3 -I -c '
import sys, json
s = json.load(sys.stdin)
sys.exit(0 if eval(sys.argv[1]) else 1)' "$1"
}
mapped() { snap 's["backend"]["character"] is not None and s["backend"]["character"]["buffer_attached"] and s["backend"]["character"]["configured"]'; }

SHOT=0
shot() { # shot <name>: screenshot (sway) or geometry dump (kwin) into $T
    SHOT=$((SHOT + 1))
    case "$COMP" in
    sway) grim -t ppm "$T/$SHOT-$1.ppm" ;;
    kwin)
        cat >"$T/dump.js" <<'EOF'
var l = workspace.windowList();
for (var i = 0; i < l.length; i++) { var w = l[i], g = w.frameGeometry;
  print("BWGEOM " + w.resourceClass + " " + g.x + " " + g.y + " " + g.width + " " + g.height + " " + w.hidden); }
print("BWGEOM end");
EOF
        local before
        before=$(grep -c 'BWGEOM end' "$T/compositor.log" || true)
        local id
        id=$(busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss "$T/dump.js" "bw$SHOT" | awk '{print $2}')
        busctl --user call org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script run >/dev/null
        wait_for 5 sh -c "[ \$(grep -c 'BWGEOM end' '$T/compositor.log') -gt $before ]" || true
        busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting unloadScript s "bw$SHOT" >/dev/null || true
        awk -v n="$before" '/BWGEOM end/{c++; next} /BWGEOM/ && c==n {sub(/.*BWGEOM /,""); print}' "$T/compositor.log" >"$T/$SHOT-$1.geom"
        ;;
    esac
}

# KWin's resourceClass of the daemon's windows; empty for a Flatpak client here.
KWCLASS=bentwired
[ -n "${BENTWIRE_SCENARIO_FLATPAK:-}" ] && KWCLASS="(bentwired|$BENTWIRE_SCENARIO_FLATPAK|)"

# Character pixels: the fixture's frames are opaque squares inset 4 px in a 32 px cell.
# shown_at <x> <y>: the character's square is on screen at top-left (x, y).
shown_at() {
    case "$COMP" in
    sway) python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-"*.ppm --expect "$(( $1 + 4 )),$(( $2 + 4 )),$(( $1 + 28 )),$(( $2 + 28 ))" ;;
    kwin) grep -Eq "^$KWCLASS $1 $2 32 32 false$" "$T/$SHOT-"*.geom ;;
    esac
}
absent() {
    case "$COMP" in
    sway) python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-"*.ppm --expect none ;;
    kwin) ! grep -Eq "^$KWCLASS " "$T/$SHOT-"*.geom ;;
    esac
}
balloon_on_screen() { # balloon_on_screen agent|office
    case "$COMP" in
    sway) python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-"*.ppm --balloon "$1" ;;
    # KWin lists no subsurfaces in windowList and cannot take screenshots here, so this
    # is the backend's own record of the attached subsurface buffer.
    kwin) snap "any(b['buffer_attached'] and b['office'] == ('$1' == 'office') for b in s['backend']['balloons'])" ;;
    esac
}
status() { "$BIN/bentwire" status | sed -n "s/^$1=//p"; }

"$BIN/bentwire" doctor >"$T/doctor2.txt" 2>&1 || true
check "doctor: the running daemon and its character" grep -Eq '^ok +daemon +daemon [0-9.]+ running, character "pebble"' "$T/doctor2.txt"
check "doctor: the drag mode before a drag (B-WL-7)" grep -Eq '^ok +drag +no drag yet' "$T/doctor2.txt"
if [ "$TRAY" = 1 ]; then
    check "doctor: bentwire's tray item registered" wait_for 5 sh -c "\"$BIN/bentwire\" doctor | grep -Eq \"^ok +tray +tray host answers, bentwire's item registered\""
fi

echo "1. startup and show"
check "show --wait succeeds" timeout 60 "$BIN/bentwire" show --wait
check "surface configured and buffer attached" wait_for 5 mapped
X=$(status left)
Y=$(status top)
# KWin: the primary output is the right one, at x = LW (B-CFG-3).
PX=0
[ "$COMP" = kwin ] && PX=$LW
check "first-run position on the primary output (B-CFG-3)" test "$X,$Y" = "$((PX + W - 48 - 32)),$((H - 96 - 32))"
check "layer surface keyboard_interactivity none" snap 's["backend"]["character"]["keyboard_interactivity"] == "none"'
sleep 0.5
shot show
check "character on screen at ($X,$Y)" shown_at "$X" "$Y"

echo "1a. real pointer (sway: zwlr_virtual_pointer_v1, KWin: org_kde_kwin_fake_input)"
if [ "$COMP" = sway ] && [ -x "$BIN/examples/vptr" ]; then
    vp() { printf '%s\n' "$@" >&7; sleep 0.3; }
    CX=$((X + 16)) CY=$((Y + 16))
    vp "move $CX $CY" "press 1" "release 1"
    check "click on an opaque pixel gives Click($CX, $CY) (B-UI-1)" wait_for 5 python3 -I -c '
import re, sys
log = open(sys.argv[1]).read()
sys.exit(0 if re.search(r"member=Click\n\s*uint32 1\n\s*uint32 0\n\s*int32 " + sys.argv[2] + r"\n\s*int32 " + sys.argv[3] + r"\n\s*boolean false", log) else 1)' "$T/signals.log" "$CX" "$CY"
    check "the arrow on pointer enter (B-WL-10, wp_cursor_shape_v1)" snap 's["backend"]["cursor_shape"]["device"] and s["backend"]["cursor_shape"]["set"] >= 1'
    N=$(grep -c 'member=Click' "$T/signals.log")
    sleep 0.6 # past double_click_ms
    vp "move $((X + 1)) $((Y + 1))" "press 1" "release 1"
    sleep 0.5
    check "click on a transparent pixel goes through (B-WL-6, K5)" test "$(grep -c 'member=Click' "$T/signals.log")" = "$N"
    sleep 0.6
    STEPS=("move $CX $CY" "press 1")
    for i in 1 2 3 4 5 6 7 8 9 10; do STEPS+=("movenf $((CX - 5 * i + 2)) $((CY - 3 * i + 1))" "move $((CX - 5 * i)) $((CY - 3 * i))" "sleep 30"); done
    STEPS+=("release 1")
    vp "${STEPS[@]}"
    check "drag of (-50, -30) moves the character 1:1 (R-UI-2, B-WL-7, K6)" wait_for 5 sh -c "\"$BIN/bentwire\" status | grep -qx 'left=$((X - 50))' && \"$BIN/bentwire\" status | grep -qx 'top=$((Y - 30))'"
    # Relative drag into the layout edge, where the frame that reaches it moves the cursor 6
    # of 13 px, to x 0, and back to x 115 near the start (B-WL-7).
    timeout 60 "$BIN/bentwire" moveto 107 "$Y" --speed 0 --wait >/dev/null
    sleep 0.6
    STEPS=("move 123 $CY" "press 1")
    for _ in $(seq 12); do STEPS+=("rel -13 0" "sleep 8"); done
    for _ in $(seq 23); do STEPS+=("rel 5 0" "sleep 8"); done
    STEPS+=("release 1")
    vp "${STEPS[@]}"
    check "relative drag into the layout edge and back keeps the character under the cursor (B-WL-7)" wait_for 5 sh -c "\"$BIN/bentwire\" status | grep -qx 'left=99'"
    check "doctor: drag mode on sway, no repeated motion (B-WL-7)" sh -c "\"$BIN/bentwire\" doctor | grep -Eq '^ok +drag +frames without motion count .*no motion repeated.*drags: [1-9]'"
    timeout 60 "$BIN/bentwire" moveto "$X" "$Y" --speed 0 --wait >/dev/null
    sleep 0.6
    vp "move $CX $CY" "press 2" "release 2"
    check "right click opens the menu with a grab (B-WL-9)" wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["buffer_attached"]'
    vp "move 20 20" "press 1" "release 1"
    check "outside click closes it via popup_done (K3)" wait_for 5 snap 's["backend"]["menu"] is None and s["menu"] is None'
elif [ "$COMP" = kwin ] && [ -x "$BIN/examples/kwptr" ]; then
    # Drags across the edge between the outputs with relative motion, as a mouse does:
    # right to left and back, slightly diagonal, then right to left at mouse rate. KWin's
    # edge barrier holds the cursor at the edge while relative events go on, also with
    # motion while y still moves, and the frames that reach and leave the edge move it less
    # than their deltas; KWin acknowledges a margin before it moves the surface. The
    # character must stay under the cursor (B-WL-7, A-DESK-5): before the fix for #42 it
    # was 100 px off after the diagonal drags and 9 px after the straight one. At y 300 the
    # left output (H / LS high) is beside the primary one.
    Y=300
    mkfifo "$T/kwptr"
    "$BIN/examples/kwptr" <"$T/kwptr" >"$T/kwptr.log" 2>&1 &
    PIDS+=($!)
    exec 8>"$T/kwptr"
    # kw_drag <x> <steps> <dx> <dy> <ms>: drag from (x + 16, Y + 16) by steps times (dx, dy),
    # ms apart; sets CUX and CUY to the cursor before the release.
    kw_drag() {
        timeout 60 "$BIN/bentwire" moveto "$1" "$Y" --speed 0 --wait >/dev/null
        sleep 0.6
        printf '%s\n' "move $(($1 + 16)) $((Y + 16))" "sleep 200" "press 1" "sleep 100" \
            "burst $2 $3 $4 $5" "sleep 200" "mark dragged$1$5" >&8
        wait_for 15 grep -q "dragged$1$5" "$T/kwptr.log" || true
        echo 'print("BWCURSOR " + workspace.cursorPos.x + " " + workspace.cursorPos.y);' >"$T/cursor.js"
        local n id
        n=$(grep -c BWCURSOR "$T/compositor.log" || true)
        id=$(busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss "$T/cursor.js" bwcursor | awk '{print $2}')
        busctl --user call org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script run >/dev/null
        wait_for 5 sh -c "[ \$(grep -c BWCURSOR '$T/compositor.log') -gt $n ]" || true
        busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting unloadScript s bwcursor >/dev/null || true
        read -r CUX CUY < <(sed -n 's/.*BWCURSOR //p' "$T/compositor.log" | tail -1) || true
        echo "release 1" >&8
    }
    under_cursor() { # the grab point (16, 16) within 1 px of the cursor on both axes
        wait_for 5 sh -c "
            L=\$(\"$BIN/bentwire\" status | sed -n 's/^left=//p'); D=\$(( ${CUX%.*} - 16 - L ));
            TP=\$(\"$BIN/bentwire\" status | sed -n 's/^top=//p'); E=\$(( ${CUY%.*} - 16 - TP ));
            [ \$D -ge -1 ] && [ \$D -le 1 ] && [ \$E -ge -1 ] && [ \$E -le 1 ]"
    }
    on_output() { # on_output <x>: the dropped surface is recreated on the output at x
        wait_for 5 snap "s['backend']['character']['output'] == [o for o in s['outputs'] if o['x'] == $1][0]['id'] and s['backend']['character']['buffer_attached']"
    }
    kw_drag $((LW + 100)) 92 -13 1 8
    check "cursor crossed onto the left output" test "${CUX%.*}" -lt "$LW"
    check "drag right to left keeps the character under the cursor (B-WL-7)" under_cursor
    check "dropped surface recreated on the left output (B-WL-4)" on_output 0
    kw_drag 100 92 13 -1 8
    check "cursor crossed onto the right output" test "${CUX%.*}" -ge "$LW"
    check "drag left to right keeps the character under the cursor (B-WL-7)" under_cursor
    check "dropped surface recreated on the right output (B-WL-4)" on_output "$LW"
    check "the arrow on pointer enter (B-WL-10, wp_cursor_shape_v1)" snap 's["backend"]["cursor_shape"]["device"] and s["backend"]["cursor_shape"]["set"] >= 1'
    kw_drag $((LW + 100)) 92 -13 0 1
    check "cursor crossed onto the left output at mouse rate" test "${CUX%.*}" -lt "$LW"
    check "drag at mouse rate keeps the character under the cursor (B-WL-7)" under_cursor
    check "doctor: drag mode on KWin, a repeated motion seen (B-WL-7)" sh -c "\"$BIN/bentwire\" doctor | grep -Eq '^ok +drag +frames without motion are dropped: a motion repeated'"
    # A drag that starts on the fractional output, with pebble-big (128 x 128) at size 3, at
    # mouse rate (1 ms apart): the character must have caught up 1 s after the last motion.
    # Each motion used to draw the 768 x 768 buffer again (buffer scale 2), and the drag
    # fell behind the cursor (B-WL-7).
    X=100
    "$BIN/bentwire" select pebble-big >/dev/null
    "$BIN/bentwire" scale 3 >/dev/null
    timeout 60 "$BIN/bentwire" moveto "$X" 100 --speed 0 --wait >/dev/null
    sleep 0.6
    check "buffer scale 2 with a viewport on the left output (B-WL-6)" wait_for 5 snap 's["backend"]["character"]["buffer_scale"] == 2 and s["backend"]["character"]["viewport"]'
    {
        echo "move $((X + 192)) 292"; echo "sleep 200"; echo "press 1"; echo "sleep 100"
        echo "burst 200 2 0 1"; echo "mark burst"
    } >&8
    wait_for 15 grep -q burst "$T/kwptr.log" || true
    # The daemon answers D-Bus between event batches: a status that takes longer than 1 s
    # means it is still drawing old motions.
    check "fast drag on the fractional output keeps up within 1 s (B-WL-7)" sh -c "timeout 1 \"$BIN/bentwire\" status | grep -qx 'left=$((X + 400))'"
    echo "release 1" >&8
    sleep 0.3
    "$BIN/bentwire" scale 1 >/dev/null
    "$BIN/bentwire" select pebble >/dev/null
    X=200
    timeout 60 "$BIN/bentwire" moveto "$X" "$Y" --speed 0 --wait >/dev/null
    sleep 0.6
else
    echo "  NOT RUN real pointer checks (build with: cargo build -p bentwired --examples)"
fi

echo "1b. context menu (xdg_popup on the layer surface)"
$TEST Pointer suii press 2 "$((X + 16))" "$((Y + 16))" >/dev/null
$TEST Pointer suii release 2 "$((X + 16))" "$((Y + 16))" >/dev/null
check "menu popup configured with a buffer" wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["configured"] and s["backend"]["menu"]["buffer_attached"]'
sleep 0.3
shot menu
if [ "$COMP" = sway ]; then
    check "menu on screen" python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-menu.ppm" --menu x
fi
$TEST Key s Escape >/dev/null
check "Esc closes the menu" wait_for 5 snap 's["backend"]["menu"] is None'

echo "1c. Size submenu (B-SCALE-1): a popup of the menu; 3x keeps the bottom centre"
timeout 60 "$BIN/bentwire" moveto 300 200 --speed 0 --wait >/dev/null
sleep 0.6
# ptr <kind> <button> <x> <y>: the real pointer where there is one (the menu then has a
# grab, which the submenu popup must live with), else Test1.
ptr() {
    if [ "$COMP" = sway ] && [ -x "$BIN/examples/vptr" ]; then
        case "$1" in motion) vp "move $3 $4" ;; *) vp "move $3 $4" "$1 $2" ;; esac
    elif [ "$COMP" = kwin ] && [ -p "$T/kwptr" ]; then
        case "$1" in motion) echo "move $3 $4" >&8 ;; *) printf 'move %s %s\n%s %s\n' "$3" "$4" "$1" "$2" >&8 ;; esac
        sleep 0.3
    else
        $TEST Pointer suii "$1" "$2" "$3" "$4" >/dev/null
    fi
}
item_xy() { # item_xy menu|submenu <label>: centre of a menu item
    snapshot_json | python3 -I -c '
import sys, json
i = [i for i in json.load(sys.stdin)[sys.argv[1]] if i.get("label") == sys.argv[2]][0]
print(i["x"] + i["w"] // 2, i["y"] + i["h"] // 2)' "$1" "$2"
}
ptr press 2 316 216
ptr release 2 316 216
check "menu open" wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["buffer_attached"]'
read -r MX MY < <(item_xy menu "&Size")
ptr motion 0 "$MX" "$MY"
check "submenu popup configured with a buffer" wait_for 5 snap 's["backend"]["submenu"] is not None and s["backend"]["submenu"]["configured"] and s["backend"]["submenu"]["buffer_attached"]'
check "1x is checked" snap '[i["checked"] for i in s["submenu"]] == [True, False, False, False]'
sleep 0.3
shot size-menu
read -r SX SY < <(item_xy submenu "&3x")
ptr motion 0 "$SX" "$SY"
ptr press 1 "$SX" "$SY"
ptr release 1 "$SX" "$SY"
check "3x chosen in the submenu" wait_for 5 sh -c "test \"\$(\"$BIN/bentwire\" scale)\" = 3"
check "menu and submenu closed" wait_for 5 snap 's["backend"]["menu"] is None and s["backend"]["submenu"] is None'
check "96 x 96 surface with the bottom centre kept" wait_for 5 snap 's["backend"]["character"]["size"] == [96, 96] and s["backend"]["character"]["buffer_attached"] and (s["left"], s["top"]) == (268, 144)'
sleep 0.5
shot size3
case "$COMP" in
sway) check "3x square on screen (B-SCALE-1)" python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-size3.ppm" --expect 280,156,352,228 ;;
kwin) check "3x surface at (268,144) (B-SCALE-1)" grep -Eq "^$KWCLASS 268 144 96 96 false$" "$T/$SHOT-size3.geom" ;;
esac
check "bentwire scale 1" "$BIN/bentwire" scale 1
check "back at (300,200) in 1x" wait_for 5 snap 's["backend"]["character"]["size"] == [32, 32] and (s["left"], s["top"]) == (300, 200)'
ptr press 2 316 216
ptr release 2 316 216
check "menu open again" wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["buffer_attached"]'
read -r MX MY < <(item_xy menu "&Size")
ptr motion 0 "$MX" "$MY"
check "submenu open again" wait_for 5 snap 's["backend"]["submenu"] is not None and s["backend"]["submenu"]["buffer_attached"]'
ptr press 1 900 600
ptr release 1 900 600
check "a click elsewhere closes both (popup_done or Test1)" wait_for 5 snap 's["backend"]["menu"] is None and s["backend"]["submenu"] is None and s["menu"] is None'
check "the daemon still draws the character" snap 's["backend"]["character"]["buffer_attached"]'

echo "2. play"
check "play Wave --wait" timeout 60 "$BIN/bentwire" play Wave --wait

echo "3. say"
timeout 60 "$BIN/bentwire" say "It looks like your build failed." --wait >"$T/say.out" 2>&1 &
SAY=$!
check "agent balloon shown" wait_for 5 snap 'any(not b["office"] and b["buffer_attached"] for b in s["backend"]["balloons"])'
sleep 0.3
shot say
check "agent balloon on screen" balloon_on_screen agent
check "say completes" wait "$SAY"

echo "4. ask, answered through Test1"
"$BIN/bentwire" ask "Build failed." --button "Show log" --button "Ignore" >"$T/ask.out" 2>&1 &
ASK=$!
check "office balloon shown" wait_for 10 snap 's["office_balloon"] is not None and any(b["office"] and b["buffer_attached"] for b in s["backend"]["balloons"])'
check "keyboard on_demand while ask is open (B-WL-8)" snap 's["backend"]["character"]["keyboard_interactivity"] == "on_demand"'
sleep 0.3
shot ask
check "office balloon on screen" balloon_on_screen office
read -r BX BY < <(snapshot_json | python3 -I -c '
import sys, json
s = json.load(sys.stdin)
r = s["office_balloon"]["buttons"][1]["rect"]
print(r["x"] + r["w"] // 2, r["y"] + r["h"] // 2)')
$TEST Pointer suii press 1 "$BX" "$BY" >/dev/null
$TEST Pointer suii release 1 "$BX" "$BY" >/dev/null
check "ask completes" wait "$ASK"
check "ask prints button:2" grep -qx 'button:2' "$T/ask.out"
check "keyboard back to none" wait_for 5 snap 's["backend"]["character"]["keyboard_interactivity"] == "none"'

echo "5. moveto"
check "moveto fully off-screen" timeout 60 "$BIN/bentwire" moveto -100 -100 --speed 0 --wait
check "margins follow off-screen (B-WL-4, no clamping)" wait_for 5 snap 's["backend"]["character"]["margins_requested"] == {"left": -100, "top": -100}'
check "moveto 200 150 --wait" timeout 60 "$BIN/bentwire" moveto 200 150 --speed 300 --wait
check "status position 200,150" test "$(status left),$(status top)" = "200,150"
check "margins requested 200,150" wait_for 5 snap 's["backend"]["character"]["margins_requested"] == {"left": 200, "top": 150}'
sleep 0.5
shot moveto
check "character on screen at (200,150)" shown_at 200 150

echo "5b. tray (StatusNotifierItem + dbusmenu)"
if [ "$TRAY" = 1 ]; then
    check "item registered with the watcher" wait_for 5 test -s "$T/sni.log"
    read -r SNI SNIPATH <"$T/sni.log" || true
    prop() { busctl --user --json=short get-property "$SNI" "$SNIPATH" org.kde.StatusNotifierItem "$1" | python3 -I -c 'import sys, json; print(json.load(sys.stdin)["data"])'; }
    check "Id is bentwire" test "$(prop Id)" = bentwire
    check "Title is the character name" test "$(prop Title)" = Pebble
    MENU=$(prop Menu || true)
    check "dbusmenu has _Hide, _Options..., _Choose Assistant..." sh -c "busctl --user call '$SNI' '$MENU' com.canonical.dbusmenu GetLayout iias 0 10 0 \
        | grep -q '\"_Hide\"' && busctl --user call '$SNI' '$MENU' com.canonical.dbusmenu GetLayout iias 0 10 0 | grep -q '_Choose Assistant'"
    size_menu() { busctl --user --json=short call "$SNI" "$MENU" com.canonical.dbusmenu GetLayout iias 0 10 0 | python3 -I -c '
import json, sys
def walk(n):
    i, props, kids = n
    if props.get("label", {}).get("data") == "_Size":
        return [(k["data"][1]["label"]["data"], k["data"][1].get("toggle-type", {}).get("data"),
                 k["data"][1].get("toggle-state", {}).get("data")) for k in kids]
    for k in kids:
        r = walk(k["data"])
        if r is not None:
            return r
print(walk(json.load(sys.stdin)["data"][1]))'; }
    check "dbusmenu has the _Size submenu, _1x checked as a radio item (B-SCALE-1)" test \
        "$(size_menu)" = "[('_1x', 'radio', 1), ('_2x', 'radio', 0), ('_3x', 'radio', 0), ('_4x', 'radio', 0)]"
    busctl --user call "$SNI" "$SNIPATH" org.kde.StatusNotifierItem Activate ii 7 9 >/dev/null
    check "Activate emits Click(1, 0, 7, 9, true)" wait_for 5 grep -q 'member=Click' "$T/signals.log"
    busctl --user call "$SNI" "$SNIPATH" org.kde.StatusNotifierItem SecondaryActivate ii 7 9 >/dev/null
    check "SecondaryActivate emits Click(4, 0, 7, 9, true)" wait_for 5 sh -c "grep -A1 'member=Click' '$T/signals.log' | grep -q 'uint32 4'"
else
    echo "  NOT RUN tray checks (python3-gi missing)"
fi

echo "5c. scale and output hot-plug (sway: swaymsg changes outputs headless; KWin: kscreen-doctor disables one)"
if [ "$COMP" = sway ]; then
    export SWAYSOCK
    SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock | head -1)
    swaymsg -q output HEADLESS-1 scale 2
    check "buffer scale 2 on a scale-2 output (B-WL-6)" wait_for 5 snap 's["backend"]["character"]["buffer_scale"] == 2 and not s["backend"]["character"]["viewport"]'
    swaymsg -q output HEADLESS-1 scale 1.5
    check "viewporter on a scale-1.5 output (B-WL-6)" wait_for 5 snap 's["backend"]["character"]["viewport"] and s["backend"]["character"]["buffer_scale"] == 2'
    swaymsg -q output HEADLESS-1 scale 1
    check "back to buffer scale 1" wait_for 5 snap 's["backend"]["character"]["buffer_scale"] == 1'
    swaymsg -q output HEADLESS-1 transform 90
    check "rotated output keeps scale 1 (B-WL-6)" wait_for 5 snap "s['outputs'][0]['w'] == $H and s['outputs'][0]['scale'] == 1 and s['backend']['character']['buffer_scale'] == 1 and not s['backend']['character']['viewport']"
    swaymsg -q output HEADLESS-1 transform normal
    check "transform back to normal" wait_for 5 snap "s['outputs'][0]['w'] == $W and s['backend']['character']['buffer_scale'] == 1"
    swaymsg -q output HEADLESS-1 position 100 0
    check "margins follow a moved output origin (B-WL-2)" wait_for 5 snap 's["outputs"][0]["x"] == 100 and s["backend"]["character"]["margins_requested"] == {"left": s["left"] - 100, "top": s["top"]}'
    swaymsg -q output HEADLESS-1 position 0 0
    check "margins back with the origin" wait_for 5 snap 's["outputs"][0]["x"] == 0 and s["backend"]["character"]["margins_requested"] == {"left": s["left"], "top": s["top"]}'
    swaymsg -q create_output
    swaymsg -q output HEADLESS-2 resolution 640x480 position $W 0
    check "second output seen" wait_for 5 snap 'len(s["outputs"]) == 2'
    check "moveto onto the second output" timeout 60 "$BIN/bentwire" moveto $((W + 300)) 200 --speed 0 --wait
    check "surface recreated on the second output (B-WL-4)" wait_for 5 snap 's["backend"]["character"]["output"] != s["outputs"][0]["id"] and s["backend"]["character"]["buffer_attached"]'
    swaymsg -q output HEADLESS-2 unplug
    check "pulled back onto the first output (B-WL-4)" wait_for 5 snap 'len(s["outputs"]) == 1 and s["left"] + 32 <= s["outputs"][0]["w"] and s["backend"]["character"]["buffer_attached"]'
    check "Move cause 4 emitted" wait_for 5 grep -q 'int32 4' "$T/signals.log"
    timeout 60 "$BIN/bentwire" moveto 200 150 --speed 0 --wait >/dev/null
elif [ "$COMP" = kwin ] && command -v kscreen-doctor >/dev/null; then
    # The character is on the left output (Virtual-0); disabling it removes its wl_output,
    # as unplugging a screen does. KWin moves the remaining, larger output to the origin,
    # so it already holds the frame: the surface moves to it, the position stays, and no
    # Move is emitted (the core emits Move(x, y, 4) only for a changed position).
    NM=$(grep -c 'member=Move$' "$T/signals.log" || true)
    kscreen-doctor output.Virtual-0.disable >/dev/null 2>&1
    check "output disabled, one left at the origin" wait_for 10 snap 'len(s["outputs"]) == 1 and s["outputs"][0]["x"] == 0'
    check "surface on the remaining output, position kept (B-WL-4)" wait_for 5 snap '(s["left"], s["top"]) == (200, 150) and s["backend"]["character"]["output"] == s["outputs"][0]["id"] and s["backend"]["character"]["buffer_attached"]'
    check "no Move for an unchanged position" test "$(grep -c 'member=Move$' "$T/signals.log")" -eq "$NM"
    kscreen-doctor output.Virtual-0.enable >/dev/null 2>&1
    check "output enabled again" wait_for 10 snap 'len(s["outputs"]) == 2'
    check "moveto back onto it" timeout 60 "$BIN/bentwire" moveto 200 150 --speed 0 --wait
    check "surface recreated on it (B-WL-4)" wait_for 5 snap '[o for o in s["outputs"] if o["x"] == 0][0]["id"] == s["backend"]["character"]["output"] and s["backend"]["character"]["buffer_attached"]'
fi

echo "6. hide"
check "hide --wait" timeout 60 "$BIN/bentwire" hide --wait
check "surface unmapped" wait_for 5 snap 's["backend"]["character"] is None'
sleep 0.5
shot hide
check "character gone from screen" absent

echo "6b. tray menu click"
if [ "$TRAY" = 1 ]; then
    SHOWID=$(busctl --user --json=short call "$SNI" "$MENU" com.canonical.dbusmenu GetLayout iias 0 10 0 | python3 -I -c '
import json, sys
def walk(n):
    i, props, kids = n
    if props.get("label", {}).get("data") == "_Show":
        return i
    for k in kids:
        r = walk(k["data"])
        if r is not None:
            return r
print(walk(json.load(sys.stdin)["data"][1]))')
    check "hidden character: tray menu offers _Show" test "$SHOWID" != None
    busctl --user call "$SNI" "$MENU" com.canonical.dbusmenu Event isvu "$SHOWID" clicked s "" 0 >/dev/null
    check "tray Show shows the character with cause 2 (B-TRAY-1)" wait_for 5 python3 -I -c '
import re, sys
sys.exit(0 if re.search(r"member=Shown\n\s*uint32 2", open(sys.argv[1]).read()) else 1)' "$T/signals.log"
fi

echo "7. D-Bus signals"
"$BIN/bentwire" quit || true
wait_for 5 sh -c "! kill -0 $BW" || true
sleep 0.3
check "signal order" python3 -I "$REPO/scripts/desktop/signals.py" "$T/signals.log" \
    Shown RequestStart RequestComplete BalloonShown BalloonShown AskComplete RequestComplete \
    Move RequestComplete Hidden RequestComplete

echo "8. session bus loss (a second daemon with a tray on its own bus)"
dbus-daemon --session --fork --print-address=3 --print-pid=4 3>"$T/bus2.addr" 4>"$T/bus2.pid"
BUS2=$(cat "$T/bus2.addr")
DBUS_SESSION_BUS_ADDRESS=$BUS2 XDG_STATE_HOME=$T/home/state2 daemon --no-audio \
    --characters "$FIXTURES" >"$T/bentwired2.log" 2>&1 &
BW2=$!
PIDS+=($BW2)
check "second daemon up" wait_for 10 busctl --address="$BUS2" status org.bentwire.Agent
sleep 0.5
kill "$(cat "$T/bus2.pid")"
check "exits within 2 s when its bus goes away" wait_for 2 sh -c "! kill -0 $BW2"
kill -9 "$BW2" 2>/dev/null || true
RC2=0
wait "$BW2" || RC2=$?
check "exit status 0" test "$RC2" = 0
check "no panic (ksni tray shut down first)" sh -c "! grep -q panicked '$T/bentwired2.log'"

if [ "$FAILS" -eq 0 ]; then
    echo "scenario $COMP: all checks passed"
else
    echo "scenario $COMP: $FAILS check(s) failed; see $T"
    exit 1
fi
