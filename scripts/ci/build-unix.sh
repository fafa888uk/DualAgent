#!/usr/bin/env bash
# DualAgent CI builds on standard GitHub-hosted runners.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
output="${DUALAGENT_ARTIFACT_DIR:-$root/release-dist}"
mkdir -p "$output"
cd "$root"

case "${1:?specify the build target}" in
  ios)
    bash scripts/build-ios-ipa.sh
    artifact="$root/src-tauri/target/ios/dualagent-ios-unsigned.ipa"
    unzip -tq "$artifact"
    work="$(mktemp -d)"
    unzip -q "$artifact" -d "$work"
    apps=("$work"/Payload/*.app)
    [[ "${#apps[@]}" == 1 ]]
    plist="${apps[0]}/Info.plist"
    plutil -lint "$plist"
    executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$plist")
    [[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist")" = io.github.fafa888uk.dualagent ]]
    [[ "$(lipo -archs "${apps[0]}/$executable")" = arm64 ]]
    [[ ! -e "${apps[0]}/_CodeSignature" && ! -e "${apps[0]}/embedded.mobileprovision" ]]
    cp "$artifact" "$output/dualagent-ios-unsigned.ipa"
    ;;
  macos-universal)
    # Stage the universal Bridge binary as an app resource (one-click Bridge).
    mkdir -p "$root/src-tauri/resources/bridge"
    (cd "$root/bridge" && CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -trimpath -o /tmp/bridge-arm64 . && CGO_ENABLED=0 GOOS=darwin GOARCH=amd64 go build -trimpath -o /tmp/bridge-amd64 . && lipo -create /tmp/bridge-arm64 /tmp/bridge-amd64 -output "$root/src-tauri/resources/bridge/dualagent-bridge")
    npm run tauri -- build --target universal-apple-darwin --bundles app --ci
    apps=("$root"/src-tauri/target/universal-apple-darwin/release/bundle/macos/*.app)
    [[ "${#apps[@]}" == 1 && -d "${apps[0]}" ]]
    stage="$(mktemp -d)"
    cp -R "${apps[0]}" "$stage/"
    ln -s /Applications "$stage/Applications"
    hdiutil create -volname DualAgent -srcfolder "$stage" -ov -format UDZO "$output/dualagent-macos-universal.dmg"
    hdiutil verify "$output/dualagent-macos-universal.dmg"
    ;;
  linux-x64)
    mkdir -p "$root/src-tauri/resources/bridge"
    (cd "$root/bridge" && CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -trimpath -o "$root/src-tauri/resources/bridge/dualagent-bridge" .)
    npm run tauri -- build --target x86_64-unknown-linux-gnu --bundles deb --ci
    packages=("$root"/src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb/*.deb)
    [[ "${#packages[@]}" == 1 && -f "${packages[0]}" ]]
    [[ "$(dpkg-deb --field "${packages[0]}" Architecture)" = amd64 ]]
    cp "${packages[0]}" "$output/dualagent-linux-amd64.deb"
    ;;
  bridge)
    bash scripts/package-bridge.sh "$output"
    ;;
  *)
    printf 'Unsupported build target %s\n' "$1" >&2
    exit 2
    ;;
esac
