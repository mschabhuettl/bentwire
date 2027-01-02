# Changelog

All notable changes to bentwire are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and bentwire uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). bentwire stays at 0.x until the
D-Bus API (`org.bentwire.Agent1`) and the character format (`format = 1`) are frozen.

## [Unreleased]

## [0.20.3] - 2027-01-02

### Security

- `bentwire convert` reads character files from the net (ACS, ACF/ACA, Agent 1.5, ACT). A
  review of the readers and the converter, the part 0.20.2 only spot-checked, found ways
  for a small crafted file to make the conversion panic, allocate many GiB or run for
  hours. It affects only `convert`, never the daemon. Fixed:
  - A WAVE sound with 0 bits per sample panicked (division by zero), and more than 32 bits
    overflowed; sound formats now need at least one channel and 1 to 32 bits per sample.
  - Memory: ACS animation list entries pointing at one record, the parsed ACS and ACA/AAF
    structures, and the ACT reader's LZ output and pixels now count against the 1 GiB
    budget per file; ACT bitmaps are limited to 10,000,000 bytes like ACS images; MS ADPCM
    blocks must hold the samples they declare; the sheet layout and an actor's display size
    are checked against the loader's limits before anything is allocated (the old layout
    could also overflow and panic, and divided by zero for an empty picture).
  - Time: OLE streams read only their own sectors and are looked up by name; ACT sounds
    are copied once; the ACT transition check, the web character's file lookup, the WMF
    player's object slots and colour list, and the sound deduplication no longer grow with
    the square of the input; the WMF player reuses its masks and counts its work per pose
    and per actor (16 and 7.8 times the most any real character needs); ACF overlays no
    longer recompute their base picture.
  - Web characters read animation files only if they are regular files (no fifo, no
    device behind a link).
  - Limits come from the real files with a wide margin; the classics pack still converts
    byte-identically.
- A balloon theme's `theme.toml` has at most 1 MiB and must be a regular file.

### Fixed

- `bentwire doctor --json` replaced its own keys when the user or host name equalled one
  (for example a user named `result`); only values are anonymised now.

### Added

- Mutation fuzzing of the character loader (`.bwc`, manifest, PNG, WAVE, FLAC), balloon
  themes, add-on archives and the whole converter, with a pass that sets header fields to
  extreme values and a time limit per case; a short run is part of the tests.
- The CLI's stable output (usage texts, `status`, the `doctor --json` frame) is pinned in
  `docs/cli/`.

## [0.20.2] - 2027-01-02

### Security

- Character files, balloon themes and pack archives are untrusted input; a review of
  everything that reads them found ways for a downloaded file to crash the daemon or make it
  run out of memory. All are fixed:
  - An indexed PNG with more than 256 palette entries (a character sheet or icon, or a
    balloon-theme picture) made the daemon panic, at every start when the character was
    the chosen one or a theme add-on was installed. Such files are now rejected; the
    character's other pictures and the daemon keep working.
  - The character scan read `character.toml` of every `.bwc` without a size limit, so a
    small compressed file could exhaust memory without being selected. Manifests now have
    at most 4 MiB and are read like the loader reads them.
  - Loading a character had limits per file but none overall. Files are now read only if
    they are regular files of at most 256 MiB (a fifo or device is refused), FLAC decodes
    to at most 256 MiB, and one character's decoded pictures and sounds share a budget of
    1 GiB, checked from each PNG header before decoding. The largest real character needs
    150 MB.
  - `canvas` and `display` are limited to 2^24 pixels (2.7 times the largest real
    character), so a manifest cannot ask for picture buffers of many GiB.
  - `bentwire characters install` unpacked pack archives with `tar`, which let links and
    fifos through and had no size limit. It now uses the add-on extractor with its rules
    and limits (folders and regular files only, at most 256 MiB packed, 1 GiB unpacked,
    10000 entries) and cuts off oversized downloads.
  - Balloon themes: file names must be relative paths inside the theme folder and regular
    files; one picture has at most 2^22 pixels, all of a theme's pictures together at most
    16 MiB.
  - Add-on ZIP archives must be plain (no data after the end record, no ZIP64), so the
    entry limit is checked against the count the ZIP reader uses.
  - Control characters in an add-on's version or a pack archive's name are refused (they
    were printed to the terminal); `speaking_speed = nan` in `config.toml` now means the
    default; relative `XDG_DATA_DIRS` entries are ignored, as the XDG spec requires.

### Fixed

- Without a sound card, libasound printed about 30 lines to stderr (the journal) at every
  sound the daemon tried to play. While a device is opened its messages are now collected:
  the one warning of a failed open names how many there were and where the first came
  from; `RUST_LOG=debug` prints them in full as before. A playing stream's messages still
  reach stderr.

## [0.20.1] - 2027-01-02

### Fixed

- When D-Bus activation starts bentwired but it exits before answering (no Wayland
  compositor, for example), the CLI says so and points to `bentwire doctor` instead of
  printing the raw `org.freedesktop.DBus.Error.NoReply` error.
- `bentwire doctor` in the Flatpak no longer suggests installing `org.bentwire.Agent.service`
  when the daemon is not activatable; it says to log in again after installing flatpak. A
  compositor it cannot name shows as "compositor unknown".
