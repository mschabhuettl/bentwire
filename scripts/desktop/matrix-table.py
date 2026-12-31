"""Markdown table of the compositor matrix: compositor by check, from the RESULT lines of
scripts/desktop/matrix.sh (TSV: RESULT, comp, version, check, result, detail).

usage: python3 -I matrix-table.py matrix.tsv
"""
import sys

CHECKS = ["start", "show", "screen", "balloon", "ask", "menu", "pointer click",
          "pointer drag", "pointer drag rel", "pointer drag abs again", "drag held end",
          "drag release frame", "real mouse drag", "real keyboard menu", "real keyboard ask",
          "scale 1.25",
          "scale 1.5", "scale 2", "scale 1",
          "two outputs", "move across", "hot-plug", "normal window", "fullscreen", "hide"]
CELL = {"ok": "ok", "FAIL": "**FAIL**", "NOT RUN": "-"}

rows, notes = {}, []
for line in open(sys.argv[1]):
    f = line.rstrip("\n").split("\t")
    if len(f) < 6 or f[0] != "RESULT":
        continue
    _, comp, version, check, result, detail = f[:6]
    r = rows.setdefault((comp, version), {})
    r[check] = CELL.get(result, result)
    if result in ("FAIL", "NOT RUN") and detail and check != "doctor":
        notes.append(f"- {comp} {version}, {check}: {result.lower()}, {detail}")

checks = [c for c in CHECKS if any(c in r for r in rows.values())]
print("| Compositor | " + " | ".join(checks) + " |")
print("|---|" + "---|" * len(checks))
for (comp, version), r in rows.items():
    print(f"| {comp} {version} | " + " | ".join(r.get(c, "-") for c in checks) + " |")
print()
print("`ok` passed, `-` not run, **FAIL** failed; fullscreen: `covers` means the fullscreen")
print("window is drawn over the character (the B-WL-3 expectation), `under` that the character")
print("stays above it. Why a check did not run or failed:")
print()
for n in notes:
    print(n)
