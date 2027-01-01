#!/bin/bash
# Compositor matrix (docs/desktop.md, "Compositor matrix"): bentwired on one compositor,
# headless or nested, with the checks that compositor allows: doctor, show, screen,
# balloon, ask, menu, real pointer, output scales 1.25, 1.5, 2 and back to 1, two outputs
# with different scales and a move across them, a normal and a fullscreen window, hide.
# The checks are chosen by capability (virtual pointer, screencopy, output configuration,
# outputs), not by compositor name; what cannot run is reported as NOT RUN with the reason.
#
# usage: scripts/desktop/matrix.sh COMP [BIN_DIR]
#   COMP: sway, kwin (from the host), labwc, wayfire, niri, river, cosmic, hyprland (from
#   the container image $BENTWIRE_MATRIX_IMAGE, default localhost/bw-compositors, built from
#   scripts/desktop/Containerfile; scripts/desktop/matrix-all.sh builds it).
#   BENTWIRE_MATRIX_HOST=1 runs a container compositor from the host instead, if installed.
#   BENTWIRE_MATRIX_MEMORY: memory limit of the compositor container (podman --memory, default 2g).
# Build first: cargo build -p bentwired -p bentwire && cargo build -p bentwired --examples
# Output: one line per check, "RESULT<TAB>comp<TAB>version<TAB>check<TAB>result<TAB>detail",
# result ok, FAIL, NOT RUN or an observation (fullscreen); also appended to
# $BENTWIRE_MATRIX_OUT when set. Exit status 1 when a check failed, 77 when the compositor
# does not start (the reason is the "start" line). Artefacts stay in the printed directory
# on failure or with BENTWIRE_SCENARIO_KEEP=1.
set -euo pipefail

COMP=${1:?usage: matrix.sh COMP [BIN_DIR]}
REPO=$(cd "$(dirname "$0")/../.." && pwd)
BIN=${2:-$REPO/target/debug}
FIXTURES=$REPO/crates/bentwired/tests/fixtures/characters
IMAGE=${BENTWIRE_MATRIX_IMAGE:-localhost/bw-compositors}

if [ -z "${BENTWIRE_MATRIX_INNER:-}" ]; then
    T=$(mktemp -d)
    echo "matrix $COMP: artefacts in $T"
    mkdir -m 0700 "$T/run"
    # podman keeps its own state in the real runtime directory.
    export BENTWIRE_HOST_RUNTIME=${XDG_RUNTIME_DIR:-/run/user/$(id -u)} BENTWIRE_HOST_HOME=$HOME
    export XDG_RUNTIME_DIR=$T/run HOME=$T/home XDG_CONFIG_HOME=$T/home/cfg
    export XDG_STATE_HOME=$T/home/state XDG_DATA_HOME=$T/home/data XDG_CACHE_HOME=$T/home/cache
    export XDG_DATA_DIRS=$T/nonexistent BENTWIRE_MATRIX_INNER=1 MATRIX_DIR=$T
    mkdir -p "$HOME"
    rc=0
    dbus-run-session -- "$0" "$@" || rc=$?
    if [ "$rc" -eq 0 ] && [ -z "${BENTWIRE_SCENARIO_KEEP:-}" ]; then
        rm -rf "${T:?}"
    fi
    exit "$rc"
fi

T=$MATRIX_DIR
# podman with the real home and runtime directory (its storage and state live there).
pod() {
    env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
        HOME="$BENTWIRE_HOST_HOME" XDG_RUNTIME_DIR="$BENTWIRE_HOST_RUNTIME" \
        DBUS_SESSION_BUS_ADDRESS="unix:path=$BENTWIRE_HOST_RUNTIME/bus" podman "$@"
}
PIDS=()
CNAME=
# Runtime directory of a compositor that needs a shorter one than $XDG_RUNTIME_DIR, and
# extra podman flags for its container (Hyprland).
COMP_RUNTIME=
POD_EXTRA=()
cleanup() {
    exec 8>&- # end of input for the uinput helper (it runs as root, kill cannot reach it)
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    [ -n "$CNAME" ] && pod rm -f -t 1 "$CNAME" >/dev/null 2>&1 || true
    wait 2>/dev/null || true
    [ -n "$COMP_RUNTIME" ] && rm -rf "${COMP_RUNTIME:?}"
    return 0
}
trap cleanup EXIT

VERSION=?
FAILS=0
result() { # result <check> <result> [detail]
    local line
    line=$(printf 'RESULT\t%s\t%s\t%s\t%s\t%s' "$COMP" "$VERSION" "$1" "$2" "${3:-}")
    echo "$line"
    [ -n "${BENTWIRE_MATRIX_OUT:-}" ] && echo "$line" >>"$BENTWIRE_MATRIX_OUT"
    [ "$2" = FAIL ] && FAILS=$((FAILS + 1))
    return 0
}
wait_for() { # wait_for <seconds> <command...>
    local n=$(($1 * 10))
    shift
    for _ in $(seq "$n"); do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; done
    return 1
}
socket() { ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | grep -vx "${PARENT:-none}" | head -1; }

