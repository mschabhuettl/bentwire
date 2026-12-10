#!/bin/bash
# Soak test: bentwired on headless sway for a long time, with idle animations and a steady
# mix of say, play, ask, speech, character, size and smooth changes, hide and show, and
# reload. Samples CPU time, resident memory (anonymous and file-backed), open file
# descriptors and threads of the daemon, and fails on growth beyond the limits below.
#
# usage: scripts/soak.sh [SECONDS] [BIN_DIR]     (default 600 s, target/release: the CPU
# limit is for an optimised build)
# Needs dbus-run-session, busctl, python3, sway. Characters: characters/builtin (all 14).
# Sound goes to the session's PulseAudio socket when there is one (else ALSA, else none);
# speech needs libespeak-ng. The doctor output says what was available.
# BENTWIRE_SOAK_INTERVAL: seconds between samples (default 30).
# Output: samples.csv and soak.txt in the printed directory (kept on failure or with
# BENTWIRE_SCENARIO_KEEP=1); the last lines of soak.txt are the verdict.
#
# Before the clock starts, every character is shown once at every size with smooth edges
# on and off, so the caches are filled (the sheet cache moves from anonymous memory to
# mmapped files). Limits (measured on 0.12 runs, see docs/testing.md "Soak"), against the
# baseline, the first quarter of the run (at least 3 minutes):
#   - during the warm-up (empty sheet cache, so every sheet is decoded into anonymous
#     memory), anonymous RSS rises by at most 128 MiB: only characters in use stay
#     loaded (B-CHAR-8);
#   - fds and threads: never above the baseline maximum plus 2 (sound and speech open and
#     close streams; their threads come and go);
#   - anonymous RSS: the least-squares slope over the samples below 2 MiB per hour (runs
#     with at least an hour after the baseline; shorter ones are too noisy), and no
#     sample more than 16 MiB above the baseline maximum;
#   - the disk cache ($XDG_CACHE_HOME/bentwire) does not grow by more than 1 MiB (the
#     warm-up filled it);
#   - file-backed mappings (the mmapped sheet cache, libraries, fonts): their total size
#     stays below the cache size plus 64 MiB (a mapping leak maps the same files again).
#     File-backed RSS is reported only: it rises while the kernel faults in more pages of
#     those files and is bounded by them;
#   - CPU: below 25 % of one core on average, and the CPU per interval in the last third
#     not more than 1.5 times that of the first third after the baseline (plus 1 % of a core).
set -euo pipefail

DUR=${1:-600}
REPO=$(cd "$(dirname "$0")/.." && pwd)
BIN=${2:-$REPO/target/release}
INTERVAL=${BENTWIRE_SOAK_INTERVAL:-30}

if [ -z "${BENTWIRE_SOAK_INNER:-}" ]; then
    T=$(mktemp -d)
    echo "soak: ${DUR} s, artefacts in $T"
    mkdir -m 0700 "$T/run"
    host_pulse=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pulse/native
    [ -S "$host_pulse" ] && [ -z "${PULSE_SERVER:-}" ] && export PULSE_SERVER=unix:$host_pulse
    export XDG_RUNTIME_DIR=$T/run HOME=$T/home XDG_CONFIG_HOME=$T/home/cfg
    export XDG_STATE_HOME=$T/home/state XDG_DATA_HOME=$T/home/data XDG_CACHE_HOME=$T/home/cache
    export XDG_DATA_DIRS=$T/nonexistent BENTWIRE_SOAK_INNER=1 SOAK_DIR=$T
    mkdir -p "$HOME"
    rc=0
    dbus-run-session -- "$0" "$@" || rc=$?
    if [ "$rc" -eq 0 ] && [ -z "${BENTWIRE_SCENARIO_KEEP:-}" ]; then
        rm -rf "${T:?}"
    fi
    exit "$rc"
fi

T=$SOAK_DIR
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
}
trap cleanup EXIT
wait_for() { # wait_for <seconds> <command...>
    local n=$(($1 * 10))
    shift
    for _ in $(seq "$n"); do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; done
    return 1
}

