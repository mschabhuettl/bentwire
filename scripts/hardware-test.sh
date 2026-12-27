#!/bin/bash
# bentwire hardware test (docs/hardware-test.md): a guided run of about 20 minutes on a
# real desktop. Each step does one thing and asks one question, answered with one key:
# y (saw it), n (did not), s (skipped). Where the daemon can tell by itself (a click, a
# drag, the tray) it waits for that first. At the end it writes one report file with the
# doctor output, the answers and the daemon log of the run, without private data.
#
# usage: scripts/hardware-test.sh [--out FILE] [--from STEP] [--only STEP[,STEP...]]
#   --out FILE   report file (default ./bentwire-hardware-test-DATE.txt)
#   --from STEP  start at step STEP (e.g. tray), to repeat a part
#   --only STEPS run only these steps (e.g. mouse,drag for issue #4)
# Uses the installed bentwire and bentwired from PATH (BENTWIRE_BIN=DIR uses DIR instead).
# The daemon is restarted for the run with a log; a running systemd unit is stopped for
# the run and started again at the end.
# Answers come from the keyboard, or one per line from stdin when stdin is not a
# terminal (tests). BENTWIRE_HWTEST_WAIT: seconds to wait for a click or drag (default 60).
set -uo pipefail

OUT=
FROM=
ONLY=
while [ $# -gt 0 ]; do
    case "$1" in
    --out) OUT=$2; shift 2 ;;
    --from) FROM=$2; shift 2 ;;
    --only) ONLY=$2; shift 2 ;;
    -h | --help) sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument $1"; exit 2 ;;
    esac
done
OUT=${OUT:-bentwire-hardware-test-$(date +%Y%m%d-%H%M).txt}
WAIT=${BENTWIRE_HWTEST_WAIT:-60}
if [ -n "${BENTWIRE_BIN:-}" ]; then
    BW=$BENTWIRE_BIN/bentwire BWD=$BENTWIRE_BIN/bentwired
else
    BW=$(command -v bentwire) BWD=$(command -v bentwired)
fi
[ -x "${BW:-}" ] && [ -x "${BWD:-}" ] || { echo "bentwire and bentwired must be installed (on PATH)"; exit 1; }
BW=$(realpath "$BW") BWD=$(realpath "$BWD")
export BENTWIRE_CLI=$BW # the hooks call this one, also after a cd
W=$(mktemp -d)
trap 'rm -rf "${W:?}"' EXIT

TTY=0
[ -t 0 ] && TTY=1
ask() { # ask <question>: prints y, n or s
    local k
    while true; do
        printf '\n  >> %s [y/n/s] ' "$1" >&2
        if [ "$TTY" = 1 ]; then read -rsn1 k; else read -r k || k=s; fi
        k=${k:0:1}
        case "$k" in
        y | Y) echo >&2 "yes"; echo y; return ;;
        n | N) echo >&2 "no"; echo n; return ;;
        s | S) echo >&2 "skipped"; echo s; return ;;
        esac
    done
}
pause() { # pause <instruction>: wait for Enter (or a line on stdin)
    printf '\n  %s\n  (Enter to continue) ' "$1" >&2
    read -r _ || true
}
ANSWERS=()
record() { # record <step> <question> <answer y|n|s> [note]
    local a
    case "$3" in y) a="saw it" ;; n) a="did NOT" ;; *) a="skipped" ;; esac
    ANSWERS+=("$(printf '%-12s %-8s %s%s' "$1" "$a" "$2" "${4:+ ($4)}")")
}
step() { # step <id> <title>: false when before --from or not in --only
    if [ -n "$FROM" ]; then
        [ "$1" = "$FROM" ] || [ "${1%%-*}" = "$FROM" ] && FROM= || return 1
    fi
    if [ -n "$ONLY" ]; then
        case ",$ONLY," in *",${1%%-*},"*) ;; *) return 1 ;; esac
    fi
    printf '\n== %s: %s\n' "$1" "$2" >&2
}
# wait_signal <member> [first argument line] : waits up to WAIT s for that signal in the
# monitor log since the mark (with that first argument, e.g. 'uint32 4').
mark() { MARK=$(wc -l <"$W/signals.log"); }
wait_signal() {
    local i
    for i in $(seq $((WAIT * 4))); do
        if tail -n +"$((MARK + 1))" "$W/signals.log" | grep -A1 "member=$1" | grep -q -- "${2:-member=$1}"; then return 0; fi
        sleep 0.25
    done
    return 1
}
scrub() { # home as ~, user and host names replaced
    local host
    host=$(cat /proc/sys/kernel/hostname 2>/dev/null || hostname)
    sed -E -e "s#${HOME%/}#~#g" \
        -e "s/(^|[^[:alnum:]_-])${USER:-nouser}([^[:alnum:]_-]|$)/\1<user>\2/g" \
        -e "s/(^|[^[:alnum:]_-])${host:-nohost}([^[:alnum:]_-]|$)/\1<host>\2/g"
}