# --- compositor ------------------------------------------------------------------------
W=1280
H=720
WHERE=host
case "$COMP" in
sway | kwin) ;;
*) if [ -z "${BENTWIRE_MATRIX_HOST:-}" ]; then WHERE=container; fi ;;
esac
# in_comp <command...>: run a tool where the compositor runs (its versions of grim,
# wlr-randr, niri msg).
in_comp() {
    if [ "$WHERE" = container ]; then
        pod exec -e XDG_RUNTIME_DIR="${COMP_RUNTIME:-$XDG_RUNTIME_DIR}" \
            -e WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" -e NIRI_SOCKET="${NIRI_SOCKET:-}" "$CNAME" "$@"
    else
        "$@"
    fi
}
# The module's own device is faux/vkms; one made through configfs is named after its directory.
is_vkms() {
    local d
    d=$(readlink -f "$1/device")
    [ "$d" = /sys/devices/faux/vkms ] || [ -d "/sys/kernel/config/vkms/${d#/sys/devices/faux/}" ]
}
# vkms_card <outputs>: a vkms DRM device with at least that many outputs that this user can
# open (docs/desktop.md: scripts/desktop/matrix-setup.sh), else nothing.
vkms_card() {
    local c n
    for c in /sys/class/drm/card[0-9]*; do
        case "$c" in *-*) continue ;; esac
        n=$(find /sys/class/drm -maxdepth 1 -name "${c##*/}-Virtual-*" | wc -l)
        if is_vkms "$c" && [ "$n" -ge "$1" ] &&
            [ -r "/dev/dri/${c##*/}" ] && [ -w "/dev/dri/${c##*/}" ]; then
            echo "/dev/dri/${c##*/}"
            return
        fi
    done
}
# start_comp <command line>: in the container (sh -c) or on the host (eval).
start_comp() {
    if [ "$WHERE" = container ]; then
        CNAME=bw-matrix-$COMP-$$
        pod run -d --rm --name "$CNAME" --userns=keep-id --memory "${BENTWIRE_MATRIX_MEMORY:-2g}" \
            --network=none --cap-add=SYS_NICE -v "$T:$T" "${POD_EXTRA[@]}" \
            -e XDG_RUNTIME_DIR="${COMP_RUNTIME:-$XDG_RUNTIME_DIR}" -e HOME="$T/chome" \
            -e XDG_CONFIG_HOME="$T/ccfg" -e WLR_BACKENDS -e WLR_RENDERER -e WLR_LIBINPUT_NO_DEVICES \
            -e WLR_HEADLESS_OUTPUTS -e WAYLAND_DISPLAY -e LIBGL_ALWAYS_SOFTWARE=1 \
            "$IMAGE" sh -c "$1 >'$T/compositor.log' 2>&1" >/dev/null
    else
        sh -c "exec $1" >"$T/compositor.log" 2>&1 &
        PIDS+=($!)
    fi
}
VCMD=
SHOTTER=grim
version_of() { VCMD=$1; } # the command line printing the version, run once it started

# Parent for nested compositors (niri, cosmic-comp): headless sway on the host.
nested_parent() {
    printf 'output HEADLESS-1 resolution %dx%d\n' $W $H >"$T/parent.conf"
    WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c "$T/parent.conf" >"$T/parent.log" 2>&1 &
    PIDS+=($!)
    wait_for 10 sh -c 'ls "$XDG_RUNTIME_DIR" | grep -Eq "^wayland-[0-9]+$"' || return 1
    PARENT=$(ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | head -1)
    export WAYLAND_DISPLAY=$PARENT
}
mkdir -p "$T/ccfg" "$T/chome"
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=2
SCALER=
case "$COMP" in
sway)
    version_of "sway --version"
    printf 'output HEADLESS-1 resolution %dx%d position 0 0\n' $W $H >"$T/sway.conf"
    WLR_HEADLESS_OUTPUTS=1 start_comp "sway -c '$T/sway.conf'"
    SCALER=sway
    ;;
kwin)
    version_of "kwin_wayland --version"
    export KWIN_WAYLAND_NO_PERMISSION_CHECKS=1
    # On a vkms device with two outputs KWin renders through DRM (OpenGL in software), so
    # screenshots work; else its virtual backend, which cannot take any here.
    CARD=$(vkms_card 2)
    if [ -n "$CARD" ]; then
        start_comp "env LIBSEAT_BACKEND=noop KWIN_DRM_DEVICES=$CARD KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 kwin_wayland --drm --socket kw0 --no-lockscreen --no-global-shortcuts"
        SHOTTER=kwin
    else
        export KWIN_COMPOSE=Q
        start_comp "kwin_wayland --virtual --output-count 2 --socket kw0 --width $W --height $H --no-lockscreen --no-global-shortcuts"
    fi
    SCALER=kscreen
    ;;
labwc)
    version_of "labwc --version"
    mkdir -p "$T/ccfg/labwc"
    start_comp "labwc -C '$T/ccfg/labwc'"
    SCALER=wlr-randr
    ;;
wayfire)
    version_of "wayfire --version"
    printf '[core]\nplugins = \n' >"$T/ccfg/wayfire.ini"
    start_comp "wayfire -c '$T/ccfg/wayfire.ini'"
    SCALER=wlr-randr
    ;;
river)
    version_of "river -version"
    start_comp "river -no-xwayland -c true"
    SCALER=wlr-randr
    ;;
niri | cosmic)
    if [ "$COMP" = niri ]; then version_of "niri --version"; else version_of "pacman -Q cosmic-comp"; fi
    nested_parent || { result start "NOT RUN" "the parent sway did not start"; exit 77; }
    if [ "$COMP" = niri ]; then
        mkdir -p "$T/ccfg/niri"
        printf 'output "winit" { scale 1.0; }\nhotkey-overlay { skip-at-startup; }\n' >"$T/ccfg/niri/config.kdl"
        start_comp "niri"
        SCALER=niri
    else
        start_comp "cosmic-comp"
        SCALER=wlr-randr
    fi
    ;;
