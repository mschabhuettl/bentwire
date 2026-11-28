#!/usr/bin/env bash
# Lints a bentwire .deb with lintian or a .rpm with rpmlint, each the version packaged in
# the distribution image (printed first). Fails on any error or warning not accepted in
# the package's lintian overrides (packaging/debian/lintian-overrides, shipped in the .deb)
# or in packaging/nfpm/bentwire.rpmlintrc. Info and pedantic tags are shown, but only fail
# when they are errors or warnings. The accepted findings are listed in docs/releasing.md.
#
# usage: scripts/package-lint.sh PACKAGE.deb|PACKAGE.rpm [IMAGE]
# IMAGE defaults to docker.io/library/debian:trixie (.deb) or docker.io/library/fedora:43
# (.rpm). Needs podman (CONTAINER=docker works too) and network access.
set -euo pipefail
PKG=$(realpath "${1:?usage: package-lint.sh PACKAGE.deb|PACKAGE.rpm [IMAGE]}")
RC=$(realpath "$(dirname "$0")/../packaging/nfpm/bentwire.rpmlintrc")
case "$PKG" in
*.deb) KIND=deb IMAGE=${2:-docker.io/library/debian:trixie} ;;
*.rpm) KIND=rpm IMAGE=${2:-docker.io/library/fedora:43} ;;
*) echo "package-lint: not a .deb or .rpm: $PKG" >&2; exit 2 ;;
esac

INNER=$(cat <<'EOF'
set -euo pipefail
if [ "$KIND" = deb ]; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq lintian >/dev/null
    lintian --version
    lintian --allow-root --info --display-info --pedantic --fail-on error,warning "/pkg/$PKGNAME"
else
    dnf install -y -q rpmlint >/dev/null 2>&1
    echo "rpmlint $(rpmlint --version)"
    rpmlint --strict -r /bentwire.rpmlintrc "/pkg/$PKGNAME"
fi
EOF
)

echo "package-lint: $(basename "$PKG") in $IMAGE"
# Under its own name: rpmlint checks that the file name matches the package.
"${CONTAINER:-podman}" run --rm -e KIND="$KIND" -e PKGNAME="$(basename "$PKG")" \
    -v "$PKG:/pkg/$(basename "$PKG"):ro" \
    -v "$RC:/bentwire.rpmlintrc:ro" "$IMAGE" bash -c "$INNER"
echo "package-lint: no unaccepted errors or warnings"
