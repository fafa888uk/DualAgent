# DualAgent 统一双端协议 / Unified Protocol v1

版本：1.0（随 v0.2.0 冻结）
适用：Windows 桌面端（Tauri/Rust）、iOS 原生端（SwiftUI）、Bridge（Go）。

## 设计原则

1. **一份数据模型，三端共用**：账号、任务、记忆条目、交接报告、审批记录的
   JSON 结构以桌面端 Rust 结构体（serde camelCase 序列化）为准，Bridge 与
   iOS 逐字段对齐，Schema 见本目录 `*.schema.json`。
2. **不伪造能力**：平台无法自动注入上下文时，客户端必须显示限制，并提供
   可直接发送的结构化交接指令（上下文包 Markdown/JSON 导出），不得显示
   「同步成功」。
3. **凭据不入协议**：协议只传设备令牌（Authorization: Bearer），不传任何
   账号 Cookie、密码或访问令牌原文。

## 传输映射

| 协议对象 | 桌面端 Tauri 命令 | Bridge HTTP 接口 | iOS 客户端 |
|---|---|---|---|
| 记忆条目 MemoryEntry | `memory_upsert` / `memory_delta` / `memory_list` | `POST /v1/protocol/memory`、`GET /v1/protocol/memory?projectId=&since=` | BridgeAPI.memoryDelta |
| 上下文包 ContextPack | `memory_context_pack` | 由条目增量在端侧组装 | 同左 |
| 交接报告 HandoverReport | `memory_submit_handover` | `POST /v1/protocol/handover` | BridgeAPI.submitHandover |
| 任务 TaskRecord | `scheduler_*` 命令族 | `GET /v1/protocol/tasks/{id}`、`POST /v1/protocol/tasks/{id}/control`（pause/resume/cancel） | BridgeAPI.task / controlTask |
| 审批策略/审计 | `approval_*` 命令族 | 桌面端本地策略；iOS 经任务控制通道查看（策略本体不跨端同步时须明示） | ApprovalView（只读查看 + 人工确认入口） |
| 账号 AgentProfile | 账号快照 + `agent_infer_capabilities` | `GET /v1/accounts/{id}` | BridgeAPI.accounts |
| 配对 | `bridge_local_pairing` | `POST /v1/pair`（一次性、5 分钟有效） | 扫码配对（AVFoundation） |

## 同步模型（记忆引擎）

- 每条 MemoryEntry 带 `seq`（项目内单调递增，服务端赋值）与 `version`
  （条目版本）。客户端保存各项目的 `watermarkSeq`，增量拉取 `since=watermark`。
- 写入必须带 `baseVersion`（写前读到的版本）。版本不符返回冲突
  （桌面端记 ConflictRecord；Bridge 返回 HTTP 409 + currentVersion），
  **禁止静默覆盖**。
- 删除以墓碑条目（`deleted=true`）形式参与增量同步。
- `sensitive=true` 的条目在桌面端落盘时以 `enc:v1:` AES-256-GCM 加密；
  传输层始终走 Bridge 的 HTTPS（自签证书 + 配对时指纹校验）。

## 任务状态机

`queued → assigned → running ⇄ paused / blocked → review → done`，
失败 `failed → queued`（重试），任意活动状态可 `cancelled`。
硬性门禁：无上下文包下发记录不得进入 running；无交付证据不得 done；
审核不通过从 review 退回 assigned（原责任人）。
租约：running 任务持有 15 分钟租约，心跳续租；超时回收回 queued 并
等待替补（attempts+1）。应用重启时 running 一律回 queued，不显示为
仍在运行。紧急停止：全局开关取消全部活动任务并落盘记录。

## 任务控制语义（Bridge）

- `pause`：中断当前 turn 并记录暂停意图；任务本体由桌面调度器重新排队。
- `resume`：仅清除暂停意图，**不虚构重启**；调度器随后按状态机推进。
- `cancel`：执行真实取消（中断 turn / 移除排队项）。
- 任务按设备 Owner 隔离：非属主设备查询与控制一律 404。

## 审批模型

风险分级 low/medium/high。低风险白名单（读代码、常规修改、装开源依赖、
本地测试/构建、开发分支 commit/push、已过门禁的 PR 操作、免费 CI、
符合发布策略的发布）可由策略预授权自动通过；高风险操作
（删仓库、改账号安全、扩权限、产生费用、导出密钥）**永远人工**，
策略无法白名单化。每次自动审批写审计记录（对象、申请者、审批者=策略
id、依据、结果、时间），策略可撤销（enabled=false 即时生效）。
平台原生审批（GitHub 分支保护、系统弹窗）不在本协议绕过范围内。

## 配对与设备授权

- Windows 显示一次性配对串/二维码：5 分钟有效、单次使用，Bridge 交换后
  发放设备令牌（默认 30 天过期，可撤销）。
- 默认仅监听 127.0.0.1；局域网访问须用户显式开启；不默认暴露公网。
- iOS 令牌存 Keychain；应用解锁可用 Face ID（LocalAuthentication）。

## 版本与兼容

协议 v1 内只增字段不改语义；新字段一律可选（serde default / Codable
默认值）。破坏性变更升 v2 并保留 v1 读取兼容。
