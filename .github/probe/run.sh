#!/bin/bash
# Builds the probe with and without the `processing` background mode and runs both in the simulator.
set -uo pipefail
out="$1"
here="$(cd "$(dirname "$0")" && pwd)"
work="$RUNNER_TEMP/probe"
mkdir -p "$work" "$out"
xcrun -sdk iphonesimulator swiftc -parse-as-library -target arm64-apple-ios26.0-simulator \
  "$here/Probe.swift" -o "$work/Probe" || exit 1
for variant in none processing; do
  app="$work/$variant/Probe.app"; id="app.nectarlink.probe.$variant"
  mkdir -p "$app" && cp "$work/Probe" "$app/Probe"
  modes=""; [ "$variant" = processing ] && modes="<key>UIBackgroundModes</key><array><string>processing</string></array>"
  cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>Probe</string>
<key>CFBundleName</key><string>Probe</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string><key>CFBundleShortVersionString</key><string>1.0</string>
<key>MinimumOSVersion</key><string>26.0</string><key>UILaunchScreen</key><dict/>
<key>BGTaskSchedulerPermittedIdentifiers</key><array><string>$id.listed.*</string><string>$id.listed.exact</string></array>
$modes
</dict></plist>
PLIST
  codesign -s - --force "$app"
  xcrun simctl install booted "$app"
done
for variant in none processing; do
  xcrun simctl launch --console-pty booted "app.nectarlink.probe.$variant" > "$out/run-$variant.txt" 2>&1 &
  for _ in $(seq 45); do sleep 1; grep -q "PROBE DONE" "$out/run-$variant.txt" && break; done
  echo "== $variant"; cat "$out/run-$variant.txt"
done
xcrun simctl spawn booted log show --last 3m --style compact \
  --predicate 'subsystem == "com.apple.BackgroundTasks" OR process == "dasd" OR (process == "Probe" AND eventMessage CONTAINS[c] "task")' \
  > "$out/system-log.txt" 2>&1 || true
grep -i "nectarlink" "$out/system-log.txt" | head -60
