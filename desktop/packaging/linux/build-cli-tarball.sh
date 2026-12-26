#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Packs the release CLI for this machine's architecture, with what running it
# as a headless node needs (#731):
#   dist/Nectarlink-<version>-linux-<x86_64|aarch64>-cli.tar.xz
set -euo pipefail

version="${1:?Usage: build-cli-tarball.sh VERSION}"
binary="target/release/nectarlink"
arch="$(uname -m)"
case "$arch" in
    x86_64|aarch64) ;;
    *) echo "No Linux CLI archive for $arch." >&2; exit 1 ;;
esac
archive="dist/Nectarlink-${version}-linux-${arch}-cli.tar.xz"
here="desktop/packaging/linux"

if [[ ! -x "$binary" ]]; then
    echo "The release CLI binary is missing: $binary" >&2
    exit 1
fi

"$binary" --version
"$binary" --help >/dev/null

stage=$(mktemp -d)
check=$(mktemp -d)
trap 'rm -rf "$stage" "$check"' EXIT

install -Dm755 "$binary" "$stage/nectarlink"
cargo xtask notices --cli "$stage/THIRD-PARTY-NOTICES.txt" --target "$arch-unknown-linux-gnu"
install -Dm644 LICENSES/GPL-3.0-or-later.txt "$stage/LICENSE-GPL-3.0-or-later.txt"
install -Dm644 "$here/nectarlink-node.service" "$stage/systemd/user/nectarlink-node.service"
install -Dm644 "$here/nectarlink-node.system.service" "$stage/systemd/system/nectarlink-node.service"
install -Dm644 "$here/node.toml.example" "$stage/node.toml.example"

mkdir -p dist
tar -C "$stage" -cf - . | xz -9 > "$archive"
tar -xJf "$archive" -C "$check"
test -x "$check/nectarlink"
grep -q '^toml ' "$check/THIRD-PARTY-NOTICES.txt"
"$check/nectarlink" --version
# The example config is one the daemon reads.
"$check/nectarlink" --data-dir "$check/data" daemon --config "$check/node.toml.example" --check >/dev/null

echo "Built $archive"
