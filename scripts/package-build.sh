#!/usr/bin/env bash
# Builds bentwire_VERSION-1_ARCH.deb and bentwire-VERSION-1.ARCH.rpm (amd64 and x86_64, or
# arm64 and aarch64, after the machine of the binaries) into OUTDIR from release binaries
# in BINDIR and this checkout (packaging/nfpm/nfpm.yaml, needs nfpm).
# The staged layout follows packaging/aur/bentwire/PKGBUILD package().
#
# usage: scripts/package-build.sh VERSION BINDIR OUTDIR
set -euo pipefail
VERSION=${1:?usage: package-build.sh VERSION BINDIR OUTDIR}
BINDIR=$(realpath "${2:?usage: package-build.sh VERSION BINDIR OUTDIR}")
OUTDIR=${3:?usage: package-build.sh VERSION BINDIR OUTDIR}
mkdir -p "$OUTDIR"
OUTDIR=$(realpath "$OUTDIR")
cd "$(dirname "$0")/.."
# nfpm takes Go's names and writes the Debian and rpm ones.
case $(readelf -h "$BINDIR/bentwired" | sed -n 's/^ *Machine: *//p') in
    *X86-64) ARCH=amd64 ;;
    AArch64) ARCH=arm64 ;;
    *) echo "package-build: unknown machine of $BINDIR/bentwired" >&2; exit 1 ;;
esac
STAGE=$(mktemp -d)
trap 'rm -rf "${STAGE:?}"' EXIT

install -Dm755 "$BINDIR"/{bentwired,bentwire,bentwire-convert,bentwire-notify,bentwire-mqtt} \
    -t "$STAGE/usr/bin/"
install -d "$STAGE/usr/share/bentwire/characters"
cp -r --no-preserve=ownership characters/builtin "$STAGE/usr/share/bentwire/characters/"
install -Dm644 packaging/dbus/org.bentwire.Agent.service -t "$STAGE/usr/share/dbus-1/services/"
install -Dm644 packaging/systemd/{bentwired,bentwire-notify,bentwire-mqtt}.service \
    -t "$STAGE/usr/lib/systemd/user/"
install -d "$STAGE/usr/share/bentwire/clients"
cp -a --no-preserve=ownership clients/{shell,claude-code,git,systemd} \
    "$STAGE/usr/share/bentwire/clients/"
rm "$STAGE"/usr/share/bentwire/clients/*/test.sh
install -Dm755 scripts/hardware-test.sh -t "$STAGE/usr/share/bentwire/"
sed 's|%h/.local/share/bentwire/systemd/|/usr/share/bentwire/clients/systemd/|' \
    clients/systemd/bentwire-failure@.service >"$STAGE/usr/lib/systemd/user/bentwire-failure@.service"
chmod 644 "$STAGE/usr/lib/systemd/user/bentwire-failure@.service"
install -Dm644 README.md docs/credits.md -t "$STAGE/usr/share/doc/bentwire/"
install -d "$STAGE/usr/share/man/man1"
for f in docs/man/*.1; do
    gzip -9n <"$f" >"$STAGE/usr/share/man/man1/${f##*/}.gz"
done
install -Dm644 LICENSE-MIT LICENSE-APACHE assets/fonts/LICENSE-LGPL-2.1.txt assets/fonts/LICENSE-OFL-1.1.txt \
    -t "$STAGE/usr/share/licenses/bentwire/"

# Debian only (packager: deb in nfpm.yaml): the machine-readable copyright file and the
# lintian overrides, staged under deb/.
install -Dm644 packaging/debian/copyright -t "$STAGE/deb/usr/share/doc/bentwire/"
install -Dm644 packaging/debian/lintian-overrides "$STAGE/deb/usr/share/lintian/overrides/bentwire"
# Stripped like dh_strip does it (lintian: unstripped-binary-or-object); the tarball keeps
# the unstripped binaries.
strip --remove-section=.comment --remove-section=.note "$STAGE"/usr/bin/*
# One changelog entry for this version (changelog.Debian.gz and the rpm %changelog), dated
# from its CHANGELOG.md heading.
DATE=$(sed -n "s/^## \[$VERSION\] - \([0-9-]*\)$/\1/p" CHANGELOG.md)
[ -n "$DATE" ] || { echo "package-build: no '## [$VERSION] - DATE' in CHANGELOG.md" >&2; exit 1; }
cat >"$STAGE/changelog.yml" <<CHANGELOG
- semver: $VERSION-1
  date: ${DATE}T00:00:00Z
  packager: $(sed -n 's/^maintainer: //p' packaging/nfpm/nfpm.yaml)
  deb:
    urgency: medium
    distributions: [unstable]
  changes:
    - note: Release $VERSION, see CHANGELOG.md in https://github.com/mschabhuettl/bentwire
CHANGELOG

# The checkout's umask may leave group-writable modes.
chmod -R u=rwX,go=rX "$STAGE"
# nfpm reads the contents relative to the working directory.
CONFIG=$PWD/packaging/nfpm/nfpm.yaml
export VERSION ARCH
for p in deb rpm; do
    (cd "$STAGE" && nfpm package --config "$CONFIG" --packager "$p" --target "$OUTDIR/")
done
