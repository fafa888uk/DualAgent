# 安全审查结论 v0.1.1（对应 PR #1 遗留问题逐项复核）

状态口径：已修 / 部分修 / 未修（附原因）。证据为文件与行为描述，不含任何密钥原文。

## 1. Tauri 命令注册完整性 —— 已修
- `src-tauri/src/lib.rs`：`generate_handler!` 已补齐全部 18 个此前未注册命令
  （cancel_cue_browser_waiting 等，含 upsert_external_agent）。
- 新增守卫 `scripts/ci/check-tauri-commands.py`：校验「定义数 == 注册数」
  （本地结果 defined=93 registered=93，含本版新增 16 个工具中心命令），
  已接入 `scripts/ci/test-unix.sh`，CI 测试门禁内执行，漂移即失败。

## 2. CI 测试门禁 —— 已修
- `.github/workflows/build.yml`：build 与 bridge 任务的 needs 由 `[detect]`
  改为 `[detect, test]`，测试失败不再构建、不发布。release.yml 复用 build
  工作流，继承该门禁。

## 3. 凭证存储安全 —— 已修（Windows 有平台限制说明）
- `src-tauri/src/storage.rs`：敏感字段落盘加密，格式 `enc:v1:` +
  AES-256-GCM（随机 nonce），覆盖 ExternalAgentRecord.api_key、
  AccountRecord.proxy_url（可含代理凭据）、ProxyPool.proxies。
- 密钥：应用数据目录下 `.dualagent-store-key`（随机 32 字节），Unix 创建
  权限 0600；accounts.json 本体 Unix 落盘后收紧为 0600。
- 旧明文自动迁移：加载时明文透传，下一次保存即改写为密文。
- 限制：Windows 上密钥文件依赖用户配置目录的默认 ACL（未单独设置 ACL），
  同一 Windows 用户下的其他进程理论上可读；后续可评估接入 Windows
  Credential Manager / DPAPI。内存中仍为明文（应用运行所需）。
- WebDav 密码字段本来就 `skip_serializing`，从不落盘，未受影响。

## 4. Cookie / 同步包传输安全 —— 已修
- 同步包本体一直是 PBKDF2-HMAC-SHA256（120,000 次）+ AES-256-GCM 密文，
  局域网与 Relay 传输的都是密文，服务端从不发送明文包。
- 本版加固：局域网访问令牌 `derive_lan_token`（sync_bundle.rs）由单次
  SHA-256 改为 PBKDF2-HMAC-SHA256 120,000 次（salt 绑定协议版本与端口）；
  新增 `LanAttemptGuard`：连续 5 次令牌失败锁定 60 秒。
- 兼容性：令牌派生与 0.1.0 不兼容，局域网同步双端需同为 0.1.1+；
  密文包格式本身未变。
- Relay：见第 5 项。

## 5. Relay 接口鉴权 —— 已修（部署侧需配合）
- `relay-worker/src/index.js`：`POST /v1/drop` 创建接口新增共享密钥校验：
  请求头 `X-Relay-Create-Secret` 与环境变量 `RELAY_CREATE_SECRET` 做
  SHA-256 定时安全比较；未授权返回 401；服务端未配置该密钥时返回 503
  （fail-closed，不再允许匿名创建）。GET/DELETE 原有 tokenHash 校验保留。
- 客户端 `upload_relay_drop` 从环境变量 `MAAM_RELAY_CREATE_SECRET` 注入
  请求头，不硬编码、不落盘。
- 部署注意：现有线上 Relay 必须先设置 `RELAY_CREATE_SECRET` 并给客户端
  配置同名环境变量，否则中转同步创建会被拒绝（这是预期的收紧行为）。

## 6. Bridge 设备权限隔离 —— 已修
- 设备令牌过期：`bridge/config.go` device 新增 `ExpiresAt`，默认 30 天；
  配对交换与 device-add 均写入过期时间；`authenticate` 对过期令牌返回
  401；旧记录按 `At + 30 天` 兼容判定。撤销沿用 device-revoke / 删除
  设备记录（桌面端工具中心已提供撤销按钮）。
- 任务按设备隔离：record/startRequest 新增 Owner（设备令牌的 SHA-256
  摘要，服务端以 bearer 令牌覆盖客户端传入值，防伪造）；listJobs 过滤、
  getJob/cancelJob 非属主返回 404、launchJob 属主冲突拒绝；队列任务
  透传 Owner。旧任务（Owner 为空）在重启前对已认证设备可见，属兼容
  过渡，文档在此明示。
- Go 测试：TestDeviceTokenExpiry、TestExpiredDeviceRejectedByAuthenticate、
  TestJobDeviceIsolation、TestInitLocalGeneratesValidConfig，本地
  `go test ./...` 全通过。

## 7. 执行沙箱（Muse vs Codex 差异）—— 部分对齐（差异明示）
- 共同基线：Bridge 的 `codexCommand`（bridge/rpc.go）对两引擎统一施加
  环境变量白名单（仅透传 PATH/HOME 等必要项，剔除各类密钥与代理变量）、
  以账号独立 home 作为凭据目录、以项目目录为工作目录。
- Codex 侧：app-server 权限配置为 workspace profile、网络禁用、
  `.env` 文件拒绝、approval_policy=never、强制官方 ChatGPT 登录方式。
- Muse 侧（bridge/muse.go）：复用同一命令构造，并额外剔除代理变量、
  设置独立 XDG/APPDATA 目录；CLI 参数含 `--sandbox-network restricted`、
  `--approval-mode on-request`、`--disable-web-tools`、
  `--no-foreign-personal-context`。
- 剩余差异与风险：Muse 的 on-request 审批在无人值守 Bridge 场景下
  依赖 CLI 自身的审批判定，粒度不如 Codex 的权限 profile 细；Muse 引擎
  没有等价的 `.env` 文件级拒绝规则，依赖工作目录隔离与网络受限模式。
  在官方 CLI 提供等价权限配置前，此差异保留并在此明示，不宣称已完全对齐。

## 8. TLS 证书校验 —— 已确认
- 全仓 grep 无 `InsecureSkipVerify`、`danger_accept_invalid_certs`、
  `rejectUnauthorized: false` 等关闭校验写法；本版新增的代理诊断
  （proxy_diag.rs）同样使用默认证书校验，失败会原样报告。

## 9. 本版新增面
- 浏览器管理：只启动真实浏览器并指向每账号独立配置目录；不读取其他
  浏览器的 Cookie/密码/Token；不以改 User-Agent 冒充 Chrome（协议层
  HTTP 客户端的既有 UA 是 API 协议兼容用途，与浏览器登录无关）。
- Bridge 一键初始化：`init-local` 生成自签名证书（仅回环 SAN，或用户
  显式给定的局域网 IP），私钥文件 0600；证书不静默写入系统信任库，
  信任确认走系统/设备侧流程；默认仅监听 127.0.0.1。
