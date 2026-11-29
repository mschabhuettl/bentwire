#!/usr/bin/env bash
# Keeps the man pages in docs/man/ in step with the binaries' usage texts: every option
# (--name) a binary's --help lists must appear in its page and vice versa (--help itself
# may be documented); for bentwire also every command (the literal words of a usage line
# and of a COMMANDS entry).
#
# usage: scripts/man-check.sh BINDIR    (e.g. target/debug after cargo build --workspace)
set -euo pipefail
export LC_ALL=C
BINDIR=${1:?usage: man-check.sh BINDIR}
cd "$(dirname "$0")/.."
fail=0

# The literal words at the start of a line, up to the first argument: a placeholder
# (<x>, \fIx), an optional part ([) or an option (-).
lead() { sed -E 's/(\\fI|<|\[|-).*//; s/\\f[BRP]//g; s/ +/ /g; s/^ //; s/ $//'; }
# Unescaped page text.
plain() { sed -E 's/\\-/-/g; s/\\f[BIRP]//g' "$1"; }

compare() { # binary, kind, help set, page set
    local only
    if [ -z "$3" ] || [ -z "$4" ]; then
        echo "man-check: $1: no $2 found in --help or in the page (extractor broken?)"
        fail=1
        return
    fi
    only=$(comm -23 <(echo "$3") <(echo "$4"))
    [ -z "$only" ] || { echo "man-check: $1: $2 in --help but not in docs/man/$1.1:" $only; fail=1; }
    only=$(comm -13 <(echo "$3") <(echo "$4"))
    [ -z "$only" ] || { echo "man-check: $1: $2 in docs/man/$1.1 but not in --help:" $only; fail=1; }
}

for bin in bentwired bentwire bentwire-convert bentwire-notify bentwire-mqtt; do
    page=docs/man/$bin.1
    # bentwire-convert has no --help (usage on stderr, exit 2), bentwired prints to stderr.
    help=$("$BINDIR/$bin" --help 2>&1 || true)
    h=$(grep -oE -- '--[a-z][a-z0-9-]*' <<<"$help" | sort -u)
    m=$(plain "$page" | grep -oE -- '--[a-z][a-z0-9-]*' | grep -vx -- --help | sort -u || true)
    compare "$bin" options "$h" "$m"
    if [ "$bin" = bentwire ]; then
        h=$(grep -E '^  [a-z]' <<<"$help" | lead | sort -u)
        # Entries of the COMMANDS section, not of the indented option lists (.RS/.RE).
        m=$(awk '/^\.SH/ { on = ($2 == "COMMANDS") } /^\.RS/ { d++ } /^\.RE/ { d-- }
                 on && !d && prev == ".TP" { print } { prev = $0 }' "$page" | lead | sort -u)
        compare "$bin" commands "$h" "$m"
    fi
done
[ "$fail" = 0 ] && echo "man-check: 5 man pages match --help"
exit "$fail"