echo "bentwire hardware test: about 20 minutes. Answer each question with y (saw it),"
echo "n (did not) or s (skip). The report goes to $OUT."

# --- doctor and the daemon run -----------------------------------------------------------
"$BW" doctor >"$W/doctor.txt" 2>&1
"$BW" doctor --json >"$W/doctor.json" 2>/dev/null
cat "$W/doctor.txt" >&2
UNIT=0
if systemctl --user is-active -q bentwired 2>/dev/null; then
    UNIT=1
    systemctl --user stop bentwired
fi
"$BW" quit >/dev/null 2>&1 || true
for _ in $(seq 20); do busctl --user status org.bentwire.Agent >/dev/null 2>&1 || break; sleep 0.25; done
dbus-monitor --session "type='signal',interface='org.bentwire.Character1'" >"$W/signals.log" 2>/dev/null &
MON=$!
RUST_LOG=${RUST_LOG:-info} "$BWD" ${BENTWIRE_HWTEST_DAEMON_ARGS:-} >"$W/bentwired.log" 2>&1 &
DAEMON=$!
for _ in $(seq 40); do busctl --user status org.bentwire.Agent >/dev/null 2>&1 && break; sleep 0.25; done
finish() {
    kill "$MON" 2>/dev/null
    "$BW" quit >/dev/null 2>&1
    wait "$DAEMON" 2>/dev/null
    [ "$UNIT" = 1 ] && systemctl --user start bentwired
}
trap 'finish; rm -rf "${W:?}"' EXIT
B() { timeout 120 "$BW" "$@" >/dev/null 2>>"$W/cli.log"; }
NOUT=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["probe"]["wayland"].get("outputs", [])))' "$W/doctor.json" 2>/dev/null || echo 0)

# Without the compositor step (--only, --from) the later steps still need Wire shown.
case "$FROM,$ONLY," in ,, | compositor* | *,compositor,*) ;; *) B select wire; B show --wait ;; esac

# --- compositor ------------------------------------------------------------------------
if step compositor "the character appears"; then
    B select wire
    B show --wait
    record compositor "Wire appeared at the bottom right of the main screen" "$(ask "Do you see Wire (a bent piece of wire) at the bottom right of your main screen?")"
    B say "It looks like you are testing bentwire on real hardware." --wait &
    p=$!
    record compositor-2 "word balloon with text next to the character" "$(ask "A word balloon with text appeared next to it, fully readable?")"
    wait "$p"
    echo "  Click one of the two buttons in the yellow balloon." >&2
    timeout $((WAIT * 2)) "$BW" ask "Is this balloon fully visible?" --heading "Office balloon" --button "Looks good" --button "Broken" >"$W/ask.out" 2>/dev/null
    case "$(head -1 "$W/ask.out")" in
    button:1) record compositor-3 "Office balloon with two buttons, clicked" y "answered: Looks good" ;;
    button:2) record compositor-3 "Office balloon with two buttons, clicked" n "answered: Broken" ;;
    *) record compositor-3 "Office balloon with two buttons, clicked" s "no answer within $((WAIT * 2)) s"
       B stop --all ;;
    esac
fi

# --- mouse -----------------------------------------------------------------------------
if step mouse "clicks"; then
    mark
    echo "  Click once on the character (on its wire, not next to it)." >&2
    if wait_signal Click; then
        record mouse "a click on the character reaches bentwire" y "Click signal"
    else
        record mouse "a click on the character reaches bentwire" "$(ask "No click arrived. Did you click on the character?")" "no Click signal"
    fi
    record mouse-2 "a click on a transparent spot goes to the window below" "$(ask "Click on an empty spot inside the character's box (between the wire): did the click reach the window below it?")"
fi

# --- drag and menu ---------------------------------------------------------------------
if step drag "drag and menu"; then
    mark
    echo "  Drag the character with the left button to another place on this screen." >&2
    if wait_signal DragComplete; then
        record drag "drag arrives (DragComplete)" y
    else
        record drag "drag arrives (DragComplete)" n "no DragComplete within $WAIT s"
    fi
    record drag-2 "the character stayed under the pointer, no jitter or lag" "$(ask "Did the character stay under the pointer during the drag, without jitter or lag?")"
    B scale 1
    echo "  Right-click the character, open Size and choose 2x." >&2
    ok=n
    for _ in $(seq $((WAIT * 2))); do [ "$("$BW" scale 2>/dev/null)" = 2 ] && ok=y && break; sleep 0.5; done
    record drag-3 "right-click menu, Size > 2x chosen" "$ok" "$([ $ok = y ] && echo "scale is 2" || echo "scale did not change")"
    record drag-4 "menu opened at the pointer and closed after the choice" "$(ask "Did the menu open where you clicked and close after you chose 2x?")"
    record drag-5 "an outside click closes the menu" "$(ask "Right-click the character again, then click somewhere else: did the menu close?")"
    B scale 1
