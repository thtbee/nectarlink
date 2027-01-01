#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Whether a release's SHA256SUMS.txt came from release.yml's run for that tag, by its
# build provenance, before channels.yml signs a feed for it.
#
# The proof names the repository as it was called when the release was made, and GitHub
# only finds it under that name. So 0.1.7 and 0.1.8, from before the repository moved,
# have a copy here (.github/attestations) that says thtbee/nectarlink. It's checked in
# the same way, signature included. Any other release needs one under the name of now.
#
#   check-sums.sh <tag> <SHA256SUMS.txt>
set -euo pipefail

tag="${1:?usage: check-sums.sh <tag> <sums>}"
sums="${2:?usage: check-sums.sh <tag> <sums>}"

# verify <repository> [more options]
verify() {
    local repository="$1"
    shift
    gh attestation verify "${sums}" --repo "${repository}" \
        --signer-workflow "${repository}/.github/workflows/release.yml" \
        --source-ref "refs/tags/${tag}" "$@"
}

if verify "${GITHUB_REPOSITORY}"; then
    exit 0
fi
case "${tag}" in
    v0.1.7 | v0.1.8)
        echo "Nothing under ${GITHUB_REPOSITORY}. Checking the copy from before the move."
        verify thtbee/nectarlink --bundle "$(dirname "$0")/../attestations/${tag}.jsonl"
        ;;
    *)
        echo "::error::nothing proves that ${tag}'s sums came from the release workflow" >&2
        exit 1
        ;;
esac
