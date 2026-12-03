#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Signs a channel's feed (write-feed.py's output) into the envelope the apps
# read, <channel>.sig.json (core/nectarlink-feed-signature). The key comes
# from FEED_SIGNING_KEY, a repository secret; the tool refuses a key the apps
# don't have pinned, and opens what it wrote before it's published.
#
#   sign-feed.sh <checkout> <feed.json> <out.sig.json>
set -euo pipefail

usage="usage: sign-feed.sh <checkout> <feed.json> <out.sig.json>"
checkout="${1:?${usage}}"
feed="$(realpath "${2:?${usage}}")"
out="$(realpath -m "${3:?${usage}}")"
if [ -z "${FEED_SIGNING_KEY:-}" ]; then
    echo "::error::FEED_SIGNING_KEY isn't set; the apps only read signed feeds" >&2
    exit 1
fi
cargo run --quiet --locked --manifest-path "${checkout}/Cargo.toml" -p nectarlink-feed-signature --     seal "${feed}" "${out}"
