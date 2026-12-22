# DualAgent · 原生 iOS 客户端

[项目首页](../README.md) · [安装包说明](../docs/INSTALL.md) · [连接开发电脑](../docs/BRIDGE.md)

这里是 SwiftUI 工程，最低系统为 iOS 17。手机负责查看项目、同步记录和控制远端任务，开发环境运行在连接的电脑上。Bridge 离线时，页面保留上次同步的数据。

## 两种 IPA 的区别

| 构建 | 对应文件 | 配对入口 |
| :-- | :-- | :-- |
| [原生 SwiftUI 工作流](../.github/workflows/ios-native-ipa.yml) | `dualagent-ios-native-unsigned.ipa` | 我的 → 设备配对 → 扫码配对 |
| [Tauri 发布脚本](../scripts/build-ios-ipa.sh) | `dualagent-ios-unsigned.ipa` | 开发中心 → 扫码连接 |

两个文件都是未签名包，需要自行签名。原生工作流的产物和 GitHub Releases 的附件是分开的。查看编译结果时，请按提交号核对 [对应的工作流记录](https://github.com/fafa888uk/DualAgent/actions/workflows/ios-native-ipa.yml)。

## 配对与使用

1. 在开发电脑上启动 Bridge，按 [连接手机](../docs/BRIDGE.md#连接手机) 生成一次性配对码。每台设备使用独立的码，5 分钟内有效。
2. 在「我的」中扫码或粘贴配对信息，核对连接的主机。客户端通过 `POST /v1/pair` 换取设备令牌，保存在本机 Keychain。
3. 在「消息」「团队」「项目」「任务」中查看记录和进度。换机时，除了在「我的」中解绑，还要在 Bridge 主机端撤销旧设备。

## 从源码构建

在装有 Xcode 的 Mac 上，从仓库根目录执行：

```sh
brew install xcodegen
cd ios
xcodegen generate
xcodebuild -project DualAgent.xcodeproj -scheme DualAgent \
  -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build
```

这里检查未签名构建，不会安装到手机。工程配置见 [project.yml](project.yml)，应用标识为 `io.github.fafa888uk.dualagent`。

## 代码入口

- [五个标签页](Sources/DualAgentApp.swift) · [视图](Sources/Views/) · [状态和同步](Sources/AppState.swift)
- [协议模型](Sources/Models.swift) · [Bridge 请求](Sources/BridgeAPI.swift) · [Keychain](Sources/Keychain.swift)
- [双端协议](../docs/protocol/README.md) · [界面设计与复验](../docs/UI-WORKSPACE.md)
