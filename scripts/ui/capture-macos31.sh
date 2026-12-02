#!/usr/bin/env bash
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_OS:-}" == macOS ]] || { echo "Ephemeral macOS CI only" >&2;exit 2; }
image="$1"; out="$PWD/ui-evidence"; mkdir -p "$out"
mount=$(mktemp -d "$RUNNER_TEMP/dualagent-mount.XXXXXX")
stage=$(mktemp -d "$RUNNER_TEMP/dualagent-stage.XXXXXX")
hdiutil verify "$image" > "$out/dmg-verification.txt"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$image"
pid=''
cleanup(){ if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then kill "$pid" || true; fi; hdiutil detach "$mount" >/dev/null || true; }
trap cleanup EXIT
apps=("$mount"/*.app)
[[ ${#apps[@]} -eq 1 && -d "${apps[0]}" ]]
app="$stage/DualAgent.app"; ditto "${apps[0]}" "$app"
plist="$app/Contents/Info.plist"
executable=$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' "$plist")
bin="$app/Contents/MacOS/$executable"
[[ -x "$bin" ]]
{ sw_vers;printf 'source=build31\n';shasum -a 256 "$image";lipo -archs "$bin"; /usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$plist"; } >"$out/macos-provenance.txt"
swiftc scripts/ui/mac-window.swift -o "$stage/probe"
open -n "$app"
for _ in {1..40}; do
  pid=$(ps ax -o pid= -o command= | awk -v executable="$bin" 'index($0, executable) && $0 !~ /awk / {print $1;exit}')
  [[ -n "$pid" ]] && break; sleep 1
done
[[ -n "$pid" ]] || { echo 'The original application did not start' >&2;exit 2; }
# Limit to a user-facing window from the exact launched bundle; never screenshot an unrelated desktop.
for _ in {1..20};do
  kill -0 "$pid" || { echo 'The packaged application exited' >&2;exit 3; }
  window=$("$stage/probe" window "$pid") || { sleep 2;continue; }
  if screencapture -x -o -l "$window" "$stage/candidate.png" &&
     "$stage/probe" inspect "$stage/candidate.png" >"$out/macos-ui.txt";then
     cp "$stage/candidate.png" "$out/macos-workspace.png";sips -g pixelWidth -g pixelHeight "$out/macos-workspace.png" >>"$out/macos-provenance.txt";exit 0
  fi
  sleep 3
done
echo 'No verifiable nonblank DualAgent workspace was captured; not substituting an image.' >&2;exit 4
