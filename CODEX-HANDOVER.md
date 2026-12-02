# DualAgent 与 Codex 云端交接 / Codex Handover

## 仓库 / Repository

- 地址：https://github.com/fafa888uk/DualAgent
- 可见性：Public（公开）
- 默认分支：main
- 描述：Muse + Codex 多账号管理与双引擎 AI 协同开发平台

## 分工 / Roles

- Muse（本次）：创建公开仓库、配置 GitHub 权限、准备免费编译环境、
  配合 Codex 完成源码同步、检查构建与发布权限。
- Codex：继续实际代码开发、修复、测试、构建及交付。
- 现有开发成果位于 Codex 云端环境，基准提交：`d8de7af`。
  禁止重新创建项目源码，禁止覆盖已有开发成果；源码由 Codex 同步推送到
  本仓库 main 分支。

## Codex 访问 / Codex access

Codex 通过 OpenAI 官方 GitHub App 授权访问本仓库（不是 Muse 的 GitHub App）。

已核查（2026-12-02）：ChatGPT Codex Connector 已安装，Repository access 为
All repositories（自动包含本仓库）；权限为 checks / commit statuses / metadata
只读，actions / code / issues / pull requests / workflows 读写。Codex 侧访问
权限已就绪，无需再改。仓库 Workflow permissions 已设为 Read and write，
Actions 允许全部工作流。同步前仍请确认：

1. 在 ChatGPT / Codex 的 GitHub 连接设置中，授权仓库包含
   `fafa888uk/DualAgent`（或安装范围为 All repositories）。
2. App 权限至少包含：Contents Read and Write、Pull Requests Read and Write、
   Issues Read and Write；Actions / Workflows 按构建需求授权；
   Releases 由 GitHub Actions 使用仓库 `GITHUB_TOKEN`（contents: write）
   自动创建与上传，无需额外凭证。
3. 若出现 HTTP 403：多为 App 未选中本仓库或缺少 Workflows 权限
   （写入 `.github/workflows/*` 需要 workflows 权限），在 GitHub
   Settings → Installations 中对应 App 的配置里补齐，不要扩大到无关权限。

## 首次同步注意事项 / First sync notes

- 本仓库初始提交仅包含基础设施文件（`scripts/ci/*`、`.github/workflows/*`、
  `docs/*` 与本文件），不含项目源码、README 与 .gitignore（按要求未初始化）。
- Codex 同步源码时请保留上述 CI 文件；如需调整构建脚本以适配真实工程结构，
  直接在本仓库修改 `scripts/ci/*` 与工作流。
- 公开前已确认初始提交不含任何账号凭证、Cookie、Token 或签名私钥；
  后续提交同样禁止提交此类敏感信息（建议同步时一并检查 Git 历史）。
- 上游开源许可证及版权声明随源码同步一并带入，发布时由
  `scripts/ci/collect-licenses.sh` 生成许可证清单。

## 构建与发布 / Build & release

见 `docs/BUILD-AND-RELEASE.md`。仅使用免费标准 Hosted Runner，
测试失败禁止发布正式版。
