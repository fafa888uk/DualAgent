#!/usr/bin/env bash
# Collects license inventory: upstream LICENSE files + dependency manifests.
# Usage: collect-licenses.sh <output-file>
set -uo pipefail
OUT="${1:-LICENSES.md}"
{
  echo "# DualAgent 许可证清单 / License Inventory"
  echo
  echo "Generated: $(date -u +%Y-%m-%dT%H:%M:%SZ)  Commit: ${GITHUB_SHA:-local}"
  echo
  echo "## 项目许可证 / Project license files"
  echo
  found=0
  for f in LICENSE LICENSE.md LICENSE.txt COPYING NOTICE; do
    if [ -f "$f" ]; then echo "- $f"; found=1; fi
  done
  [ "$found" = 0 ] && echo "- （上游许可证文件随 Codex 源码同步后纳入 / Upstream license file arrives with the Codex source sync）"
  echo
  echo "## 依赖清单 / Dependency manifests"
  echo
  for f in Package.resolved package-lock.json yarn.lock pnpm-lock.yaml Cargo.lock go.sum requirements.txt Podfile.lock; do
    [ -f "$f" ] && echo "- $f"
  done
  echo
  echo "第三方组件的完整许可证文本以各组件自带文件为准 / Full license texts of third-party components are those shipped by each component."
} > "$OUT"
echo "Wrote $OUT"
