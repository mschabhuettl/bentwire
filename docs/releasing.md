# Releasing bentwire

A release is a `vX.Y.Z` tag on `main`. The tag starts `.github/workflows/release.yml`,
which builds everything, checks the packages and creates the GitHub release. Everything
below the tag is in the order it is done.

## Before the tag

Run on the commit that gets the tag, with the commands from [CONTRIBUTING.md](../CONTRIBUTING.md)
and the repository's `CLAUDE.md`:

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace`, `scripts/man-check.sh target/debug` (the man pages in
   `docs/man/` against each binary's `--help`).
2. Real-data tests: `scripts/oracle-check.sh`, `scripts/oracle-check.sh library` and
   `scripts/oracle-check.sh oracle` (need the original files, the reference parsers and the
   classics pack; "NOT RUN" is a failure here).
3. Client tests: `clients/shell/test.sh`, `clients/claude-code/test.sh`,
   `clients/git/test.sh`, `clients/systemd/test.sh`; MQTT: `scripts/mqtt-check.sh`.
4. Desktop scenarios: `scripts/desktop/scenario.sh sway` and `scripts/desktop/scenario.sh kwin`;
   the compositor matrix `scripts/desktop/matrix-all.sh` (known failures are listed under the
   table in docs/desktop.md; a new one blocks the release); `scripts/hardware-test-check.sh`;
   `scripts/memory-check.sh` (needs the classics pack);
   the soak for 3 hours, `scripts/soak.sh 10800`, after changes to the daemon's main loop,
   Wayland, sound or speech code.
5. Flatpak: `scripts/flatpak-build.sh`, then `scripts/flatpak-check.sh BUNDLE` and
   `scripts/flatpak-check.sh BUNDLE --classics` in a fresh container.
6. Arch: `makepkg -s` of the PKGBUILDs in `packaging/aur/` in a fresh Arch container as a
   normal user, with `check()` (the default), for example `bentwire-git` against the branch.
7. Debian and Fedora packages: build the release binaries
   (`cargo build --release --locked -p bentwired -p bentwire -p bentwire-convert -p
   bentwire-notify -p bentwire-mqtt`), then `scripts/package-build.sh X.Y.Z target/release
   DIR` (needs [nfpm](https://nfpm.goreleaser.com/), `scripts/nfpm-install.sh` installs the
   pinned version), then `scripts/package-check.sh` on the results in
   `docker.io/library/debian:trixie`, `docker.io/library/ubuntu:24.04` and
   `docker.io/library/fedora:43` (and the oldest supported Fedora, 41):

   ```sh
   scripts/package-check.sh DIR/bentwire_X.Y.Z-1_amd64.deb docker.io/library/debian:trixie
   scripts/package-check.sh DIR/bentwire_X.Y.Z-1_amd64.deb docker.io/library/ubuntu:24.04
   scripts/package-check.sh DIR/bentwire-X.Y.Z-1.x86_64.rpm docker.io/library/fedora:43
   ```

   Then lint them (see "Package lint" below):

   ```sh
   scripts/package-lint.sh DIR/bentwire_X.Y.Z-1_amd64.deb
   scripts/package-lint.sh DIR/bentwire-X.Y.Z-1.x86_64.rpm
   ```

   CI (`.github/workflows/ci.yml`, jobs `packages`, `packages-check` and `packages-lint`)
   runs the same on every push.
8. CI on `main` is green (CI and Flatpak workflows).

### Package lint

`scripts/package-lint.sh` runs lintian (2.122.0, the version in `debian:trixie`) with
`--display-info --pedantic --fail-on error,warning` on the .deb and rpmlint (2.8.0, the
version in `fedora:43`) with `--strict` on the .rpm; the versions come with the image tag and
are printed first. Any error or warning fails it, except the accepted ones below, and so
does a copyright file that python3-debian cannot parse as machine-readable. The
lintian overrides ship in the .deb (`packaging/debian/lintian-overrides`, installed as
`/usr/share/lintian/overrides/bentwire`), the rpmlint filters are used only by the script
(`packaging/nfpm/bentwire.rpmlintrc`; a filter that matches nothing fails it).

The man pages come from `docs/man/` (gzipped with `-9n` by `scripts/package-build.sh`), so
lintian's `no-manual-page` and rpmlint's `no-manual-page-for-binary` do not occur.

lintian, overridden:

- `hardening-no-fortify-functions` (I): `_FORTIFY_SOURCE` is a C header mechanism; the
  calls rustc generates (memcpy and friends) do not go through it.
- `initial-upload-closes-no-bugs` (W): the package is not uploaded to Debian, so there is no
  ITP bug to close.

lintian, shown but accepted (info):

- `extra-license-file` and `package-contains-documentation-outside-usr-share-doc`: each
  builtin character folder carries its CC0 `LICENSE` and each client folder its
  `README.md`, so a folder stays self-contained when copied.
- `arch-dep-package-has-big-usr-share`: the builtin characters are about 8 MB, too little
  for a separate arch-independent package.
- `spelling-error-in-binary` (experimental, hidden by default): "occured" is in the
  flacenc crate.

rpmlint, filtered:

- `files-duplicate` (W) and `files-duplicated-waste` (E): the character folders' identical
  `LICENSE` files and the sounds shared by a character and its retro variant (about
  150 kB).
- `symlink-to-binary-with-shebang` (W): the git hooks are symlinks to one dispatcher script,
  as in `clients/git/hooks`.
- `zero-perms` (W, the same symlinks): nfpm writes symlinks with mode 0; Linux ignores the
  mode of a symlink.

`packaging/debian/copyright` names the licences of the statically linked crates that are
not MIT and offer no MIT choice or add a licence (AND). After a dependency change, check it
against the linked set (the command prints exactly those crates; C code that a `-sys` crate
compiles in, so far only libdeflate, needs its own stanza too):

```sh
for p in bentwired bentwire bentwire-convert bentwire-notify bentwire-mqtt; do
  cargo tree --locked -p $p -e normal --target x86_64-unknown-linux-gnu --prefix none -f '{p} {l}'
