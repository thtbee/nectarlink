#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Signs a channel's feed (write-feed.py's output) into the envelope the apps
# read, <channel>.sig.json (core/nectarlink-feed-signature).
#
#   sign-feed.sh build <checkout>
#   sign-feed.sh seal <checkout> <feed.json> <out.sig.json>
#
# Two steps, so the key is never around while anything compiles: `build`
# makes the tool in a job without the key, and `seal`, in the next job, only
# runs it (as an artifact it loses its executable bit, which `seal` restores). The key
# comes from FEED_SIGNING_KEY, a secret of the feed-signing environment; the
# tool refuses a key the apps don't have pinned, refuses a feed without a
# current `seq` and `signed_at` (write-feed.py writes them; they're inside
# what's signed), and opens what it wrote before it's published. Both run inside the checkout so its
# rust-toolchain.toml picks the compiler.
set -euo pipefail

usage="usage: sign-feed.sh build <checkout> | seal <checkout> <feed.json> <out.sig.json>"
mode="${1:?${usage}}"
checkout="$(realpath "${2:?${usage}}")"
tool="${checkout}/target/release/nectarlink-feed-signature"
case "${mode}" in
    build)
        if [ -n "${FEED_SIGNING_KEY:-}" ]; then
            echo "::error::build the signer in a step without FEED_SIGNING_KEY" >&2
            exit 1
        fi
        cd "${checkout}"
        # The pinned compiler, installed if the runner doesn't have it.
        rustup show active-toolchain || rustup toolchain install
        cargo build --quiet --locked --release -p nectarlink-feed-signature
        ;;
    seal)
        feed="$(realpath "${3:?${usage}}")"
        out="$(realpath -m "${4:?${usage}}")"
        if [ -z "${FEED_SIGNING_KEY:-}" ]; then
            echo "::error::FEED_SIGNING_KEY isn't set; the apps only read signed feeds" >&2
            exit 1
        fi
        [ ! -f "${tool}" ] || chmod +x "${tool}"
        if [ ! -x "${tool}" ]; then
            echo "::error::run sign-feed.sh build first" >&2
            exit 1
        fi
        (cd "${checkout}" && "${tool}" seal "${feed}" "${out}")
        ;;
    *)
        echo "${usage}" >&2
        exit 2
        ;;
esac
