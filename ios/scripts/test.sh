#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the app and runs its tests in the simulator, with the command-line client
# on this Mac as the PC they pair with.
#
#   ios/scripts/test.sh [<nectarlink>]
#
# <nectarlink> is the client (default: target/debug/nectarlink, from
# `cargo build -p nectarlink-cli`). Run scripts/build-ios-core.sh first. DEVICE and
# SYSTEM pick another simulator (default: iPhone 17, iOS 27.2), OUT another folder for
# the results (default: ios/build).
set -euo pipefail

ios=$(cd "$(dirname "$0")/.." && pwd)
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
device=${DEVICE:-iPhone 17}
system=${SYSTEM:-27.2}
out=${OUT:-build}
mkdir -p "$out"
# xcodebuild refuses to write over the results of an earlier run.
rm -rf "${out:?}"/*.xcresult

simulator=$(xcrun simctl list devices available --json | python3 -c '
import json, sys
name, system = sys.argv[1:]
for runtime, devices in json.load(sys.stdin)["devices"].items():
    if runtime.endswith("iOS-" + system.replace(".", "-")):
        for device in devices:
            if device["name"] == name:
                sys.exit(print(device["udid"]))
sys.exit(f"no simulator {name} with iOS {system}")
' "$device" "$system")
# Its first start takes minutes on a new Mac, so it gets going while the app builds.
started=$SECONDS
(xcrun simctl bootstatus "$simulator" -b >"$out/simulator.log" 2>&1 &&
    echo "NL-MEASURED simulator_start_seconds $((SECONDS - started))" >"$out/simulator.txt") &
booting=$!

xcodegen --quiet

xcode() {
    local log=$1
    shift
    # The whole log is kept; the terminal gets what matters of it.
    if command -v xcbeautify >/dev/null; then
        xcodebuild "$@" 2>&1 | tee "$out/$log.log" | xcbeautify --quieter
    else
        xcodebuild "$@" 2>&1 | tee "$out/$log.log"
    fi
}
common=(-project NectarLink.xcodeproj -scheme NectarLink -destination "id=$simulator" -derivedDataPath "$out/DerivedData")

xcode build build-for-testing "${common[@]}"
echo "NL-MEASURED app_build_seconds $((SECONDS - started))" >"$out/measured.txt"

# A pairing code is good for five minutes: no PC before the phone is up.
wait "$booting" || {
    echo "The simulator didn't start:" >&2
    tail -20 "$out/simulator.log" >&2
    exit 1
}
cat "$out/simulator.txt" >>"$out/measured.txt"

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
    xcode unit-tests test-without-building "${common[@]}" -parallel-testing-enabled NO -only-testing:NectarLinkTests \
    -resultBundlePath "$out/unit.xcresult" || status=1
if ! grep -qF "$from_phone" "$pc/files/clipboard.txt" 2>/dev/null; then
    echo "The PC never got the iPhone's text." >&2
    status=1
fi
xcode ui-tests test-without-building "${common[@]}" -parallel-testing-enabled NO -only-testing:NectarLinkUITests \
    -resultBundlePath "$out/ui.xcresult" || status=1

grep -h -o 'NL-MEASURED .*' "$out/unit-tests.log" >>"$out/measured.txt" || true
for result in unit ui; do
    [ -d "$out/$result.xcresult" ] || continue
    xcrun xcresulttool export attachments --path "$out/$result.xcresult" --output-path "$out/pictures/$result" || true
done
exit $status
