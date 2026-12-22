# DualAgent · 选择安装包

[下载预发布版](https://github.com/fafa888uk/DualAgent/releases) · [连接电脑](BRIDGE.md) · [文档目录](README.md)

只在电脑上用，先装桌面客户端。要在手机上查看开发任务，电脑上还需要运行 Bridge。请在同一条发布记录中选包，核对附件 `SHA256SUMS.txt` 和测试说明。

| 平台 | 选哪个文件 | 安装前 |
| :-- | :-- | :-- |
| Windows 10/11 x64 | 安装程序 `setup.exe` 或便携包 `portable.zip` | 需要 Edge WebView2 Runtime。便携版请完整解压，账号数据保存在用户数据目录。 |
| macOS 14 及以上 | 通用版 `.dmg` | 打开后拖到「应用程序」。签名和公证情况以具体构建为准。 |
| Linux amd64 | `.deb` | 适用于使用 DEB 软件包的兼容系统，先确认架构与依赖。 |
| iOS 17 及以上 | `dualagent-ios-unsigned.ipa` | 这是未签名的 Tauri 版。用自己的 Apple 账户和签名工具完成设备注册与签名，按系统提示确认开发者模式。 |
| 单独部署 Bridge | `dualagent-bridge-…zip` | 按开发电脑的系统和处理器选包，参照 [Bridge 设置](BRIDGE.md)。 |

**iPhone 上有两种界面。** 发布流程中的 Tauri 版在「开发中心」扫码；[SwiftUI 工程](../ios/README.md) 单独构建，在「我的」里配对。不要按文件扩展名判断是哪一个工程。

## 校验与配对

1. 在本机核对下载文件的 SHA-256。Linux 用 `sha256sum`，macOS 用 `shasum -a 256`，Windows PowerShell 用 `Get-FileHash -Algorithm SHA256`。按完整文件名对照摘要；不一致时请停止安装。
2. iPhone 上安装前先校验原始 IPA，再交给签名工具（例如 AltStore Classic）。重签会改变文件摘要。
3. 在电脑上 [生成配对码](BRIDGE.md#连接手机)，用手机扫描。配对码只供自己的设备使用，不要发到群聊或贴到问题报告里。

## 从源码构建

安装 Node.js 22、Rust stable 和对应系统的 Tauri 构建工具。

```sh
npm ci
npm run build
```

Windows 在已配置 MSVC 的主机上运行 `npm run tauri -- build --target x86_64-pc-windows-msvc --bundles nsis --ci`。macOS 在 Xcode 和 Rust 两种架构目标准备好后运行 `npm run tauri -- build --target universal-apple-darwin --bundles app --ci`。Tauri 版 iOS 在安装 Xcode、XcodeGen、CocoaPods 和 Rust `aarch64-apple-ios` 目标的 macOS 主机上使用 `bash scripts/build-ios-ipa.sh`。

Bridge 构建需要 Go 1.22 或更新版本。运行 `bash scripts/package-bridge.sh /absolute/output/path` 生成各平台包。

[原生 iOS 构建](../ios/README.md) · [完整打包流程](BUILD-AND-RELEASE.md) · [测试范围](ACCEPTANCE.md)
