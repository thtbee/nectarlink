#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

version="${1:?Usage: build-cli-tarball.sh VERSION}"
binary="target/release/nectarlink"
archive="dist/Nectarlink-${version}-linux-aarch64-cli.tar.xz"

if [[ "$(uname -m)" != aarch64 ]]; then
    echo "The Linux ARM64 CLI archive must be built on aarch64." >&2
    exit 1
fi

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
install -Dm644 LICENSES/GPL-3.0-or-later.txt "$stage/LICENSE-GPL-3.0-or-later.txt"

mkdir -p dist
tar -C "$stage" -cf - . | xz -9 > "$archive"
tar -xJf "$archive" -C "$check"
test -x "$check/nectarlink"
"$check/nectarlink" --version

echo "Built $archive"