hyprland)
    # Hyprland renders only on a DRM device, also headless or nested (aquamarine); without
    # a GPU, a vkms card the user can open does (Mesa's software renderer on its primary
    # node), opened directly (libseat's noop backend, no seat in the container). It runs on
    # the two-output vkms device of matrix-setup.sh.
    version_of "Hyprland --version"
    CARD=$(vkms_card 2)
    if [ -z "$CARD" ]; then
        result start "NOT RUN" "no two-output vkms DRM device this user can open (Hyprland renders only on a DRM device; sudo scripts/desktop/matrix-setup.sh)"
        exit 77
    fi
    # Its IPC socket lies four levels below the runtime directory: $T/run is too long.
    COMP_RUNTIME=$(mktemp -d /tmp/bwh.XXXXXX)
    POD_EXTRA=(--device "$CARD" -v /run/udev:/run/udev:ro -v "$COMP_RUNTIME:$COMP_RUNTIME")
    printf 'hl.monitor({ output = "", mode = "%dx%d", position = "auto", scale = "1" })\n' $W $H >"$T/ccfg/hypr.lua"
    start_comp "env AQ_DRM_DEVICES=$CARD LIBSEAT_BACKEND=noop XDG_RUNTIME_DIR=$COMP_RUNTIME Hyprland -c '$T/ccfg/hypr.lua'"
    SCALER=hyprctl
    ;;
*)
    echo "unknown compositor $COMP"
    exit 2
    ;;
esac

if [ -n "$COMP_RUNTIME" ] && wait_for 20 sh -c "ls '$COMP_RUNTIME' | grep -Eq '^wayland-[0-9]+\$'"; then
    ln -s "$COMP_RUNTIME/$(ls "$COMP_RUNTIME" | grep -E '^wayland-[0-9]+$' | head -1)" "$XDG_RUNTIME_DIR/"
fi
if [ "$COMP" = kwin ]; then
    wait_for 15 test -S "$XDG_RUNTIME_DIR/kw0" && WAYLAND_DISPLAY=kw0 || WAYLAND_DISPLAY=
else
    wait_for 20 sh -c "[ -n \"\$(ls '$XDG_RUNTIME_DIR' | grep -E '^wayland-[0-9]+\$' | grep -vx '${PARENT:-none}')\" ]" &&
        WAYLAND_DISPLAY=$(socket) || WAYLAND_DISPLAY=
fi
if [ -z "$WAYLAND_DISPLAY" ]; then
    why=$(grep -m1 -E 'what\(\)' "$T/compositor.log" 2>/dev/null ||
        grep -m1 -iE 'error|fail|cannot|unable' "$T/compositor.log" 2>/dev/null || true)
    why=$(echo "$why" | sed 's/^ *//')
    [ "$WHERE" = container ] && VERSION=$(pod run --rm "$IMAGE" sh -c "$VCMD" 2>/dev/null |
        grep -m1 -oE '[0-9]+\.[0-9]+(\.[0-9]+)?' | head -1)
    VERSION=${VERSION:-?}
    result start "NOT RUN" "the compositor did not start: ${why:-no Wayland socket}"
    exit 77
fi
export WAYLAND_DISPLAY
VERSION=$(in_comp sh -c "$VCMD" 2>/dev/null | grep -m1 -oE '[0-9]+\.[0-9]+(\.[0-9]+)?' | head -1)
VERSION=${VERSION:-?}
[ "$COMP" = niri ] && NIRI_SOCKET=$(ls "$XDG_RUNTIME_DIR"/niri.*.sock 2>/dev/null | head -1) && export NIRI_SOCKET
[ "$COMP" = sway ] && SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock | head -1) && export SWAYSOCK
sleep 1

# --- doctor and daemon -----------------------------------------------------------------
"$BIN/bentwire" doctor >"$T/doctor.txt" 2>&1 || true
"$BIN/bentwire" doctor --json >"$T/doctor.json" 2>/dev/null || true
if grep -Eq '^ok +layer-shell' "$T/doctor.txt"; then
    result start ok "$(grep -Ec '^[a-z]+ +output ' "$T/doctor.txt") output(s)"
else
    result start FAIL "$(grep -m1 -E '^problem' "$T/doctor.txt" | sed 's/  */ /g')"
    exit 1
fi
global() { python3 -I -c 'import json,sys; j=json.load(open(sys.argv[1])); sys.exit(0 if any(g["interface"]==sys.argv[2] for g in j["probe"]["wayland"]["globals"]) else 1)' "$T/doctor.json" "$1"; }
result doctor ok "$(grep -Ec '^warning' "$T/doctor.txt") warning(s): $(grep -E '^warning' "$T/doctor.txt" | awk '{print $2}' | tr '\n' ' ')"

dbus-monitor --session "type='signal',interface='org.bentwire.Character1'" >"$T/signals.log" 2>&1 &
PIDS+=($!)
"$BIN/bentwired" --test-interface --no-tray --no-audio --characters "$FIXTURES" >"$T/bentwired.log" 2>&1 &
BW=$!
PIDS+=($BW)
if ! wait_for 15 busctl --user status org.bentwire.Agent; then
    result show FAIL "bentwired did not start: $(tail -1 "$T/bentwired.log")"
    exit 1
fi

snapshot_json() { busctl --user --json=short call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1 Snapshot \
    | python3 -I -c 'import sys, json; print(json.load(sys.stdin)["data"][0])'; }
