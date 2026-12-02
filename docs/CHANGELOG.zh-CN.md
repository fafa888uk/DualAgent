## 0.3.0-rc.1（2026-12-02）

- 新增：Windows 全新工作台与左侧导航（PR #6）——工作台真实计数、9 条路由、账号搜索、八种主题（system/light/dark/oled/aurora/glacier/graphite/custom，自定义品牌色含 4.5:1 对比度修正）、长对话渐进加载（首屏 64 条、按需续载，2000 条合成数据首屏渲染中位耗时由 253.3 ms 降至 10.0 ms）。
- 新增：iOS 原生 SwiftUI 与桌面端统一外观——五 Tab（消息/团队/项目/任务/我的）、八种主题与桌面端同名同逻辑、Liquid Glass 双守卫降级（iOS 26 glassEffect / 低版本 Material / Reduce Transparency 纯色面）、项目页 GitHub 仓库动态（手动触发、无凭据独立会话、拒绝重定向、错误不伪装成功）、任务页状态筛选与搜索、取消任务二次确认、同项目刷新合并防竞态。
- 修复（Issue #5）：Windows 便携 ZIP 此前不含 dualagent-bridge.exe，干净环境无内置 Bridge 可用。现便携包分阶段打包 Bridge 至三处客户端候选查找位置，并对最终 ZIP 做归档内容断言（缺 Bridge 或主 exe 即构建失败）；已由 CI 构建产物实证（含断言的 Windows 构建通过、ZIP 内容核验含 Bridge）。
- 修复：Windows UI 证据链三处缺陷——目标匹配运算符优先级错误、截图脚本吞掉 node 真实错误且不检测 WebView2 Runtime、工作流 before/after 共用一个工件等待截止。证据脚本已改为 Stage A/B 分阶段诊断；复跑已定案失败在 Stage A（打包应用未采纳 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS 注入的调试参数，CDP 端口从不打开），Windows 打包应用截图验收仍未通过，待应用侧受控调试入口方案，不记为通过。
- 门禁：Tauri 命令 ACL 全链扩展为 132/132（新增 workspace_github_read 本地只读权限）；前端构建、命令守卫与 CI Test gate（含 cargo test、go test）在合并前全部通过。
- 真机：0.2.2 原生 IPA 已在真实 iPhone 验证首页与 Bridge 在线（2026-12-02）；0.3.0 的真机逐页验收待安装本版 IPA 后执行。正式版（Latest）发布仍受仓库验收门禁约束：docs/acceptance.json 中真实账号与真机项未全部通过前，本版以 rc 预发布形式交付，版本号与产物均为 0.3.0。

## 0.2.2-beta.1（2026-12-02）

- 严重修复：工具中心与协同平台的表单参数丢失。run() 进入 busy 状态时 paint() 以「处理中…」重建界面并销毁输入框，随后动作再读取表单值，导致浏览器类型、自定义 Chrome 路径、WebView 回退开关、Bridge 局域网 IP、配对设备名称、指定账号网络诊断，以及协同平台的工作模式、群组仓库/路径、记忆条目、总任务标题等参数全部读空。现已引入表单快照机制：重建前快照全部输入值、重建后回填，动作读取时元素不存在则回退快照；失败弹窗后界面恢复且输入保留。
- 修复：Bridge 配对授权不再固定为 false。配对页新增「允许该设备新增账号并发起官方授权」复选框（默认不勾选），勾选状态随配对参数传递到 Bridge 的设备授权记录；文案明确授权范围（新增 Codex 账号、官方授权、登记项目、执行任务）。
- 新增：Bridge 页在本机 Bridge 已启动时直接展示本机连接地址与「已在本机运行」状态，配对串生成后可一键复制，Windows 本机使用不再需要手动拼接连接串。TLS 证书验证保持不放松。
- 修复：本机 CLI 检测严格化。此前仅按文件名在 PATH 中命中即报告存在，可能把 Claude 桌面版误识别为 Muse CLI；现改为文件名 + --version 输出双重校验（带 3 秒超时，防止 GUI 程序挂起检测），并支持 DUALAGENT_CODEX_CLI / DUALAGENT_CLAUDE_CLI 环境变量手动指定路径。
- 修复：Bridge 状态识别登录自启等外部拉起的实例。无 runtime.json 记录时改为探测配置的监听地址，能连通即报告运行中，避免重复启动时因端口占用报错；停止操作仍只针对本应用记录的 PID，不会误杀外部实例。
- 新增：Bridge 状态返回已保存的局域网 IP 与自动检测到的局域网 IP，初始化输入框自动回填检测结果，用户可手动修改。
- 新增 CI 门禁：scripts/ci/check-frontend-calls.py 审计前端全部 invoke 调用（含 callCommand 动态分发通道的字面量调用点），被调用但未注册的命令直接阻断测试门禁；已注册但前端未调用的命令仅警告。
- 新增：scripts/ci/smoke-windows.ps1 便携版冒烟脚本（解压、启动、存活断言、按 PID 安全停止），供 Windows CI 构建后执行（build.yml 接入补丁需网页端合入）。

