# SPDX-License-Identifier: GPL-3.0-or-later
# shellcheck shell=bash
# The simulator the tests run in. Sourced by test.sh and test-screens.sh, which have gone
# to ios/ and set `out`. DEVICE and SYSTEM pick another one (default: iPhone 17, iOS 27.2).

: "${out:?the folder for the results}"

simulator=$(xcrun simctl list devices available --json | python3 -c '
import json, sys
name, system = sys.argv[1:]
for runtime, devices in json.load(sys.stdin)["devices"].items():
    if runtime.endswith("iOS-" + system.replace(".", "-")):
        for device in devices:
            if device["name"] == name:
                sys.exit(print(device["udid"]))
sys.exit(f"no simulator {name} with iOS {system}")
' "${DEVICE:-iPhone 17}" "${SYSTEM:-27.2}")

# Its first start takes minutes on a new Mac, so it gets going while other things are done.
simulator_start() {
    local started=$SECONDS
    (xcrun simctl bootstatus "$simulator" -b >"$out/simulator.log" 2>&1 &&
        echo "NL-MEASURED simulator_start_seconds $((SECONDS - started))" >"$out/simulator.txt") &
    booting=$!
}

simulator_wait() {
    wait "$booting" || {
        echo "The simulator didn't start:" >&2
        tail -20 "$out/simulator.log" >&2
        exit 1
    }
}

# One simulator, since copies of it would each start from nothing. And a test that hangs
# is stopped and named, rather than holding up all the others until the job's time is over.
# Eight minutes, because some go through 14 screens, and each opens the app for 13 seconds.
# shellcheck disable=SC2034 # for the scripts that source this
test_options=(-parallel-testing-enabled NO -test-timeouts-enabled YES
    -default-test-execution-time-allowance 480 -maximum-test-execution-time-allowance 480)

# xcode <log> <arguments>: xcodebuild with its whole log kept; the terminal gets what matters of it.
xcode() {
    local log=$1
    shift
    if command -v xcbeautify >/dev/null; then
        xcodebuild "$@" 2>&1 | tee "$out/$log.log" | xcbeautify --quieter
    else
        xcodebuild "$@" 2>&1 | tee "$out/$log.log"
    fi
}

# The pictures the tests in $out/<name>.xcresult took, into $out/pictures/<name>.
export_pictures() {
    [ -d "$out/$1.xcresult" ] || return 0
    xcrun xcresulttool export attachments --path "$out/$1.xcresult" --output-path "$out/pictures/$1" || true
}
