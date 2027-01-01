#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Runs the unit tests of an app that's already built for testing, without a PC: the few that
# need one say so and are left out. test.sh builds the app and runs them all.
#
#   ios/scripts/test-units.sh <Build/Products>
#
# OUT is the folder for the results (default: ios/build), DEVICE and SYSTEM pick the simulator.
set -euo pipefail

products=$(cd "${1:?the Build/Products folder of a build for testing}" && pwd)
cd "$(dirname "$0")/.."
out=${OUT:-build}
mkdir -p "$out"
rm -rf "${out:?}/unit.xcresult"

runs=("$products"/*.xctestrun)
[ -f "${runs[0]}" ] || { echo "no .xctestrun in $products" >&2; exit 1; }

# shellcheck source=ios/scripts/simulator.sh
source scripts/simulator.sh
simulator_start
simulator_wait
xcode unit-tests test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
    "${test_options[@]}" -only-testing:NectarLinkTests -resultBundlePath "$out/unit.xcresult"
