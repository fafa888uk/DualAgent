#!/usr/bin/env bash
# DualAgent CI test gate (macOS / Linux). Release is blocked when tests fail.
# Searches the real project layout: root, src-tauri (Rust/Tauri), bridge/server (Go/Rust).
set -uo pipefail
ran=0; failed=0

# Swift / Xcode
if [ -f Package.swift ]; then ran=1; swift test || failed=1; fi

# Go modules anywhere up to depth 3 (bridge/, server/, root)
while IFS= read -r gomod; do
  ran=1
  echo "== go test in $(dirname "$gomod") =="
  (cd "$(dirname "$gomod")" && go test ./...) || failed=1
done < <(find . -maxdepth 3 -name go.mod -not -path './vendor/*' -not -path './node_modules/*' 2>/dev/null)

# Rust: Tauri crate and/or any workspace up to depth 3
while IFS= read -r cargo; do
  ran=1
  echo "== cargo test in $(dirname "$cargo") =="
  (cd "$(dirname "$cargo")" && cargo test --locked 2>/dev/null || cargo test) || failed=1
done < <(find . -maxdepth 3 -name Cargo.toml -not -path './target/*' -not -path './node_modules/*' 2>/dev/null)

# Node / Tauri frontend
if [ -f package.json ] && grep -q '"test"[[:space:]]*:' package.json; then ran=1; npm test || failed=1; fi

# Python
if [ -f pyproject.toml ] || [ -f requirements.txt ]; then
  if python3 -c "import pytest" 2>/dev/null && ls tests test 2>/dev/null | grep -q .; then ran=1; python3 -m pytest -q || failed=1; fi
fi

# Xcode iOS tests
XCP=$(find . -maxdepth 4 -name '*.xcodeproj' -not -path '*/Pods/*' -not -path './node_modules/*' | head -1 || true)
if [ -n "$XCP" ] && command -v xcodebuild >/dev/null; then
  SCHEME=$(xcodebuild -project "$XCP" -list 2>/dev/null | awk '/Schemes:/{f=1;next} f&&NF{print $1;exit}')
  if [ -n "$SCHEME" ]; then ran=1; xcodebuild -project "$XCP" -scheme "$SCHEME" -destination 'generic/platform=iOS' test CODE_SIGNING_ALLOWED=NO || failed=1; fi
fi

if [ "$ran" = 0 ]; then echo "NO_TESTS_DETECTED: no test target found yet (pre source-sync). Gate passes with this notice."; fi
exit $failed