## 0.2.1-beta.1（2026-12-02）

- 严重修复：Tauri ACL 权限链断裂。lib.rs 注册 131 个命令，但 build.rs AppManifest 仅声明 55 个、capabilities 仅授权 55 个，导致 76 个命令在真实运行时被 ACL 拒绝（含 save_browser_settings 等浏览器、Bridge、记忆、调度、审批、额度、群组、更新、代理池命令）。现已全量补齐：声明 131、授权 131。
- 新增永久 CI 门禁：scripts/ci/check-tauri-commands.py 扩展为全链检查（定义 → 注册 → AppManifest → Capability → 越权检查），任一环节缺失即阻断发布。
- 权限边界不变：全部应用命令仅授予本地 manager WebView（local: true），远程账号网页不获得任何本地命令权限，无通配符授权。
- 说明：v0.2.0-beta.1 的 Windows 构建存在上述缺陷，其发布流水线已取消，请勿使用；本版为修复版。

# DualAgent v0.2.0（开发版，未发布）

- 新增：Project Memory Engine 项目共享记忆引擎——目标/需求/版本/架构/任务状态/已知错误/测试与编译结果/审核意见/下一步计划持久化；条目版本化 + 项目内序号增量同步；并发修改产生冲突标记不静默覆盖；敏感条目 enc:v1: 加密落盘；为成员生成结构化上下文包（关键词/标签检索，非语义检索）；结构化交接报告写入记忆并可导出 Markdown。
- 新增：中央任务调度引擎——任务唯一 ID/依赖/优先级/验收标准/交付证据；流水线模板拆解（非 AI 拆解）；按能力与负载自动分配（Muse 默认统筹审核、Codex 默认开发）；上下文包前置校验（无上下文包不得开工）；任务租约 + 心跳、掉线回收替补、幂等防重复、重启断点恢复（running 不伪装存活）、全局紧急停止；无证据不得完成、审核退回原责任人。
- 新增：Muse 自动审批策略引擎——按项目/账号/操作/风险一次配置持续生效；低风险白名单自动通过并写审计记录；删仓库/改账号安全/扩权限/付费/导出密钥永远人工，策略不可白名单化；策略可撤销；平台原生审批不绕过。
- 新增：群组自动初始化与自动组队——建群即生成记忆空间、任务池、能力权限矩阵、默认审批策略、文件索引快照、GitHub 绑定与免费构建配置；按真实能力推荐角色；新成员先领上下文包才能开工。
- 新增：统一双端协议 v1（docs/protocol/）——账号/任务/记忆/交接/审批 JSON Schema；Bridge 新增协议端点（记忆增量、交接提交、任务查询与暂停/恢复/取消），复用设备令牌鉴权与任务设备隔离。
- 新增：iOS 原生 SwiftUI 客户端源码（ios/）——五入口（首页/群组/任务/项目/我的）、Liquid Glass（iOS 26 glassEffect，旧系统 Material 回退）、Keychain 存令牌、Face ID 解锁、扫码配对（解析真实 dualagent://bridge 配对串）、远程任务控制、离线状态明示。需 macOS CI 编译验证，本机未编译。
- 新增：免费编译额度台账——GitHub Actions 与 Codemagic（500 分钟/月，与紫序 LilaShift 共享）本地台账，构建前校验、超额阻止、用量回写；平台无公开实时额度 API，台账只记本机已知用量。
- 新增：首次启动一站式引导（登录→组队→绑定→启动）与三种工作模式（手动/智能协同/自动执行无人值守）+ 最终成果模式，位于主界面「协同」入口。
- 说明：版本号升至 0.2.0；本条目为开发版记录，正式发布以 CI 编译与真实账号端到端验收为准。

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