fi

# --- tray ------------------------------------------------------------------------------
if step tray "tray icon"; then
    record tray "bentwire's icon in the system tray" "$(ask "Is there a bentwire icon (the character's face) in the system tray?")"
    mark
    echo "  Left-click the tray icon." >&2
    if wait_signal Click; then
        record tray-2 "tray left click reaches bentwire" y "Click signal"
    else
        record tray-2 "tray left click reaches bentwire" n "no Click within $WAIT s"
    fi
    mark
    echo "  Right-click the tray icon and choose Hide." >&2
    if wait_signal Hidden; then
        record tray-3 "tray menu: Hide" y "Hidden signal"
    else
        record tray-3 "tray menu: Hide" n "no Hidden within $WAIT s"
    fi
    mark
    echo "  Right-click the tray icon again and choose Show." >&2
    if wait_signal Shown; then
        record tray-4 "tray menu: Show" y "Shown signal"
    else
        record tray-4 "tray menu: Show" n "no Shown within $WAIT s"
        B show --wait
    fi
    mark
    echo "  Middle-click the tray icon (if your panel passes middle clicks on)." >&2
    if wait_signal Click 'uint32 4$'; then
        record tray-5 "tray middle click reaches bentwire" y "Click signal, button 4"
    else
        record tray-5 "tray middle click reaches bentwire" n "no Click with button 4 within $WAIT s"
    fi
fi

# --- HiDPI and fractional scale --------------------------------------------------------
if step hidpi "HiDPI and fractional scale"; then
    grep -E '^[a-z]+ +output ' "$W/doctor.txt" >&2
    B select wire
    B moveto 300 300 --wait
    record hidpi "sharp at the current display scale" "$(ask "Is the character sharp (no blur, no jagged edges) at your display scale?")"
    B scale 2
    record hidpi-2 "bentwire scale 2: twice as large and still sharp" "$(ask "It is twice as large now: still sharp?")"
    B scale 1
    pause "If you can, set this screen's scale to 125 % or 150 % in the display settings now (or skip the next question)."
    "$BW" doctor >"$W/doctor-scaled.txt" 2>&1
    record hidpi-3 "fractional scale: same size on screen, sharp, still clickable" "$(ask "After the change: same size relative to the screen, sharp, and still clickable?")" \
        "$(grep -E '^[a-z]+ +output ' "$W/doctor-scaled.txt" | sed 's/  */ /g' | cut -d' ' -f3- | tr '\n' ';')"
    pause "Set the scale back if you like."
fi

# --- fullscreen and several screens ----------------------------------------------------
if step screens "fullscreen and several screens"; then
    echo "  Click once inside the yellow balloon, beside the text (not on a button), then press Tab and Enter." >&2
    timeout $((WAIT * 2)) "$BW" ask "Keyboard test: click here, then Tab and Enter." --heading "Office balloon" --button "First" --button "Second" >"$W/askkey.out" 2>/dev/null
    case "$(head -1 "$W/askkey.out")" in
    button:2) record screens-5 "the ask balloon takes the keyboard after a click" y "Tab and Enter chose Second" ;;
    button:1) record screens-5 "the ask balloon takes the keyboard after a click" n "First chosen: Tab did not arrive" ;;
    *) record screens-5 "the ask balloon takes the keyboard after a click" s "no answer within $((WAIT * 2)) s"
       B stop --all ;;
    esac
    pause "Open a window in fullscreen on the character's screen (a video, or F11 in a browser)."
    record screens "a fullscreen window covers the character" "$(ask "Is the character hidden behind the fullscreen window?")"
    pause "Leave fullscreen. Make a normal window cover the character's spot."
    record screens-2 "the character stays above normal windows" "$(ask "Is the character drawn above the normal window?")"
    if [ "$NOUT" -ge 2 ]; then
        record screens-3 "drag onto the other screen" "$(ask "Drag the character onto your other screen and back, also slowly along the edge between them, and let go at the edge: does it cross over, stay under the pointer and look right (size, sharpness) there?")"
        record screens-4 "turn off the other screen: the character comes back" "$(ask "With the character on the other screen, turn that screen off (or unplug it): does the character come back onto the remaining one?")"
    else
        record screens-3 "drag onto the other screen" s "one screen"
        record screens-4 "turn off the other screen: the character comes back" s "one screen"
    fi
