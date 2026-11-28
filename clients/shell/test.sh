#!/bin/bash
# Scripted test of the shell integration for bash and zsh.
#
# Starts `bentwired --headless` with characters/builtin under dbus-run-session, feeds
# command lines to an interactive bash and zsh that source clients/shell/bentwire.sh, and
# checks which CLI calls the integration made, that the daemon accepted them (request
# ids, a matching trace call line with method and args, RequestStart after Test1.Advance), that the prompt never waits for the
# CLI, and that nothing is sent when the daemon is not running.
#
# usage: clients/shell/test.sh        (needs: cargo build -p bentwired -p bentwire)
# Exit status 0 = all checks passed.
set -u
# shellcheck source=../testlib.sh
. "$(dirname "$0")/../testlib.sh"
bw_setup "$@"
INTEGRATION=$BW_REPO/clients/shell/bentwire.sh
export BENTWIRE_LONG_SECONDS=1

# session <shell> <command line>...: one interactive shell, one prompt per line
session() {
    local sh=$1
    shift
    case $sh in
        bash) printf '%s\n' ". $INTEGRATION" "$@" exit | bash --norc --noprofile -i >"$BW_DIR/$sh.out" 2>&1 ;;
        zsh) printf '%s\n' ". $INTEGRATION" "$@" exit | zsh -f -i >"$BW_DIR/$sh.out" 2>&1 ;;
    esac
}

bw_start_daemon
"$BW_BIN/bentwire" show >/dev/null
# For "slow Processing call": the fake CLI holds back "play Processing" until the end of
# the command has either sent its stop (the ordering bug) or is waiting for the send lock
# (a blocked flock on the lock file in /proc/locks); the command itself runs until that
# Processing call has started. Events, not sleeps, so a slow runner cannot change the
# outcome; the 10 s bounds only keep a broken run from hanging.
cat >"$BW_DIR/delay" <<EOF
#!/bin/bash
if [ "\$*" = "play Processing" ]; then
    : >"$BW_DIR/processing.started"
    for _ in \$(seq 100); do
        grep -q '^stop --all' "$BW_LOG" && break
        ino=\$(stat -c %i "\$XDG_RUNTIME_DIR"/bentwire-shell-*.lock 2>/dev/null | paste -sd'|') &&
            grep -Eq "^[0-9]+: -> FLOCK .*:(\$ino) " /proc/locks && break
        sleep 0.1
    done
fi
exec "$BENTWIRE_CLI" "\$@"
EOF
cat >"$BW_DIR/longcmd" <<EOF
#!/bin/sh
for _ in \$(seq 100); do [ -e "$BW_DIR/processing.started" ] && exit 0; sleep 0.1; done
exit 1
EOF
# the integration's "timeout 3" would cut the held-back call short: a pass-through
mkdir "$BW_DIR/notimeout"
printf '#!/bin/sh\nshift\nexec "$@"\n' >"$BW_DIR/notimeout/timeout"
chmod +x "$BW_DIR/delay" "$BW_DIR/longcmd" "$BW_DIR/notimeout/timeout"
calls_at_least() { [ "$(wc -l <"$BW_LOG")" -ge "$1" ]; }

