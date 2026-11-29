#!/usr/bin/env bash
# Builds the five release binaries in ${CARGO_TARGET_DIR:-target}/TARGET/release with line tables, moves their
# debug info into OUTDIR/bentwire-VERSION-TARGET-debug.tar.xz (files named by GNU build id,
# laid out as under /usr/lib/debug) and strips it from the binaries (release.yml, job
# build; docs/releasing.md, "Debug files"). Reproducible: the build paths are remapped
# (workspace to ".", $CARGO_HOME to "/cargo") and the archive has fixed mtimes, owners,
# modes and order, so two builds of one commit in different directories give the same
# bytes.
#
# usage: scripts/release-build.sh VERSION TARGET OUTDIR
set -euo pipefail
VERSION=${1:?usage: release-build.sh VERSION TARGET OUTDIR}
TARGET=${2:?usage: release-build.sh VERSION TARGET OUTDIR}
OUTDIR=${3:?usage: release-build.sh VERSION TARGET OUTDIR}
cd "$(dirname "$0")/.."
# Physical path: cargo passes the resolved path to rustc, a symlinked checkout would not match.
ws=$(pwd -P)
ch=$(realpath "${CARGO_HOME:-$HOME/.cargo}")
# RUSTFLAGS and CFLAGS split at whitespace.
case "$ws$ch" in *[[:space:]]*)
    echo "release-build: no whitespace allowed in '$ws' or '$ch'" >&2; exit 1 ;;
esac

# Only for this build; RUSTFLAGS does not reach build scripts or proc macros (--target).
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export RUSTFLAGS="--remap-path-prefix=$ws=. --remap-path-prefix=$ch=/cargo"
# C code built through the cc crate (libdeflate-sys).
export CFLAGS="-ffile-prefix-map=$ws=. -ffile-prefix-map=$ch=/cargo"
# A second run takes the binaries from deps/ again instead of the ones the first run
# stripped.
bins=(bentwired bentwire bentwire-convert bentwire-notify bentwire-mqtt)
rel=${CARGO_TARGET_DIR:-target}/$TARGET/release
rm -f "${bins[@]/#/$rel/}"
cargo build --release --locked --target "$TARGET" \
    -p bentwired -p bentwire -p bentwire-convert -p bentwire-notify -p bentwire-mqtt \
    --bin bentwired --bin bentwire --bin bentwire-convert \
    --bin bentwire-notify --bin bentwire-mqtt

stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
for b in "${bins[@]}"; do
    f="$rel/$b"
    id=$(readelf -n "$f" | sed -n 's/^ *Build ID: //p')
    [ -n "$id" ] || { echo "$b: no GNU build id" >&2; exit 1; }
    d="$stage/usr/lib/debug/.build-id/${id:0:2}"
    mkdir -p "$d"
    objcopy --only-keep-debug "$f" "$d/${id:2}.debug"
    chmod 644 "$d/${id:2}.debug"
    # A new file: $f is a hard link to cargo's copy in deps/, which keeps its debug info.
    objcopy --strip-debug "$f" "$f.stripped"
    mv "$f.stripped" "$f"
done
# Uncompressed sections and xz -9: 15 MB instead of 34 MB with zlib sections. One xz
# thread: multi-threaded xz splits into blocks and gives other bytes.
mkdir -p "$OUTDIR"
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
tar -C "$stage" --sort=name --format=gnu --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 \
    --numeric-owner --mode=u=rwX,go=rX -cf - usr |
    xz -9 -T1 >"$OUTDIR/bentwire-$VERSION-$TARGET-debug.tar.xz"