export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1
printf 'output HEADLESS-1 resolution 1280x720 position 0 0\n' >"$T/sway.conf"
sway -c "$T/sway.conf" >"$T/compositor.log" 2>&1 &
PIDS+=($!)
wait_for 10 sh -c 'ls "$XDG_RUNTIME_DIR" | grep -Eq "^wayland-[0-9]+$"' || { echo "sway did not start"; exit 1; }
WAYLAND_DISPLAY=$(ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | head -1)
export WAYLAND_DISPLAY

mkdir -p "$XDG_DATA_HOME/bentwire/characters"
ln -s "$REPO/characters/builtin" "$XDG_DATA_HOME/bentwire/characters/builtin"
"$BIN/bentwire" doctor >"$T/doctor.txt" 2>&1 || true
"$BIN/bentwired" --test-interface --no-tray >"$T/bentwired.log" 2>&1 &
BW=$!
PIDS+=($BW)
wait_for 15 busctl --user status org.bentwire.Agent || { echo "bentwired did not start"; cat "$T/bentwired.log"; exit 1; }
B() { timeout 120 "$BIN/bentwire" "$@" >/dev/null 2>&1 || echo "$(date +%s) bentwire $* failed" >>"$T/errors.log"; }
SPEECH=0
grep -Eq '^ok +speech' "$T/doctor.txt" && SPEECH=1

mapfile -t CHARS < <("$BIN/bentwire" characters | cut -f1)
mapfile -t ANIMS < <(printf '%s\n' Wave Greet Congratulate Thinking Writing Searching Processing GetAttention Alert Explain Pleased Surprised)

snapshot_json() {
    busctl --user --json=short call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1 Snapshot |
        python3 -I -c 'import sys, json; print(json.load(sys.stdin)["data"][0])'
}
answer_ask() { # press the last button of the open Office balloon
    local xy=
    for _ in $(seq 50); do
        xy=$(snapshot_json | python3 -I -c '
import sys, json
b = json.load(sys.stdin)["office_balloon"]
if b and b["buttons"]:
    r = b["buttons"][-1]["rect"]
    print(r["x"] + r["w"] // 2, r["y"] + r["h"] // 2)' 2>/dev/null || true)
        [ -n "$xy" ] && break
        sleep 0.2
    done
    [ -n "$xy" ] || return 0
    # shellcheck disable=SC2086
    busctl --user call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1 Pointer suii press 1 $xy >/dev/null
    # shellcheck disable=SC2086
    busctl --user call org.bentwire.Agent /org/bentwire/Test org.bentwire.Test1 Pointer suii release 1 $xy >/dev/null
}

# One step of the load, by number: each kind comes round regularly, characters in turn.
step() {
    local n=$1 c=${CHARS[$(($1 / 11 % ${#CHARS[@]}))]}
    case $(($1 % 11)) in
    0) B select "$c"; B show --wait ;;
    1) B say "Step $n: it looks like you are testing for a long time." --wait ;;
    2) B play "${ANIMS[$((n % ${#ANIMS[@]}))]}" --wait ;;
    3) "$BIN/bentwire" ask "Step $n" --button Yes --button No >/dev/null 2>&1 &
       local a=$!
       answer_ask
       timeout 30 tail --pid=$a -f /dev/null || { kill $a 2>/dev/null; echo "$(date +%s) ask $n not answered" >>"$T/errors.log"; } ;;
    4) [ "$SPEECH" = 1 ] && B say "Speaking step $n." --speak --wait || B say "Step $n." --wait ;;
    5) B moveto $((100 + n * 37 % 900)) $((100 + n * 23 % 400)) --wait ;;
    6) B scale $((n / 11 % 4 + 1)) ;;
    7) B smooth "$([ $((n / 11 % 2)) = 0 ] && echo on || echo off)" ;;
    8) B hide --wait; B show --wait ;;
    9) timeout 60 busctl --user call org.bentwire.Agent /org/bentwire/Agent org.bentwire.Agent1 Reload >/dev/null 2>&1 ||
           echo "$(date +%s) reload failed" >>"$T/errors.log" ;;
    10) sleep 5 ;; # idle animations
    esac
}

