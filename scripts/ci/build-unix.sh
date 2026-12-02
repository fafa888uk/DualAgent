#!/usr/bin/env bash
# DualAgent CI build script (macOS / Linux) — free GitHub-hosted runners only.
# Detects the project stack actually present in the repo and builds it.
# It never fabricates artifacts: if no buildable target is found it writes a
# detection report and exits successfully for CI, but produces no binaries.
set -uo pipefail

PLATFORM="${1:-unknown}"        # ios | macos-arm64 | macos-x64 | linux-x64 | linux-arm64
COMPONENT="${2:-app}"           # app | bridge
DIST="${GITHUB_WORKSPACE:-$PWD}/dist"
mkdir -p "$DIST"
REPORT="$DIST/detection-${PLATFORM}-${COMPONENT}.txt"
{
  echo "platform=$PLATFORM component=$COMPONENT"
  echo "date=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "commit=${GITHUB_SHA:-local}"
  echo "runner_os=${RUNNER_OS:-unknown} runner_arch=${RUNNER_ARCH:-unknown}"
  echo "--- top level ---"; ls -la
} | tee "$REPORT"

built=0

# ---------- iOS: Xcode project / workspace ----------
if [ "$PLATFORM" = "ios" ]; then
  WS=$(find . -maxdepth 3 -name '*.xcworkspace' -not -path '*/.*' | head -1 || true)
  PRJ=$(find . -maxdepth 3 -name '*.xcodeproj' -not -path '*/.*' | head -1 || true)
  if [ -n "$WS" ] || [ -n "$PRJ" ]; then
    if [ -n "$WS" ]; then TARGET=(-workspace "$WS"); else TARGET=(-project "$PRJ"); fi
    SCHEME=$(xcodebuild "${TARGET[@]}" -list 2>/dev/null | awk '/Schemes:/{f=1;next} f&&NF{print $1;exit}')
    SCHEME="${SCHEME:-DualAgent}"
    echo "Building iOS scheme: $SCHEME" | tee -a "$REPORT"
    xcodebuild "${TARGET[@]}" -scheme "$SCHEME" -configuration Release \
      -sdk iphoneos -derivedDataPath build/DD \
      CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" build || exit 1
    APP=$(find build/DD/Build/Products -maxdepth 2 -name '*.app' -type d | head -1 || true)
    if [ -n "$APP" ]; then
      mkdir -p build/Payload && cp -R "$APP" build/Payload/
      (cd build && zip -qry "$DIST/DualAgent-iOS-unsigned.ipa" Payload)
      built=1
    fi
  fi
fi

# ---------- Swift Package ----------
if [ "$built" = 0 ] && [ -f Package.swift ]; then
  echo "Swift Package detected" | tee -a "$REPORT"
  swift build -c release || exit 1
  BIN_DIR=$(swift build -c release --show-bin-path)
  find "$BIN_DIR" -maxdepth 1 -type f -perm +111 -exec cp {} "$DIST/" \; 2>/dev/null || true
  built=1
fi

# ---------- Go ----------
if [ "$built" = 0 ] && [ -f go.mod ]; then
  echo "Go module detected" | tee -a "$REPORT"
  case "$PLATFORM" in
    linux-arm64) export GOOS=linux GOARCH=arm64 ;;
    linux-x64)   export GOOS=linux GOARCH=amd64 ;;
    macos-arm64) export GOOS=darwin GOARCH=arm64 ;;
    macos-x64)   export GOOS=darwin GOARCH=amd64 ;;
    windows-x64) export GOOS=windows GOARCH=amd64 ;;
  esac
  NAME="DualAgent-${COMPONENT}-${PLATFORM}"
  [ "$GOOS" = windows ] && NAME="${NAME}.exe"
  CGO_ENABLED=0 go build -trimpath -ldflags "-s -w" -o "$DIST/$NAME" . || exit 1
  built=1
fi

# ---------- Rust ----------
if [ "$built" = 0 ] && [ -f Cargo.toml ]; then
  echo "Rust crate detected" | tee -a "$REPORT"
  cargo build --release || exit 1
  find target/release -maxdepth 1 -type f -perm +111 -not -name '*.d' -exec cp {} "$DIST/" \; 2>/dev/null || true
  built=1
fi

# ---------- Node ----------
if [ "$built" = 0 ] && [ -f package.json ]; then
  echo "Node project detected" | tee -a "$REPORT"
  if [ -f package-lock.json ]; then npm ci; else npm install; fi
  npm run build --if-present || exit 1
  if [ -d dist-app ]; then cp -R dist-app/* "$DIST/" 2>/dev/null || true; fi
  built=1
fi

# ---------- Python ----------
if [ "$built" = 0 ] && { [ -f pyproject.toml ] || [ -f setup.py ] || [ -f requirements.txt ]; }; then
  echo "Python project detected" | tee -a "$REPORT"
  python3 -m pip install --upgrade pip >/dev/null 2>&1 || true
  [ -f requirements.txt ] && python3 -m pip install -r requirements.txt
  python3 -m build --wheel --outdir "$DIST" 2>/dev/null || \
    echo "No python build backend produced a wheel; source-only stage." | tee -a "$REPORT"
  built=1
fi

# ---------- Existing build outputs (Tauri / Electron / Flutter / CMake etc.) ----------
if [ "$built" = 0 ]; then
  for d in build/release build/Release out release target/release; do
    if [ -d "$d" ]; then cp -R "$d"/* "$DIST/" 2>/dev/null || true; built=1; fi
  done
fi

if [ "$built" = 0 ]; then
  echo "NO_BUILDABLE_TARGET: no Xcode/Swift/Go/Rust/Node/Python target detected for $PLATFORM/$COMPONENT yet." | tee -a "$REPORT"
  echo "This is expected before the Codex source sync lands; CI stays green, no artifact is fabricated."
fi
exit 0
