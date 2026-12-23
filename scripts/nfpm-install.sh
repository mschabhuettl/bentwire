#!/usr/bin/env bash
# Installs the pinned nfpm release for this machine (x86_64 or aarch64, checked against its
# SHA-256) into DIR (CI).
# usage: scripts/nfpm-install.sh DIR
set -euo pipefail
VERSION=2.48.0
case $(uname -m) in
    x86_64) ARCH=x86_64 SHA256=6d7f9a28b2f397934403950fcbba83f598b08d02edbe79a0815b3b4897341750 ;;
    aarch64) ARCH=arm64 SHA256=a9a75213763783b7669719e505474c748c5ad7dc66591a195619deb50f85c2f4 ;;
    *) echo "nfpm-install: no pinned nfpm for $(uname -m)" >&2; exit 1 ;;
esac
DIR=${1:?usage: nfpm-install.sh DIR}
TMP=$(mktemp -d)
trap 'rm -rf "${TMP:?}"' EXIT
curl -fsSL -o "$TMP/nfpm.tar.gz" \
    "https://github.com/goreleaser/nfpm/releases/download/v$VERSION/nfpm_${VERSION}_Linux_${ARCH}.tar.gz"
echo "$SHA256  $TMP/nfpm.tar.gz" | sha256sum -c --quiet
tar -C "$TMP" -xzf "$TMP/nfpm.tar.gz" nfpm
install -Dm755 "$TMP/nfpm" -t "$DIR/"