CLK=$(getconf CLK_TCK)
sample() { # time, cpu seconds, rss anon kB, rss file kB, fds, threads, mapped file kB, cache kB
    local stat st
    stat=$(cat "/proc/$BW/stat") || return 1
    st=$(cat "/proc/$BW/status")
    printf '%s,%s,%s,%s,%s,%s,%s,%s\n' "$(($(date +%s) - START))" \
        "$(echo "$stat" | awk -v c="$CLK" '{sub(/.*\) /, ""); printf "%.2f", ($12 + $13) / c}')" \
        "$(echo "$st" | awk '/^RssAnon:/ {print $2}')" \
        "$(echo "$st" | awk '/^RssFile:/ {print $2}')" \
        "$(ls "/proc/$BW/fd" | wc -l)" \
        "$(echo "$st" | awk '/^Threads:/ {print $2}')" \
        "$(python3 -I -c '
import sys
n = 0
for l in open(sys.argv[1]):
    f = l.split()
    if len(f) > 5 and f[5].startswith("/") and not f[5].startswith("/memfd"):
        a, b = f[0].split("-")
        n += int(b, 16) - int(a, 16)
print(n // 1024)' "/proc/$BW/maps")" \
        "$(du -sk "$XDG_CACHE_HOME/bentwire" | cut -f1)"
}
W0=$(date +%s)
anon() { awk '/^RssAnon:/ {print $2}' "/proc/$BW/status"; }
A0=$(anon) APEAK=$A0
for c in "${CHARS[@]}"; do
    for z in 1 2 3 4; do
        for sm in on off; do B select "$c"; B scale "$z"; B smooth "$sm"; B show --wait; done
    done
    a=$(anon)
    [ "$a" -gt "$APEAK" ] && APEAK=$a
done
echo "warm-up: ${#CHARS[@]} characters at 4 sizes, smooth on and off, in $(($(date +%s) - W0)) s; anonymous RSS $((A0 / 1024)) MiB before, at most $((APEAK / 1024)) MiB during it (limit +128)" >"$T/warmup.txt"
echo "$A0 $APEAK" >"$T/warmup-anon"
B scale 1
echo "t,cpu_s,rss_anon_kb,rss_file_kb,fds,threads,map_file_kb,cache_kb" >"$T/samples.csv"
START=$(date +%s)
NEXT=0
n=0
while [ $(($(date +%s) - START)) -lt "$DUR" ]; do
    kill -0 "$BW" 2>/dev/null || { echo "bentwired died"; tail -20 "$T/bentwired.log"; exit 1; }
    if [ $(($(date +%s) - START)) -ge "$NEXT" ]; then
        # Quiescent point: no request running (the last step waited for its own).
        sample >>"$T/samples.csv"
        NEXT=$((NEXT + INTERVAL))
    fi
    step "$n"
    n=$((n + 1))
done
sample >>"$T/samples.csv"
kill -0 "$BW" 2>/dev/null || { echo "bentwired died"; exit 1; }
"$BIN/bentwire" quit >/dev/null 2>&1 || true
wait_for 10 sh -c "! kill -0 $BW" || true

{
    cat "$T/warmup.txt"
    echo "steps: $n in ${DUR} s; characters: ${#CHARS[@]}; speech: $SPEECH; sound: $(grep -E '^[a-z]+ +sound' "$T/doctor.txt" | sed 's/  */ /g')"
    echo "errors: $(cat "$T/errors.log" 2>/dev/null | wc -l)"
    grep -E 'panicked|ERROR' "$T/bentwired.log" | head -5 || true
    python3 -I - "$T/samples.csv" "$DUR" "$T/warmup-anon" <<'PY'
import csv, sys
rows = [{k: float(v) for k, v in r.items()} for r in csv.DictReader(open(sys.argv[1]))]
dur = float(sys.argv[2])
warm = max(180.0, dur / 4)
w = [r for r in rows if r["t"] <= warm]
a = [r for r in rows if r["t"] > warm]
fail = []
a0, apeak = (int(x) for x in open(sys.argv[3]).read().split())
if (apeak - a0) / 1024 > 128:
    # Visiting every character with an empty sheet cache must not keep them all (B-CHAR-8).
    fail.append("warmup_anon")
def mib(kb):
    return kb / 1024
print("samples: %d, baseline the first %d s (%d samples)" % (len(rows), warm, len(w)))
for r in rows[:: max(1, len(rows) // 12)] + rows[-1:]:
    print("  t=%5d s  cpu=%7.1f s  anon=%6.1f MiB  file=%6.1f MiB  fds=%3d  threads=%2d  mapped=%6.1f MiB  cache=%6.1f MiB"
          % (r["t"], r["cpu_s"], mib(r["rss_anon_kb"]), mib(r["rss_file_kb"]), r["fds"], r["threads"],
             mib(r["map_file_kb"]), mib(r["cache_kb"])))
if len(a) < 3 or not w:
    print("too few samples after the baseline; no verdict")
    sys.exit(1)
for k, slack in (("fds", 2), ("threads", 2)):
    top = max(r[k] for r in w)
    peak = max(r[k] for r in a)
    print("%s: baseline max %d, after %d (limit %d)" % (k, top, peak, top + slack))
    if peak > top + slack:
        fail.append(k)
n = len(a)
mx = sum(r["t"] for r in a) / n
my = sum(r["rss_anon_kb"] for r in a) / n
den = sum((r["t"] - mx) ** 2 for r in a)
slope = sum((r["t"] - mx) * (r["rss_anon_kb"] - my) for r in a) / den * 3600 / 1024 if den else 0
top = max(r["rss_anon_kb"] for r in w)
peak = max(r["rss_anon_kb"] for r in a)
print("anon RSS: slope %.2f MiB/h (limit 2), baseline max %.1f MiB, after %.1f MiB (limit +16)"
      % (slope, mib(top), mib(peak)))
span = a[-1]["t"] - a[0]["t"]
if (slope > 2 and span >= 3600) or mib(peak - top) > 16:
    fail.append("rss_anon")
print("file RSS: baseline max %.1f MiB, after %.1f MiB (reported only)"
      % (mib(max(r["rss_file_kb"] for r in w)), mib(max(r["rss_file_kb"] for r in a))))
top = max(r["cache_kb"] for r in w)
peak = max(r["cache_kb"] for r in a)
print("disk cache: baseline max %.1f MiB, after %.1f MiB (limit +1)" % (mib(top), mib(peak)))
if mib(peak - top) > 1:
    fail.append("cache")
over = max(r["map_file_kb"] - r["cache_kb"] for r in rows)
print("mapped files: up to %.1f MiB, at most %.1f MiB more than the cache (limit 64)"
      % (mib(max(r["map_file_kb"] for r in rows)), mib(over)))
if mib(over) > 64:
    fail.append("mapped")
cpu = rows[-1]["cpu_s"] / max(rows[-1]["t"], 1) * 100
third = max(1, n // 3)
def rate(s):
    return (s[-1]["cpu_s"] - s[0]["cpu_s"]) / max(s[-1]["t"] - s[0]["t"], 1) * 100
first, last = rate(a[:third + 1]), rate(a[-third - 1:])
print("CPU: %.1f %% of a core on average (limit 25); first third after the baseline %.1f %%, last third %.1f %% (limit %.1f %%)"
      % (cpu, first, last, first * 1.5 + 1))
if cpu > 25 or last > first * 1.5 + 1:
    fail.append("cpu")
print("verdict: " + ("FAIL " + ", ".join(fail) if fail else "ok"))
sys.exit(1 if fail else 0)
PY
} | tee "$T/soak.txt"
grep -q '^verdict: ok' "$T/soak.txt" && ! grep -q panicked "$T/bentwired.log"
