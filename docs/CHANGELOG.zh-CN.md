# DualAgent v0.1.1-beta.1（测试版）

- 修复：补齐全部 18 个未注册的 Tauri 命令（共 93 个命令全部注册），新增自动化守卫，杜绝“功能定义了但前端调用失败”。
- 修复：CI 测试门禁接通，测试失败不再构建与发布。
- 安全：accounts.json 中的 API Key 与代理凭据改为本机密钥 AES-256-GCM 加密落盘（旧明文自动迁移）；局域网同步令牌改用 PBKDF2 派生并增加失败锁定；Bridge 设备令牌 30 天过期、任务按设备隔离；Relay 创建接口新增共享密钥鉴权。
- 新增：浏览器管理中心——自动检测 Chrome/Edge/Brave/Firefox，Muse 登录优先使用外部 Chrome，每个账号独立浏览器配置目录，WebView 保留为兼容回退；附 CEF 评估文档。
- 新增：网络诊断——系统代理自动检测（兼容 Clash Verge Rev），一键检测 Facebook/Meta AI/ChatGPT/OpenAI 的 DNS、TCP、TLS、HTTP 状态，ERR_CONNECTION_CLOSED 给出具体修复建议。
- 新增：Bridge 一键连接——安装包内置 Bridge，一键初始化（本地 HTTPS、空闲端口、默认仅本机监听）、启动/停止/重启、一次性扫码配对、设备管理与撤销、登录后自动恢复。
- 优化：工具中心（首次引导、浏览器管理、网络诊断、Bridge 服务、高级设置说明）与玻璃质感界面；账号体系聚焦 Muse 与 Codex，Codex 官方授权不强制 API Key。
- 已知限制：外部浏览器登录取决于站点官方流程是否支持外部回跳；Relay 需部署侧配置 RELAY_CREATE_SECRET；局域网同步双端需同为 0.1.1+。详见 docs/USER-GUIDE-v0.1.1.md 与 docs/SECURITY-REVIEW-v0.1.1.md。

# DualAgent 开发版

- 保留叠号 Muse 会话和额度代码，并增加 Codex 开发中心及移动端额度入口。
- Bridge 接入官方 ChatGPT 设备授权和浏览器回调，使用独立 Codex 目录与系统凭证存储。具有账号授权权限的手机可新增 Codex 账号。
- 接入官方 Muse Code 工程执行，并支持群聊中的双引擎开发成员。
- 增加持久化任务队列、前置依赖、优先级和独立 Git Worktree。
- 增加基于 HTTPS 的设备二维码配对、设备撤销、任务输出和会话恢复。
- 增加 Windows、macOS、iOS 及 Bridge 构建工作流。正式版需通过实际验收。
