# Hardware test

bentwire is tested on headless and nested compositors (docs/desktop.md, "Compositor
matrix"), never on a real screen with a real mouse, a real tray and real speakers. The
hardware test is a guided run of about 20 minutes that checks exactly that and writes one
report for the open issues #4 (mouse, drag and menu), #5 (tray), #7 (HiDPI and fractional
scale) and #8 (fullscreen and several screens).

## Run it

Install bentwire first (a package, the AUR, or `cargo install` as in docs/desktop.md), so
that `bentwire` and `bentwired` are on `PATH`, then, in a terminal on the desktop to test:

```sh
scripts/hardware-test.sh            # from a checkout or the release tarball
```

From a package, the script is also in `/usr/share/bentwire/hardware-test.sh`.

The script stops a running daemon (also the systemd unit, which it starts again at the
end) and runs its own with a log. Each step does one thing on the screen and asks one
question; answer with one key:

- `y`: I saw it (or heard it)
- `n`: I did not
- `s`: skip (cannot check here, for example no second screen)

Where bentwire can tell by itself (a click on the character, a drag, the tray menu, the
menu choice), the step waits up to 60 s for you to do it and records the result without a
question. `--from STEP` starts at a later step (`--from tray`), `--only STEP,...` runs just
the steps named, `--out FILE` names the report. One issue at a time, each in about ten
minutes: `--only compositor,mouse,drag` (#4), `--only tray` (#5), `--only hidpi` (#7),
`--only screens` (#8).

## Steps

| Step | What happens | Question |
|---|---|---|
| compositor | Wire appears, says a sentence, shows an Office balloon with two buttons | does it appear, is the balloon readable; you click a button |
| mouse | you click the character, then a transparent spot inside its box | does the click arrive; does the second one reach the window below |
| drag | you drag the character, then choose Size > 2x in its right-click menu | does it stay under the pointer; does the menu open, close and work |
| tray | you click the tray icon, use its menu to hide and show, middle-click it | is there an icon; do click, Hide, Show and the middle click arrive |
| hidpi | the character at your scale, at size 2, then after you change the screen scale | sharp, same size relative to the screen, still clickable |
| screens | an ask balloon you answer with the keyboard, a fullscreen window, a normal window, a second screen if there is one | does the balloon take Tab and Enter after a click; fullscreen covers it, normal windows do not; crossing (also along the edge) and unplugging a screen |
| sound | Quack squeaks, then a sentence is spoken | did you hear it, did the beak move |
| hooks | a failed `make` in a shell with the integration, a git commit, a Claude Code notification | did the character react |
| autostart | the daemon is stopped and the next `bentwire say` starts it through D-Bus | did it start; is the systemd unit enabled |

## The report

`bentwire-hardware-test-DATE.txt` in the current directory, with:

- machine: architecture, kernel, distribution name;
- the answers, one line per question (`saw it`, `did NOT`, `skipped`, with what bentwire
  recorded by itself);
- `bentwire doctor`, before and after the scale change;
- the daemon log of the run.

It contains no private data: the home directory is written as `~`, the user and host
names as `<user>` and `<host>`. Read it before you attach it to the issue. Please attach
it to the issues it concerns, or open a new one when something else failed.

## aarch64 (Fedora Asahi and others)

Since 0.14 each release has aarch64 packages (`arm64.deb`, `aarch64.rpm`, a tarball) and
`bentwire-bin` on the AUR builds for aarch64 too; install one of them as above. To test a
checkout instead, build from source:

```sh
sudo dnf install cargo rust wayland-devel libxkbcommon-devel alsa-lib-devel espeak-ng
git clone https://github.com/mschabhuettl/bentwire && cd bentwire
cargo build --release -p bentwired -p bentwire
BENTWIRE_BIN=target/release scripts/hardware-test.sh
```

`BENTWIRE_BIN=DIR` runs the binaries in `DIR` instead of the installed ones; the
characters then come from `~/.local/share/bentwire/characters` (copy or link
`characters/builtin` there, see docs/desktop.md).

## Testing the script

`scripts/hardware-test-check.sh` runs the whole script under headless sway at scale 1.5
with scripted answers (`y` to every question, nobody clicks) and checks the report: every
step in order, the recorded results, the doctor output, the daemon log, and that no home
path, user or host name is in it.