for sh in bash zsh; do
    command -v $sh >/dev/null || { echo "  skip $sh (not installed)"; continue; }
    echo "$sh: failed commands"
    : >"$BW_LOG"
    session $sh false 'cargo() { return 101; }' 'cargo build' '(exit 130)' \
        'BENTWIRE_SHELL_OFF=1' false 'unset BENTWIRE_SHELL_OFF' true
    bw_wait 10 bw_has '^say ' 2
    sleep 1.5 # let stray timers fire (they must not send anything)
    bw_check "failure animation twice" bw_has '^play GetAttention$' 2
    bw_check "generic failure text" bw_has '^say It looks like that command failed \(exit status 1\)\.$'
    bw_check "build failure text" bw_has '^say It looks like your build failed\.$'
    bw_check "nothing for Ctrl-C, opt-out or success" test "$(wc -l <"$BW_LOG")" -eq 4
    bw_check "no Processing for short commands" test "$(bw_count '^play Processing')" -eq 0
    bw_check "daemon received each call (method, args, id)" bw_received '.'

    echo "$sh: long-running command"
    : >"$BW_LOG"
    session $sh 'sleep 2.5' 'BENTWIRE_SHELL_IGNORE=sleep' 'sleep 2.5'
    bw_wait 10 bw_has '^say Done'
    sleep 1.5
    bw_check "Processing while running" bw_has '^play Processing$'
    bw_check "stopped when done" bw_has '^stop --all$'
    bw_check "Congratulate when done" bw_has '^play Congratulate$'
    bw_check "done text" bw_has '^say Done after [0-9]+ s: sleep$'
    bw_check "ignored command not watched" test "$(bw_count '^play Processing')" -eq 1
    bw_check "call order" test "$(cut -f1 "$BW_LOG" | cut -d' ' -f1-2 | tr '\n' '|')" = \
        "play Processing|stop --all|play Congratulate|say Done|"
    bw_check "daemon received each call (method, args, id)" bw_received '.'
    bw_advance 5000
    bw_check "daemon started Congratulate and the done text" bw_started '^(play Congratulate|say Done)'

    echo "$sh: long-running command ended by Ctrl-C (status 130)"
    : >"$BW_LOG"
    session $sh 'sleep 2.5; (exit 130)'
    bw_wait 10 bw_has '^stop --all$'
    sleep 1.5
    bw_check "Processing, then only stop (no success)" test "$(cut -f1 "$BW_LOG" | tr '\n' '|')" = \
        "play Processing|stop --all|"
    bw_check "daemon received each call (method, args, id)" bw_received '.'

    # The Processing call of the timer and the calls at the end of the command run
    # detached; a slow Processing call must still reach the daemon before the stop.
    echo "$sh: slow Processing call, command ends meanwhile"
    : >"$BW_LOG"
    rm -f "$BW_DIR/processing.started"
    PATH=$BW_DIR/notimeout:$PATH BENTWIRE_CLI=$BW_DIR/delay session $sh "$BW_DIR/longcmd"
    bw_wait 30 calls_at_least 4
    bw_check "client order Processing, stop, Congratulate, Done" \
        test "$(cut -f1 "$BW_LOG" | cut -d' ' -f1-2 | tr '\n' '|')" = "play Processing|stop --all|play Congratulate|say Done|"
    bw_check "daemon received them in that order" \
        test "$(jq -r 'select(.type == "call") | .method' "$BW_TRACE" | tail -4 | tr '\n' ' ')" = "Play StopAll Play Speak "
done

# nf_session <shell> <prev> <command line>...: like session, with the not-found handler
# opted in, the integration sourced twice, and with prev=1 an earlier handler defined first
# (prev=2: the same handler autoloaded from $fpath, zsh only)
nf_session() {
    local sh=$1 prev=$2 name=command_not_found_handle lines=()
    shift 2
    [ "$sh" = zsh ] && name=command_not_found_handler
    [ "$prev" = 1 ] && lines+=("$name() { echo \"previous handler: \$1\"; return 127; }")
    if [ "$prev" = 2 ]; then
        mkdir -p "$BW_DIR/fpath"
        printf '%s\n' 'echo "previous handler: $1"' 'return 127' >"$BW_DIR/fpath/$name"
        lines+=("fpath=($BW_DIR/fpath \$fpath)" "autoload -Uz $name")
    fi
    lines+=("export BENTWIRE_SHELL_NOT_FOUND=1" ". $INTEGRATION" ". $INTEGRATION" "$@" exit)
    case $sh in
        bash) printf '%s\n' "${lines[@]}" | bash --norc --noprofile -i >"$BW_DIR/$sh.out" 2>&1 ;;
        zsh) printf '%s\n' "${lines[@]}" | zsh -f -i >"$BW_DIR/$sh.out" 2>&1 ;;
    esac
}
nf_say() { printf '^say I can'"'"'t find the command "%s"\\.$' "$1"; }

