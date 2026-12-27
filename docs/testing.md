# Testing

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Plain `cargo test` uses only synthetic characters and the bundled font. It includes the
renderer's golden images (`crates/bentwire-render/tests/golden`; regenerate with
`BENTWIRE_BLESS=1`) and the D-Bus end-to-end tests on a private bus
(`cargo test -p bentwired --test e2e`).

Real-data tests compare against the original files and the reference oracle. The files
are not public, so CI does not run these tests. They need `BENTWIRE_SOURCES` (one or more
directories, colon-separated, with your own copies of the original character files and
DLLs, in any layout; files are found by file name and checked by SHA-256 against
`docs/sources.md`), `BENTWIRE_REFERENCE` (a directory with the Python reference parsers
and prototype used as test oracle, not public) and the classics pack in `BENTWIRE_CLASSICS`
(default `../bentwire-classics`, a checkout of
[bentwire-classics](https://github.com/mschabhuettl/bentwire-classics) next to this one):

```sh
scripts/oracle-check.sh
```

The script builds a temporary `characters/` directory with `builtin` and `classics` and sets
`BENTWIRE_PACKS` to it, for the test that loads every character of every pack in the daemon.
Extra arguments filter the tests: `scripts/oracle-check.sh library` runs only that test,
`scripts/oracle-check.sh oracle` the daemon's playback path against interpreter B and the
B-FB-2 table.

With a variable unset or the pack missing, an ignored test fails with "NOT RUN", and
`oracle-check.sh` prints "NOT RUN" and exits 77. They never count as passed.

The converter round trips run on `BENTWIRE_ORACLE_THREADS` threads (default: the CPUs, at
most 8), and their memory grows with them: `act_vector_round_trip_and_structure` peaks at
about 0.95 GiB with 2 threads, 1.5 GiB with 4 and above 2 GiB with 8 (measured for 0.16,
the same at v0.14.0). Under a memory cap of 2 GiB run it with `BENTWIRE_ORACLE_THREADS=4`.

Desktop scenario (show, play, say, ask answered over D-Bus, moveto, hide, with signal and
screen checks). It also needs `dbus-run-session`, `busctl`, `python3` (with
`python-gobject` for the tray checks), `sway` and `grim`, or `kwin_wayland`:

```sh
cargo build -p bentwired -p bentwire && cargo build -p bentwired --examples
scripts/desktop/scenario.sh sway     # headless sway, screenshots with grim
scripts/desktop/scenario.sh kwin     # kwin_wayland --virtual
```

Under sway the script also checks a real virtual pointer (click, click-through, drag,
menu grab), output scales 2 and 1.5, output hot-plug and the tray against a minimal
StatusNotifierItem watcher. Screenshots are taken with grim and checked by colour and
position. Under KWin, screenshots are not possible on the build machine: KWin's
ScreenShot2 needs an OpenGL render node, and the VM has none. The character's geometry
is therefore read through KWin scripting (`workspace.windowList()`), and balloons and
menu through the backend's own record (`Test1.Snapshot`). The scale and hot-plug steps
run under sway only.

Compositor matrix (docs/desktop.md, "Compositor matrix"): the scenario's core checks plus
scales 1.25 to 2, two outputs, normal and fullscreen windows, under each compositor; the
compositors that the host lacks run in a rootless podman container
(`scripts/desktop/Containerfile`):

```sh
cargo build -p bentwired -p bentwire && cargo build -p bentwired --examples
scripts/desktop/matrix.sh sway                 # one compositor (CI runs this one)
scripts/desktop/matrix-all.sh --update-docs    # all, and the table in docs/desktop.md
```

A check that cannot run reports NOT RUN with the reason, never ok.

Soak: `scripts/soak.sh [SECONDS]` runs bentwired on headless sway with idle animations
and a steady mix of say, play, ask (answered), speech, character, size and smooth
changes, hide and show, and reload, and samples CPU time, anonymous and file-backed
RSS, open file descriptors and threads every 30 s. After a warm-up (a quarter of the run,
at least 3 minutes) it fails when fds or threads rise by more than 2, anonymous RSS grows
by more than 2 MiB per hour or 16 MiB in all, file-backed RSS by more than 32 MiB, or CPU
use rises over the run (the script's header has the exact limits). CI runs 600 s; before
a release run 3 hours (`scripts/soak.sh 10800`) under the daemon lock.

Measured for 0.12 (release build, builtin characters, 3 hours, 6144 load steps, speech and
PulseAudio on): CPU 4.7 % of a core on average, the same in the first and last third;
anonymous RSS 44 to 45 MiB, falling to 36 MiB after about 75 minutes and flat from then;
file-backed RSS 240 to 278 MiB (pages of the 441 MiB sheet cache, which stays mapped at
470 MiB with libraries and fonts); 16 to 20 fds and 8 to 10 threads (sound and speech
streams come and go); the disk cache did not grow after the warm-up.

Hardware test script: `scripts/hardware-test-check.sh` runs `scripts/hardware-test.sh`
under headless sway with scripted answers and checks its report (docs/hardware-test.md).

Client tests (shell integration, Claude Code hooks, git hooks, systemd helper; need
`dbus-run-session`, `gdbus`, `jq`, `git`):

```sh
cargo build -p bentwired -p bentwire && clients/shell/test.sh && clients/claude-code/test.sh \
    && clients/git/test.sh && clients/systemd/test.sh
```

Parser fuzzing: `BENTWIRE_FUZZ_ROUNDS=40000 cargo test --release -p agent-formats --test
malformed` (default 1500 rounds per fixture).
