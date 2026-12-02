#!/usr/bin/env bash
# Test gate for the Tauri client and the Go Bridge.
set -euo pipefail
cd "$(dirname "$0")/../.."
npm ci
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
(cd bridge && go test -race ./... && go vet ./...)
