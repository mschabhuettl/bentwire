# bentwired on the desktop

How to build, install and run the daemon on KDE Plasma (Wayland), what the automated
desktop checks cover, and what could not be verified on the headless build machine.

## Build and install (user-local)

```sh
cargo build --release -p bentwired -p bentwire
install -Dm755 target/release/bentwired target/release/bentwire -t ~/.local/bin/
# characters: copy or symlink the packs (A-PACK-1); classics is its own repository
mkdir -p ~/.local/share/bentwire/characters
cp -r characters/builtin ~/.local/share/bentwire/characters/
git clone https://github.com/mschabhuettl/bentwire-classics ~/.local/share/bentwire/characters/classics
# D-Bus activation, so `bentwire ...` starts the daemon on demand (B-RUN-1)
install -Dm644 packaging/dbus/org.bentwire.Agent.service -t ~/.local/share/dbus-1/services/
sed -i "s|^Exec=.*|Exec=$HOME/.local/bin/bentwired|" ~/.local/share/dbus-1/services/org.bentwire.Agent.service
```

Optional systemd user unit (start with the session instead of on demand):

```sh
install -Dm644 packaging/systemd/bentwired.service -t ~/.config/systemd/user/
sed -i "s|^ExecStart=.*|ExecStart=$HOME/.local/bin/bentwired|" ~/.config/systemd/user/bentwired.service
systemctl --user daemon-reload && systemctl --user enable --now bentwired
```

Arch packages needed at build time: `rust`, `wayland`, `libxkbcommon`, `alsa-lib`,
`pkgconf`. At run time the daemon needs a compositor with `zwlr_layer_shell_v1` version 4
or later (Plasma 6, sway, Hyprland); without it it exits with a message.

## Run

```sh
bentwired &                       # or rely on D-Bus activation
bentwire show
bentwire play Writing
bentwire say "It looks like your build failed."
bentwire ask "Build failed." --button "Show log" --button "Ignore"
```