snap() { snapshot_json | python3 -I -c 'import sys, json
s = json.load(sys.stdin)
sys.exit(0 if eval(sys.argv[1]) else 1)' "$1"; }
snapval() { snapshot_json | python3 -I -c 'import sys, json
s = json.load(sys.stdin)
print(eval(sys.argv[1]))' "$1"; }
TEST="busctl --user call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1"
status() { "$BIN/bentwire" status | sed -n "s/^$1=//p"; }
# mv_to <x> <y> [--speed MS]: moveto --wait, once more after a second when a drag that
# has not seen its release yet interrupts it (Dragged).
mv_to() {
    local sp=(--speed 0)
    [ $# -gt 2 ] && sp=("${@:3}")
    timeout 60 "$BIN/bentwire" moveto "$1" "$2" "${sp[@]}" --wait >/dev/null 2>&1 ||
        { sleep 1; timeout 60 "$BIN/bentwire" moveto "$1" "$2" "${sp[@]}" --wait >/dev/null 2>&1; } || true
}
mapped='s["backend"]["character"] is not None and s["backend"]["character"]["buffer_attached"] and s["backend"]["character"]["configured"]'

if timeout 60 "$BIN/bentwire" show --wait >/dev/null && wait_for 5 snap "$mapped"; then
    result show ok
elif grep -q 'did not bind river_layer_shell_v1' "$T/compositor.log"; then
    # river 0.5 hands layer surfaces to its window manager; without one it closes them.
    # bentwired retries every 5 s, also when nothing changes on screen (no idle, B-WL-2).
    busctl --user set-property org.bentwire.Agent /org/bentwire/Character org.bentwire.Character1 IdleOn b false
    n0=$(grep -c 'did not bind river_layer_shell_v1' "$T/compositor.log")
    sleep 16
    n1=$(grep -c 'did not bind river_layer_shell_v1' "$T/compositor.log")
    if [ $((n1 - n0)) -ge 2 ] && [ $((n1 - n0)) -le 4 ]; then
        result show "NOT RUN" "river closes layer surfaces unless its window manager binds river_layer_shell_v1 (none packaged); bentwired retries every 5 s ($((n1 - n0)) in 16 s, B-WL-2)"
    else
        result show FAIL "river refuses the surface; bentwired retried $((n1 - n0)) times in 16 s, expected 2 to 4 (B-WL-2)"
    fi
    exit 0
else
    result show FAIL "not mapped: $(snapval 's["backend"]["character"]' 2>&1 | head -c 200)"
    exit 1
fi
# Place the character at a known spot on the first output (logical coordinates).
read -r OX OY < <(snapval '" ".join(str(s["outputs"][0][k]) for k in ("x", "y"))')
X=$((OX + 200)) Y=$((OY + 150))
mv_to "$X" "$Y"
sleep 0.5

# char_output: the wl_output name of the character's output (doctor --json, by position).
char_output() {
    "$BIN/bentwire" doctor --json >"$T/doctor-now.json" 2>/dev/null || true
    python3 -I -c '
import json, sys
o = json.load(open(sys.argv[1]))["probe"]["wayland"]["outputs"]
print([x["name"] for x in o if (x["x"], x["y"]) == (int(sys.argv[2]), int(sys.argv[3]))][0])' "$T/doctor-now.json" "$@"
}

# --- screen ----------------------------------------------------------------------------
SHOT=0
# shot <name> [output name]: a PPM in $T; fails when the compositor offers no screenshot.
shot() {
    SHOT=$((SHOT + 1))
    local f="$T/$SHOT-$1.ppm"
    if [ "$SHOTTER" = kwin ]; then
        timeout 30 python3 -I "$REPO/scripts/desktop/kwin-shot.py" "$f" ${2:+"$2"}
    elif [ -n "${2:-}" ]; then in_comp grim -t ppm -o "$2" "$f"; else in_comp grim -t ppm "$f"; fi >"$T/grim.log" 2>&1
}
bbox_near() { # bbox_near <file> <x0> <y0> <x1> <y1>: within 2 px
    python3 -I "$REPO/scripts/desktop/bbox.py" "$1" --near "$2,$3,$4,$5"
}
SCREEN=0
NAME1=$(char_output "$OX" "$OY" 2>/dev/null || true)
if shot show "$NAME1"; then
    SCREEN=1
    if bbox_near "$T/$SHOT-show.ppm" $((X - OX + 4)) $((Y - OY + 4)) $((X - OX + 28)) $((Y - OY + 28)); then
        result screen ok
    else
        result screen FAIL "character not at ($X,$Y) in the screenshot"
    fi
else
    result screen "NOT RUN" "no screenshot: $(head -1 "$T/grim.log")"
fi

# --- balloon, ask, menu ----------------------------------------------------------------
timeout 60 "$BIN/bentwire" say "It looks like your build failed." --wait >/dev/null 2>&1 &
SAY=$!
if wait_for 5 snap 'any(not b["office"] and b["buffer_attached"] for b in s["backend"]["balloons"])'; then
    if [ "$SCREEN" = 1 ]; then
        shot say
        if python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-say.ppm" --balloon agent >/dev/null; then
            result balloon ok
        else
            result balloon FAIL "attached but not on screen"
        fi
    else
        result balloon ok "attached (no screenshot)"
    fi
else
    result balloon FAIL "no balloon subsurface"
fi
wait "$SAY" || true
"$BIN/bentwire" ask "Build failed." --button "Show log" --button "Ignore" >"$T/ask.out" 2>&1 &
ASK=$!
if wait_for 10 snap 's["office_balloon"] is not None and any(b["office"] and b["buffer_attached"] for b in s["backend"]["balloons"])'; then
    read -r BX BY < <(snapval '(lambda r: "%d %d" % (r["x"] + r["w"] // 2, r["y"] + r["h"] // 2))(s["office_balloon"]["buttons"][1]["rect"])')
    $TEST Pointer suii press 1 "$BX" "$BY" >/dev/null
    $TEST Pointer suii release 1 "$BX" "$BY" >/dev/null
fi
if timeout 10 tail --pid="$ASK" -f /dev/null && grep -qx 'button:2' "$T/ask.out"; then
    result ask ok
else
    kill "$ASK" 2>/dev/null || true
    result ask FAIL "$(head -1 "$T/ask.out")"
fi
$TEST Pointer suii press 2 $((X + 16)) $((Y + 16)) >/dev/null
$TEST Pointer suii release 2 $((X + 16)) $((Y + 16)) >/dev/null
if wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["configured"] and s["backend"]["menu"]["buffer_attached"]'; then
    result menu ok "xdg_popup configured"
else
    result menu FAIL "no configured popup"
fi
$TEST Key s Escape >/dev/null
wait_for 5 snap 's["backend"]["menu"] is None' || true

# --- real pointer ----------------------------------------------------------------------
PTR=
read -r LW LH < <(snapval '" ".join(str(max(o[k] + o[d] for o in s["outputs"])) for k, d in (("x", "w"), ("y", "h")))')
if global zwlr_virtual_pointer_manager_v1 && [ -x "$BIN/examples/vptr" ]; then
    mkfifo "$T/ptr"
    "$BIN/examples/vptr" "$LW" "$LH" <"$T/ptr" >"$T/ptr.log" 2>&1 &
    PIDS+=($!)
    PTR=vptr
elif global org_kde_kwin_fake_input && [ -x "$BIN/examples/kwptr" ]; then
    mkfifo "$T/ptr"
    "$BIN/examples/kwptr" <"$T/ptr" >"$T/ptr.log" 2>&1 &
    PIDS+=($!)
    PTR=kwptr
fi
if [ -n "$PTR" ]; then
    exec 7>"$T/ptr"
    sleep 0.5
    vp() { printf '%s\n' "$@" >&7; sleep 0.3; }
    CX=$((X + 16)) CY=$((Y + 16))
    # drag_check <check> [CURSOR_X CURSOR_Y]: after a drag that grabbed the character at
    # (16, 16), the release position of DragComplete minus (16, 16) must be where the
    # character is, within 1 px (it stayed under the cursor, B-WL-7), and the cursor
    # position the commands moved to.
    drag_check() {
        local L TP P
        sleep 1
        P=$(python3 -I -c '
import re, sys
m = re.findall(r"member=DragComplete\n\s*uint32 \d+\n\s*uint32 \d+\n\s*int32 (-?\d+)\n\s*int32 (-?\d+)", open(sys.argv[1]).read())
print(*m[-1]) if m else print("x x")' "$T/signals.log")
        read -r PX PY <<<"$P"
        L=$(status left) TP=$(status top)
        if [ "$PX" = x ] || [ "$L,$TP" = "$X,$Y" ]; then
            result "$1" FAIL "no drag (character at $L,$TP)"
        elif [ $# -gt 1 ] && [ "$PX,$PY" != "$2,$3" ]; then
            result "$1" FAIL "released at $PX,$PY, the cursor was at $2,$3; character at $L,$TP"
        elif [ $((PX - 16 - L)) -lt -1 ] || [ $((PX - 16 - L)) -gt 1 ] ||
            [ $((PY - 16 - TP)) -lt -1 ] || [ $((PY - 16 - TP)) -gt 1 ]; then
            result "$1" FAIL "character at $L,$TP, released at $PX,$PY"
        else
            result "$1" ok "under the cursor at $PX,$PY"
        fi
    }
    vp "move $CX $CY" "press 1" "release 1"
    if wait_for 5 grep -q 'member=Click' "$T/signals.log"; then
        result "pointer click" ok "$PTR"
    else
        result "pointer click" FAIL "no Click signal ($PTR)"
    fi
    sleep 0.6
    ABS=("move $CX $CY" "press 1")
    for i in 1 2 3 4 5 6 7 8 9 10; do ABS+=("move $((CX - 5 * i)) $((CY - 3 * i))" "sleep 30"); done
    ABS+=("release 1")
    vp "${ABS[@]}"
    drag_check "pointer drag" $((CX - 50)) $((CY - 30))
    sleep 1
    mv_to "$X" "$Y"
    sleep 0.6
    # The same drag as relative motion, which is what a mouse sends.
    if [ "$PTR" = vptr ]; then
        STEPS=("move $CX $CY" "press 1")
        for _ in 1 2 3 4 5 6 7 8 9 10; do STEPS+=("rel -5 -3" "sleep ${BENTWIRE_MATRIX_REL_MS:-30}"); done
        STEPS+=("release 1")
        vp "${STEPS[@]}"
    else
        printf '%s\n' "move $CX $CY" "sleep 200" "press 1" "sleep 100" "burst 10 -5 -3 30" "sleep 200" "release 1" >&7
        sleep 1
    fi
    drag_check "pointer drag rel" $((CX - 50)) $((CY - 30))
    sleep 1
    mv_to "$X" "$Y"
    sleep 0.6
    # The absolute drag again, after the mouse drag (a compositor whose grab mapping only
    # shows in relative motion, niri).
    vp "${ABS[@]}"
    drag_check "pointer drag abs again" $((CX - 50)) $((CY - 30))
    sleep 1
    mv_to "$X" "$Y"
    sleep 0.6
    # Mouse drags that end on a frame without motion (B-WL-7): with a pause after each
    # step the surface has followed the cursor, so a wlroots compositor sends the second
    # step's frame without wl_pointer.motion (the position on the character did not
    # change). "held end" releases in a frame of its own after it, "release frame" in the
    # same frame as its relative motion. The character must end under the cursor.
    vp "move $CX $CY" "press 1" "rel -5 -3" "sleep 300" "rel -5 -3" "sleep 300" "release 1"
    drag_check "drag held end" $((CX - 10)) $((CY - 6))
    sleep 1
    mv_to "$X" "$Y"
    if [ "$PTR" = vptr ]; then
        sleep 0.6
        vp "move $CX $CY" "press 1" "rel -5 -3" "sleep 300" "relnf -5 -3" "release 1"
        drag_check "drag release frame" $((CX - 10)) $((CY - 6))
        sleep 1
        mv_to "$X" "$Y"
    else
        result "drag release frame" "NOT RUN" "needs zwlr_virtual_pointer_v1 (frames under the test's control)"
    fi
else
    result "pointer drag rel" "NOT RUN" "no virtual pointer or fake input protocol"
    result "pointer drag abs again" "NOT RUN" "no virtual pointer or fake input protocol"
    result "drag held end" "NOT RUN" "no virtual pointer or fake input protocol"
    result "drag release frame" "NOT RUN" "no virtual pointer or fake input protocol"
    result "pointer click" "NOT RUN" "no virtual pointer or fake input protocol"
    result "pointer drag" "NOT RUN" "no virtual pointer or fake input protocol"
fi

# --- real mouse and keyboard (#4) -----------------------------------------------------
# Kernel input devices (uinput, needs sudo) take the path of real hardware through udev and
# libinput, with pointer acceleration, into a compositor that reads them: KWin on DRM.
if [ "$SHOTTER" = kwin ] && [ -n "$PTR" ] && sudo -n true 2>/dev/null; then
    mkfifo "$T/ui"
    sudo -n python3 -I "$REPO/scripts/desktop/uinput.py" <"$T/ui" >"$T/ui.log" 2>&1 &
    exec 8>"$T/ui"
    ui() { printf '%s\n' "$@" >&8; }
    if wait_for 10 grep -q ready "$T/ui.log"; then
        sleep 1
        # A drag at 1000 Hz, one count per event (accelerated by libinput).
        vp "move $CX $CY"
        ui "press 1" "sleep 100" "burst 80 -1 -1 1000" "sleep 200" "release 1"
        drag_check "real mouse drag"
        sleep 1
        mv_to "$X" "$Y"
        sleep 0.6
        # The menu from a real right click, closed with Esc from a real keyboard.
        vp "move $CX $CY"
        ui "press 3" "release 3"
        if ! wait_for 5 snap 's["backend"]["menu"] is not None and s["backend"]["menu"]["configured"]'; then
            result "real keyboard menu" FAIL "no menu after a right click"
        else
            ui "key esc"
            if wait_for 5 snap 's["backend"]["menu"] is None'; then
                result "real keyboard menu" ok "opened by a click, closed by Esc"
            else
                result "real keyboard menu" FAIL "Esc did not close the menu"
            fi
        fi
        # The ask balloon gets the keyboard after a real click on it (on_demand, #8): the
        # first button has the focus, Tab moves it to the second, Enter presses that.
        "$BIN/bentwire" ask "Build failed." --button "Show log" --button "Ignore" >"$T/ask2.out" 2>&1 &
        ASK=$!
        if wait_for 10 snap 's["office_balloon"] is not None and any(b["office"] and b["buffer_attached"] for b in s["backend"]["balloons"])'; then
            read -r BX BY < <(snapval '(lambda r: "%d %d" % (r["x"] + 2, r["y"] - 4))(s["office_balloon"]["buttons"][0]["rect"])')
            # Just above the first button: inside the balloon, on no control.
            vp "move $BX $BY"
            ui "press 1" "release 1" "sleep 300" "key tab" "key enter"
        fi
        if timeout 10 tail --pid="$ASK" -f /dev/null && grep -qx 'button:2' "$T/ask2.out"; then
            result "real keyboard ask" ok "click, Tab, Enter: the second button"
        else
            kill "$ASK" 2>/dev/null || true
            result "real keyboard ask" FAIL "$(head -1 "$T/ask2.out")"
        fi
    else
        result "real mouse drag" "NOT RUN" "no uinput devices: $(tail -1 "$T/ui.log")"
        result "real keyboard menu" "NOT RUN" "no uinput devices"
        result "real keyboard ask" "NOT RUN" "no uinput devices"
    fi
    exec 8>&- # end of input: the helper removes its devices
elif [ "$COMP" = kwin ]; then # other compositors: no such columns (docs/desktop.md)
    result "real mouse drag" "NOT RUN" "needs KWin on DRM (vkms) and sudo for uinput (matrix-setup.sh)"
    result "real keyboard menu" "NOT RUN" "needs KWin on DRM (vkms) and sudo for uinput"
    result "real keyboard ask" "NOT RUN" "needs KWin on DRM (vkms) and sudo for uinput"
fi

# --- output scales ---------------------------------------------------------------------
# hyprctl in Hyprland's own runtime directory (also with BENTWIRE_MATRIX_HOST).
hypr() { in_comp env XDG_RUNTIME_DIR="$COMP_RUNTIME" timeout 10 hyprctl -i 0 "$@"; }
set_scale() { # set_scale <output name> <scale>; 124 when the compositor does not answer
    case "$SCALER" in
    sway) swaymsg -q output "$1" scale "$2" ;;
    # Hyprland 0.57 on vkms never answers some wlr-output-management configurations
    # (wlr-randr waits for good); its own IPC (hyprctl) does.
    wlr-randr) in_comp timeout 10 wlr-randr --output "$1" --scale "$2" ;;
    hyprctl) hypr eval "hl.monitor({ output = \"$1\", mode = \"${W}x$H\", position = \"auto\", scale = \"$2\" })" ;;
    kscreen) kscreen-doctor "output.$1.scale.$2" ;;
    niri) in_comp niri msg output "$1" scale "$2" ;;
    esac >>"$T/scaler.log" 2>&1
}
# buffer expectation per scale: 1 -> buffer 1; 2 -> buffer 2; fractional -> buffer 2 + viewport.
expect_buffer() {
    case "$1" in
    1) echo 's["backend"]["character"]["buffer_scale"] == 1 and not s["backend"]["character"]["viewport"]' ;;
    2) echo 's["backend"]["character"]["buffer_scale"] == 2 and not s["backend"]["character"]["viewport"]' ;;
    *) echo 's["backend"]["character"]["buffer_scale"] == 2 and s["backend"]["character"]["viewport"]' ;;
    esac
}
buffer_desc() { case "$1" in 1) echo "buffer scale 1" ;; 2) echo "buffer scale 2" ;; *) echo "buffer scale 2 + viewport" ;; esac; }
CID=$(snapval 's["backend"]["character"]["output"]')
# origin <output id>: its current top-left (compositors with an automatic layout move
# outputs when a scale changes).
origin() { snapval "(lambda o: '%d %d' % (o['x'], o['y']))([o for o in s['outputs'] if o['id'] == $1][0])"; }
for R in 1.25 1.5 2 1; do
    S=$R
    src=0
    [ -n "$NAME1" ] && { set_scale "$NAME1" "$S" || src=$?; }
    if [ "$src" = 124 ]; then
        result "scale $R" "NOT RUN" "the compositor did not answer the output configuration within 10 s"
        continue
    elif [ -z "$NAME1" ] || [ "$src" != 0 ]; then
        result "scale $R" "NOT RUN" "no way to set the output scale ($(tail -1 "$T/scaler.log" 2>/dev/null))"
        continue
    fi
    # Hyprland takes the nearest scale that divides the mode (1.6 for 1.5 at 1280x720).
    NOTE=
    if [ "$SCALER" = hyprctl ]; then
        S=$(hypr monitors -j | python3 -I -c 'import json, sys; print("%g" % round([m["scale"] for m in json.load(sys.stdin) if m["name"] == sys.argv[1]][0], 3))' "$NAME1")
        # Its notice about the adjusted scale would be in the screenshot.
        [ "$S" = "$R" ] || { NOTE=" (Hyprland took $S)"; hypr dismissnotify >/dev/null; }
        # Only a near scale counts: an unchanged output would otherwise pass as scale S.
        if ! python3 -I -c 'import sys; sys.exit(abs(float(sys.argv[1]) - float(sys.argv[2])) > 0.15)' "$S" "$R"; then
            result "scale $R" FAIL "Hyprland took scale $S"
            continue
        fi
    fi
    if ! wait_for 5 snap "abs([o for o in s['outputs'] if o['id'] == $CID][0]['scale'] - $S) < 0.01"; then
        result "scale $R" FAIL "output scale not seen: $(snapval '[o["scale"] for o in s["outputs"]]')"
        continue
    fi
    read -r OX OY < <(origin "$CID")
    X=$((OX + 200)) Y=$((OY + 150))
    mv_to "$X" "$Y"
    if ! wait_for 5 snap "s['backend']['character']['output'] == $CID and $(expect_buffer "$S") and s['backend']['character']['buffer_attached']"; then
        result "scale $R" FAIL "buffer $(snapval '(s["backend"]["character"]["buffer_scale"], s["backend"]["character"]["viewport"], s["backend"]["character"]["output"], s["outputs"], s["left"], s["top"])')"
        continue
    fi
    if [ "$SCREEN" = 1 ]; then
        sleep 0.5
        read -r X0 Y0 X1 Y1 < <(python3 -I -c "s=$S; print(*(round(v * s) for v in ($X - $OX + 4, $Y - $OY + 4, $X - $OX + 28, $Y - $OY + 28)))")
        if shot "scale$S" "$NAME1" && bbox_near "$T/$SHOT-scale$S.ppm" "$X0" "$Y0" "$X1" "$Y1"; then
            result "scale $R" ok "$(buffer_desc "$S"), on screen$NOTE"
        else
            result "scale $R" FAIL "buffer right, not at ($X0,$Y0) on screen"
        fi
    else
        result "scale $R" ok "$(buffer_desc "$S") (no screenshot)$NOTE"
    fi
