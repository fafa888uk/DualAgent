#!/usr/bin/env bash
# Generates bilingual (zh-CN + English) release notes from git history.
# Usage: release-notes.sh <tag> <output-file>
set -uo pipefail
TAG="${1:-dev}"
OUT="${2:-RELEASE-NOTES.md}"
PREV=$(git describe --tags --abbrev=0 "${TAG}^" 2>/dev/null || true)
RANGE="HEAD"; [ -n "$PREV" ] && RANGE="${PREV}..HEAD"
{
  echo "# DualAgent ${TAG}"
  echo
  echo "## 更新日志（简体中文）"
  echo
  if [ -n "$PREV" ]; then echo "自 ${PREV} 以来的变更："; echo; fi
  git log $RANGE --pretty='- %s (%h)' 2>/dev/null || echo "- 初始版本"
  echo
  echo "## Changelog (English)"
  echo
  if [ -n "$PREV" ]; then echo "Changes since ${PREV}:"; echo; fi
  git log $RANGE --pretty='- %s (%h)' 2>/dev/null || echo "- Initial release"
  echo
  echo "## 校验 / Verification"
  echo
  echo "- SHA-256 校验见随附的 SHA256SUMS.txt / See SHA256SUMS.txt attached to this release."
  echo "- 构建来源 / Build provenance: GitHub Actions (free standard hosted runners), commit ${GITHUB_SHA:-local}, run ${GITHUB_RUN_ID:-local}."
  echo "- iOS IPA 为未签名包，请使用个人证书自签后安装 / The iOS IPA is unsigned; re-sign it with your own certificate before installing."
} > "$OUT"
echo "Wrote $OUT"