Daemon options: `--characters DIR` (extra search root, repeatable), `--no-tray`,
`--no-audio`, `--test-interface` (exports `org.bentwire.Test1` with `Pointer`, `Key`,
`Snapshot`, A-TEST-3). `RUST_LOG=debug` gives more log output. Configuration:
`~/.config/bentwire/config.toml` (B-CFG-1; the menu's "Options..." creates it), reloaded
on `SIGHUP` and the D-Bus call `Reload`. State: `~/.local/state/bentwire/state.toml`.

Headless mode for tests: `bentwired --headless [--outputs WxH+X+Y[@S],...] [--seed N |
--draws FILE] [--trace FILE] [--dump-frames DIR]` (T-4, format in spec 3.14 A-DESK-4).

## Automated checks

- `cargo test -p bentwired --test e2e`: D-Bus end to end on a private bus (T-5).
- `scripts/desktop/scenario.sh sway`: headless sway; real-pointer click, click-through,
  drag and menu grab (virtual pointer), show, menu, play, say, ask
  (answered through `Test1.Pointer`), moveto, tray (minimal SNI watcher), output scale
  2 and 1.5, output hot-plug pull-back, hide; checks D-Bus signals, what the backend
  requested, and grim screenshots (character, balloons and menu found by colour at the
  expected position).
- `scripts/desktop/scenario.sh kwin`: the same under `kwin_wayland --virtual`. KWin
  cannot take screenshots on this machine (its ScreenShot2 needs an OpenGL render node;
  the VM has none), so the character's geometry is read through KWin scripting
  (`workspace.windowList()`), and balloons and menu through the backend's own record
  (`Test1.Snapshot`). The scale steps run under sway only; for hot-plug, KWin disables one
  output with `kscreen-doctor` (when installed) and enables it again.
- `scripts/desktop/plasma-check.sh`: the tray icon in a real Plasma panel (#5).
  plasmashell 6, kded6 (the StatusNotifierWatcher) and kactivitymanagerd run on KWin's DRM
  backend on the vkms device of `scripts/desktop/matrix-setup.sh`. Checked: the item
  registers with Plasma's watcher, the panel draws an icon for it (a screenshot before and
  after bentwired starts), a left click on that icon calls `Activate` (bentwired emits
  `Click` with `from_tray`), a right click makes Plasma read the dbusmenu (`GetLayout`) and
  report it opened (`Event "opened"`). Not checked: how the menu looks; it does not show
  in KWin's screenshot of this session. plasmashell needs software rendering there
  (`QT_QUICK_BACKEND=software`, `LIBGL_ALWAYS_SOFTWARE=1`; otherwise it crashes).

## Compositor matrix

`scripts/desktop/matrix.sh COMP` runs one set of checks under one compositor without
hardware: start, `bentwire doctor`, show (screenshot), word and Office balloon, menu,
click and drag with a virtual pointer (absolute motion as from a tablet, relative motion
as from a mouse, also mouse drags that end on a frame without pointer motion, released
after it or in it; the character must stay under the cursor), output scales 1.25, 1.5, 2
and back to 1, two outputs with different scales, moving the character across them, a
normal window over the character's spot (the character stays above it) and a fullscreen
window (it covers the character), hide, and a clean exit. sway and KWin run on the host;
labwc, wayfire, niri, river, cosmic-comp and Hyprland in a rootless podman container
with current Arch packages (`scripts/desktop/Containerfile`); niri and cosmic-comp run
nested in headless sway (they have no headless backend). KWin and Hyprland render on a
virtual DRM device without a GPU: `sudo scripts/desktop/matrix-setup.sh` creates a `vkms`
device with two outputs and gives the user access to it and to its hot-plug switch. There
KWin runs on its DRM backend (OpenGL in software; screenshots through
`org.kde.KWin.ScreenShot2`, `scripts/desktop/kwin-shot.py`); without it KWin falls back to
`--virtual` (no screenshots) and Hyprland says NOT RUN. KWin on DRM also reads a kernel
mouse and keyboard (`scripts/desktop/uinput.py`, through sudo; the setup's udev rule hands
their nodes to the user): "real mouse drag" drags at 1000 Hz through libinput with its
pointer acceleration, "real keyboard menu" opens the menu with a right click and closes it
with Esc from the keyboard (#4), "real keyboard ask" clicks into an ask balloon and answers
it with Tab and Enter (#8). "hot-plug" unplugs the vkms output under the character through
the connector's `status` in configfs, as a cable pulled, and plugs it back (#8). These four
columns run only under KWin. All of them, one after another, and the table below:

```sh
cargo build -p bentwired -p bentwire && cargo build -p bentwired --examples
scripts/desktop/matrix-all.sh --update-docs   # about 15 minutes; builds the image once
```

CI runs the sway column on every push (Ubuntu's sway). Tested versions and results
(2026-12):

<!-- matrix:begin -->
| Compositor | start | show | screen | balloon | ask | menu | pointer click | pointer drag | pointer drag rel | pointer drag abs again | drag held end | drag release frame | real mouse drag | real keyboard menu | real keyboard ask | scale 1.25 | scale 1.5 | scale 2 | scale 1 | two outputs | move across | hot-plug | normal window | fullscreen | hide |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| sway 1.11 | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | - | - | - | ok | ok | ok | ok | ok | ok | - | ok | covers | ok |
| kwin 6.6.7 | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | - | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | covers | ok |
| labwc 0.20.3 | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | - | - | - | ok | ok | ok | ok | ok | ok | - | ok | covers | ok |
| wayfire 0.11.0 | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | - | - | - | ok | ok | ok | ok | ok | ok | - | ok | covers | ok |
| niri 26.04 | ok | ok | ok | ok | ok | ok | ok | **FAIL** | ok | ok | ok | ok | - | - | - | ok | ok | ok | ok | - | - | - | ok | covers | ok |
| cosmic 1.12.0 | ok | ok | ok | ok | ok | ok | - | - | - | - | - | - | - | - | - | ok | ok | ok | ok | - | - | - | ok | covers | ok |
| river 0.5.2 | ok | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - | - |
| hyprland 0.57.2 | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | ok | - | - | - | ok | - | - | - | - | - | - | ok | covers | ok |

`ok` passed, `-` not run, **FAIL** failed; fullscreen: `covers` means the fullscreen
window is drawn over the character (the B-WL-3 expectation), `under` that the character
stays above it. Why a check did not run or failed:

- kwin 6.6.7, drag release frame: not run, needs zwlr_virtual_pointer_v1 (frames under the test's control)
- niri 26.04, pointer drag: fail, released at -59,1, the cursor was at 166,136; character at -75,-15
- niri 26.04, two outputs: not run, one output only (nested in one window)
- niri 26.04, move across: not run, one output only
- cosmic 1.12.0, pointer drag rel: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, pointer drag abs again: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, drag held end: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, drag release frame: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, pointer click: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, pointer drag: not run, no virtual pointer or fake input protocol
- cosmic 1.12.0, two outputs: not run, one output only (nested in one window)
- cosmic 1.12.0, move across: not run, one output only
- river 0.5.2, show: not run, river closes layer surfaces unless its window manager binds river_layer_shell_v1 (none packaged); bentwired retries every 5 s (3 in 16 s, B-WL-2)
- hyprland 0.57.2, scale 1.5: not run, the compositor did not answer the output configuration within 10 s
- hyprland 0.57.2, scale 2: not run, the compositor did not answer the output configuration within 10 s
- hyprland 0.57.2, scale 1: not run, the compositor did not answer the output configuration within 10 s
- hyprland 0.57.2, two outputs: not run, one output only (nested in one window)
- hyprland 0.57.2, move across: not run, one output only
<!-- matrix:end -->

What this means:

- **river 0.5** splits the compositor from the window manager; layer surfaces are shown
  only when the window manager binds `river_layer_shell_v1`, and no such window manager
  is packaged yet. Without one, river closes every layer surface at once. bentwired used
  to recreate it in a busy loop (tens of thousands of times a minute); it now retries
  every 5 s with one warning (B-WL-2). Reproduction: start `river` with no `-c` command
  and run `bentwired`.
- **Hyprland** (0.57 on Arch) needs a DRM device for both its headless and its nested
  backend (aquamarine: `CBackend::create() failed!` without one; `vgem` is not enough). The
  matrix runs it on `vkms` with Mesa's software renderer on the primary node, in its own
  short runtime directory (its IPC socket lies four levels below it) and with libseat's
  `noop` backend. There it does not answer an output configuration to scale 1.5, 2 or back
  to 1 (wlr-randr waits for good; bounded to 10 s, NOT RUN), and vkms has one output.
- **niri, first absolute pointer drag**: niri reports the pointer during a drag relative
  to the surface position at the press (like sway) and, after each move of the surface,
  sends a motion of its own with the same surface-local position. With relative motion
  (a mouse, a touchpad) bentwire learns that from the first such motion, and keeps it for
  later drags (B-WL-7, since 0.14; before, mouse drags drifted too, unseen by the check).
  With only absolute motion (a tablet; `zwlr_virtual_pointer_v1.motion_absolute` here)
  niri's motions are the same as a nested KWin's, so the first drag of a session before
  any mouse drag drifts away from the cursor. Reproduction: `scripts/desktop/matrix.sh
  niri`, checks "pointer drag" (fails) and "pointer drag abs again" (passes).
- **cosmic-comp** nested has no virtual pointer protocol (no pointer checks) and one
  output; **niri** nested has one output.
- **KWin** on `--virtual` (no vkms device) cannot take screenshots (no render node); the
  screen and scale columns then check buffers only.

## Not verified headless (please check on Plasma)

Checked under headless sway with a virtual pointer (`zwlr_virtual_pointer_v1`, the
`vptr` example): click on an opaque pixel, click-through on a transparent one (K5), a
drag staying 1:1 (K6), the right-click menu with a real popup grab and its dismissal by
an outside click (K3). Under KWin these run only through `Test1` (no virtual pointer
there), so on Plasma please check:

- K1 negative margins and positions partly off-output (requested and recorded, not seen
  on screen under KWin).
- K2 the top layer below a full-screen window and above normal windows.
- K3 and K6 with a real mouse on KWin (drags use relative-pointer deltas during the
  implicit grab when the compositor sends them, else absolute motion mapped with the
  applied position, A-DESK-5; a nested KWin sends none).
- K4 keyboard focus of the ask balloon after a real click (`on_demand` is requested and
  checked, focus itself is not).
- K7 the tray in Plasma's system tray (tested against a minimal watcher: registration,
  Id, Title, dbusmenu labels, a menu click, Activate).
- K8 output hot-plug on KWin (tested on sway).
- Sound output through a real audio device (sounds are traced with their duration).
- KWin pixels: no screenshot comparison under KWin (see above).