done

# --- two outputs -----------------------------------------------------------------------
# hotplug <x> <y of the second output>: on the vkms device of matrix-setup.sh, unplug the
# second connector with the character on it, as a cable pulled (#8), then plug it back.
HP=/sys/kernel/config/vkms/bentwire/connectors/n1/status
hotplug() {
    [ "$COMP" = kwin ] || return 0
    if [ "$SHOTTER" != kwin ] || [ ! -w "$HP" ]; then
        result "hot-plug" "NOT RUN" "needs KWin on the vkms device of matrix-setup.sh"
        return
    fi
    mv_to $(($1 + 100)) $(($2 + 100)) --speed 300
    wait_for 5 snap "s['backend']['character']['output'] != $CID" || true
    echo 2 >"$HP"
    if ! wait_for 10 snap "len(s['outputs']) == 1 and s['backend']['character']['output'] == $CID and s['backend']['character']['buffer_attached']"; then
        result "hot-plug" FAIL "after the unplug: $(snapval '(len(s["outputs"]), s["backend"]["character"]["output"], s["left"], s["top"])')"
    elif ! snap "(lambda o: o['x'] <= s['left'] < o['x'] + o['w'] and o['y'] <= s['top'] < o['y'] + o['h'])(s['outputs'][0])"; then
        result "hot-plug" FAIL "character left beyond the remaining output: $(snapval '(s["left"], s["top"], s["outputs"])')"
    else
        echo 1 >"$HP"
        if wait_for 10 snap "len(s['outputs']) == 2"; then
            result "hot-plug" ok "unplugged under the character: on the remaining output; plugged back"
        else
            result "hot-plug" FAIL "the output did not come back"
        fi
    fi
    echo 1 >"$HP"
}
if [ "$COMP" = sway ]; then
    swaymsg -q create_output && swaymsg -q output HEADLESS-2 resolution ${W}x${H} position $W 0
    sleep 0.5
