# Roadmap

What is planned for bentwire, in rough order. Plans change; the GitHub milestones and issues
track the current state.

## Principles

- **Made with AI, no AI inside.** bentwire is developed with AI help but contains none: no
  model, no network service, nothing generative at runtime. Clients that drive bentwire from
  outside (for example coding-assistant hooks) are fine.
- **Keep it simple.** The daemon stays small and does one thing. There is no plugin code in
  the daemon process. The open interface is the D-Bus API and the CLI; integrations are
  separate programs that use only that API.
- **Versatile and scriptable.** bentwire should be usable for anything, so interfaces and
  integrations come before polish.

## Packaging (right after 0.1.1)

- AUR packages `bentwire` (from source) and `bentwire-bin` (from the release), maybe
  `bentwire-git`. The PKGBUILDs live in `packaging/aur/`.

## 0.1.2

- Fixes from testing on a real KDE Plasma desktop: real mouse under KWin, tray, sound,
  HiDPI, fullscreen windows, multiple screens.
- Keep an eye on the shell-integration test that failed once.

## 0.2 "Everyday use"

- `bentwire characters install classics`, which downloads the classics release.
- **Notification bridge:** optionally reads desktop notifications and lets the character
  say them, with a per-app filter.
- **MQTT bridge `bentwire-mqtt`:** maps topics to say, play, ask, show and hide, and
  publishes answers (`button:<n>`) back, with Home Assistant MQTT discovery. Example Home
  Assistant automations go into the docs. It works with Node-RED and others too.
- **Developer docs:** a D-Bus reference with the introspection XML, every signal
  documented, short examples in shell, Python, Rust and JavaScript, and a template for your
  own bridge.
- **More ready-made clients:** a shell hook on failure or "command not found", git hooks,
  systemd failures.
- **Faster first frame:** cache the decoded sheets in `~/.cache/bentwire/` and load them
  with mmap, preload the default character at daemon start, and put the frames of the Show
  animation first in the sheet.
- A test for the time-of-day query of Office 97 animations.

## 0.3 "It speaks"

- **Speech output with lip sync** through espeak-ng, which is small, has no AI and sounds
  like 1999. The mouth is driven by the existing lip-sync table.
- **Add-ons:** an add-on manifest (`addon.toml`: name, kind, version, command) and
  `bentwire addons list/install/enable/disable`. Add-ons are characters, balloon themes
  and bridges. Enabled bridges run as their own processes and stop with the daemon.

## 0.4 "Wire"

- **Wire**, the first own character (see below), replaces the placeholder in `builtin`.
- Small fixes from 0.3: espeak-ng set up before other threads, speech stopped before the
  wait for bridges at shutdown, size limits for add-on archives, `Reload` over D-Bus
  instead of a signal by process id.

## 0.5 "Polish and reach"

- Optional smoothing for vector characters.
- **Quack**, the second own character (see below).

## 0.6 "Proven and slim"

