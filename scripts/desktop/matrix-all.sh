#!/bin/bash
# The compositor matrix for every compositor, one after another (at most one daemon at a
# time), and its table for docs/desktop.md.
#
# usage: scripts/desktop/matrix-all.sh [--update-docs] [COMP...]
#   COMP default: sway kwin labwc wayfire niri cosmic river hyprland
#   --update-docs replaces the table between the matrix markers in docs/desktop.md.
# Builds the container image (scripts/desktop/Containerfile) when it is missing;
# BENTWIRE_MATRIX_REBUILD=1 rebuilds it (newer Arch packages). Results: matrix.tsv in the
# printed directory. Exit status 1 when a check failed.
set -uo pipefail
REPO=$(cd "$(dirname "$0")/../.." && pwd)
UPDATE=
[ "${1:-}" = --update-docs ] && UPDATE=1 && shift
COMPS=("$@")
[ ${#COMPS[@]} -eq 0 ] && COMPS=(sway kwin labwc wayfire niri cosmic river hyprland)
IMAGE=${BENTWIRE_MATRIX_IMAGE:-localhost/bw-compositors}
if [ -n "${BENTWIRE_MATRIX_REBUILD:-}" ] || ! podman image exists "$IMAGE"; then
    podman build --pull=always -t "$IMAGE" -f "$REPO/scripts/desktop/Containerfile" "$REPO/scripts/desktop" || exit 1
fi
OUT=$(mktemp -d)
echo "matrix-all: results in $OUT/matrix.tsv"
rc=0
for c in "${COMPS[@]}"; do
    BENTWIRE_MATRIX_OUT=$OUT/matrix.tsv "$REPO/scripts/desktop/matrix.sh" "$c" >"$OUT/$c.log" 2>&1
    r=$?
    echo "$c: exit $r ($(grep -c $'\tFAIL\t' "$OUT/$c.log") failed)"
    [ "$r" = 1 ] && rc=1
done
python3 -I "$REPO/scripts/desktop/matrix-table.py" "$OUT/matrix.tsv" >"$OUT/table.md"
cat "$OUT/table.md"
if [ -n "$UPDATE" ]; then
    python3 -I - "$REPO/docs/desktop.md" "$OUT/table.md" <<'PY'
import sys
doc, table = open(sys.argv[1]).read(), open(sys.argv[2]).read()
a, b = "<!-- matrix:begin -->\n", "<!-- matrix:end -->"
i, j = doc.index(a) + len(a), doc.index(b)
open(sys.argv[1], "w").write(doc[:i] + table + doc[j:])
PY
fi
exit $rc
