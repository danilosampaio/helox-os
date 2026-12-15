#!/usr/bin/env bash
# ext4's tools as the image has them (recipe/helox-e2fsprogs), built for this machine, for the installer's tests:
# this system's own would take the whole disk for the partition. Says where they are; builds them once, into
# installer/target/e2fs, and again when the recipe changes.
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
recipe="$here/recipe/helox-e2fsprogs"
key="$(cat "$recipe"/recipe.toml "$recipe"/*.patch | sha256sum | cut -c1-12)"
out="$here/installer/target/e2fs-$key"
if [ ! -x "$out/resize2fs" ]; then
    work="$(mktemp -d "$here/installer/target/e2fs-build.XXXX")"
    trap 'rm -rf "$work"' EXIT
    url="$(sed -n 's/^tar = "\(.*\)"$/\1/p' "$recipe/recipe.toml")"
    kept="$here/redox/recipes/wip/web/helox-e2fsprogs/source.tar"
    if [ -f "$kept" ]; then cp "$kept" "$work/source.tar"; else curl -fsSL -o "$work/source.tar" "$url"; fi
    # The sum published for this version (kernel.org's sha256sums.asc).
    echo "857e6ef800feaa2bb4578fbc810214be5d3c88b072ea53c5384733a965737329  $work/source.tar" | sha256sum -c --quiet >&2
    mkdir "$work/source"
    tar -xf "$work/source.tar" -C "$work/source" --strip-components=1
    git init -q "$work/source"
    git -C "$work/source" apply "$recipe"/*.patch
    (cd "$work/source" && ./configure --disable-nls --disable-fuse2fs --disable-uuidd --disable-imager --disable-defrag --without-libarchive > /dev/null 2>&1 \
        && make -s -j4 libs > /dev/null 2>&1 && make -s -C e2fsck e2fsck > /dev/null 2>&1 && make -s -C resize resize2fs > /dev/null 2>&1)
    mkdir -p "$out"
    cp "$work/source/e2fsck/e2fsck" "$out/"
    cp "$work/source/resize/resize2fs" "$out/resize2fs"
fi
echo "$out"
