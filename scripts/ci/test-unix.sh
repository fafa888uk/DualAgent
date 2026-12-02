#!/usr/bin/env bash
# Test gate for the Tauri client and the Go Bridge.
set -euo pipefail
cd "$(dirname "$0")/../.."
npm ci
python3 scripts/ci/check-tauri-commands.py
python3 scripts/ci/check-frontend-calls.py
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
(cd bridge && go test -race ./... && go vet ./...)
