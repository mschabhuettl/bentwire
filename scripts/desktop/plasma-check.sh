#!/bin/bash
# The tray icon in a real Plasma panel (#5): KWin on its DRM backend on the vkms device of
# scripts/desktop/matrix-setup.sh, plasmashell (software Qt Quick), kded6 (the
# StatusNotifierWatcher) and kactivitymanagerd in a private session bus, then bentwired.
# Checks: the item registers with Plasma's watcher, the panel draws an icon for it, a left
# click on that icon reaches bentwired as Activate (Click with from_tray), and a right click
# makes Plasma read the dbusmenu (GetLayout) and draw a menu.
#
#   cargo build -p bentwired -p bentwire --examples
#   scripts/desktop/plasma-check.sh [BINDIR]        (default target/debug)
#
# Needs plasmashell, kded6, kactivitymanagerd, kwin_wayland, busctl, dbus-monitor, python3
# with gi and the vkms device; without them it prints NOT RUN and exits 77. Screenshots stay
# in the printed directory on failure (BENTWIRE_SCENARIO_KEEP=1 keeps them always).
set -u
REPO=$(cd "$(dirname "$0")/../.." && pwd)
[ -n "${BW_PLASMA_INNER:-}" ] || BIN=$(cd "${1:-$REPO/target/debug}" && pwd)
KA=/usr/lib/x86_64-linux-gnu/libexec/kactivitymanagerd
[ -x "$KA" ] || KA=/usr/libexec/kactivitymanagerd

