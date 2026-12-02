# DualAgent iOS（原生 SwiftUI）

统一协议 v1 的 iOS 客户端：通过已配对的 Bridge（HTTPS + 设备令牌）查看
智能体与任务、同步项目共享记忆、远程控制任务、扫码配对。iOS 端不运行
本地开发环境，所有执行都在 Windows/云端节点进行；Bridge 离线时界面
明示离线，不伪造执行状态。

## 结构

- `project.yml`：XcodeGen 工程定义（bundle id io.github.fafa888uk.dualagent，iOS 17+）
- `Sources/Models.swift`：协议 v1 数据模型（与 docs/protocol Schema 对齐）
- `Sources/BridgeAPI.swift`：协议客户端（配对交换、任务、记忆增量、交接、任务控制）
- `Sources/Keychain.swift`：设备令牌 Keychain 存储
- `Sources/AppState.swift`：全局状态、增量同步、Face ID 解锁
- `Sources/Views/`：首页 / 群组 / 任务 / 项目 / 我的 五个 Tab + 扫码配对

## 构建（需 macOS + Xcode）

```bash
brew install xcodegen   # 或使用已有 Xcode 工程生成方式
cd ios && xcodegen generate
xcodebuild -project DualAgent.xcodeproj -scheme DualAgent \
  -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build
```

未签名 IPA 打包沿用仓库根目录 `scripts/build-ios-ipa.sh` 的约定（Payload/
DualAgent.app 打包为 .ipa）。**签名状态必须明示**：无 Apple 开发者证书时
产物为未签名 IPA，需用户自签后安装；iOS 更新遵循系统签名机制，不承诺
静默安装。

## 配对流程

1. Windows 端在「工具中心 → Bridge 服务」生成一次性配对二维码
   （`dualagent://bridge?url=<https origin>#<token>`，5 分钟单次有效）。
2. iOS 端「我的 → 扫码配对」扫描后向 `POST /v1/pair` 交换长期设备令牌，
   令牌存 Keychain；解绑清除本机令牌，彻底撤销需在 Windows 端设备列表操作。

## 本地验证状态

本仓库开发机无 Xcode，Swift 代码未在本地编译；编译验证由 macOS CI
（GitHub Actions 免费 Runner）承担，验收前不得宣称 iOS 已编译通过。