- `--wait` against `bentwired --headless` waits for the fake clock, which only
  `org.bentwire.Test1.Advance` moves on; on a terminal the CLI now says so, and the man
  pages describe it.

## [0.20.0] - 2027-01-01

### Changed

- The converter draws the metafile font Courier New with the bundled Liberation Mono
  (SIL OFL 1.1, metric-compatible) instead of Tahoma (#57). Converted actors with Courier
  New text (in the classics pack: 5 poses of `scribble-97`) change; packs need a
  regeneration.

### Added

- `scripts/flathub-prepare.sh`: the manifest of a Flathub submission, built from the
  release tag; the metainfo has desktop screenshots and branding colours. Not submitted:
  the app ID and its domain are still open (docs/flatpak.md, "Flathub").
- Agent1 property `BalloonTheme` and `office_balloon.theme` in `Test1.Snapshot`: the
  balloon theme in use, so a pack can check that its theme is drawn (#58).

### Fixed

- `bentwire doctor` with a daemon running reports the characters and the balloon theme the
  daemon has, including those under its `--characters` roots, instead of what it finds in
  the default roots (#58).

## [0.19.0] - 2027-01-01

### Fixed

- The daemon grew with every character switch: memory freed with a character stayed in
  the allocator's per-thread pools. It now goes back to the system: after selecting all 61
  characters of the classics pack twice, the daemon is back at 23 MB instead of 105 MB
  (`scripts/memory-check.sh`).
- Loading a character needs one copy of each sheet less at its peak: 400 MB instead of
  490 MB for the largest classics character.
- `scripts/screenshots.sh` waits for the Plasma panel in its final place and for the tray
  icon to be drawn before the first still (#55).

### Added

- `scripts/memory-check.sh`: daemon memory across character switches.
- The compositor matrix runs Hyprland with two outputs: two outputs with different
  scales, moving across them, and the scales 1.5 (Hyprland takes 1.6), 2 and 1.

### Documentation

- docs/character-format.md, open point 2: the measured size of the ACT rectangle
  scaling question (#56).

## [0.18.1] - 2027-01-01

### Fixed

- niri: the first drag of a session with only absolute motion (a tablet, a touch screen)
  drifted away from the cursor until a mouse drag had taught bentwired how niri maps grab
  motion. bentwired now knows it from the compositor's process name.
- `bentwire characters install` without curl said only "downloading ... failed"; it now
  says that curl cannot be run (#54). The .deb and .rpm recommend curl, the AUR packages
  depend on it.

### Security

- zbus 6.12 (RUSTSEC-2026-0740: one D-Bus message could cut a program off from the bus or
  use up its memory). zip 9: its advisories concern `extract()`, the stream reader and AES,
  none of which bentwire uses; it unpacks entry by entry with its own checks.

### Added

- CI job `Dependencies`: `cargo deny check` (RustSec advisories, licences, sources;
  `deny.toml`) on dependency changes and every Monday.

## [0.18.0] - 2026-12-31

### Fixed

- No tray icon for the whole session when bentwired started while kded6 already owned the
  StatusNotifierWatcher name but had not loaded its watcher module yet (start of a Plasma
  session): the registration failed with `UnknownObject` once and was not tried again. It
  is now tried again every 2 s for a minute.

### Added

- Compositor matrix: KWin runs on its DRM backend on a virtual `vkms` device
  (`scripts/desktop/matrix-setup.sh`), so its screen and scale checks use screenshots; a
  kernel mouse and keyboard (uinput through libinput) drag, open the menu and answer an ask
  balloon; the output under the character is unplugged and plugged back.
- `scripts/desktop/plasma-check.sh`: the tray icon in a real Plasma panel.

## [0.17.0] - 2026-12-28

### Added

- `bentwire doctor` shows how the daemon reads drags on this compositor and why (a line
  `drag`, from the new Agent1 property `DragMode`): whether a motion repeated a position on
  the character, which decides how frames without a motion count. A report from a
  compositor that is not in the matrix then says what bentwire inferred.
- The desktop matrix runs Hyprland (on a `vkms` card with software rendering, no GPU
  needed); its scale changes other than 1.25 stay NOT RUN there (no answer from the
  compositor).

### Fixed

- A daemon that quit while it was still writing a sheet cache entry (right after showing
  a character) logged the warning "sheet cache ...: No such file or directory"; the
  unfinished entry is now dropped silently, as intended.

## [0.16.0] - 2026-12-28

### Security

- D-Bus through zbus 6 (and the tray through ksni 0.4, which builds on it): zbus 5 took a
  message with a header field it did not know as an error and stopped reading the
  connection. A session bus that passes such fields on (dbus-broker does) let any client on
  it cut bentwired, the CLI and the bridges off the bus. zbus 5 gets no fix.

### Fixed

- KWin: a character dragged with a mouse and released right after the pointer was held
  (at the edge between two screens or at the screen edge) stays where the pointer is instead
  of one step further. KWin sends a motion for every cursor move, even one that does not
  change the position on the character; once bentwire sees one, it drops the movement of
  frames without a motion.

### Changed

- Compositor matrix: two drag checks that end on a frame without motion, released after it
  and in it (docs/desktop.md).
- The real-data tests take `BENTWIRE_ORACLE_THREADS` (default: CPUs, at most 8); their
  memory grows with it (docs/testing.md).

## [0.15.0] - 2026-12-27

### Added

- Hardware test: `--only STEP,...` runs just the steps for one issue in about ten minutes
  (docs/hardware-test.md); new steps for the ask balloon's keyboard focus after a click
  and for a middle click on the tray icon.

### Fixed

- labwc: a character dragged with a mouse stays under the pointer instead of moving half as
  far. labwc (like other wlroots compositors) sends no motion when the pointer's position
  on the character did not change, and bentwire dropped the movement of those frames.

## [0.14.0] - 2026-12-23

### Fixed

- A removed character pack no longer leaves its character on screen until a restart: the
  next rescan (`bentwire characters`, SIGHUP) shows the default in place of a chosen
  character that is gone, and keeps the choice; when the pack or add-on is back, the chosen
  character is current again (#50).
- niri: a dragged character stays under the pointer. niri sends motions of its own while
  the cursor stands still; bentwire took them as cursor motion, and the character drifted
  away by one step each time, also with a mouse. An absolute pointer (a tablet) is fixed
  once a mouse drag happened in the session; the first one before still drifts
  (docs/desktop.md).

### Added

- The pointer is the arrow over the character, its balloons and its menu, where the
  compositor offers `wp_cursor_shape_v1` (B-WL-10); before, it kept whatever the compositor
  showed last, such as a resize cursor from a window edge.
- aarch64 release binaries: a tarball, debug files, an `arm64` .deb and an `aarch64` .rpm on
  every release, built natively on an arm64 runner and installed and linted there in fresh
  containers; CI also tests on arm64. `bentwire-bin` on the AUR takes them on aarch64. The
  Flatpak bundle stays x86_64.

### Changed

- Dependencies updated within their versions (`cargo update`); CI and the release build
  with Rust 1.100.1.

## [0.13.0] - 2026-12-10

### Added

- `bentwire characters install mascots` installs the new
  [mascots pack](https://github.com/mschabhuettl/bentwire-mascots): Ferris, Tux and the Go
  gopher, drawn anew by code as bentwire characters (modern and retro), each under its own
  free licence (#25). `install` takes `classics` or `mascots`.
- bentwire-convert: the character rig of the builtin characters is public (Design, Anim,
  Seq and helpers, `Role::Rgb` for any colour, a Design's `Provenance` with its licence,
  LICENSE text, generator and header), so a pack outside this repository can draw its
  characters with it. The builtin characters are unchanged byte for byte.

### Fixed

- Sheet cache: a daemon that quit while a decoded sheet was still being written left its
  temp file (16 to 126 MB with the classics pack) in `~/.cache/bentwire/sheets/`, where
  nothing removed it and the 512 MiB limit did not count it; the same sheet could also be
  written twice at once. The daemon now removes such temp files at start and at a normal
  exit (after a kill at the next start), and one entry is written once (#50).
- A fast walk through characters that were not cached yet (for example the classics
  gallery) started one background write per sheet, each with a copy of the decoded sheet:
  the daemon reached 714 MB. The copies held for writing now stay within 256 MiB.
- `bentwire ask` showed its balloon only when its animation ended; an animation that
  branches back at random (`Explain` of some classics characters) kept it away for up to
  80 s. The balloon now appears at the latest one pass of the animation after it started
  (#52).
- `bentwire-convert --theme` no longer writes `bullet-tip.png`, `arrow-up.png` and
  `arrow-down.png`, which no `theme.toml` key names and bentwire never loaded (#51).
- After Stop or Hide, the exit run of an animation whose way out is a rare random branch
  (f1 `IdleLooksAtUser`: 1 % per 500 ms) held the next request for about a minute. An exit
  run that revisits a frame now ends after 3 s at the latest (A-CORE-6, #53).

## [0.12.0] - 2026-12-10

### Added

- `bentwire doctor [--json]` checks the desktop: version, session and compositor, the
  Wayland globals bentwire uses or would like, outputs with size and scale, whether a tray
  host answers, sound and speech, config and character paths, and the running daemon. Each
  line is ok, warning or problem with one sentence on what to do; no private data (the
  home directory as `~`, no user or host name). `bentwired --probe` does the work.
- `scripts/hardware-test.sh` (also in the tarball and packages, in
  `/usr/share/bentwire/`): a guided 20-minute test on a real desktop, one key per
  question, with one report file for issues #4, #5, #7 and #8 (docs/hardware-test.md).
- A compositor matrix without hardware (`scripts/desktop/matrix-all.sh`): sway, KWin,
  labwc, wayfire, niri, cosmic-comp, river and Hyprland with scales 1 to 2, two outputs,
  normal and fullscreen windows; the table is in docs/desktop.md. The sway part runs in CI.
- A soak test (`scripts/soak.sh`): the daemon under steady load for hours, failing on
  growth of memory, file descriptors, threads or CPU; 10 minutes of it run in CI.

### Fixed

- bentwired kept every character ever selected in memory. With an empty sheet cache a
  walk through the classics pack in the gallery grew it to 2.9 GB; now only the
  characters in use stay loaded (B-CHAR-8).
- A compositor that closes the character's layer surface before configuring it (river
  0.5 without a window manager that supports layer shell) no longer makes bentwired
  recreate it in a busy loop; it retries every 5 s and says so once in the log.

### Changed

- The release tarball is reproducible (fixed order, times and owners).

## [0.11.0] - 2026-11-29

### Added

- Floppy, a 3.5 inch floppy disk with a face, bentwire's seventh own character (CC0-1.0),
  drawn by code like the others: `floppy` (smooth, 1x and 2x) and `floppy-retro` (15
  colours, hard edges). It slides its metal shutter open and seeks with its drive head (with
  a short seek sound) while it saves and writes, checks its disc when idle and carries a
  line of text on its label. Wire stays the default.

### Changed

- The debug asset is reproducible: the build paths are remapped (the workspace to `.`,
  `CARGO_HOME` to `/cargo`), and the archive has fixed mtimes, owners and order and is
  compressed single-threaded, so two builds of the same commit give the same file. It keeps
  the line tables (about 15 MB). Panic messages from dependencies now name
  `/cargo/registry/...` instead of the build machine's path.
- Greybeard's mug reads as a mug at 1x: an opaque yellow body with a visible handle and a
  shine, and its rim meets his mouth on the sip (it was a light blue glass).
- `quack-retro` drops its unused palette entry (11 colours); no pixel changes.

## [0.10.0] - 2026-11-29

### Added

- Greybeard, an old sysadmin with a long grey beard, bentwire's sixth own character
  (CC0-1.0), drawn by code like the others: `greybeard` (smooth, 1x and 2x) and
  `greybeard-retro` (15 colours, hard edges). He sips from his mug when idle, strokes his
  beard while he thinks and peers over his glasses while he searches. Wire stays the
  default.
- Man pages for `bentwire`, `bentwired`, `bentwire-convert`, `bentwire-notify` and
  `bentwire-mqtt` (`docs/man/`), shipped in the tarball, the AUR packages, the `.deb` and
  the `.rpm`. `scripts/man-check.sh` compares each page with the binary's `--help` in both
  directions, and CI runs it.
- A release asset with the separate debug information of the release binaries
  (`bentwire-VERSION-x86_64-unknown-linux-gnu-debug.tar.xz`, files named by GNU build id),
  so a backtrace from a packaged binary can be resolved with gdb or eu-addr2line; how is in
  docs/releasing.md.

### Changed

- Blink: the line it types is a legible pixel font on a dark strip with room to the arm, its
  brows have room under the top bar of the I-beam, and `blink-retro` drops its four unused
  palette entries (11 colours).
- The `.deb` and `.rpm` no longer need lint exceptions for missing man pages.
- The client test "slow Processing" waits on events instead of the clock (the held-back
  `play Processing` is released by the end-of-command lock wait or by a `stop` that
  overtook it), so a slow CI runner cannot fail it, while a reordering still does.

## [0.9.0] - 2026-11-28

### Added

- Blink, a text cursor with a face, bentwire's fifth own character (CC0-1.0), drawn by code
  like the others: `blink` (smooth, 1x and 2x) and `blink-retro` (15 colours, hard edges).
  It blinks off and on when idle, types a line with a key click per character while it
  writes, turns into an I-beam while it searches, shows a text spinner while it processes
  and flashes like a visual bell on Alert. Wire stays the default.
- The `.deb` carries a machine-readable Debian copyright file and a changelog generated from
  this file; the `.rpm` carries a changelog too.
- lintian (on the `.deb`) and rpmlint (on the `.rpm`) run in CI and gate the release
  (`scripts/package-lint.sh`); accepted findings are listed with their reason in
  docs/releasing.md.

### Changed

- Cron: "!", "?" and the z's no longer overlap the right bell, the short arm reaches the chin
  in Think, the way up to the magnifier keeps the same margin as the other frames, and the
  tray icon keeps a margin beside the gloves.
- Hermit: the retro tray icon is back to about the size of the other retro icons, with
  calmer eyes.
- The binaries in the `.deb` and `.rpm` are stripped, and the `.rpm` requires library
  sonames instead of package names.
- CI runs the client tests (shell integration, Claude Code hooks, git hooks, systemd
  helper); before, only `cargo test` ran there (issue #9).

## [0.8.0] - 2026-11-28

### Added

- Cron, an alarm clock with a face, bentwire's fourth own character (CC0-1.0), drawn by
  code like Wire, Quack and Hermit: `cron` (smooth, 1x and 2x) and `cron-retro` (15
  colours, hard edges). Same animation set; its hands spin for Processing and Searching, it
  rings on Alert and GetAttention, ticks when idle and lets its bells droop when asleep.
  Wire stays the default.
- `.deb` (Debian 13, Ubuntu 24.04) and `.rpm` (Fedora 41 and newer) packages on every
  GitHub release, built with nfpm from the release binaries; espeak-ng is only recommended.
  `scripts/package-check.sh` installs, runs and removes them in fresh containers, and CI
  does the same on every push.
- A release checklist (`docs/releasing.md`) with the complete list of release assets.

### Changed

- `sha256sums.txt` of a release lists every asset: the tarball, the Flatpak bundle, the
  `.deb` and the `.rpm` (in 0.7.0 it listed only the tarball).
- Hermit: the tray icon is less tightly cropped, and Show takes about 1 s instead of 1.4 s.

## [0.7.0] - 2026-11-28

### Added

- Flatpak (`org.bentwire.Agent`): a manifest built from source with offline cargo sources
  (`packaging/flatpak/`), and `bentwire-VERSION-x86_64.flatpak` on every GitHub release.
  It holds the daemon, the CLI, the builtin characters and espeak-ng, and needs only
  Wayland, PulseAudio, the tray watcher and the network (for `characters install` and
  add-ons); docs/flatpak.md lists each permission with its reason. KWin works fully; sway
  offers no layer-shell to sandboxed clients, so the Flatpak needs an override there.
  AppStream metainfo, desktop file and icon are ready for a later Flathub submission.

- Hermit, a hermit crab in a spiral shell, bentwire's third own character (CC0-1.0),
  drawn by code like Wire and Quack: `hermit` (smooth, 1x and 2x) and `hermit-retro`
  (15 colours, hard edges). Same animation set; it comes out of its shell for Show, pulls
  back in for Hide and when startled, sleeps half inside, snaps its claw when waving and
  clacks on Alert and GetAttention. Wire stays the default.

### Changed

- Inside a Flatpak the daemon broadcasts `RequestStart`, `RequestComplete`, `AskComplete`
  and `Bookmark`, because the Flatpak bus proxy drops signals addressed to one client
  (B-Q-2a); the CLI adds a match rule while it waits, so `--wait` and `ask` need a 0.7
  CLI against a sandboxed daemon. Outside Flatpak they stay unicast. In the sandbox the
  tray item registers under its unique bus name.
- Smooth edges: thin runs of an aliased 2x picture are fitted to the pixel grid before
  averaging, so 1 px lines along rows and columns keep their full colour instead of
  turning into two half-covered pixels (B-SMOOTH-1). Unsmoothed pictures are unchanged.

### Fixed

- FLAC files written by the converter declared a minimum block size smaller than their
  fixed block size, so `flac -d` warned that frame numbers did not increase. The sound is
  unchanged; builtin characters and the classics pack 2026.11.4 are regenerated.

## [0.6.0] - 2026-11-27

### Changed

- The Office balloon follows the original more closely, now proven from Office XP's
  balloon library (docs/research/office-assistant.md): its size comes from the proven area
  terms, minimum and growth steps, a refused width widens until the longest word fits (up
  to the free space), and portrait and landscape are chosen by the original tie rule. Most
  balloons get somewhat narrower.
- Office balloon theme: buttons and bullets use the proven state order (normal, hot,
  pressing, pressed, disabled); a focused button keeps its picture and shows a focus
  rectangle around its caption; a disabled caption is grey #B2B2B2. Themes extracted by
  older converters still load. `bentwire-convert --theme` writes the arrows as 5 frames of
  17x9.
- The converter writes smaller PNGs (the smallest indexed bit depth, libdeflate at level
  12) with the same pixels; the builtin characters shrink by 4 to 11 %, the classics pack
  2026.11.3 from 91 MB to 71 MB installed.
- `addons`: no warning when the daemon is slow to answer `Reload`; a warning when the
  session bus itself does not answer.
- The "espeak-ng not available" reason stays on one log line.
- `scripts/screenshots.sh` also draws the README picture of Quack.

### Fixed

- `addons install`: the tar header limit is 1 MiB (pax data of real archives can exceed
  64 KiB), and the error names the limit.

## [0.5.1] - 2026-11-27

### Fixed

- The test for the 5 s `Reload` timeout no longer counts the first build of the CLI, which
  made `check()` of the AUR source package fail for 0.5.0.

## [0.5.0] - 2026-11-27

### Added

- Quack, a rubber debugging duck, bentwire's second own character (CC0-1.0), drawn by
  code like Wire: `quack` (smooth, 1x and 2x) and `quack-retro` (12 colours, hard edges).
  Same animation set as Wire; it wobbles on the water when idle and squeaks on Alert and
  GetAttention. Wire stays the default.
- Smooth edges (off by default): vector characters such as the Office 97 and Bob actors
  are drawn anti-aliased from their 2x pictures, at size 1 on a 1x screen. Tray item
  "Smooth Edges", `bentwire smooth on|off`, config key `smooth`, D-Bus property `Smooth`;
  the choice is remembered.

### Changed

- A position saved for a smaller character (the 96 px placeholder of 0.3) or on an
  output that is gone is pulled inside an output at start.
- `addons`: the CLI waits at most 5 s for the daemon's `Reload` and says so when it does
  not answer.
- A missing espeak-ng-data no longer prints espeak-ng's error on every daemon start; the
  reason is part of the once-per-run "espeak-ng not available" line.
- A hand-copied `bentwire-placeholder` is reported once in the log as removable.

### Fixed

- `addons install`: the headers of a tar entry (GNU long names, pax extensions) are
  limited to 64 KiB, so a crafted archive cannot make the CLI hold up to 1 GiB in memory.

## [0.4.0] - 2026-11-27

### Added

- Wire, bentwire's own character (CC0-1.0): a piece of bent wire with a face, drawn by
  code from one vector rig. Two renderings: `wire` (smooth, 1x and 2x, the default) and
  `wire-retro` (11 colours, hard edges). It has the Agent states and animation set, the
  Office animation names, return animations and exit branches, and mouths for speech
  output.
- D-Bus method `org.bentwire.Agent1.Reload`, which does what SIGHUP does. After an add-on
  change the CLI calls it instead of signalling a looked-up process id.

### Changed

- Wire replaces `bentwire-placeholder` in `builtin`. With only `builtin` installed, the
  default character is `wire`.
- `addons install`: archives and downloads are limited to 256 MiB packed, 1 GiB unpacked
  and 10000 entries, checked while unpacking.
- espeak-ng is loaded and initialised at daemon start, before any other thread, because
  it sets the process locale. After installing espeak-ng, restart the daemon.
- Docs: the SAPI 4 reading of voice gender and pitch is marked as inferred.

### Fixed

- Quit, SIGTERM and the end of the session bus stop speech and sounds before the daemon
  waits for its bridges.

## [0.3.0] - 2026-11-27

### Added

- Speech output with espeak-ng: `say` texts and `ask` headings and texts are spoken and
  the mouth follows the phonemes. Off by default; `bentwire speech on`, the tray item
  "Speech", the D-Bus property `Speech` or `speech = true`. `bentwire say --speak` /
  `--no-speak` decides per text (`SpeakWith`). espeak-ng is optional and loaded at run
  time.
- Add-ons: `bentwire addons list|install|enable|disable|remove` installs characters,
  balloon themes and bridges from a folder, a `.zip` or `.tar.gz`, or an HTTPS URL
  (`--sha256`). Enabled bridges run as their own processes, are restarted with backoff
  when they exit and stop with the daemon; an install never enables a bridge. Format in
  `docs/addon-format.md`.

### Fixed

- Programs the daemon starts (`xdg-open` for Options...) no longer inherit blocked
  signals.

## [0.2.2] - 2026-11-27

### Changed

- Faster start: the daemon keeps the characters it found in
  `~/.cache/bentwire/discovery.json` and reads only manifests that changed since the last
  start (about 120 ms less with the classics pack).

## [0.2.1] - 2026-11-21

### Fixed

- After Animate! a notification or any other client request no longer waits forever
  behind a looping animation: the client request ends the Animate! play.
- Gallery: Microsoft Bob greetings with a user name placeholder and the licence string of
  Agent 1.5 characters are no longer shown as intro phrases.
- Gallery: the Choose Assistant balloon no longer jumps while browsing when the character
  stands in the middle or upper part of the screen or at a size factor of 3 or 4, no longer
  moves when the pointer touches a button, reopens where it was closed, and after a size
  change moves once and then stays.

## [0.2.0] - 2026-11-15

### Added

- The Choose Assistant gallery shows one of the character's intro phrases (its ExtraData,
  or the greeting lines of an Office 97 actor) instead of the description, a new one each
  time the character is shown. Characters without them keep the description.
- `bentwire-notify`, an optional notification bridge: the character says desktop
  notifications, filtered per app with `--only` and `--ignore` or
  `~/.config/bentwire/notify.toml`, with an optional systemd user unit.
- `bentwire-mqtt`, an MQTT bridge: topics for say, play, show, hide and ask, answers
  (`button:<n>`) and the visibility state published back, Home Assistant discovery and
  example automations, an optional systemd user unit.
- Faster first frame: decoded character sheets are cached in `~/.cache/bentwire/sheets/`
  (at most 512 MiB) and mapped on load, and the startup character loads while the daemon
  starts.
- `docs/dbus.md`: a developer reference of the D-Bus API with the introspection XML
  (`docs/dbus/org.bentwire.Agent.xml`, kept current by a test), examples in shell,
  Python, Rust and JavaScript, and a template for your own bridge.
- More ready-made clients: an opt-in command-not-found handler for bash and zsh
  (`BENTWIRE_SHELL_NOT_FOUND=1`; keeps the usual message and status 127 and chains to an
  existing handler), git hooks in `clients/git/` and a systemd `OnFailure=` template in
  `clients/systemd/` that says which unit failed.

### Fixed

- Dragging across an output edge keeps the character under the cursor when KWin's edge
  barrier holds the cursor for part of a mouse movement. Before, it ended up to 20 px off
  after a horizontal crossing and up to the barrier's width after a slightly diagonal
  one. The same holds at the layout edge under sway.
- D-Bus: the introspection names every argument as the spec does; `Set` of an unknown
  property fails with `UnknownProperty` and `GetAll` of an unknown interface with
  `UnknownInterface`.
- Sound: a PipeWire stream that reports an error after its format was negotiated falls
  back to ALSA instead of staying silent.

## [0.1.3] - 2026-11-15

### Fixed

- Sound works on PulseAudio and PipeWire desktops without pipewire-alsa or
  pulseaudio-alsa. bentwired now plays through the running sound server: the PulseAudio
  protocol first (PulseAudio, or PipeWire with pipewire-pulse), then PipeWire's own
  protocol, then ALSA's default device. The client libraries are loaded at run time and
  are not package dependencies.
- The log says once which audio backend is used (`audio: pulse`, `audio: pipewire`,
  `audio: alsa <device>`), and once when one fails and the next is tried.
- ALSA's device list is read only when the default device fails, so the journal no longer
  fills with JACK, OSS and dsnoop errors on every sound.
- Drag: a drag that starts on a fractionally scaled output (for example 1.5) no longer
  lags behind the cursor. The character is drawn once per batch of pointer events and
  only moved while its picture is unchanged.
- Choose Assistant: the balloon keeps its size and place while browsing, so Back and Next
  stay under the mouse, also in a screen corner and at size 3x.
- First start: the "Install more characters" hint stays until you click the character.
- `bentwire characters install classics` no longer prints curl progress bars; it prints
  one line for the download.

## [0.1.2] - 2026-11-12

### Added

- Arch Linux packages on the AUR, with the PKGBUILDs in `packaging/aur/`: `bentwire` (from
  source), `bentwire-bin` (the release binaries) and `bentwire-git` (`main`). They install
  the binaries, the placeholder character under `/usr/share/bentwire/characters/`, the D-Bus
  activation file and the systemd user unit (not enabled).
- `bentwire characters install classics` downloads the latest bentwire-classics release,
  checks it against its `sha256sums.txt` and installs it into
  `~/.local/share/bentwire/characters/classics`. Run again, it updates; a git checkout there
  is left alone.
- On its first start with only the placeholder installed, the placeholder says once how to
  get the classic characters.
- `bentwire select` with an unknown id suggests close ids, and the install command when the
  classics are missing.
- Character names come with their product, for example "Clippit (Office 97)" and
  "Merlin (Microsoft Agent 1.5)", the same in `bentwire characters`, Choose Assistant, the
  tray menu and the classics gallery. A name is never empty (A-LABEL-1).
- Character size: 1x, 2x, 3x or 4x, from the new "Size" submenu of the character menu and
  the tray, `bentwire scale <n>`, the config key `scale`, or the D-Bus property
  `org.bentwire.Agent1.Scale`. Bitmap characters scale pixel-exact; the Office 97 vector
  actors use their 2x drawings. Input region, drag, `moveto`, `gestureat` and balloon
  placement follow the size; balloons keep their size. A change keeps the character's
  bottom centre, applies at once and is remembered across restarts. `bentwire scale`
  without an argument prints the current factor.
- The converter can take a palette from a sibling character with the same pictures
  (`palette-from` in the classics `options.txt`, A-CONV-7).

### Changed

- Characters installed while the daemon runs are found without a restart (`bentwire
  characters`, `select`, Choose Assistant).
- Until you choose a character (`select` or Choose Assistant's OK), the default follows what
  is installed: `clippit` when the classics are there, else the placeholder. A choice is
  kept. State files from 0.1.1 keep their character unless it is the placeholder.
- Without a remembered position, the character first appears on the primary output (KDE
  Plasma), else on the output the compositor picks for new surfaces, else on the leftmost
  output.
- Sound: the audio device is opened only while a sound plays, so PipeWire can suspend the
  sink, and PipeWire's ALSA device is used when PipeWire runs.
- CI uses `actions/checkout` v7 (v4 ran on the deprecated Node 20).

### Fixed

- Switching characters (`select`, Choose Assistant's Back and Next) keeps the character
  standing on the same spot instead of keeping its top-left corner, so it no longer jumps.
  The gallery balloon stays in place while it still fits next to the new character.
- Dragging the character from one monitor to another on KDE Plasma no longer stalls and then
  jumps ahead of the cursor: relative pointer motion held back by KWin's edge barrier is
  ignored.
- When the session bus goes away (logout), bentwired saves its state and exits instead of
  running on; the tray no longer panics on exit ("all futures in select! were completed").
- Sound recovers after PipeWire restarts or the audio device fails.
- Without pipewire-alsa, bentwired no longer holds the sound card and so no longer silences
  other programs.
- A broken ALSA stream (after an underrun, suspend or device removal) no longer spins a CPU
  core and floods the journal with "audio stream error" lines.
- A stuck audio device can no longer delay bentwired's exit on SIGTERM.

## [0.1.1] - 2026-11-11

A cleanup release: no new daemon features. The matching classics pack is
[bentwire-classics 2026.11.1](https://github.com/mschabhuettl/bentwire-classics/releases/tag/2026.11.1).

### Added

- [CONTRIBUTING.md](https://github.com/mschabhuettl/bentwire/blob/v0.1.1/CONTRIBUTING.md):
  build, tests, the real-data test setup, the desktop scenario, screenshots and conventions.
- A gallery: `scripts/gallery.sh` renders every character in its rest pose at 1x on a
  transparent background, byte-identical on every run; `docs/gallery/` holds the `builtin`
  pack's image.
- Animated GIFs: `scripts/screenshots.sh --gifs` (or `scripts/gifs.sh`) records the
  character appearing, `say`, `ask` with a click, the menu, a drag and a tour, and `--all`
  makes PNGs and GIFs.
- `docs/roadmap.md` is now the full public roadmap: the principles (made with AI, no AI
  inside; a small daemon whose open interface is the D-Bus API and the CLI) and the plan
  for packaging, 0.1.2, 0.2, 0.3, 0.4 and own characters. The README links it and says
  "Built with AI assistance. Contains no AI."
- `docs/sources.md` lists the sources of the new classics characters Genie, Peedy, Robby
  (Agent 2.0) and Ozzar (Agent 1.5).

### Changed

- **Breaking for the real-data test setup:** the real-data tests, `scripts/oracle-check.sh`
  and the classics `regenerate.sh` take the original files from `BENTWIRE_SOURCES` (one or
  more directories with your own copies, in any layout, found by file name and checked by
  SHA-256) and the reference parsers from `BENTWIRE_REFERENCE`. The two variables of 0.1.0
  are gone.
- The repository history was rewritten once before republishing: private traces and
  internal planning files were removed from every commit. `docs/sources.md` and
  `docs/research/` now give product, version, file name, size and SHA-256 of each source
  file, and no download locations.
- `scripts/screenshots.sh` runs a real KDE Plasma 6 session headless (KWin nested in
  headless sway, the default Breeze look and wallpaper, the tray icon in the panel)
  instead of a plain sway desktop. `docs/credits.md` credits the KDE artwork.
- The README follows a new layout (header with badges, features, quick start, contents),
  with a short note to Microsoft.

### Fixed

- Animations listed in a character's `source.missing_animations` were removed from its
  animations but stayed members of its states, so the daemon treated such a character
  differently from one that never had them. They are now dropped from the states too, and
  a state left empty is dropped.
- Dragging the character works when the compositor delivers no relative-pointer events
  (seen under nested KWin): `bentwired` falls back to absolute pointer motion.

## [0.1.0] - 2026-11-11

First release.

### Added

- `bentwired`, a daemon that shows one animated character above the windows of a Wayland
  desktop (layer shell, Plasma 6, sway, Hyprland): animations, idle behaviour, the Agent word
  balloon, the Office balloon with buttons, labels and check boxes, the right-click menu
  (Hide, Options..., Choose Assistant..., Animate!), dragging, a tray icon, sound, HiDPI and
  fractional scaling, English and German.
- D-Bus API `org.bentwire.Agent1` on the bus name `org.bentwire.Agent`, with D-Bus
  activation and an optional systemd user unit.
- `bentwire`, a command line client for the D-Bus API (`show`, `hide`, `play`, `say`, `ask`,
  `moveto`, `gestureat`, `stop`, `characters`, `select`, `animations`, `status`, `quit`)
  and `bentwire convert` for local conversion.
- An open character format (`docs/character-format.md`): a folder with `character.toml`
  and PNG sheets, or a single `.bwc` file.
- Converters from Agent 2.0 ACS, Agent 2.0 web characters (ACF + ACA), Agent 1.5 (OLE ACS,
  ACF + AAF) and Office 97 / Microsoft Bob actors (ACT, bitmap and vector).
- Character packs (`pack.toml`) and search roots; the `builtin` pack with a CC0 placeholder
  character. Microsoft's characters are in the separate `bentwire-classics` repository.
- Shell integration for bash and zsh, and Claude Code hooks (`clients/`).
- Configuration file `~/.config/bentwire/config.toml`, reloaded on `SIGHUP`.
- Documentation: behaviour spec, format research, sources, credits, decisions, roadmap.

[Unreleased]: https://github.com/mschabhuettl/bentwire/compare/v0.20.3...HEAD
[0.20.3]: https://github.com/mschabhuettl/bentwire/compare/v0.20.2...v0.20.3
[0.20.2]: https://github.com/mschabhuettl/bentwire/compare/v0.20.1...v0.20.2
[0.20.1]: https://github.com/mschabhuettl/bentwire/compare/v0.20.0...v0.20.1
[0.20.0]: https://github.com/mschabhuettl/bentwire/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/mschabhuettl/bentwire/compare/v0.18.1...v0.19.0
[0.18.1]: https://github.com/mschabhuettl/bentwire/compare/v0.18.0...v0.18.1
[0.18.0]: https://github.com/mschabhuettl/bentwire/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/mschabhuettl/bentwire/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/mschabhuettl/bentwire/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/mschabhuettl/bentwire/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/mschabhuettl/bentwire/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/mschabhuettl/bentwire/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/mschabhuettl/bentwire/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/mschabhuettl/bentwire/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/mschabhuettl/bentwire/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/mschabhuettl/bentwire/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/mschabhuettl/bentwire/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/mschabhuettl/bentwire/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/mschabhuettl/bentwire/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/mschabhuettl/bentwire/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/mschabhuettl/bentwire/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/mschabhuettl/bentwire/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/mschabhuettl/bentwire/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/mschabhuettl/bentwire/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/mschabhuettl/bentwire/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/mschabhuettl/bentwire/compare/v0.1.3...v0.2.0
[0.1.3]: https://github.com/mschabhuettl/bentwire/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/mschabhuettl/bentwire/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/mschabhuettl/bentwire/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/mschabhuettl/bentwire/releases/tag/v0.1.0
