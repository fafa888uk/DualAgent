<p align="center"><img src="src-tauri/icons/128x128.png" width="68" alt="DualAgent"></p>

<h1 align="center">DualAgent</h1>

<p align="center"><strong>电脑上跑任务，iPhone 上看改动</strong></p>

<p align="center"><a href="https://github.com/fafa888uk/DualAgent/releases"><strong>下载预发布版</strong></a> · <a href="docs/INSTALL.md">安装</a> · <a href="docs/BRIDGE.md">配对电脑</a> · <a href="docs/CHANGELOG.zh-CN.md">更新记录</a></p>

任务在电脑上跑，进度在 iPhone 上看。电脑保持开机并运行 Bridge，配对后，你可以在手机上查看终端输出、对比代码改动，或取消还在排队的任务。当前提供预发布版，iPhone 安装包需要自行签名。

![Linux 桌面端的 Bridge 配对窗口](docs/screenshots/dualagent-linux-bridge.png)

*Linux 桌面端实拍：Bridge 配对窗口。*

## 第一次连接

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/pair-dark.svg">
    <img src="docs/images/pair-light.svg" width="672" alt="Bridge 运行在开发电脑上，iPhone 配对后通过 HTTPS 查看任务">
  </picture>
</p>

1. **选安装包**　按 [安装说明](docs/INSTALL.md) 选择桌面端、iPhone 客户端或独立 Bridge。iOS 的 IPA 需要自行签名。
2. **在电脑上启动 Bridge**　登记一个测试项目，确认项目路径和允许访问的账号，生成一次性连接码。[配置电脑](docs/BRIDGE.md)
3. **用手机配对**　扫描二维码，核对主机和项目名称。先试着跑一组测试，看看终端输出是否同步。

## 账号、任务和同步

- **账号与会话**　分别管理 Codex 和 Muse Code 的登录、会话和额度。网页账号与命令行账号分开。
- **并行任务**　按依赖和优先级排队。启用 Git Worktree 后，各项任务可以使用独立工作树和分支。
- **历史与同步**　按项目查任务和差异。可通过局域网、WebDAV 或加密文件同步聊天与配置；账号 Cookie 和代理凭据不随同步包传输。新设备需要单独配对。

<details>
<summary>查看 Linux 客户端的账号页</summary>

[![账号页](docs/screenshots/dualagent-linux-muse.png)](docs/screenshots/dualagent-linux-muse.png)

</details>

## 开发与构建

桌面端使用 Tauri、Rust 和 TypeScript，[Bridge](bridge/) 用 Go 编写。iPhone 有两条构建路径：发布流程中的 `dualagent-ios-unsigned.ipa` 使用 Tauri；[原生 SwiftUI 工程](ios/README.md) 单独构建，界面入口略有不同。

[文档目录](docs/README.md) · [构建与发布](docs/BUILD-AND-RELEASE.md) · [测试记录](docs/ACCEPTANCE.md) · [紫序联调](docs/LILASHIFT.md) · [English changelog](docs/CHANGELOG.en.md)

## 来源与许可

基于 ldjx7 的 [叠号（Multi-Agent Account Manager）](https://github.com/ldjx7/multi-agent-account-manager) 开发。原项目版权、版本和改动说明见 [NOTICE](NOTICE) 与 [上游记录](docs/UPSTREAM.md)。

[Apache-2.0](LICENSE) · [第三方依赖](DEPENDENCIES.md)
