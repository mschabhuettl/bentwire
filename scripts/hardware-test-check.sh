#!/bin/bash
# Runs scripts/hardware-test.sh under headless sway with scripted answers and checks its
# report: every step in order, the answers, the doctor output, the daemon log, no home
# path, user or host name.
#
# usage: scripts/hardware-test-check.sh [BIN_DIR]   (default target/debug)
# Needs dbus-run-session, dbus-monitor, busctl, python3, sway.
set -euo pipefail
REPO=$(cd "$(dirname "$0")/.." && pwd)
BIN=$(cd "${1:-$REPO/target/debug}" && pwd)

if [ -z "${BENTWIRE_HWCHECK_INNER:-}" ]; then
    T=$(mktemp -d)
    echo "hardware-test-check: artefacts in $T"
    mkdir -m 0700 "$T/run"
    REAL_USER=${USER:-$(id -un)}
    export XDG_RUNTIME_DIR=$T/run HOME=$T/home XDG_CONFIG_HOME=$T/home/cfg
    export XDG_STATE_HOME=$T/home/state XDG_DATA_HOME=$T/home/data XDG_CACHE_HOME=$T/home/cache
    export XDG_DATA_DIRS=$T/nonexistent BENTWIRE_HWCHECK_INNER=1 HWCHECK_DIR=$T USER=$REAL_USER
    mkdir -p "$HOME"
    rc=0
    dbus-run-session -- "$0" "$@" || rc=$?
    [ "$rc" -eq 0 ] && [ -z "${BENTWIRE_SCENARIO_KEEP:-}" ] && rm -rf "${T:?}"
    exit "$rc"
fi

T=$HWCHECK_DIR
SWAY=
trap '[ -n "$SWAY" ] && kill "$SWAY" 2>/dev/null; wait 2>/dev/null || true' EXIT
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1
printf 'output HEADLESS-1 resolution 1280x720 position 0 0 scale 1.5\n' >"$T/sway.conf"
sway -c "$T/sway.conf" >"$T/sway.log" 2>&1 &
SWAY=$!
for _ in $(seq 100); do
    WAYLAND_DISPLAY=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'wayland-[0-9]' -printf '%f\n' | head -1)
    [ -n "$WAYLAND_DISPLAY" ] && break
    sleep 0.1
done
[ -n "$WAYLAND_DISPLAY" ] || { echo "sway did not start"; exit 1; }
export WAYLAND_DISPLAY
mkdir -p "$XDG_DATA_HOME/bentwire/characters" "$XDG_DATA_HOME/dbus-1/services"
ln -s "$REPO/characters/builtin" "$XDG_DATA_HOME/bentwire/characters/builtin"
# D-Bus activation for the autostart step.
printf '[D-BUS Service]\nName=org.bentwire.Agent\nExec=%s/bentwired\n' "$BIN" \
    >"$XDG_DATA_HOME/dbus-1/services/org.bentwire.Agent.service"
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null
dbus-update-activation-environment WAYLAND_DISPLAY XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME XDG_CACHE_HOME HOME

# The calls the hooks make, to check that they reached the daemon.
dbus-monitor --session "type='method_call',destination='org.bentwire.Agent'" >"$T/calls.log" 2>/dev/null &
MON=$!
# Every question and pause gets one line: y for all of them; the steps that wait for a
# click, drag or tray action time out after 2 s (nobody clicks here).
printf 'y\n%.0s' {1..100} | BENTWIRE_BIN=$BIN BENTWIRE_HWTEST_WAIT=2 BENTWIRE_HWTEST_DAEMON_ARGS=--no-tray \
    timeout 600 "$REPO/scripts/hardware-test.sh" --out "$T/report.txt" >"$T/run.log" 2>&1
kill "$MON" 2>/dev/null || true
R=$T/report.txt
fails=0
check() { # check <what> <command...>
    if "${@:2}"; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}
ids=$(sed -n '/^== answers/,/^$/p' "$R" | awk 'NR > 1 && NF {print $1}' | sed 's/-[0-9]*$//' | uniq | tr '\n' ' ')
check "steps in order: $ids" test "$ids" = "compositor mouse drag tray hidpi screens sound hooks autostart "
check "the character appeared (answer y)" grep -Eq '^compositor +saw it' "$R"
check "Office balloon: the click timed out" grep -Eq '^compositor-3 +skipped' "$R"
check "a click on the character: none (no pointer), then the answer" grep -Eq '^mouse +saw it .*no Click signal' "$R"
check "drag: no DragComplete" grep -Eq '^drag +did NOT .*no DragComplete' "$R"
check "menu: the scale did not change" grep -Eq '^drag-3 +did NOT .*scale did not change' "$R"
check "tray middle click: no Click" grep -Eq '^tray-5 +did NOT .*no Click with button 4' "$R"
check "ask balloon keyboard: no answer, skipped" grep -Eq '^screens-5 +skipped .*no answer' "$R"
check "one output: the screen steps skipped" grep -Eq '^screens-3 +skipped .*one screen' "$R"
check "hooks found the clients" grep -Eq '^hooks +saw it' "$R"
check "D-Bus activation started the daemon" grep -Eq '^autostart +saw it' "$R"
check "shell hook reached the daemon" grep -q 'It looks like your build failed' "$T/calls.log"
check "git hook reached the daemon" grep -q 'Committed: hardware test commit' "$T/calls.log"
check "Claude Code hook reached the daemon" grep -q 'Claude needs your permission to use Bash' "$T/calls.log"
check "doctor output" grep -Eq '^ok +layer-shell' "$R"
check "doctor after the scale change" grep -q '^== bentwire doctor after the scale change' "$R"
check "output with scale 1.5" grep -Eq 'output .*1\.5' "$R"
check "daemon log" grep -q '^== daemon log of the run' "$R"
check "daemon log has lines" test "$(sed -n '/^== daemon log of the run/,$p' "$R" | wc -l)" -gt 3
check "no home path" bash -c "! grep -qF '$HOME' '$R' && ! grep -qF '$HWCHECK_DIR' '$R'"
check "no user name" bash -c "! grep -qw '$USER' '$R'"
check "no host name" bash -c "! grep -qw '$(cat /proc/sys/kernel/hostname)' '$R'"
# --only runs just the steps named, after showing Wire (a stored hidden state would leave
# the steps without a character).
dbus-monitor --session "type='method_call',destination='org.bentwire.Agent'" >"$T/only-calls.log" 2>/dev/null &
MON=$!
printf 'y\n%.0s' {1..100} | BENTWIRE_BIN=$BIN BENTWIRE_HWTEST_WAIT=2 BENTWIRE_HWTEST_DAEMON_ARGS=--no-tray \
    timeout 600 "$REPO/scripts/hardware-test.sh" --only mouse,screens --out "$T/only.txt" >"$T/only.log" 2>&1
kill "$MON" 2>/dev/null || true
check "--only without the compositor step: Wire shown first" grep -q 'member=Show$' "$T/only-calls.log"
ids=$(sed -n '/^== answers/,/^$/p' "$T/only.txt" | awk 'NR > 1 && NF {print $1}' | sed 's/-[0-9]*$//' | uniq | tr '\n' ' ')
check "--only mouse,screens: just those steps: $ids" test "$ids" = "mouse screens "
if [ "$fails" -gt 0 ]; then
    echo "hardware-test-check: $fails check(s) failed; report and run log in $T"
    exit 1
fi
echo "hardware-test-check: all checks passed"
