# DualAgent 构建与发布 / Build & Release

## 免费编译策略 / Free build policy

- 仅使用 GitHub Actions 面向公开仓库提供的免费标准 Hosted Runner：
  `macos-latest`、`windows-latest`、`ubuntu-latest`。
- Only free standard GitHub-hosted runners for public repositories are used.
- 严格禁止付费 Larger Runner、付费云编译服务及任何未经授权的付费服务。
  Larger runners and paid build services are strictly prohibited.
- 免费资源暂时不可用时等待或重新调度，不自动切换付费资源。
- 已启用：依赖缓存（actions/cache）、重复任务自动取消（concurrency
  cancel-in-progress）、矩阵并行构建、测试门禁（测试失败禁止发布正式版）。

## 自动构建产物 / Artifacts

`Build` 工作流（push / PR / 手动触发）在三大 Runner 上按目标矩阵构建：

- iOS 未签名 IPA（支持自签安装）/ unsigned iOS IPA
- Windows x64 应用与便携版 ZIP / Windows x64 app + portable ZIP
- Windows Bridge
- macOS Apple Silicon / Intel 客户端与 Bridge
- Linux x64 客户端、Linux x64 / ARM64 Bridge

构建脚本 `scripts/ci/build-unix.sh`、`scripts/ci/build-windows.ps1` 会自动识别
仓库中实际存在的工程类型（Xcode / Swift Package / Go / Rust / Node / .NET /
Python），只构建真实存在的目标，绝不生成虚假产物；未同步源码前输出检测报告。

每个目标同时生成 SHA-256 校验文件（SHA256SUMS-*.txt）。

## 自动发布 / Releases

推送版本标签即可发布：

```bash
git tag v1.0.0        # 正式版 Latest
git tag v1.0.0-beta.1 # 测试版 Pre-release
git push origin --tags
```

`Release` 工作流会：先跑测试门禁 → 多平台构建 → 汇总产物 → 生成
`SHA256SUMS.txt`、`BUILD-PROVENANCE.txt`（构建来源）、中英文 `RELEASE-NOTES.md`
（更新日志）与 `LICENSES.md`（许可证清单）→ 创建 GitHub Release 并上传全部
安装包。标签含 `-alpha/-beta/-rc/-pre/-test` 时自动标记为 Pre-release，
否则为 Latest。历史版本全部保留。

禁止上传账号凭证、Cookie、Token 与签名私钥；工作流权限仅为完成构建发布
所需的最小权限（Build: contents read；Release: contents write）。
