# 上游源码分析

分析版本为上游默认分支 `main` 的 `2ac9d69c52696531b1746222221673b42408486c`（`v0.3.1`）。版权为 Copyright 2026 ldjx7，Apache License 2.0。源码从该提交的 GitHub 归档导入，在本地以单独的基线提交保留原文。许可证允许衍生与分发，需保留相关声明并标明修改。[上游源码](https://github.com/ldjx7/multi-agent-account-manager/tree/2ac9d69c52696531b1746222221673b42408486c) · [许可证](../LICENSE)

| 机制 | 上游源码 |
| --- | --- |
| 架构 | 前端为 TypeScript 和 Vite，管理页调用 Tauri 2 IPC。Rust 的 `SessionManager` 管理账号、窗口、任务和持久化，移动端账号会话插件使用 Swift 和 Kotlin。`storage.rs` 处理 JSON 数据迁移和原子写入。 |
| 账号隔离 | 以账号 UUID 选择独立浏览容器。Windows 使用 WebView2 数据目录，macOS 和 iOS 17 及以上使用标识化 `WKWebsiteDataStore`，Android 上游使用 WebView 多配置文件。各平台分开实现 Cookie 插入、提取、清除。`platform.rs` 和 `proxy_bridge.rs` 负责代理配置、检测及本地转发。 |
| Muse 登录与额度 | `providers.rs` 规定入口和域名范围。会话管理器处理登录状态、邮箱及额度刷新，`protocol_muse.rs` 实现 Noise、Protobuf、GraphQL/WebSocket 通道。WebView 可处理原生协议未覆盖的操作。套餐和额外额度来自上游监听和探测的业务返回，服务端变化会影响兼容性。 |
| 群聊 | 群组、角色、消息、上下文和会话绑定以 `GroupChatRecord` 等结构储存。Rust 管理任务队列和流式状态。并行、评审与接力由 `session_manager.rs` 调度，`group_transport.rs` 在上游连接通用 API 和本地 CLI。DualAgent 接入独立的 Codex Bridge 通道。 |
| 多端同步 | `sync_bundle.rs` 使用 AES-256-GCM 与 PBKDF2 支持文件备份、局域网临时分享、WebDAV 及可选的加密中继。接收端增量合并。上游可导出 Cookie 和外部 Agent 配置。DualAgent 默认排除 Cookie、代理和外部凭据，并移除了第三方中继入口。 |
| 构建 | 上游使用 GitHub Actions 生成 macOS、Windows、iOS、Android 安装包。iOS 通过 `scripts/build-ios-ipa.sh` 生成未签名包。DualAgent 停用上游更新入口，加入 Bridge、多平台包和正式发布门槛。 |

Codex 的 OAuth 回调与设备授权委托官方 CLI。Bridge 经 stdio 读取 App Server 的账号、额度和模型，并通过命名权限配置执行线程及任务。[App Server](https://learn.chatgpt.com/docs/app-server) · [官方授权](https://learn.chatgpt.com/docs/auth) · [权限配置](https://learn.chatgpt.com/docs/permissions)
