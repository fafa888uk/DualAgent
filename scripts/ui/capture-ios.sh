#!/usr/bin/env bash
# Capture the actual unsigned SwiftUI target, without fixture accounts or pairing secrets.
set -euo pipefail
out="$PWD/ui-evidence"; mkdir -p "$out"
cd ios
command -v xcodegen >/dev/null || brew install xcodegen
xcodegen generate
device=$(xcrun simctl list devices available -j | python3 -c 'import json,sys; ds=json.load(sys.stdin)["devices"]; print(next(d["udid"] for k in sorted(ds,reverse=True) if ".iOS-" in k for d in ds[k] if d["name"].startswith("iPhone")))')
xcrun simctl boot "$device" || xcrun simctl list devices booted | grep -F "$device"
xcrun simctl bootstatus "$device" -b
xcodebuild -quiet -project DualAgent.xcodeproj -scheme DualAgent -configuration Debug -destination "id=$device" -derivedDataPath "$RUNNER_TEMP/da-sim" CODE_SIGNING_ALLOWED=NO build
bundle="$RUNNER_TEMP/da-sim/Build/Products/Debug-iphonesimulator/DualAgent.app"
xcrun simctl install "$device" "$bundle"
xcrun simctl list devices booted > "$out/simulator.txt"
xcodebuild -version >> "$out/simulator.txt"
id=io.github.fafa888uk.dualagent
for mode in light dark; do
  xcrun simctl ui "$device" appearance "$mode"
  xcrun simctl launch "$device" "$id"
  sleep 3
  xcrun simctl io "$device" screenshot "$out/ios-$mode.png"
  xcrun simctl terminate "$device" "$id"
done
