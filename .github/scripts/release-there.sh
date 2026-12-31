#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Whether a nightly's release is out already, for a run that was cut off after it and
# is started again (nightly.yml, "Re-run failed jobs"). Prints "yes" when the one
# there has exactly the files of this run, by its sums, and "no" when it can be made.
# A draft the cut-off run left is removed. A release with other files is an error.
#
#   release-there.sh <tag> <SHA256SUMS.txt>
set -euo pipefail

tag="${1:?usage: release-there.sh <tag> <sums>}"
sums="${2:?usage: release-there.sh <tag> <sums>}"

draft="$(gh release view "${tag}" --repo "${GITHUB_REPOSITORY}" --json isDraft --jq .isDraft 2>/dev/null || true)"
case "${draft}" in
    false)
        if ! gh release download "${tag}" --repo "${GITHUB_REPOSITORY}" --pattern SHA256SUMS.txt --output - | cmp -s - "${sums}"; then
            echo "::error::${tag} is out already, with other files than this run's" >&2
            exit 1
        fi
        echo yes
        ;;
    true)
        gh release delete "${tag}" --repo "${GITHUB_REPOSITORY}" --yes >&2
        echo no
        ;;
    *) echo no ;;
esac