if [ -z "${BW_PLASMA_INNER:-}" ]; then
    for t in plasmashell kded6 kwin_wayland busctl dbus-monitor "$KA" "$BIN/bentwired" "$BIN/examples/kwptr"; do
        command -v "$t" >/dev/null || { echo "plasma-check: NOT RUN ($t missing)"; exit 77; }
    done
    CARD=
    for c in /sys/class/drm/card[0-9]*; do
        case "$c" in *-*) continue ;; esac
        [ "$(readlink -f "$c/device")" = /sys/devices/faux/bentwire ] && [ -w "/dev/dri/${c##*/}" ] &&
            CARD=/dev/dri/${c##*/}
    done
    [ -n "$CARD" ] || { echo "plasma-check: NOT RUN (no vkms device; sudo scripts/desktop/matrix-setup.sh)"; exit 77; }
    T=$(mktemp -d "${TMPDIR:-/tmp}/bw-plasma.XXXXXX")
    R=$(mktemp -d /tmp/bwp.XXXXXX)
    chmod 700 "$R"
    env -i PATH="$PATH" HOME="$T/home" XDG_RUNTIME_DIR="$R" LANG=C.UTF-8 BW_PLASMA_INNER=1 \
        T="$T" CARD="$CARD" BIN="$BIN" KA="$KA" REPO="$REPO" dbus-run-session -- "$0" 2>"$T/session.log"
    rc=$?
    fusermount3 -u "$R/doc" 2>/dev/null # the document portal's mount (kded starts it)
    rm -rf "${R:?}"
    if [ "$rc" -eq 0 ] && [ -z "${BENTWIRE_SCENARIO_KEEP:-}" ]; then rm -rf "${T:?}"; else echo "plasma-check: artefacts in $T"; fi
    exit "$rc"
fi

# --- inside the private session bus ------------------------------------------------------
mkdir -p "$T/home"
PIDS=()
cleanup() { # KWin on DRM does not always end on SIGTERM; it would keep the card
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done
    sleep 2
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
FAILS=0
check() { # check <name> ok|FAIL [detail]
    printf '  %-4s %s%s\n' "$2" "$1" "${3:+: $3}"
    [ "$2" = ok ] || FAILS=$((FAILS + 1))
}
wait_for() { local n=$1; shift; for _ in $(seq "$n"); do "$@" >/dev/null 2>&1 && return 0; sleep 1; done; return 1; }
shot() { timeout 20 python3 -I "$REPO/scripts/desktop/kwin-shot.py" "$T/$1.ppm"; } # the workspace

env LIBSEAT_BACKEND=noop KWIN_DRM_DEVICES="$CARD" KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
    KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 kwin_wayland --drm --no-lockscreen --socket kd0 >"$T/kwin.log" 2>&1 &
PIDS+=($!)
export WAYLAND_DISPLAY=kd0 QT_QPA_PLATFORM=wayland XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE \
    KDE_FULL_SESSION=true QT_QUICK_BACKEND=software LIBGL_ALWAYS_SOFTWARE=1
wait_for 15 test -S "$XDG_RUNTIME_DIR/kd0" || { check "KWin on DRM" FAIL "no socket"; exit 1; }
"$KA" >"$T/kamd.log" 2>&1 &
PIDS+=($!)
kded6 >"$T/kded.log" 2>&1 &
PIDS+=($!)
# A Plasma session loads kded's StatusNotifierWatcher module at its start; until then
# kded owns the watcher's name without the object. Load it as the session does.
wait_for 20 busctl --user status org.kde.kded6
busctl --user call org.kde.kded6 /kded org.kde.kded6 loadModule s statusnotifierwatcher >/dev/null 2>&1
plasmashell --no-respawn >"$T/plasma.log" 2>&1 &
PIDS+=($!)
if ! wait_for 60 busctl --user status org.kde.plasmashell || ! wait_for 20 busctl --user status org.kde.StatusNotifierWatcher; then
    check "plasmashell and its watcher" FAIL "$(grep -v MESA "$T/plasma.log" | tail -1)"
    exit 1
fi
plasmashell --version 2>/dev/null | sed 's/^/  /'
sleep 5
shot before

stdbuf -oL dbus-monitor --session "interface='org.kde.StatusNotifierItem'" "interface='com.canonical.dbusmenu'" \
    "interface='org.bentwire.Character1',member='Click'" >"$T/bus.log" 2>&1 &
PIDS+=($!)
"$BIN/bentwired" --no-audio >"$T/bentwired.log" 2>&1 &
PIDS+=($!)
registered() { busctl --user get-property org.kde.StatusNotifierWatcher /StatusNotifierWatcher \
    org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems | grep -q StatusNotifierItem; }
if wait_for 20 registered; then
    check "the item registers with Plasma's StatusNotifierWatcher" ok
else
    check "the item registers with Plasma's StatusNotifierWatcher" FAIL
    exit 1
fi
sleep 5
shot after
read -r IX IY < <(python3 -I - "$T/before.ppm" "$T/after.ppm" <<'PY'
import sys
def ppm(p):
    d = open(p, "rb").read()
    head = d.split(b"\n", 3)
    w, h = map(int, head[1].split())
    return w, h, head[3]
w, h, a = ppm(sys.argv[1])
_, _, b = ppm(sys.argv[2])
# The panel: the bottom 60 rows. The leftmost group of changed columns (the clock to the
# right of the tray may change its minute in between).
pts = [(x, y) for y in range(h - 60, h) for x in range(w)
       if a[3 * (y * w + x):3 * (y * w + x) + 3] != b[3 * (y * w + x):3 * (y * w + x) + 3]]
if not pts:
    print("x x")
else:
    x0 = min(p[0] for p in pts)
    cols = sorted({p[0] for p in pts})
    x1 = x0
    for c in cols:
        if c > x1 + 8:
            break
        x1 = c
    ys = [p[1] for p in pts if p[0] <= x1]
    print((x0 + x1) // 2, (min(ys) + max(ys)) // 2)
PY
)
if [ "$IX" = x ]; then
    check "the panel draws an icon for it" FAIL "no change in the panel"
    exit 1
fi
check "the panel draws an icon for it" ok "around $IX,$IY"

mkfifo "$T/ptr"
"$BIN/examples/kwptr" <"$T/ptr" >"$T/ptr.log" 2>&1 &
PIDS+=($!)
exec 7>"$T/ptr"
printf '%s\n' "move $IX $IY" "sleep 300" "press 1" "release 1" >&7
tray_click() { grep -A5 'member=Click' "$T/bus.log" | grep -q 'boolean true'; }
if wait_for 5 grep -q 'member=Activate' "$T/bus.log" && wait_for 5 tray_click; then
    check "a left click on the icon: Activate, Click with from_tray" ok
else
    check "a left click on the icon: Activate, Click with from_tray" FAIL "$(grep -o 'member=[A-Za-z]*' "$T/bus.log" | sort -u | tr '\n' ' ')"
fi
printf '%s\n' "sleep 500" "press 2" "release 2" >&7
if wait_for 5 grep -q 'member=GetLayout' "$T/bus.log"; then
    check "a right click on the icon: Plasma reads the dbusmenu (GetLayout)" ok
    opened() { grep -A2 'member=Event' "$T/bus.log" | grep -q '"opened"'; }
    if wait_for 5 opened; then
        check "Plasma opens the menu (dbusmenu Event opened)" ok
    else
        check "Plasma opens the menu (dbusmenu Event opened)" FAIL
    fi
    # Not verified here: the menu does not show in KWin's screenshot of this session.
    sleep 2
    shot menu
    echo "  note the drawn menu is not checked (menu.ppm; it does not show in this session)"
else
    check "a right click on the icon: Plasma reads the dbusmenu (GetLayout)" FAIL "$(grep -o 'member=[A-Za-z]*' "$T/bus.log" | sort -u | tr '\n' ' ')"
fi
[ "$FAILS" = 0 ] && echo "plasma-check: all checks passed" || echo "plasma-check: $FAILS check(s) failed"
exit $((FAILS > 0))
