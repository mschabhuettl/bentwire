<div align="center">

# bentwire

**The animated desktop characters of Microsoft Agent and the Office Assistant, on Linux Wayland.**

[![CI](https://github.com/mschabhuettl/bentwire/actions/workflows/ci.yml/badge.svg)](https://github.com/mschabhuettl/bentwire/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/mschabhuettl/bentwire)](https://github.com/mschabhuettl/bentwire/releases/latest)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#licences)

<img src="https://raw.githubusercontent.com/mschabhuettl/bentwire-classics/main/screenshots/hero.gif" width="800" alt="Clippit appears on a KDE Plasma desktop, waves and says hello in its word balloon">

</div>

bentwire brings the animated desktop characters of Microsoft Agent and the Office Assistant
to the Linux Wayland desktop. A small daemon shows one character above your windows that
plays its animations, speaks in a word balloon and asks questions in an Office-style
balloon. Scripts, your shell and Claude Code drive it over D-Bus or through the `bentwire`
command.

bentwire reads the original character files (Agent 2.0 ACS, ACF/ACA web characters, Agent
1.5, Office 97 and Microsoft Bob ACT actors) and converts them into its own open format. It
ships no Microsoft characters: they live in the separate
[bentwire-classics](https://github.com/mschabhuettl/bentwire-classics) repository.

## Features

- **The original characters.** Reads Agent 2.0 ACS, ACF/ACA web characters, Agent 1.5,
  Office 97 and Microsoft Bob ACT actors and converts them into an open format (a folder
  or a single `.bwc` file).
- **Faithful playback.** Branching animations, idle behaviour, sounds, the Agent word
  balloon, and the Office balloon with buttons, labels, check boxes and the Office XP
  theme.
- **At home on the desktop.** Wayland layer shell (Plasma 6, sway, Hyprland), click-through
  on transparent pixels, dragging, the right-click menu with Choose Assistant..., a tray
  icon, HiDPI and fractional scaling, English and German.
- **Scriptable.** A D-Bus API (`org.bentwire.Agent1`) with D-Bus activation, and the
  `bentwire` command line client.
- **Integrations.** Reacts to your bash or zsh commands and to Claude Code sessions.
- **Clean room.** Written from documented formats and observed runtime behaviour; no
  Microsoft code or data in this repository.

## In action

<table>
<tr>
<td align="center"><img src="https://raw.githubusercontent.com/mschabhuettl/bentwire-classics/main/screenshots/say.gif" width="400" alt="Clippit says a sentence, typed out in the Agent word balloon"><br><code>bentwire say</code></td>
<td align="center"><img src="https://raw.githubusercontent.com/mschabhuettl/bentwire-classics/main/screenshots/ask.gif" width="400" alt="Clippit shows a Build failed message with Show log and Ignore buttons in the Office balloon, and the pointer clicks Show log"><br><code>bentwire ask</code></td>
</tr>
<tr>
<td align="center"><img src="https://raw.githubusercontent.com/mschabhuettl/bentwire-classics/main/screenshots/menu.gif" width="400" alt="Clippit's right-click menu with Hide, Options..., Choose Assistant... and Animate!, the pointer moving over its items"><br>The right-click menu</td>
<td align="center"><img src="https://raw.githubusercontent.com/mschabhuettl/bentwire-classics/main/screenshots/tour.gif" width="400" alt="Clippit, Merlin, Genie, Peedy and Rover one after another: each appears, greets and leaves"><br>Some of the classic characters</td>
</tr>
<tr>
<td align="center" colspan="2"><img src="docs/screenshots/tour.gif" width="400" alt="Blink, Cron, Floppy, Greybeard, Hermit, Quack and Wire, each smooth and retro, one after another: each appears, greets and leaves"><br>The builtin characters</td>
</tr>
</table>

On a real KDE Plasma 6 desktop. More screenshots and GIFs are in
[bentwire-classics](https://github.com/mschabhuettl/bentwire-classics#screenshots-and-gifs);
[docs/screenshots/](docs/screenshots/) has the same with the builtin character only.

## Quick start

This builds from source: it needs Rust 1.90 or newer ([rustup](https://rustup.rs); the
`cargo` of Ubuntu 24.04 and Debian 13 is too old) and the build dependencies under
[From source](#from-source). Packages are under [Install](#install).

```sh
git clone https://github.com/mschabhuettl/bentwire && cd bentwire
cargo build --release -p bentwired -p bentwire
target/release/bentwire characters install classics
target/release/bentwired &    # the daemon; give it a second to claim its bus name
sleep 1
target/release/bentwire show
target/release/bentwire say "It looks like you're writing a letter."
```

For a permanent install with D-Bus activation, see [Install](#install).

## Contents

- [Install](#install)
- [Usage](#usage)
- [Integration](#integration)
- [Configuration](#configuration)
- [Own character files](#own-character-files)
- [The characters, and a note to Microsoft](#the-characters-and-a-note-to-microsoft)
- [Known gaps](#known-gaps)
- [Documentation](#documentation)
- [Licences](#licences)

## Install

bentwire needs a Wayland compositor with `zwlr_layer_shell_v1` version 4 or later (Plasma 6,
sway, Hyprland; without it the daemon exits with a message) and a session bus. The tray
icon needs a StatusNotifierItem host (Plasma's system tray).

### Arch Linux

bentwire is on the AUR as [`bentwire`](https://aur.archlinux.org/packages/bentwire) (built
from source), [`bentwire-bin`](https://aur.archlinux.org/packages/bentwire-bin) (the release
binaries) and [`bentwire-git`](https://aur.archlinux.org/packages/bentwire-git) (`main`).
Install one with an AUR helper:

```sh
yay -S bentwire
```

The PKGBUILDs are kept in [`packaging/aur/`](packaging/aur/).

The package installs the daemon, the CLI, the builtin characters Wire, Quack, Hermit, Cron, Blink,
Greybeard and Floppy and the D-Bus activation file, so `bentwire say hello` starts the daemon on demand. The optional systemd user unit is
installed but not enabled. Speech output needs espeak-ng, an optional dependency that
AUR helpers do not install by default: `sudo pacman -S espeak-ng`. The classics pack is not packaged, because its repository grants
no licence for Microsoft's files; install it as described [below](#the-classics-pack).

To build from source without a package, install the build dependencies and follow
[From source](#from-source):

```sh
sudo pacman -S --needed rust base-devel pkgconf wayland libxkbcommon alsa-lib git
```

(`rustup` works instead of `rust`.)

### Debian, Ubuntu and Fedora

Each [GitHub release](https://github.com/mschabhuettl/bentwire/releases) has a .deb (Debian
13 trixie, Ubuntu 24.04 and newer) and an .rpm (Fedora 41 and newer) for x86_64 and for
aarch64 (`arm64.deb`, `aarch64.rpm`). Download it and install it with the package manager,
which pulls in the dependencies:

```sh
sudo apt install ./bentwire_0.20.3-1_amd64.deb     # Debian, Ubuntu
sudo dnf install ./bentwire-0.20.3-1.x86_64.rpm    # Fedora
```

They install the same files as the Arch package (below `/usr`): `bentwire say hello` starts
the daemon on demand, the systemd user units are installed but not enabled. espeak-ng for
speech is a recommended dependency, which apt and dnf install by default. Remove the package
with `sudo apt purge bentwire` or `sudo dnf remove bentwire`; your settings and characters in
your home directory stay.

### From source

Rust 1.90 or newer ([rustup](https://rustup.rs) where the distribution's `cargo` is older, as
on Ubuntu 24.04 and Debian 13) and the build dependencies:

```sh
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libasound2-dev git   # Debian, Ubuntu
sudo dnf install gcc pkgconf-pkg-config wayland-devel libxkbcommon-devel alsa-lib-devel git     # Fedora
```

The Arch packages are [above](#arch-linux). Then:

```sh
git clone https://github.com/mschabhuettl/bentwire
cd bentwire
cargo build --release -p bentwired -p bentwire
install -Dm755 target/release/bentwired target/release/bentwire -t ~/.local/bin/

# The builtin characters, Wire, Quack, Hermit, Cron, Blink, Greybeard and Floppy.
mkdir -p ~/.local/share/bentwire/characters
cp -r characters/builtin ~/.local/share/bentwire/characters/

# D-Bus activation, so that `bentwire ...` starts the daemon on demand.
install -Dm644 packaging/dbus/org.bentwire.Agent.service -t ~/.local/share/dbus-1/services/
sed -i "s|^Exec=.*|Exec=$HOME/.local/bin/bentwired|" ~/.local/share/dbus-1/services/org.bentwire.Agent.service
```

Optional: start the daemon with the session instead of on demand.

```sh
install -Dm644 packaging/systemd/bentwired.service -t ~/.config/systemd/user/
sed -i "s|^ExecStart=.*|ExecStart=$HOME/.local/bin/bentwired|" ~/.config/systemd/user/bentwired.service
systemctl --user daemon-reload && systemctl --user enable --now bentwired
```

Release binaries for x86_64 and aarch64 Linux are attached to each
[GitHub release](https://github.com/mschabhuettl/bentwire/releases).

### Flatpak

Each [GitHub release](https://github.com/mschabhuettl/bentwire/releases) has a Flatpak
bundle, `bentwire-VERSION-x86_64.flatpak` (app ID `org.bentwire.Agent`, with Wire, Quack,
Hermit, Cron, Blink, Greybeard, Floppy and espeak-ng). The runtime comes from Flathub:

```sh
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user bentwire-0.20.3-x86_64.flatpak
flatpak run --command=bentwire org.bentwire.Agent say hello   # starts the daemon on demand
flatpak run --command=bentwire org.bentwire.Agent characters install classics
```

If flatpak itself was installed just now, log out and in once first: until then the session
bus does not see the app's D-Bus service, and `say hello` answers "bentwired is not running".

It works on KDE Plasma; sway hides layer-shell from sandboxed apps, so use a host install
there (or the override in the docs). Permissions, how a host `bentwire` and the client hooks
work with it, and what the sandbox leaves out (the notification bridge) are in
[docs/flatpak.md](docs/flatpak.md).

### Wire, the default builtin character

<img src="docs/images/wire.png" width="840" alt="Wire, a copper wire coiled into a spring with a round face, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Wire is bentwire's own character: a piece of bent wire with a face, drawn entirely by code
from one vector rig (`crates/bentwire-convert/src/wire/`) and free to use (CC0). It comes in
two renderings, `wire` (smooth, sharp on HiDPI screens) and `wire-retro` (12 colours, hard
edges, as in 1997; `bentwire select wire-retro`), with the Agent animation set and a mouth
that moves with speech output.

### Quack, the rubber debugging duck

<img src="docs/images/quack.png" width="496" alt="Quack, a yellow rubber duck with an orange beak floating on a little water, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Quack is the second builtin character: a rubber duck to explain your bugs to, drawn by code
the same way (`crates/bentwire-convert/src/quack/`, CC0), as `quack` and `quack-retro`
(`bentwire select quack`). It has Wire's animations, wobbles on the water when idle and
squeaks on Alert and GetAttention.

### Hermit, the hermit crab

<img src="docs/images/hermit.png" width="496" alt="Hermit, a red hermit crab with eyes on stalks looking out of a cream spiral shell, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Hermit is the third builtin character: a hermit crab in a spiral shell, drawn by code the
same way (`crates/bentwire-convert/src/hermit/`, CC0), as `hermit` and `hermit-retro`
(`bentwire select hermit`). It has Wire's animations, peeks out of its shell when it
appears, pulls into it to hide, when surprised and to sleep, snaps its claws as it waves
and clacks them on Alert and GetAttention.

### Cron, the alarm clock

<img src="docs/images/cron.png" width="496" alt="Cron, a teal twin-bell alarm clock with brass bells, a face on its dial and little arms and feet, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Cron is the fourth builtin character: a twin-bell alarm clock with a face, drawn by code the
same way (`crates/bentwire-convert/src/cron/`, CC0), as `cron` and `cron-retro`
(`bentwire select cron`). It has Wire's animations, spins its hands while it processes and
searches, ticks its minute hand on when idle, rings on Alert and GetAttention (bells
shaking, the hammer a blur) and lets its bells droop while it sleeps.

### Blink, the text cursor

<img src="docs/images/blink.png" width="496" alt="Blink, a green block text cursor with a face, little arms and feet, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Blink is the fifth builtin character: a text cursor with a face, drawn by code the same way
(`crates/bentwire-convert/src/blink/`, CC0), as `blink` and `blink-retro` (`bentwire select
blink`). It has Wire's animations, blinks (the block goes hollow and comes back) when idle,
types a short line with a key click per character while it writes, turns into an I-beam
while it searches, shows a text spinner while it processes, flashes on Alert and beeps on
Alert and GetAttention.

### Greybeard, the old sysadmin

<img src="docs/images/greybeard.png" width="496" alt="Greybeard, a bald old man with round glasses, a long grey beard and a red cardigan, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Greybeard is the sixth builtin character: an old sysadmin with a long grey beard, round
glasses and a cardigan, drawn by code the same way (`crates/bentwire-convert/src/greybeard/`,
CC0), as `greybeard` and `greybeard-retro` (`bentwire select greybeard`). He has Wire's
animations, sips from a mug when idle, strokes his beard while he thinks, peers over his
glasses while he searches and lets them slip while he sleeps.

### Floppy, the floppy disk

<img src="docs/images/floppy.png" width="496" alt="Floppy, a blue 3.5 inch floppy disk with a metal shutter, a face and a paper label reading BACKUP, little arms and feet, says hello in the Agent word balloon: on the left smooth, on the right the retro rendering with hard pixels">

Floppy is the seventh builtin character: a 3.5 inch floppy disk with a face, drawn by code
the same way (`crates/bentwire-convert/src/floppy/`, CC0), as `floppy` and `floppy-retro`
(`bentwire select floppy`). It has Wire's animations, slides its metal shutter open while it
saves and writes, the drive head stepping across the disc with a seek sound, opens the
shutter for a quick check when idle, and carries a line of text on its label.

### The classics pack

The classic characters (Clippit, Merlin, Rocky, the Office 97 and Microsoft Bob actors and
more, 61 in all, most of them Microsoft's) and the Office balloon theme come as a separate
pack:

```sh
bentwire characters install classics
```

This downloads the latest [bentwire-classics release](https://github.com/mschabhuettl/bentwire-classics/releases),
checks it against the release's `sha256sums.txt` and installs it into
`~/.local/share/bentwire/characters/classics`. Run it again to update. A running daemon
picks the characters up at once. To follow the repository instead, clone it to the same
place (`git clone https://github.com/mschabhuettl/bentwire-classics
~/.local/share/bentwire/characters/classics`); `install` leaves a git checkout alone.

See the [gallery](https://github.com/mschabhuettl/bentwire-classics#gallery) of all of them.
bentwire grants no licence for these files; see the pack's README. With only `builtin`
installed, the daemon shows `wire`
(<img src="docs/gallery/wire.png" height="24" alt="Wire">,
[docs/gallery/](docs/gallery/)) and, once on its first start, tells you the install command.
Until you choose a character yourself (`bentwire select` or Choose Assistant), the default
follows what is installed: `clippit` when the classics are there, else Wire.

### The mascots pack

Ferris, Tux and the Go gopher, each drawn anew by code as a bentwire character (modern and
retro), come as a third pack, each character under its own free licence (CC0, CC0 with the
Tux acknowledgement, CC BY 4.0):

```sh
bentwire characters install mascots
```

It works like the classics install and goes to `~/.local/share/bentwire/characters/mascots`.
The projects do not endorse bentwire; see the
[pack's README](https://github.com/mschabhuettl/bentwire-mascots#readme) for the gallery,
the licences with their sources and the mascots left out.

<details>
<summary>Where the daemon looks for characters</summary>

Characters are searched in these roots, in order: each entry of the config key
`character_paths`, `$XDG_DATA_HOME/bentwire` (normally `~/.local/share/bentwire`), then
each `$XDG_DATA_DIRS` entry plus `/bentwire`. Inside a root, `characters/` holds
characters (a folder with `character.toml`, or a `.bwc` file) and packs (a folder with
`pack.toml`). The first character with a given id wins.

</details>

## Usage

```sh
bentwire show
bentwire play Writing
bentwire say "It looks like your build failed."
bentwire ask "Build failed." --button "Show log" --button "Ignore"
bentwire characters            # installed characters
bentwire select rocky
bentwire scale 2              # character size 1 to 4; no argument prints it
bentwire hide
```

Right-click the character for its menu: Hide, Options... (creates and opens the config
file), Choose Assistant... (a gallery balloon to browse and pick a character), Animate! and Size
(1x to 4x, also in the tray menu). Drag it with the left or right mouse button. A left click on the tray icon shows
a hidden character. Every command and option is in [docs/usage.md](docs/usage.md).

## Integration

- **Shell** (bash and zsh): the character reacts to failed and long-running commands (and,
  opt-in, to a command that is not found). Add
  `. /path/to/bentwire/clients/shell/bentwire.sh` to `~/.bashrc` or `~/.zshrc`. Details in
  [clients/shell/README.md](clients/shell/README.md).
- **Claude Code hooks**: thinking, writing, attention and done animations. Details in
  [clients/claude-code/README.md](clients/claude-code/README.md).
- **Git hooks**: commits, merges, pushes and failing repository hooks, per repository or
  for all through `core.hooksPath`. Details in [clients/git/README.md](clients/git/README.md).
- **systemd**: a failed unit is announced through `OnFailure=bentwire-failure@%n.service`.
  Details in [clients/systemd/README.md](clients/systemd/README.md).

All of them use only the `bentwire` CLI and never start the daemon themselves.
The Arch, Debian and Fedora packages install the clients to `/usr/share/bentwire/clients/`
and the systemd template as `bentwire-failure@.service`.

- **Desktop notifications**: `bentwire-notify` makes the character say your
  notifications, with `--only APP` / `--ignore APP` filters or
  `~/.config/bentwire/notify.toml`. It talks to the daemon over D-Bus (which may start
  it) and has an optional user unit, `packaging/systemd/bentwire-notify.service`.
  Details in [crates/bentwire-notify/README.md](crates/bentwire-notify/README.md).

**MQTT and Home Assistant**: `bentwire-mqtt` bridges MQTT topics to say, play, show, hide
and ask, publishes the answers (`button:1`, `ok`, ...) and visibility, and announces itself
to Home Assistant through MQTT discovery; Node-RED uses the same topics. Config, topics and
example automations in [crates/bentwire-mqtt/README.md](crates/bentwire-mqtt/README.md).

**Speech**: with espeak-ng installed (optional, loaded at run time), `bentwire speech on`,
the tray item "Speech" or `speech = true` makes the character speak `say` texts and `ask`
questions while its mouth follows the phonemes. `bentwire say --speak` / `--no-speak`
decides per text. Off by default.

**Add-ons**: characters, balloon themes and bridges packaged with an `addon.toml` install
with `bentwire addons install <folder|archive|https URL>` and are switched with `bentwire
addons enable|disable`; enabled bridges run as their own processes next to the daemon.
`bentwire-notify` and `bentwire-mqtt` can run as bridge add-ons instead of systemd units.
See [docs/addon-format.md](docs/addon-format.md).

## Configuration

`~/.config/bentwire/config.toml` (`$XDG_CONFIG_HOME`). All keys are optional. The
menu's Options... writes a commented default file if none exists. Send `SIGHUP` to
`bentwired` to reload it. A file that fails to parse keeps the previous config, and
unknown keys are ignored.

| Key | Default | Meaning |
|---|---|---|
| `character` | unset | Character id to start with (after the state file) |
| `language` | `"auto"` | `auto`, `de` or `en` (menu, tray, balloon buttons, names); `auto` reads `LC_ALL`, `LC_MESSAGES`, `LANG` |
| `sound_effects` | `true` | Play character sounds |
| `balloon` | `true` | Show the word balloon for `say` |
| `balloon_font` | `""` | One font for every character's balloon; empty = each character's own |
| `speaking_speed` | `1.0` | Word pacing factor, 0.5 to 1.5 |
| `speech` | `false` | Speak with espeak-ng (optional); once set in the tray, with `bentwire speech` or over D-Bus, that choice wins over this key |
| `idle` | `true` | Idle animations on at start |
| `double_click_ms` | `500` | Double-click interval |
| `character_paths` | `[]` | Extra character search roots, searched first |
| `scale` | `1` | Character size 1 to 4; once chosen in the Size menu, with `bentwire scale` or over D-Bus, that choice wins over this key |
| `smooth` | `false` | Smooth (anti-aliased) edges for vector characters such as the Office 97 actors, at size 1 on a 1x screen; once set in the tray, with `bentwire smooth` or over D-Bus, that choice wins over this key |

State (character, position, visibility, size) is kept in `~/.local/state/bentwire/state.toml`.
Decoded character pictures are cached in `~/.cache/bentwire/sheets/` (`$XDG_CACHE_HOME`, at
most 512 MiB), the characters found in `~/.cache/bentwire/discovery.json`; deleting either
is safe.

**Balloon font.** The word balloon of `say` uses the character's own font: "MS Sans Serif"
13 px for the Microsoft Agent characters; Office 97 actors name no font and get the same
default. bentwire looks that family up through fontconfig, which falls back to `sans-serif`
(DejaVu Sans on most Linux systems) when it is not installed. The Office balloon (`ask`)
and the menu always use the bundled Tahoma (Wine's free replacement), so mixed fonts are
expected. To make the word balloon look like the original, set one font for all
characters: `balloon_font = "Tahoma"` uses the bundled font and needs no installed fonts
(any fontconfig family works too). The daemon rereads the file on `SIGHUP` or at the next
start.

**Requests run one after another.** `show`, `hide`, `play`, `say`, `ask`, `moveto` and
`gestureat` go into one queue per character, as in Microsoft Agent. An `ask` sent while a
`say` is still speaking waits until the text has been fully shown, then plays the ask's
animation (default `Explain`, `--animation ""` for none) and opens the Office balloon. The
word balloon hides on its own 1.5 s after the text ends, so both balloons can be visible
for a moment. While the Office balloon is open the queue goes on, but a later `say` or
`ask` waits until the balloon is answered (with `--mode autodown` the open balloon is
dismissed instead). `bentwire stop --all` drops everything still queued.

Commands that queue a request print its id (for `bentwire stop ID` and scripts) and return
at once; with `--wait` they return when the request has run.

## Own character files

```sh
bentwire convert MERLIN.ACS ~/.local/share/bentwire/characters/merlin.bwc
```

The format is detected from the file content. A destination ending in `.bwc` gives a
single package file; any other destination gives a folder. Supported sources:

| Source | Give `convert` | Notes |
|---|---|---|
| Agent 2.0 character (`.acs`) | the `.acs` | |
| Agent 2.0 web character (`.acf` + `.aca`) | the `.acf` | its `.aca` animation files must sit next to it (names matched case-insensitively); missing ones are listed, not invented |
| Agent 1.5 character (OLE `.acs`) | the `.acs` | damaged animation streams are reported per animation |
| Agent 1.5 web character (`.acf` + `.aaf`) | the `.acf` | as for 2.0 web characters |
| Office 97 / Microsoft Bob actor (`.act`), vector | the `.act` | rasterised at 1x and 2x |
| Office 97 / Microsoft Bob actor (`.act`), bitmap | the `.act` plus `--palette FILE` | the Office palette is read from an Office `.acs` file or `MSO97.DLL` |

For ACT actors, `--lang TAG` sets the language of the name (default `en`) and
`--codepage LABEL` the codepage of names and strings (default `windows-1252`; for example
`shift_jis` for Japanese actors). Conversion fails loudly on anything it cannot represent
instead of guessing. The converted character keeps its source file name and SHA-256 in
`[source]`.

To rebuild the whole `classics` pack from the original files, see the
[bentwire-classics README](https://github.com/mschabhuettl/bentwire-classics#regenerate).

## The characters, and a note to Microsoft

bentwire's code is its own; the classic characters are not, and they live in the separate
[bentwire-classics](https://github.com/mschabhuettl/bentwire-classics) repository.

> **Microsoft, please don't sue me ❤️**
>
> bentwire is a private, non-commercial fun project made out of affection for Clippy and
> his friends. I make no money from it and have no commercial interest in it. bentwire is
> not affiliated with or endorsed by Microsoft. The full note, with the trademarks and how
> to ask for a removal, is at the top of the
> [bentwire-classics README](https://github.com/mschabhuettl/bentwire-classics#readme).

## Known gaps

bentwire has run on a real KDE Plasma 6.6 session (plasmashell and KWin), but only a
nested, headless one: KWin inside headless sway, with a virtual pointer, no GPU and no real
mouse. There, show, play, say, ask, the right-click menu, a drag and output scale 2 were run
and captured; the tray icon registered with Plasma's own StatusNotifierWatcher, and
Plasma's system tray drew it in the panel. Under headless sway a virtual pointer also
checked a click on an opaque pixel, click-through on a transparent one, a drag staying 1:1,
and the right-click menu with a real popup grab and its dismissal by an outside click.
Please check on a Plasma desktop with real hardware:

<details>
<summary>The open points</summary>

- Negative margins and positions partly off the output (requested and recorded, not
  seen on screen under KWin).
- The character's layer below a full-screen window and above normal windows.
- Clicks, drags and the menu grab with a real mouse on KWin. With a virtual pointer under
  the nested KWin, a right click opened the menu, a click on an Office balloon button
  answered it and a drag moved the character; dismissing the menu by an outside click
  was not tried there.
- Keyboard focus of the ask balloon after a real click (`on_demand` is requested and
  checked, the focus itself is not).
- Clicking the tray icon and its menu inside Plasma's system tray (tested only against a
  minimal watcher: menu labels, a menu click, Activate).
- Output hot-plug on KWin (tested on sway).
- Sound through a real sound card. Sound was tested against PulseAudio, PipeWire (with
  and without pipewire-pulse) and ALSA in containers with a null sink
  (`scripts/audio-backends.sh`).
- Pixels under KWin: the nested KWin's output was captured and checked by eye, and the
  captures are byte-identical across runs, but there is no automated comparison against
  expected images. KWin composited with QPainter there, without OpenGL.
- Fractional scale (1.5, through viewporter): only the requests were checked, and sway
  accepted them; not run under KWin.
- Multi-monitor setups: covered only by a second headless output under sway and its
  removal.
- `hidpi` sheets on a real 2x output (the nested KWin ran at scale 2, a real HiDPI panel
  was not used).
- Options... opening the config file through a real `xdg-open` handler (tested with a
  fake `xdg-open`, which shows that the file is written).

</details>

## Documentation

- [docs/usage.md](docs/usage.md): daemon options and the full CLI reference.
- [docs/dbus.md](docs/dbus.md): the D-Bus API for developers: every method, property and
  signal, the introspection XML, examples in shell, Python, Rust and JavaScript, and a
  bridge template.
- [docs/desktop.md](docs/desktop.md): the daemon on the desktop, and what the automated
  desktop checks cover.
- [docs/testing.md](docs/testing.md): tests, real-data tests and the desktop scenario.
- [docs/spec.md](docs/spec.md): the behaviour, derived from clean-room research of the
  original runtimes.
- [docs/character-format.md](docs/character-format.md): the bentwire character format.
- [docs/research/](docs/research/): the format and runtime research.
- [docs/architecture.md](docs/architecture.md): crates, ownership, clean-room rules.
- [docs/decisions.md](docs/decisions.md): the choices bentwire made where the research left
  a gap.
- [docs/sources.md](docs/sources.md): every source file and analysed binary.
- [docs/credits.md](docs/credits.md): prior work, the bundled font, crate licences.
- [docs/roadmap.md](docs/roadmap.md): the public roadmap: principles and what is planned next.
- [CONTRIBUTING.md](CONTRIBUTING.md): build, tests, real-data test setup, conventions.
- [CHANGELOG.md](CHANGELOG.md).

## Licences

- Code: MIT OR Apache-2.0 ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
- `characters/builtin`: CC0-1.0, generated by bentwire's own code.
- `assets/fonts`: Wine's Tahoma replacement, LGPL-2.1 or later, and Liberation Mono,
  SIL OFL 1.1 ([assets/fonts/README.md](assets/fonts/README.md)).
- The classics pack is not part of this repository. bentwire grants no licence for it.

Built with AI assistance. Contains no AI.
