#!/usr/bin/env bash
# Daemon memory across character switches: one headless bentwired selects the smallest
# character of the classics pack and notes its resident size, then selects every character
# of the pack in turn, twice (first round with a cold sheet cache, B-CHAR-7), then the
# smallest one again. Characters no longer in use are dropped (B-CHAR-8) and their memory
# goes back to the system, so the resident size at the end must be within 40 MB of the
# first. Prints the sizes and per round the highest VmHWM of one selection. Needs
# dbus-run-session, busctl and the pack (BENTWIRE_CLASSICS, default ../bentwire-classics);
# without it "NOT RUN", exit 77.
#
# usage: scripts/memory-check.sh [BIN_DIR]    (default target/debug)
set -euo pipefail
REPO=$(cd "$(dirname "$0")/.." && pwd)
BIN=$(cd "${1:-$REPO/target/debug}" && pwd)
PACK=${BENTWIRE_CLASSICS:-$REPO/../bentwire-classics}
if ! ls "$PACK"/*.bwc >/dev/null 2>&1; then
    echo "NOT RUN: no classics pack at $PACK (BENTWIRE_CLASSICS)"
    exit 77
fi
PACK=$(cd "$PACK" && pwd)
if [ -z "${BENTWIRE_MEMORY_INNER:-}" ]; then
    export BENTWIRE_MEMORY_INNER=1
    exec dbus-run-session -- "$0" "$BIN"
fi
T=$(mktemp -d)
P=
cleanup() {
    [ -n "$P" ] && kill "$P" 2>/dev/null && wait "$P" 2>/dev/null
    rm -rf "${T:?}"
}
trap cleanup EXIT
export XDG_CONFIG_HOME=$T/cfg XDG_STATE_HOME=$T/state XDG_CACHE_HOME=$T/cache XDG_DATA_HOME=$T/data
kb() { # kb VmRSS|VmHWM: the value in kB; fails when there is none
    local v
    v=$(sed -n "s/^$1:[[:space:]]*\([0-9]*\) kB/\1/p" "/proc/$P/status")
    [ -n "$v" ] || { echo "FAIL: no $1 for pid $P" >&2; return 1; }
    echo "$v"
}
select_id() { timeout 60 "$BIN/bentwire" select "$1" >/dev/null || { echo "FAIL: select $1"; exit 1; }; }
settled_rss() { # VmRSS once the sheet cache writes are done
    # The cache (512 MB) holds only part of the pack, so the second round decodes again;
    # a background write keeps its sheet until the file is written: wait until there is
    # no temp file for 1 s (at most 30 s, else fail).
    local quiet=0
    for _ in $(seq 60); do
        if [ -z "$(find "$XDG_CACHE_HOME" -name '*.tmp' 2>/dev/null)" ]; then
            quiet=$((quiet + 1))
            [ "$quiet" -ge 2 ] && { kb VmRSS; return; }
        else
            quiet=0
        fi
        sleep 0.5
    done
    echo "FAIL: sheet cache writes still running after 30 s" >&2
    return 1
}
"$BIN/bentwired" --headless --no-audio --no-tray --characters "$PACK" >"$T/bentwired.log" 2>&1 &
P=$!
for _ in $(seq 100); do busctl --user status org.bentwire.Agent >/dev/null 2>&1 && break; sleep 0.1; done
ids=$(find "$PACK" -maxdepth 1 -name '*.bwc' -printf '%f\n' | sed 's/\.bwc$//' | sort)
# The two smallest; the character in use stays loaded until the next one is (B-CHAR-8),
# so both measurements come after the same pair.
by_size=$(find "$PACK" -maxdepth 1 -name '*.bwc' -printf '%s %f\n' | sort -n | sed 's/^[0-9]* //; s/\.bwc$//')
small=$(sed -n 1p <<<"$by_size") small2=$(sed -n 2p <<<"$by_size")
select_id "$small2"
select_id "$small"
first=$(settled_rss) || exit 1
echo "$small first: VmRSS $first kB"
for round in 1 2; do
    peak=0 at=
    for c in $ids; do
        echo 5 >"/proc/$P/clear_refs" # resets VmHWM to the current size
        select_id "$c"
        h=$(kb VmHWM) || exit 1
        [ "$h" -gt "$peak" ] && peak=$h at=$c
    done
    r=$(settled_rss) || exit 1
    echo "round $round: VmRSS $r kB, highest VmHWM $peak kB (selecting $at)"
done
select_id "$small2"
select_id "$small"
last=$(settled_rss) || exit 1
echo "$small again: VmRSS $last kB"
if [ "$last" -gt $((first + 40960)) ]; then
    echo "FAIL: $((last - first)) kB more than before the switches"
    exit 1
fi
echo "ok"