fi
NOUT=$(snapval 'len(s["outputs"])')
if [ "$NOUT" -lt 2 ]; then
    result "two outputs" "NOT RUN" "one output only (nested in one window)"
    result "move across" "NOT RUN" "one output only"
else
    # The other output's wl_output name (the character is on NAME1).
    "$BIN/bentwire" doctor --json >"$T/doctor2.json" 2>/dev/null || true
    NAME2=$(python3 -I -c '
import json, sys
print([o["name"] for o in json.load(open(sys.argv[1]))["probe"]["wayland"]["outputs"] if o["name"] != sys.argv[2]][0])' "$T/doctor2.json" "$NAME1")
    if set_scale "$NAME2" 2 && set_scale "$NAME1" 1 && wait_for 5 snap 'sorted(round(o["scale"], 2) for o in s["outputs"])[:2] == [1.0, 2.0]'; then
        result "two outputs" ok "$NAME1 at 1, $NAME2 at 2"
        read -r X2 Y2 < <(snapval '(lambda o: "%d %d" % (o["x"], o["y"]))([o for o in s["outputs"] if round(o["scale"]) == 2][0])')
        mv_to $((X2 + 100)) $((Y2 + 100)) --speed 300
        if wait_for 5 snap "[o for o in s['outputs'] if o['id'] == s['backend']['character']['output']][0]['x'] == $X2 and s['backend']['character']['buffer_scale'] == 2 and s['backend']['character']['buffer_attached']"; then
            read -r OX OY < <(origin "$CID")
            X=$((OX + 200)) Y=$((OY + 150))
            mv_to "$X" "$Y" --speed 300
            if wait_for 5 snap "s['backend']['character']['output'] == $CID and s['backend']['character']['buffer_scale'] == 1 and s['backend']['character']['buffer_attached']"; then
                result "move across" ok "recreated on each output with its scale"
            else
                result "move across" FAIL "not back at scale 1"
            fi
            hotplug "$X2" "$Y2"
        else
            result "move across" FAIL "not on the scale-2 output: $(snapval 's["backend"]["character"]')"
        fi
    else
        result "two outputs" "NOT RUN" "cannot give the outputs different scales ($(tail -1 "$T/scaler.log" 2>/dev/null))"
        result "move across" "NOT RUN" "see two outputs"
    fi
fi
read -r OX OY < <(origin "$CID")
X=$((OX + 200)) Y=$((OY + 150))
mv_to "$X" "$Y"
sleep 0.5

# --- normal and fullscreen windows (B-WL-3) ---------------------------------------------
# A window filled with magenta: the character's top layer must be above it; a fullscreen
# window: compositors usually draw it above the top layer (B-WL-3, K2).
window_case() { # window_case normal|fullscreen
    "$BIN/examples/fsclient" "$1" ff00ff "$NAME1" >"$T/fs-$1.log" 2>&1 &
    local fp=$!
    PIDS+=($fp)
    if ! wait_for 5 grep -q configured "$T/fs-$1.log"; then
        kill "$fp" 2>/dev/null || true
        echo "no-window"
        return
    fi
    sleep 1
    if [ "$COMP" = kwin ]; then
        echo 'var l = workspace.stackingOrder; for (var i = 0; i < l.length; i++) print("BWSTACK " + i + " " + l[i].resourceClass + " " + l[i].fullScreen);' >"$T/stack.js"
        local id
        id=$(busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting loadScript ss "$T/stack.js" "bws$1" | awk '{print $2}')
        busctl --user call org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script run >/dev/null
        sleep 0.5
        busctl --user call org.kde.KWin /Scripting org.kde.kwin.Scripting unloadScript s "bws$1" >/dev/null || true
        python3 -I -c '
import re, sys
l = [m.groups() for m in re.finditer(r"BWSTACK (\d+) (\S+) (\S+)", open(sys.argv[1]).read())]
b = max((int(i) for i, c, f in l if c == "bentwired"), default=None)
w = max((int(i) for i, c, f in l if c == "bentwire-fsclient"), default=None)
print("no-window" if b is None or w is None else ("character-above" if b > w else "window-above"))' "$T/compositor.log"
    elif [ "$SCREEN" = 1 ] && shot "$1" "$NAME1"; then
        python3 -I "$REPO/scripts/desktop/bbox.py" "$T/$SHOT-$1.ppm" --cover $((X - OX + 4)),$((Y - OY + 4)),$((X - OX + 28)),$((Y - OY + 28))
    else
        echo "no-screenshot"
    fi
    kill "$fp" 2>/dev/null || true
    sleep 0.5
}
# New windows open where the pointer is (labwc) or on the focused output.
[ -n "$PTR" ] && vp "move $((X + 300)) $((Y + 100))"
for M in normal fullscreen; do
    R=$(window_case "$M")
    case "$M:$R" in
    normal:character-above) result "normal window" ok "character above it" ;;
    normal:window-above) result "normal window" FAIL "window drawn over the character" ;;
    fullscreen:window-above) result "fullscreen" "covers" "the fullscreen window is drawn over the character (B-WL-3 expectation)" ;;
    fullscreen:character-above) result "fullscreen" "under" "the character stays above the fullscreen window" ;;
    *:no-screenshot) result "$( [ "$M" = normal ] && echo 'normal window' || echo fullscreen)" "NOT RUN" "no screenshot" ;;
    *) result "$( [ "$M" = normal ] && echo 'normal window' || echo fullscreen)" "NOT RUN" "window not shown or not found ($R)" ;;
    esac
done

# --- hide ------------------------------------------------------------------------------
if timeout 60 "$BIN/bentwire" hide --wait >/dev/null && wait_for 5 snap 's["backend"]["character"] is None'; then
    result hide ok
else
    result hide FAIL "still mapped"
fi
"$BIN/bentwire" quit >/dev/null 2>&1 || true
wait_for 5 sh -c "! kill -0 $BW" || true
if grep -q panicked "$T/bentwired.log"; then
    result exit FAIL "panic in the daemon log"
fi

if [ "$FAILS" -eq 0 ]; then
    echo "matrix $COMP: no check failed"
else
    echo "matrix $COMP: $FAILS check(s) failed; see $T"
    exit 1
fi
