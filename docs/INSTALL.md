# DualAgent 安装和构建

当前分支为开发版。GitHub Actions 生成的安装包需要通过相应平台的验收。

- **iOS 17 及以上**。下载 `dualagent-ios-unsigned.ipa` 后，使用自己的 Apple ID 和正常的开发签名工具安装，例如 AltStore Classic。选择导入 IPA 并完成注册设备和系统要求的开发者模式确认。自签凭据由签名工具管理。未签名 IPA 不能直接在 iPhone 上安装。
- **Windows 10/11 x64**。运行 NSIS 安装程序，或解压便携版并运行其中的应用。需要 Microsoft Edge WebView2 Runtime。便携版的程序可从解压目录运行，账户数据保存在用户数据目录。
- **macOS 14 及以上**。打开 DMG 并将 DualAgent 拖到「应用程序」。自行构建或测试的包受 macOS 对应用签名和公证的设置约束。
- **Bridge**。选择对应操作系统与处理器架构的包。[安装和配对步骤](BRIDGE.md)

下载后对照 `SHA256SUMS.txt` 核验文件。Linux 用 `sha256sum`，macOS 用 `shasum -a 256`，Windows PowerShell 用 `Get-FileHash -Algorithm SHA256`。

## 从源码构建

安装 Node.js 22、Rust stable 和对应系统的 Tauri 构建工具。

```sh
npm ci
npm run build
```

Windows 在已配置 MSVC 的主机上运行 `npm run tauri -- build --target x86_64-pc-windows-msvc --bundles nsis --ci`。macOS 在 Xcode 和 Rust 两种架构目标准备好后运行 `npm run tauri -- build --target universal-apple-darwin --bundles app --ci`。iOS 在安装 Xcode、XcodeGen、CocoaPods 和 Rust `aarch64-apple-ios` 目标的 macOS 主机上使用 `bash scripts/build-ios-ipa.sh`。

Bridge 构建需要 Go 1.22 或更新版本。运行 `bash scripts/package-bridge.sh /absolute/output/path` 生成各平台包。
