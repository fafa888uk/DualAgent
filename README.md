<p align="center"><img src="src-tauri/icons/128x128.png" width="76" alt="DualAgent"></p>
<h1 align="center">DualAgent</h1>
<p align="center"><strong>在电脑上运行开发任务，在 iPhone 上看进度和代码差异。</strong></p>
<p align="center"><a href="https://github.com/fafa888uk/DualAgent/releases"><strong>下载预发布版</strong></a> · <a href="docs/INSTALL.md">安装</a> · <a href="docs/BRIDGE.md">配对电脑</a> · <a href="docs/CHANGELOG.zh-CN.md">更新记录</a></p>

开发任务由电脑上的 Bridge 执行。手机配对后，可以选项目、看输出、取消排队的任务，或从上次停下的地方继续。代码和工作目录留在电脑上。

## 先连上一个项目

1. **电脑端**　从 [Releases](https://github.com/fafa888uk/DualAgent/releases) 选对应平台的软件包，核对 `SHA256SUMS.txt`。目前提供的是预发布版本。
2. **连接设备**　在开发电脑上启动 [Bridge](docs/BRIDGE.md)，只登记希望在移动端访问的项目。用客户端完成配对，确认主机和项目名称。
3. **试一个任务**　打开项目，选择已登录的账号。提交后可以在任务页查看队列、终端输出和实际改动。

## 工作台

| 场景 | 可以做什么 |
| :-- | :-- |
| 切换账号 | 分开管理登录状态、会话和额度。网页账号与命令行账号独立。 |
| 并行开发 | 设置任务依赖、优先级和并发上限。启用 Git Worktree 后，各任务在独立工作树与分支中运行。 |
| 回看改动 | 按项目查找历史任务，在会话中查看差异和终端输出摘要。 |
| 换一台设备 | 通过局域网、WebDAV 或加密文件同步聊天与配置。账号 Cookie 与代理凭据不随同步包传输，Bridge 设备需要单独配对。 |

<details>
<summary>查看 Linux 客户端的账号页与配对窗口</summary>

[![账号页](docs/screenshots/dualagent-linux-muse.png)](docs/screenshots/dualagent-linux-muse.png)
[![Bridge 配对窗口](docs/screenshots/dualagent-linux-bridge.png)](docs/screenshots/dualagent-linux-bridge.png)

</details>

## 开发与构建

桌面端采用 Tauri、Rust 和 TypeScript，iOS 客户端使用 SwiftUI。[Bridge](bridge/) 用 Go 编写，为不同的命令行工具和账号分别保存配置与授权。

- [客户端安装与构建](docs/INSTALL.md) · [Bridge 权限与设备管理](docs/BRIDGE.md) · [构建与发布](docs/BUILD-AND-RELEASE.md) · [源码记录](docs/PROJECT_NOTES.md)
- [测试范围及已知限制](docs/ACCEPTANCE.md) · [紫序项目集成记录](docs/LILASHIFT.md) · [English changelog](docs/CHANGELOG.en.md)

## 来源与许可

基于 ldjx7 的 [叠号（Multi-Agent Account Manager）](https://github.com/ldjx7/multi-agent-account-manager) 开发。原项目版权、版本和改动说明见 [NOTICE](NOTICE) 与 [上游记录](docs/UPSTREAM.md)。

[Apache-2.0](LICENSE) · [第三方依赖](DEPENDENCIES.md)
