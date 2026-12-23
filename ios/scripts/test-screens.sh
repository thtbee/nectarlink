#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the screen tests of an app that's already built for testing, all or a share of them.
#
#   ios/scripts/test-screens.sh <Build/Products> [<share>/<shares>]
#
# Each test opens the app anew, so together they take longer than everything else: CI
# spreads them over several Macs. OUT is the folder for the results (default: ios/build).
set -euo pipefail

products=$(cd "${1:?the Build/Products folder of a build for testing}" && pwd)
share=${2:-1/1}
cd "$(dirname "$0")/.."
out=${OUT:-build}
mkdir -p "$out"
rm -rf "${out:?}/ui.xcresult"

tests=()
while IFS= read -r test; do tests+=("-only-testing:$test"); done < <(python3 scripts/share-screen-tests.py "$share")
[ ${#tests[@]} -gt 0 ] || { echo "no screen tests in share $share" >&2; exit 1; }
printf '%s\n' "${tests[@]}"

runs=("$products"/*.xctestrun)
[ -f "${runs[0]}" ] || { echo "no .xctestrun in $products" >&2; exit 1; }

# shellcheck source=ios/scripts/simulator.sh
source scripts/simulator.sh
simulator_start
simulator_wait

status=0
# One simulator: copies of it would each start from nothing.
xcode ui-tests test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
    -parallel-testing-enabled NO "${tests[@]}" -resultBundlePath "$out/ui.xcresult" || status=1
export_pictures ui
exit $status
