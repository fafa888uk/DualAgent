# DualAgent 文档

[项目首页](../README.md) · [发布与下载](https://github.com/fafa888uk/DualAgent/releases) · [更新记录](CHANGELOG.zh-CN.md) · [English changelog](CHANGELOG.en.md)

## 连接开发电脑

- **第一次使用**　先看 [各平台安装包](INSTALL.md)，再到 [Bridge 设置](BRIDGE.md) 登记项目和配对设备。
- **找不到扫码入口**　Tauri 版在「开发中心 → 扫码连接」，原生 SwiftUI 版在「我的 → 设备配对 → 扫码配对」。两个工程的区别见 [iOS 说明](../ios/README.md)。
- **换手机或移除设备**　在 Bridge 主机上核对已配对的设备，撤销旧设备授权。清除手机上的本地数据和撤销主机授权是两步操作。[设备管理](BRIDGE.md#连接手机)

## 阅读源码

| 主题 | 参考 |
| :-- | :-- |
| 桌面、iOS 与 Bridge 怎么通信 | [协议和数据模型](protocol/README.md) · [Bridge 源码](../bridge/) |
| 任务、会话与双端界面 | [工作区设计](UI-WORKSPACE.md) · [iOS 视图](../ios/Sources/Views/) |
| 怎样构建、核对产物 | [打包说明](BUILD-AND-RELEASE.md) · [本地构建用量](BUILD-QUOTA.md) · [源码记录](PROJECT_NOTES.md) |
| 哪些部分做过测试 | [开发版测试记录](ACCEPTANCE.md) · [紫序集成测试](LILASHIFT.md) |

## 项目来源

[上游项目](UPSTREAM.md) · [NOTICE](../NOTICE) · [依赖清单](../DEPENDENCIES.md) · [Apache-2.0](../LICENSE)