fi

# --- sound and speech ------------------------------------------------------------------
if step sound "sound and speech"; then
    grep -E '^[a-z]+ +(sound|speech) ' "$W/doctor.txt" >&2
    B select quack
    B show --wait
    B play Alert --wait
    record sound "Quack's squeak on Alert" "$(ask "Did you hear a squeak?")"
    B say "Hello, this is bentwire speaking." --speak --wait
    record sound-2 "speech with moving mouth" "$(ask "Did you hear the sentence spoken and see the beak move?")"
    B select wire
    B show --wait
fi

# --- hooks -----------------------------------------------------------------------------
if step hooks "shell, git and Claude Code hooks"; then
    CL=
    here=$(cd "$(dirname "$0")" && pwd)
    for d in "${BENTWIRE_CLIENTS:-}" "$here/clients" "$here/../clients" /usr/share/bentwire/clients \
        /usr/local/share/bentwire/clients "$(dirname "$BW")/../share/bentwire/clients"; do
        [ -n "$d" ] && [ -f "$d/shell/bentwire.sh" ] && CL=$d && break
    done
    if [ -z "$CL" ]; then
        record hooks "client scripts found" n "no clients/ directory found"
    else
        printf '%s\n' ". '$CL/shell/bentwire.sh'" "make --bentwire-hardware-test" exit |
            HISTFILE=/dev/null bash --norc --noprofile -i >/dev/null 2>&1 || true
        record hooks "shell hook: a failed command" "$(ask "Did the character say 'It looks like your build failed.'?")"
        G=$W/gitrepo
        git init -q "$G" && git -C "$G" -c user.name=test -c user.email=test@example.invalid \
            -c core.hooksPath="$CL/git/hooks" commit -q --allow-empty -m "hardware test commit" >/dev/null 2>&1 || true
        record hooks-2 "git post-commit hook" "$(ask "Did the character say 'Committed: hardware test commit'?")"
        if [ -x "$CL/claude-code/bentwire-hook.sh" ]; then
            echo '{"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}' | "$CL/claude-code/bentwire-hook.sh" attention >/dev/null 2>&1 || true
            # The hook sends detached and holds this lock while it does: wait for it, so that
            # the next step's quit cannot cut the speech off.
            sleep 1
            flock -w 15 "${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/bentwire-claude-hook-$(id -u).run" true 2>/dev/null || true
            record hooks-3 "Claude Code Notification hook" "$(ask "Did the character say 'Claude needs your permission to use Bash'?")"
        fi
    fi
fi

# --- autostart -------------------------------------------------------------------------
if step autostart "start on demand and with the session"; then
    "$BW" quit >/dev/null 2>&1
    wait "$DAEMON" 2>/dev/null
    if timeout 30 "$BW" say "D-Bus started me." --wait >/dev/null 2>&1; then
        record autostart "D-Bus activation starts the daemon on the first command" "$(ask "Did the character appear and say 'D-Bus started me.'?")"
    else
        record autostart "D-Bus activation starts the daemon on the first command" n "bentwire say failed: $(timeout 5 "$BW" status 2>&1 | head -1)"
    fi
    "$BW" quit >/dev/null 2>&1
    en=$(systemctl --user is-enabled bentwired 2>/dev/null || echo "not installed")
    record autostart-2 "systemd user unit" s "bentwired.service: $en; check after the next login whether the character is there"
fi

# --- report ----------------------------------------------------------------------------
finish
trap 'rm -rf "${W:?}"' EXIT
{
    echo "bentwire hardware test report"
    echo "date: $(date -u +%Y-%m-%dT%H:%MZ)"
    echo "machine: $(uname -m), kernel $(uname -r), $(. /etc/os-release 2>/dev/null; echo "${PRETTY_NAME:-unknown OS}")"
    echo
    echo "== answers"
    printf '%s\n' "${ANSWERS[@]}"
    echo
    echo "== bentwire doctor"
    cat "$W/doctor.txt"
    [ -f "$W/doctor-scaled.txt" ] && { echo; echo "== bentwire doctor after the scale change"; cat "$W/doctor-scaled.txt"; }
    echo
    echo "== CLI errors"
    cat "$W/cli.log" 2>/dev/null
    echo
    echo "== daemon log of the run"
    cat "$W/bentwired.log"
} | scrub >"$OUT"
echo
echo "Report written to $OUT. Please attach it to the issues it concerns:"
echo "  #4 mouse, drag and menu   #5 tray   #7 HiDPI and fractional scale   #8 fullscreen and screens"
