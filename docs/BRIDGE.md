# DualAgent Bridge · 连接开发电脑

[选择安装包](INSTALL.md) · [配置电脑](#配置电脑) · [连接手机](#连接手机) · [恢复任务](#运行与恢复任务)

Bridge 在开发电脑上运行，桌面和手机通过 HTTPS 连接。先登记一个测试项目，再配对自己的设备。设备可以看到这台 Bridge 上已登记的账号、项目和任务输出；项目之间有不同的访问要求时，请分开配置。

Codex 任务使用官方 Codex App Server，Muse 任务使用官方 Muse Code CLI。请在相应官方客户端完成登录。

## 配置电脑

1. 安装较新的官方 Codex CLI。当前协议在 `0.172.0-alpha.2` 上检查。完成主机系统凭证库和 Codex 沙箱的设置。Linux 需要当前用户可访问的 Secret Service（例如桌面会话的密钥环）。Windows 请将配置中的 `codex` 设为官方 `codex.exe` 的绝对路径。macOS 可用 `codex` 或官方 CLI 的绝对路径。[官方安装](https://learn.chatgpt.com/docs/cli) · [认证](https://learn.chatgpt.com/docs/auth) · [权限配置](https://learn.chatgpt.com/docs/permissions)
2. 解压对应系统的 Bridge 包，将 `bridge.example.json` 复制为 `bridge.json`。填写独立于项目目录的私有 `state` 路径和每个项目的绝对路径。Linux/macOS 状态目录权限需为 `0700`。Windows 将目录放在当前登录用户的专用目录下，并检查 ACL。使用同一个主机用户运行登录和服务。
3. 准备客户端信任的 TLS 证书和私钥。证书的 SAN 须匹配手机访问的地址。默认监听 `127.0.0.1:7443`。手机连接时，改为电脑明确的局域网或私有 VPN 地址，确保客户端能解析证书对应的主机名。私有 VPN 可使用其受信任的 HTTPS 证书。防火墙仅向预期的私有网段开放对应端口。
4. 只登记你授权给配对设备的项目，使用干净的开发检出。项目目录不要互相嵌套。不同信任范围使用独立的 Bridge 和主机账户。

## 添加 ChatGPT 账号并启动

下面以 Linux 或 macOS 二进制为例。Windows PowerShell 使用 `.\dualagent-bridge.exe`。

```sh
./dualagent-bridge login -config bridge.json -account main
./dualagent-bridge login -config bridge.json -account review
./dualagent-bridge serve -config bridge.json
```

在官方验证网页输入各自终端显示的设备代码，并确认当前登录账号。若账号设置禁止设备授权，可在电脑上运行 `login -config bridge.json -account main -browser`，由 Codex CLI 启动本机浏览器回调。操作前停止当前 Bridge 任务。重新授权时选择同一个账号 ID。退出登录使用 `logout -config bridge.json -account main`。

## 添加 Muse Code 开发账号

安装官方 Muse Code CLI，并在 `bridge.json` 中填写 `muse` 路径。为每个 Muse Code 账号添加独立的 ID，并把 `engine` 设置为 `muse`。现有 Muse 网页登录仍可用于 Web 会话与额度查询。Muse Code 由 Meta 账号另外授权，Bridge 无法读取 Muse Code 套餐、余额或登录状态。

```sh
./dualagent-bridge login -config bridge.json -account muse-main
```

按 Muse Code 的界面打开 Meta 官方登录页，完成授权后退出 CLI。需要时可采用同一个命令重新进入。Bridge 为每个 Muse Code 账号提供独立配置、数据及会话目录。[Meta Muse Code 安装](https://dev.meta.ai/docs/muse-code) · [官方认证](https://dev.meta.ai/docs/muse-code/auth)

## 连接手机

Bridge 运行时在电脑的另一终端生成一次性连接码。将示例地址替换为实际受信任的 HTTPS 地址。

```sh
./dualagent-bridge device-add -config bridge.json -label iPhone -origin https://bridge.example.net:7443 -qr pair.png
```

在自己的电脑上打开二维码。按客户端选择入口：

- **Tauri 客户端**：打开「开发中心 → 扫码连接」，或粘贴命令输出的完整连接串。
- **原生 SwiftUI 客户端**：打开「我的 → 设备配对 → 扫码配对」。也可以在同一页粘贴配对信息。[iOS 工程说明](../ios/README.md)

连接码 **5 分钟内有效且只能用一次**。每台设备请单独生成，配对后删除二维码图片。不要转发配对信息。在 Windows、macOS 和 iOS 上，设备授权保存在系统凭证存储中。

如果允许该设备新增账号和发起 Codex 官方设备授权，生成连接码时加入 `-allow-account-login`。在手机上选择「团队 → 新增 Codex 账号」，填写备注并打开 OpenAI 官方页面。选择官方页面实际提供的 Google、Apple、Microsoft、邮箱或工作区 SSO 选项并输入设备码。首次使用设备授权时，按 ChatGPT 账号设置或工作区管理员政策开启设备码授权。授权完成后回到团队。可以在项目页选择账号和项目，登记为群成员。

### 移除设备

在手机上解绑只会清除本机的配对信息。换机或丢失设备时，请在运行 Bridge 的主机上查看设备列表，核对设备 ID 后撤销旧设备授权。

```sh
./dualagent-bridge device-list -config bridge.json
./dualagent-bridge device-revoke -config bridge.json -device DEVICE_ID
```

## 运行与恢复任务

在开发中心选择已登录账号和已配置项目，输入需求并发送。界面提供任务状态、Codex 消息、终端输出、最近代码差异、取消与恢复会话。任务由主机进程管理，手机断线时主机继续运行，重连可读取仍保留的事件。Bridge 内存只保留近期输出，重启后会保留任务元数据和 Codex 会话 ID。主机进程退出会中断在跑任务。

开发任务的最高执行时长由 `maxMinutes` 控制。同一账号只运行一个任务。设置项目的 `worktrees: true` 后，不同账号的并行任务使用由当前项目提交创建的独立 Git Worktree 和 `dualagent/<task-id>` 分支。人工查看和清理这些分支时，可先在项目根目录运行 `git worktree list`。每个工作树内的变更由用户审核后提交或合并。

项目任务可以指定前置任务及优先级，`parallelLimit` 控制并发上限。等待执行的任务加密保存在 Bridge 状态目录中，重启后继续调度。已执行到一半的任务需要从保存的会话手动恢复。

Bridge 要求 Codex 确认 `dualagent_bridge` 权限配置。Muse Code 使用官方沙箱和 `on-request` 审批，关闭自动批准。当前任务工具网络关闭，需联网安装依赖及需要额外审批的操作会受限。群聊运行结果可以附带实际任务 ID、分支、代码差异和终端记录的节选，供下个成员查看。
