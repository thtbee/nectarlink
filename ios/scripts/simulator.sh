# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    quiet_simulator
}

# A quarter of an hour after its start, a service of Apple's in the iOS 27.2 simulator starts to
# crash and start again, a dozen times and more. Each time the Mac writes a report, and it's so
# slow meanwhile that tests get no answer. The app doesn't use it. What came of it is in
# simulator.log. A simulator that has just started doesn't always answer, so nothing here waits
# for it longer than half a minute.
in_simulator() {
    perl -e 'my $child = fork; exec @ARGV or exit 127 unless $child;
        $SIG{ALRM} = sub { kill "KILL", $child }; alarm 30;
        waitpid $child, 0; exit($? ? 1 : 0)' xcrun simctl spawn "$simulator" "$@"
}
quiet_simulator() {
    local label
    for label in $(in_simulator launchctl list 2>/dev/null | awk '/intelligencetasksd/ { print $3 }'); do
        for domain in system user/foreground "user/$(id -u)"; do
            if in_simulator launchctl disable "$domain/$label" >>"$out/simulator.log" 2>&1; then
                echo "switched off $domain/$label" >>"$out/simulator.log"
            fi
            in_simulator launchctl bootout "$domain/$label" >>"$out/simulator.log" 2>&1 || true
        done
    done
    echo "still there: $(in_simulator launchctl list 2>/dev/null | grep -c intelligencetasksd || true)" >>"$out/simulator.log"
}

# Ends the service behind Photos, which starts again when it's next asked for something.
photos_service_restart() {
    local domain
    for domain in system user/foreground "user/$(id -u)"; do
        if in_simulator launchctl kill KILL "$domain/com.apple.assetsd" >>"$out/simulator.log" 2>&1; then
            echo "ended $domain/com.apple.assetsd" >>"$out/simulator.log"
        fi
    done
}

# While a test looks for something, XCTest writes several lines to the app's log for each
# value it reads, and xcodebuild takes them off the console slowly. On a busy Mac the app then
# waits for the console until the test gives up. So the app under test logs nothing here.
no_app_log() {
    plutil -replace NectarLinkUITests.UITargetAppEnvironmentVariables.OS_ACTIVITY_MODE -string disable "$1"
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