done | grep -v '(/\|proc-macro' | sed 's/ (\*)$//' | sort -u | awk '/ AND / || !/MIT/'
```

## Version bump

One commit, `Version X.Y.Z`:

- `version` in `[workspace.package]` of `Cargo.toml`.
- `Cargo.lock` (`cargo build` updates it), then `scripts/flatpak-cargo-sources.sh`, which
  regenerates the Flatpak's cargo sources (CI checks them with `--check`).
- `CHANGELOG.md`: rename `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD`, add a new empty
  `## [Unreleased]`, and update the compare links at the end:
  `[Unreleased]: .../compare/vX.Y.Z...HEAD` and `[X.Y.Z]: .../compare/vPREV...vX.Y.Z`. The
  release notes are taken from this section by `scripts/changelog-notes.sh`.
- `packaging/flatpak/org.bentwire.Agent.metainfo.xml`: a new `<release version="X.Y.Z"
  date="YYYY-MM-DD"/>` first in `<releases>`.
- The version in the README examples that name a release file (Flatpak, .deb, .rpm).

The `pkgver` of the PKGBUILDs follows after the release (below), because their checksums
come from the release.

## Release assets

The workflow attaches exactly these files to the release (job `publish` fails on any
other set):

| Asset | Built by |
|---|---|
| `bentwire-X.Y.Z-ARCH-unknown-linux-gnu.tar.gz` | job `build` (binaries, builtin characters, packaging, clients, docs, man pages, licences) |
| `bentwire-X.Y.Z-ARCH-unknown-linux-gnu-debug.tar.xz` | job `build`, the debug files of the five binaries (see "Debug files") |
| `bentwire_X.Y.Z-1_amd64.deb`, `bentwire_X.Y.Z-1_arm64.deb` | job `build`, `scripts/package-build.sh` from the same binaries |
| `bentwire-X.Y.Z-1.x86_64.rpm`, `bentwire-X.Y.Z-1.aarch64.rpm` | job `build`, `scripts/package-build.sh` from the same binaries |
| `bentwire-X.Y.Z-x86_64.flatpak` | `.github/workflows/flatpak.yml` (renamed in `publish`), x86_64 only |
| `sha256sums.txt` | job `publish` |

ARCH is `x86_64` and `aarch64`: job `build` runs once per architecture, natively on an
x86_64 and an arm64 runner (`ubuntu-24.04-arm`), and `packages-check` and `packages-lint`
check the packages of each on a runner of the same architecture.

