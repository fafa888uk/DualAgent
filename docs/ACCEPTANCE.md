# DualAgent · 开发版测试记录

[文档目录](README.md) · [各版本发布说明](https://github.com/fafa888uk/DualAgent/releases) · [更新记录](CHANGELOG.zh-CN.md)

这份记录对应 2026-12-02 的开发环境，后续构建请按版本查看发布说明。上游基线 `2ac9d69c52696531b1746222221673b42408486c`。测试环境为 Linux x86-64，运行了官方 Codex CLI `0.172.0-alpha.2` 和 Muse Code `1.4.25`。

## 已执行的检查

| 检查 | 观测结果 |
| --- | --- |
| `npm ci`、`npm run build` | TypeScript 类型检查和 Vite 生产构建通过。 |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib` | Linux 42 项测试通过，覆盖上游的 Muse 消息解析、账号管理、代理、群聊与加密同步，以及新增 Codex 群成员持久化。 |
| `go test -race ./...`、`go vet ./...` | 通过。覆盖账号新增权限、官方设备授权消息的协议测试、两个真实 Git Worktree 的文件隔离、加密队列重载及依赖调度、TLS、配对过期和撤销。授权测试使用本地协议测试进程。 |
| 官方 Codex App Server | 以没有登录的独立目录创建临时本地线程，官方服务确认了预设的 `dualagent_bridge` 工作区权限配置。 |
| `scripts/smoke-bridge.py --device-auth-preflight` | 通过。以官方 Codex 和 Muse Code CLI 验证 TLS 访问控制、一次性二维码、独立账号目录、两种引擎拒绝未授权任务、设备撤销。Bridge 从 OpenAI 取得真实设备授权入口和设备码，轮询和审计未出现该设备码。测试在官方网页身份验证前结束。 |
| Bridge 打包 | Linux amd64/arm64、Windows amd64、macOS Intel/Apple Silicon 的压缩包已构建并通过 ZIP 完整性检查。Linux amd64 包内二进制实际启动。 |
| GitHub Actions | `actionlint` 检查通过。正式发布检查在缺少真实账号和真机验收记录时返回失败。构建、测试及原生包记录见 [GitHub Actions](https://github.com/fafa888uk/DualAgent/actions) 和发布包内的 `BUILD-PROVENANCE.txt`。 |
| Linux 与 Windows 候选包 | 从 [PR 构建](https://github.com/fafa888uk/DualAgent/actions/runs/46853500560) 下载并核验 SHA-256。Linux DEB 解包后的客户端在隔离桌面显示 DualAgent 窗口。Windows NSIS 安装器与 x64 便携版通过文件格式检查，实机安装和启动仍待验证。 |
| 源码和 Git 历史 | Gitleaks v8.24.3 对工作树及已同步的全部 Git 提交扫描为零发现。 |
| LilaShift 基线 | 创建独立 GitHub 分支。6 项本地化测试通过，未产生双 Agent 任务提交。[验收分支记录](LILASHIFT.md) |
| Linux 客户端 | 已构建并打开原生 Tauri 客户端，在隔离显示环境中检查 Muse 首页和 Bridge 配对面板。[Muse 首页](screenshots/dualagent-linux-muse.png) · [Bridge 面板](screenshots/dualagent-linux-bridge.png) |

## 正式版测试清单

| 编号 | 要求 | 状态 |
| --- | --- | --- |
| 1 | 两个 Muse 账号独立登录 | 待真实账号测试 |
| 2 | 两个 Codex 账号独立授权 | 已验证两套隔离目录、未登录拒绝行为和官方设备授权入口，待两个真实账号完成授权 |
| 3 | 账号之间的会话隔离 | Bridge 测试验证跨账号恢复被拒，待两种服务的真实会话验证 |
| 4 | 真实额度和接口限制 | 已接入官方 Codex 额度查询及缺失状态，保留上游 Muse 查询。待验证真实套餐、额度及重置时间 |
| 5 | iPhone 远程操作 Codex | Bridge TLS 协议已测试，待 iPhone 真机与真实 Codex 任务 |
| 6 | Muse 与 Codex 同群协作 | 已接通 Bridge 群成员分发和存储，待双服务联调 |
| 7 | A2A 真实接力 | 有调度逻辑的单元测试，待真实双服务接力 |
| 8 | 手机锁屏后任务持续 | 任务由主机进程持有，待真机锁屏与任务完成验证 |
| 9 | 断线恢复 | 本地协议测试覆盖按任务查询和会话恢复，待真机断网重连 |
| 10 | IPA 自签安装 | GitHub Actions 检查 IPA 架构、Bundle ID 和签名状态，待 iPhone 自签安装 |
| 11 | Windows 安装包运行 | GitHub Actions 已生成 NSIS 和 x64 便携包，待 Windows 实机安装与启动 |
| 12 | 凭证保护 | 已验证 Bridge 审计不记录设备令牌，待目标系统凭证存储与 Muse WebView 的完整审计 |
| 13 | 稳定性、性能和布局 | 待 iOS、Windows 和 macOS 设备回归 |
| 14 | 正式版的真实验收记录 | 待前述真实验证并回填 `docs/acceptance.json` |

## 记录时尚未完成的项目

- **远程任务**。已实现加密排队、依赖、优先级、超时和可选 Git Worktree。运行中任务的自动检查点续跑、暂停、APNs 完成通知、Live Activities 和长期输出归档仍待完成。
- **无人值守开发**。项目级预算、自动重试及修复循环、命令 allowlist、分级审批、强制交叉验收和自动 Commit / PR 待完成。群聊角色提示词已经接入，工具授权按 Bridge 和官方引擎策略执行。
- **同步与安全**。当前有 Muse 增量备份、设备配对、Bridge 主机撤销和目标平台的设备凭证存储。持续跨端项目和任务同步、Face ID 应用锁、账号代理凭据迁移、全量审计尚未完成。
- **客户端体验**。当前玻璃效果为可降级的 CSS 材质。原生 Liquid Glass、触觉反馈、灵动岛、原生动态字号、任务依赖图、交付中心和全部账户额度总表尚未完成。
- **清理与构建**。界面和 IPC 移除了其他服务入口。部分上游兼容实现仍在源码中。目标平台截图、实机验收和正式 Release 仍待完成。

真实授权须由账号所有者在官方网页或 Muse 登录界面完成。iPhone 自签与 Windows 实机验收需要相应设备。