for sh in bash zsh; do
    command -v $sh >/dev/null || continue
    echo "$sh: command not found (BENTWIRE_SHELL_NOT_FOUND=1)"
    : >"$BW_LOG"
    nf_session $sh 0 'nosuch_bw_a arg; echo "rc=$?"' nosuch_bw_b \
        'BENTWIRE_SHELL_OFF=1' 'nosuch_bw_c; echo "rc=$?"' 'unset BENTWIRE_SHELL_OFF' '(exit 127)'
    bw_wait 10 bw_has '^say It looks like' 1
    sleep 1
    bw_check "Searching for each miss" test "$(bw_count '^play Searching$')" -eq 2
    bw_check "says which command is missing" bw_has "$(nf_say nosuch_bw_a)"
    bw_check "once per miss, no failure text for the handled 127" bw_has "$(nf_say nosuch_bw_b)"
    bw_check "an exit status 127 of its own is still a failure" \
        bw_has '^say It looks like that command failed \(exit status 127\)\.$'
    bw_check "nothing else (opt-out: no call)" test "$(wc -l <"$BW_LOG")" -eq 6
    bw_check "daemon received each call (method, args, id)" bw_received '.'
    bw_check "status 127 with and without opt-out" test "$(grep -c '^rc=127$' "$BW_DIR/$sh.out")" -eq 2
    bw_check "the shell's usual message" \
        grep -Eq 'command not found: nosuch_bw_c|nosuch_bw_c: command not found' "$BW_DIR/$sh.out"

    echo "$sh: command not found chains to an earlier handler"
    : >"$BW_LOG"
    nf_session $sh 1 'nosuch_bw_d; echo "rc=$?"'
    bw_wait 10 bw_has "$(nf_say nosuch_bw_d)"
    sleep 1
    bw_check "says which command is missing" bw_has "$(nf_say nosuch_bw_d)"
    bw_check "said once (sourced twice, no self-chaining)" test "$(wc -l <"$BW_LOG")" -eq 2
    bw_check "the earlier handler ran" grep -q 'previous handler: nosuch_bw_d$' "$BW_DIR/$sh.out"
    bw_check "its status is kept" grep -q '^rc=127$' "$BW_DIR/$sh.out"
    bw_check "no message of our own" bash -c "! grep -q 'command not found' '$BW_DIR/$sh.out'"
done

if command -v zsh >/dev/null; then
    echo "zsh: command not found chains to an autoloaded earlier handler"
    : >"$BW_LOG"
    nf_session zsh 2 'nosuch_bw_e; echo "rc=$?"'
    bw_wait 10 bw_has "$(nf_say nosuch_bw_e)"
    bw_check "says which command is missing" bw_has "$(nf_say nosuch_bw_e)"
    bw_check "the earlier handler ran" grep -q 'previous handler: nosuch_bw_e$' "$BW_DIR/zsh.out"
    bw_check "its status is kept" grep -q '^rc=127$' "$BW_DIR/zsh.out"
fi

echo "bash: the user's PROMPT_COMMAND still sees the exit status"
printf '%s\n' "PROMPT_COMMAND='echo rc=\$? >>$BW_DIR/pc.log'" ". $INTEGRATION" true false '(exit 7)' exit |
    bash --norc --noprofile -i >"$BW_DIR/pc.out" 2>&1
bw_check "statuses 0, 1, 7 reach the existing PROMPT_COMMAND" \
    test "$(tail -3 "$BW_DIR/pc.log" | tr '\n' ' ')" = "rc=0 rc=1 rc=7 "

echo "prompt never waits for the CLI"
cat >"$BW_DIR/slow" <<'EOF'
#!/bin/sh
sleep 5
EOF
chmod +x "$BW_DIR/slow"
# Compared with the same session and a CLI that returns at once, so machine load does
# not matter: a waiting prompt would add at least 5 s.
elapsed_ms() { # <cli> <shell>
    local start
    start=$(date +%s%N)
    BENTWIRE_CLI=$1 session "$2" false false false 'sleep 1.5'
    echo $((($(date +%s%N) - start) / 1000000))
}
for sh in bash zsh; do
    command -v $sh >/dev/null || continue
    base=$(elapsed_ms true $sh)
    ms=$(elapsed_ms "$BW_DIR/slow" $sh)
    bw_check "$sh: 4 prompts with a 5 s CLI took ${ms} ms, ${base} ms with an instant one (< +2000)" \
        test "$ms" -lt $((base + 2000))
done

echo "silent without a daemon"
bw_stop_daemon
: >"$BW_LOG"
for sh in bash zsh; do
    command -v $sh >/dev/null || continue
    session $sh false 'sleep 1.5'
done
sleep 2
bw_check "no CLI call when bentwired is not running" bw_none
bw_finish
