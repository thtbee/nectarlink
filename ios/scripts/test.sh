#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds the app and runs its tests in the simulator, with the command-line client
# on this Mac as the PC they pair with.
#
#   ios/scripts/test.sh [--without-screens] [<nectarlink>]
#
# <nectarlink> is the client (default: target/debug/nectarlink, from
# `cargo build -p nectarlink-cli`). Run scripts/build-ios-core.sh first. DEVICE and
# SYSTEM pick another simulator (default: iPhone 17, iOS 27.2), OUT another folder for
# the results (default: ios/build). The screen tests come last, unless they run
# elsewhere (test-screens.sh).
set -euo pipefail

ios=$(cd "$(dirname "$0")/.." && pwd)
screens=true
if [ "${1:-}" = --without-screens ]; then
    screens=false
    shift
fi
client=${1:-$ios/../target/debug/nectarlink}
if [ ! -x "$client" ]; then
    echo "No command-line client at $client: run cargo build -p nectarlink-cli." >&2
    exit 1
fi
# Where it was named from, before going to the project's folder.
folder=$(cd "$(dirname "$client")" && pwd)
client=$folder/$(basename "$client")
cd "$ios"
# shellcheck source=ios/scripts/files-pc.sh
source scripts/files-pc.sh
out=${OUT:-build}
mkdir -p "$out"
# xcodebuild refuses to write over the results of an earlier run.
rm -rf "${out:?}"/*.xcresult

# shellcheck source=ios/scripts/simulator.sh
source scripts/simulator.sh
simulator_start

xcodegen --quiet

common=(-project NectarLink.xcodeproj -scheme NectarLink -destination "id=$simulator" -derivedDataPath "$out/DerivedData")

started=$SECONDS
xcode build build-for-testing "${common[@]}"
echo "NL-MEASURED app_build_seconds $((SECONDS - started))" >"$out/measured.txt"

# A pairing code is good for five minutes: no PC before the phone is up.
simulator_wait
cat "$out/simulator.txt" >>"$out/measured.txt"
# For the tests that read a video out of Photos, where nobody answers iOS's question.
photos=
if xcrun simctl privacy "$simulator" grant photos app.nectarlink; then photos=1; fi

# A PC of its own, away from any NectarLink on this Mac. /tmp, because a socket's
# path has to be short.
pc=$(mktemp -d /tmp/nl-pc.XXXXXX)
daemon=
# shellcheck disable=SC2329 # the trap below calls it
finish() {
    [ -z "$daemon" ] || kill "$daemon" 2>/dev/null || true
    cp "$pc"/*.log "$out/" 2>/dev/null || true
    rm -rf "${pc:?}"
    [ -z "${files_pc:-}" ] || files_pc_stop "$out"
}
trap finish EXIT
cat >"$pc/node.toml" <<TOML
name = "Test PC"
data_dir = "$pc/data"
lan = false
[files]
folder = "$pc/files"
[clipboard]
receive = "file"
TOML
"$client" --log info daemon --config "$pc/node.toml" >"$pc/pc.log" 2>&1 &
daemon=$!
files_pc_start "$client"

pc_do() { "$client" --data-dir "$pc/data" "$@"; }
wait_for() {
    local what=$1 seconds=$2
    shift 2
    for _ in $(seq 1 $((seconds * 5))); do
        if "$@" 2>/dev/null; then return; fi
        sleep 0.2
    done
    echo "timed out: $what" >&2
    tail -50 "$pc"/*.log >&2
    exit 1
}
wait_for "the PC is running" 30 grep -q "NectarLink is running as" "$pc/pc.log"
pc_do pair >"$pc/pair.log" 2>&1 &
wait_for "a pairing link" 30 grep -q 'nectarlink://pair' "$pc/pair.log"
link=$(grep -o 'nectarlink://pair[^"[:space:]]*' "$pc/pair.log" | head -1)

from_pc="from the PC $RANDOM$RANDOM"
from_phone="from the iPhone $RANDOM$RANDOM"
# As soon as the phone is paired, the PC sends it a text.
(
    wait_for "the phone is paired" 290 grep -q "Paired with" "$pc/pc.log"
    for _ in $(seq 1 30); do
        if pc_do clip "Test iPhone" "$from_pc" >>"$pc/clip.log" 2>&1; then exit; fi
        sleep 0.5
    done
) &

status=0
# xcodebuild hands variables that start with TEST_RUNNER_ to the tests, without it.
TEST_RUNNER_NL_FILES_PC=$files_pc TEST_RUNNER_NL_PC_LINK=$link TEST_RUNNER_NL_PC_TEXT=$from_pc TEST_RUNNER_NL_PHONE_TEXT=$from_phone \
    xcode unit-tests test-without-building "${common[@]}" "${test_options[@]}" -only-testing:NectarLinkTests \
    -resultBundlePath "$out/unit.xcresult" || status=1
if ! grep -qF "$from_phone" "$pc/files/clipboard.txt" 2>/dev/null; then
    echo "The PC never got the iPhone's text." >&2
    status=1
fi
grep -h -o 'NL-MEASURED .*' "$out/unit-tests.log" >>"$out/measured.txt" || true
export_pictures unit

# The tests that put something into Photos and read it, by themselves and with little time:
# while the simulator's Photos service works on what a test has just added, it locks itself up
# now and then, and whoever asks it anything waits for ever. Then it's started afresh, and the
# tests get one more try.
photos_tests() {
    TEST_RUNNER_NL_PHOTOS=1 xcode "$1" test-without-building "${common[@]}" \
        -parallel-testing-enabled NO -test-timeouts-enabled YES \
        -default-test-execution-time-allowance 120 -maximum-test-execution-time-allowance 120 \
        -only-testing:NectarLinkTests/PhotoReadsTests -resultBundlePath "$out/$1.xcresult"
}
if [ -n "$photos" ] && ! photos_tests photos; then
    echo "The tests with Photos failed: once more, with its service started afresh." >&2
    export_pictures photos
    photos_service_restart
    photos_tests photos-again || status=1
fi
if $screens; then
    scripts/test-screens.sh "$out/DerivedData/Build/Products" || status=1
fi
exit $status