- The Office balloon theme proven from the original: the order of the button states and
  the balloon size constants (issue #19).
- A slimmer classics pack: the same pixels in smaller PNGs, and a release archive without
  the README pictures (issue #21).

## 0.7 "Sandboxed and shelled"

- Flatpak (issue #22): a manifest built from source, a bundle on every release, Flathub
  prepared but not submitted.
- **Hermit**, the third own character (issue #24).
- Smooth edges keep thin lines; FLAC files without decoder warnings.

## 0.8 "On time and packaged"

- **Cron**, the fourth own character (issue #24).
- `.deb` (Debian 13, Ubuntu 24.04) and `.rpm` (Fedora 41 and newer) packages on every
  release, tested in fresh containers; `sha256sums.txt` lists every release asset.
- Hermit: a roomier tray icon and a shorter Show.

## 0.9 "Blinking and linted"

- **Blink**, the fifth own character (issue #24).
- lintian and rpmlint in CI, a Debian copyright file in the `.deb`.
- Cron and Hermit polish; the shell-integration flake (issue #9).

## 0.10 "Documented and bearded"

- **Greybeard**, the sixth own character (issue #24).
- Man pages for every binary, checked against `--help`; separate debug files on every
  release.
- Blink polish; more headroom for the slow client test.

## 0.11 "Floppy and tidy"

- **Floppy**, the seventh own character (issue #24).
- A reproducible debug asset; Greybeard's mug reads as a mug; `quack-retro` without its
  unused palette entry.
- After 0.11, new features paused until bentwire had been tested on real hardware. The
  owner lifted the pause on 2026-12-10 for work that can be checked without real hardware.

## 0.12 "Ready for real hardware"

- `bentwire doctor`: what the desktop offers bentwire and what to do about it.
- A compositor matrix (sway, KWin, labwc, wayfire, niri, cosmic-comp, river, Hyprland)
  with scales, two outputs and fullscreen, run without hardware; the sway part in CI.
- A soak test that watches CPU, memory, file descriptors and threads for hours.
- A guided hardware test with one report for the open issues #4, #5, #7 and #8.

## 0.13 "Mascots"

- `bentwire characters install mascots`: Ferris, Tux and the Go gopher, drawn anew by code
  (issue #25).
- The vector rig of `bentwire-convert` is open to other crates.
- Fixes from the classics session (issues #50 to #53), a byte limit for the sheet cache's
  background writes.

## 0.14 "Arm and arrow"

- aarch64 release binaries (Asahi and other ARM laptops): tarball, .deb, .rpm and
  `bentwire-bin` on the AUR; CI tests on arm64.
- `wp_cursor_shape_v1`: the arrow over the character, its balloons and the menu.
- ~~`wp_fractional_scale_v1` for exact buffers at fractional scales~~: tried and left out,
  no visible gain for pictures composed at integer densities (B-WL-6).
- niri: the character stays under the pointer during a drag with a mouse, and with a tablet
  after a mouse drag; the first tablet drag of a session stays open (docs/desktop.md).
- A removed chosen character stays the choice (#50).

## 0.15 "Held frames"

- labwc: the character stays under the pointer during a mouse drag (wlroots sends no motion
  when the position on the character did not change; B-WL-7).
- The daemon exit that once did not end in time (0.13, `b_char_6`): not reproduced in a
  4-hour soak under memory pressure (12,501 daemon exits); the diagnosis hook stays.
- Hardware test: `--only` runs one issue's checklist; issues #4, #5, #7 and #8 say what is
  checked in nested KWin and what is left for a real Plasma session.

## 0.16 "Unknown fields"

- zbus 6 and ksni 0.4: zbus 5 stopped reading a bus connection at a header field it did
  not know (a security fix with no 5.x release).
- KWin: a drag released right after a held frame ends at the pointer (B-WL-7); compositor
  matrix checks for drags that end on a frame without motion.
- Real-data tests: memory per thread measured, `BENTWIRE_ORACLE_THREADS` to fit a cap.

## 0.17 "Read the report"

- `bentwire doctor` says how the daemon reads drags on this compositor and why (Agent1
  `DragMode`), so a report from a compositor outside the matrix can be read.
- The compositor matrix runs Hyprland on a `vkms` card with software rendering.
- The sheet cache no longer warns when the daemon quits during a write.

## 0.18 "Plasma without a screen"

- Compositor matrix: KWin on its DRM backend on a virtual `vkms` device (screenshots),
  a kernel mouse and keyboard through libinput, output hot-plug (#4, #7, #8).
- A real plasmashell panel: the tray icon registers, is drawn, clicked and its menu read
  (#5).
- The tray item tries again when kded6 owns the watcher name before it serves it.

## 0.19 "Given back"

- The daemon returns the memory of characters it drops; `scripts/memory-check.sh` switches
  through the classics pack and checks it. One sheet copy less at the peak of a load.
- Compositor matrix: Hyprland with two outputs and scales (through `hyprctl`).
- Screenshots wait for the Plasma panel in place and the tray icon drawn (#55).

## 0.20 "Monospaced"

- Courier New in converted actors is drawn with the bundled Liberation Mono (#57).
- The balloon theme in use is visible over D-Bus (`BalloonTheme`, Snapshot); `bentwire
  doctor` reports what the running daemon has (#58).
- Flathub submission prepared up to the app ID decision (`scripts/flathub-prepare.sh`).
- 0.20.1: what a first-time user meets, checked from each package in a fresh container; the
  README names the build dependencies, the CLI names a daemon that exits before answering,
  `doctor` in the Flatpak points to a new login, `--wait` on the headless fake clock is named.
- 0.20.2: a review of all untrusted input (character files, themes, pack and add-on
  archives) and fixes for what it found: no downloaded file can crash the daemon or exhaust
  its memory; pack archives are unpacked by the add-on rules.
- 0.20.3: the same for `bentwire convert`: the legacy readers and the converter keep
  within memory and time limits taken from the real files; fuzzing of all loaders, with
  extreme header values; the CLI's stable output pinned in `docs/cli/`.

## Next

- Results of the owner's hardware test first (issues #4, #5, #7, #8).
- Flathub: the submission, once the app ID and its domain are decided.

## 1.0

1.0 is the promise that scripts, integrations and character files written against it keep
working for all of 1.x.

**Stable from 1.0** (changes only in 2.0):

- The D-Bus API `org.bentwire.Agent1` and `org.bentwire.Character1`: methods, signals,
  properties, their types and meaning, the error names (docs/dbus.md;
  `docs/dbus/org.bentwire.Agent.xml`, pinned by the e2e test
  `spec_5_1_introspection_matches_docs_dbus_xml`). `org.bentwire.Test1` is not part of it.
- The character format `format = 1` (docs/character-format.md), pinned by the frozen packages
  in `crates/bentwire-character/tests/format1/`, and the add-on format (docs/addon-format.md).
- The CLI: commands, options, what they print on stdout and their exit codes (spec 5.5, the
  man pages; usage texts, `status` and the `doctor --json` frame pinned in `docs/cli/` by
  the e2e test `spec_5_5_cli_output_matches_docs_cli`). Messages on stderr may change.
- `config.toml` keys and their meaning, and the client hooks' interfaces (shell, Claude
  Code, git, systemd).

**Allowed in 1.x:** new methods, signals, properties, CLI commands and options, config keys
and optional manifest keys that old readers may ignore (character-format 8); bug fixes that
make behaviour match the spec. A name that is to go is marked deprecated in the docs and the
CHANGELOG and keeps working until 2.0.

**Not covered:** the state file (`state.toml`, migrated by the daemon), the caches, the
log output, `bentwire doctor`'s wording and the Test1 interface.

**1.0 is released when:** the owner's hardware test issues (#4, #5, #7, #8) are resolved or
documented as known gaps; the review of untrusted input (character install, parsers,
config) is done and its findings fixed; `characters install` checks a release against a
key or hash the binary carries, not only against `sha256sums.txt` of the same release;
state and config files of earlier versions load (fixtures in the tests); every check of
docs/releasing.md passes on the release commit; a 1.0.0-rc.1 has been out without a new
blocking report. Flathub is not a condition.

## Own characters (after 0.2)

- Free (CC0) characters made by code, with no image generators. Each character is
  described once as a vector rig and rendered in two styles: retro pixel art (palette, hard
  edges) and a modern smooth look (anti-aliased, alpha, 1x and 2x).
- The first is **Wire**, a piece of bent wire. Done: it replaces the placeholder in
  `builtin`, as `wire` (modern, the default) and `wire-retro` (issue #23).
- The second is **Quack**, a rubber debugging duck. Done: `quack` and `quack-retro` in
  `builtin`, with a wobble when idle and a squeak on Alert and GetAttention (issue #24).
- The third is **Hermit**, a hermit crab in a spiral shell. Done: `hermit` and
  `hermit-retro` in `builtin`; it pulls into its shell for Hide and when startled, and
  sleeps half inside (issue #24).
- The fourth is **Cron**, an alarm clock with a face. Done: `cron` and `cron-retro` in
  `builtin`; its hands spin for Processing and Searching, it rings on Alert and
  GetAttention, and it ticks when idle (issue #24).
- The fifth is **Blink**, a text cursor with a face. Done: `blink` and `blink-retro` in
  `builtin`; it blinks when idle, types a line while it writes and turns into an I-beam
  while it searches (issue #24).
- The sixth is **Greybeard**, an old sysadmin with a long grey beard. Done: `greybeard` and
  `greybeard-retro` in `builtin`; he sips from his mug when idle, strokes his beard while
  he thinks and peers over his glasses while he searches (issue #24).
- The seventh is **Floppy**, a 3.5 inch floppy disk with a face. Done: `floppy` and
  `floppy-retro` in `builtin`; its metal shutter slides open and its drive head seeks while
  it saves and writes, and its label carries a line of text (issue #24).
- A separate `mascots` pack with free mascots of free-software projects, each drawn anew by
  code and under its own licence. Done in 0.13: Ferris, Tux and the Go gopher in
  [bentwire-mascots](https://github.com/mschabhuettl/bentwire-mascots), installed with
  `bentwire characters install mascots` (issue #25). Konqi, Kiki and Wilber are possible
  later (share-alike); Geeko and the GNU head would need permission; Xenia, Pepper & Carrot
  and Duke are left out (the pack's README gives the reasons).

## Deliberately not

- Speech recognition.
- AI in the core.
- X11.
- A GNOME extension comes last (GNOME has no layer-shell).
