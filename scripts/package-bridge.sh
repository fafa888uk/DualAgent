#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$1"
output="$(cd "$1" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cd "$root/bridge"
go mod download
qr_module="$(go list -m -f '{{.Dir}}' github.com/skip2/go-qrcode)"
build_flags=(-trimpath)
if [[ "${GITHUB_REF_TYPE:-}" == tag ]]; then
  tag="${GITHUB_REF_NAME:?missing GitHub release tag}"
  [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[a-z]+\.[0-9]+)?$ ]]
  build_flags+=("-ldflags=-X main.version=${tag#v}")
fi

for target in linux/amd64 linux/arm64 darwin/amd64 darwin/arm64 windows/amd64; do
  system="${target%/*}"
  architecture="${target#*/}"
  name="dualagent-bridge-$system-$architecture"
  directory="$stage/$name"
  mkdir "$directory"
  executable="dualagent-bridge"
  if [[ "$system" == windows ]]; then
    executable+=.exe
  fi
  CGO_ENABLED=0 GOOS="$system" GOARCH="$architecture" go build "${build_flags[@]}" -o "$directory/$executable" .
  cp "$root/LICENSE" "$root/NOTICE" "$root/docs/BRIDGE.md" bridge.example.json "$directory/"
  cp "$qr_module/LICENSE" "$directory/go-qrcode-LICENSE"
  (cd "$stage" && zip -qr "$name.zip" "$name")
  mv "$stage/$name.zip" "$output/$name.zip"
done
