#!/usr/bin/env bash
# Packs a program as Rune installs it on Linux: `.tar.gz` for `scripts/install.sh`, since not every
# system has zstd, and `.tar.zst` for updates. Usage: linux-pack.sh <program> <folder for the archives>
set -euo pipefail

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
install -D -s -m 755 "$1" "$root/bin/nesso-next"
install -D -m 644 crates/app/icon.png "$root/share/icons/hicolor/256x256/apps/nesso-next.png"
archive=$2/nesso-linux-x86_64.tar
mkdir -p "$2"
tar --owner=0 --group=0 --numeric-owner -cf "$archive" -C "$root" bin share
gzip -9 -c "$archive" >"$archive.gz"
zstd -q -f -T0 -19 --rm "$archive" -o "$archive.zst"