`sha256sums.txt` must list every other asset, one `<sha256>  <name>` line each. Only the
tarballs' names contain `unknown-linux-gnu.tar.gz`: the AUR update reads their lines with
`grep unknown-linux-gnu.tar.gz`.
After the release, check it against the downloaded assets:

```sh
gh release download vX.Y.Z -D rel && (cd rel && sha256sum -c sha256sums.txt)
```

## Debug files

The job `build` runs `scripts/release-build.sh`: it builds the release binaries with
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` (only there), moves the debug info of each
binary into `usr/lib/debug/.build-id/<xx>/<rest>.debug` of the `-debug.tar.xz` asset
(`objcopy --only-keep-debug`, named by the binary's GNU build id) and strips it from the
binaries. The tarball's binaries keep their symbol table, the .deb and .rpm binaries are
stripped; all keep the build id note, which `readelf -n /usr/bin/bentwired` shows. The
tarball, .deb and .rpm of one release share the binaries and so the debug files; the
Flatpak and the AUR source packages build their own and are not covered.

The binaries and the archive are reproducible for one commit, toolchain and runner image:
the script remaps the build paths (`--remap-path-prefix` for Rust, `-ffile-prefix-map`
for the C code of libdeflate-sys), the archive has the commit time as mtime, owner 0,
fixed modes, sorted names and single-threaded `xz -9`. Two builds of one commit in
different directories with different `CARGO_HOME`s give the same build ids and the same
archive bytes. Check it with two clones:

```sh
for d in a b; do git clone -q . ../rb-$d && (cd ../rb-$d &&
  scripts/release-build.sh X.Y.Z x86_64-unknown-linux-gnu dist); done
sha256sum ../rb-?/dist/*-debug.tar.xz
```

Source paths in the debug info: the workspace is `.` (`crates/bentwired/src/main.rs`,
compilation directory `.`), crates from crates.io are under `/cargo`
(`/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zbus-5.19.0/src/...`, that is
`$CARGO_HOME` with the same layout) and the standard library is under
`/rustc/<commit hash>/library/...` (rustc's own remapping; sources from the `rust-src`
component of the same toolchain). No build machine path remains.

The archive is about 14.5 MB (xz -9) and unpacks to about 165 MB. To resolve a backtrace
of a released binary (function names and file:line):

```sh
mkdir dbg && tar -C dbg -xJf bentwire-X.Y.Z-x86_64-unknown-linux-gnu-debug.tar.xz
D="set debug-file-directory $PWD/dbg/usr/lib/debug"
# source lines: a checkout of the tag for the workspace, a CARGO_HOME that has built the
# tag (cargo fetch --locked) for the crates
S=(-iex "directory $HOME/src/bentwire" -iex "set substitute-path /cargo $HOME/.cargo")
# a core dump (coredumpctl dump bentwired >core), then "bt" in gdb:
gdb -iex "$D" "${S[@]}" /usr/bin/bentwired core
# a panic: run it under gdb and stop where it panics, then "bt":
gdb -iex "$D" "${S[@]}" -ex 'break __rustc::rust_panic' -ex run --args /usr/bin/bentwired
# one address relative to the binary's load address (PIE); the file is the build id,
# readelf -n /usr/bin/bentwired, split after two characters:
eu-addr2line -f -i -C -e dbg/usr/lib/debug/.build-id/xx/rest.debug 0x1a2b3c
```

Without `S` gdb still prints function names and file:line, only `list` shows no source. For the standard library add `set
substitute-path /rustc/<hash> $(rustc --print sysroot)/lib/rustlib/src/rust`.
Unpacked into `/` instead, the files sit where gdb looks by default (`/usr/lib/debug`).

## After the release

1. AUR: update `pkgver`, `pkgrel=1` and the checksums of the three packages
   (`bentwire` from the tag archive, `bentwire-bin` from the two tarball lines of
   `sha256sums.txt`, x86_64 and aarch64, `bentwire-git` unchanged), regenerate `.SRCINFO`, commit them in
   `packaging/aur/` and push each to its AUR repository. Then, in a fresh Arch container,
   install each with `yay -S` and check the installed version with `pacman -Q`.
2. Install the published assets in fresh containers: the Flatpak bundle with
   `scripts/flatpak-check.sh` (with and without `--classics`), the .deb and .rpm with
   `scripts/package-check.sh` as above, but on the downloaded files.
