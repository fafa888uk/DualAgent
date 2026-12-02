# DualAgent

DualAgent 是面向软件项目的 Muse 和 Codex 双引擎开发团队。目标正式版本为 `v1.0.0`。当前源码和 Bridge 包属于开发版。

## 已接入

- 保留上游 Muse 的按账号 WebView 隔离、Cookie 导入、备注、头像、排序、代理测试、额度查询、单聊和群聊代码。可在 iOS 和桌面端切换账号。
- Codex 使用 Bridge 主机上的官方 CLI。每个账号有独立 `CODEX_HOME`、系统凭证存储和会话。支持手机通过 Bridge 发起官方设备码授权、电脑本机浏览器授权、手动切换和重新授权。电脑端可退出单个账号。
- Muse Code 账号使用 Meta 官方 CLI 在独立配置目录中完成授权和执行。Muse 网页账号与 Muse Code 开发账号各自管理。
- 开发中心可配对远端主机，选择授权项目及账号，查看官方模型和推理选项，提交任务、读取输出和差异、取消或继续历史会话。额度来自 `account/rateLimits/read`，缺少的窗口、重置时间或额外额度显示为暂不支持。
- Bridge 持久化等待执行的任务，支持前置任务、优先级、取消和并行上限。任务完成时将实际差异及终端输出节选交给群聊。
- 在项目中登记 Muse Code 和 Codex 成员可参与同一群聊。沿用成员角色、点名、评审和 A2A 编排。项目启用 Worktree 后，每个并行任务拥有独立的工作树和分支。
- 支持 Muse 配置和聊天的局域网扫码、WebDAV、加密文件备份。同步载荷省略账号 Cookie 和代理凭证。Bridge 设备认证通过独立流程完成。
- iOS 管理页提供消息、团队、项目、任务及我的，额度中心位于「我的」。支持系统、浅色、深色及 OLED 外观。

## 文档与验证

- [应用安装与构建](docs/INSTALL.md)
- [Bridge 安装、授权与配对](docs/BRIDGE.md)
- [验收记录与已知缺口](docs/ACCEPTANCE.md)
- [LilaShift 独立验收分支记录](docs/LILASHIFT.md)
- [上游源码分析](docs/UPSTREAM.md)
- [中文更新日志](docs/CHANGELOG.zh-CN.md) · [English changelog](docs/CHANGELOG.en.md)
- [依赖及声明的许可证](DEPENDENCIES.md)

正式 tag 只有在构建、自动测试和验收记录均通过时才能发布。带后缀的 tag 使用预发布通道。

## 许可证

源自 ldjx7 开发的[叠号（Multi-Agent Account Manager）](https://github.com/ldjx7/multi-agent-account-manager)。保留 [Apache-2.0 LICENSE](LICENSE) 和 [NOTICE](NOTICE) 中的原作者署名、版权和源码版本。
