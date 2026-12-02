#!/usr/bin/env bash
# DualAgent CI test gate (macOS / Linux). Release is blocked when tests fail.
set -uo pipefail
ran=0; failed=0
if [ -f Package.swift ]; then ran=1; swift test || failed=1; fi
if [ -f go.mod ]; then ran=1; go test ./... || failed=1; fi
if [ -f Cargo.toml ]; then ran=1; cargo test || failed=1; fi
if [ -f package.json ] && grep -q '"test"[[:space:]]*:' package.json; then ran=1; npm test || failed=1; fi
if [ -f pyproject.toml ] || [ -f requirements.txt ]; then
  if python3 -c "import pytest" 2>/dev/null && ls tests test 2>/dev/null | grep -q .; then ran=1; python3 -m pytest -q || failed=1; fi
fi
XCP=$(find . -maxdepth 3 -name '*.xcodeproj' -not -path '*/.*' | head -1 || true)
if [ -n "$XCP" ] && command -v xcodebuild >/dev/null; then
  SCHEME=$(xcodebuild -project "$XCP" -list 2>/dev/null | awk '/Schemes:/{f=1;next} f&&NF{print $1;exit}')
  if [ -n "$SCHEME" ]; then ran=1; xcodebuild -project "$XCP" -scheme "$SCHEME" -destination 'generic/platform=iOS' test CODE_SIGNING_ALLOWED=NO || failed=1; fi
fi
if [ "$ran" = 0 ]; then echo "NO_TESTS_DETECTED: no test target found yet (pre source-sync). Gate passes with this notice."; fi
exit $failed
