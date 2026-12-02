# CEF 内嵌 Chromium 方案评估（v0.1.1）

## 背景

Windows 客户端内嵌页面基于 Edge WebView2。Muse 登录 Facebook 时出现
`ERR_CONNECTION_CLOSED`，且把系统默认浏览器改成 Chrome 不影响内嵌 WebView 的
内核选择。因此评估用 CEF（Chromium Embedded Framework）替代内嵌浏览器。

## 评估维度

| 维度 | 结论 |
| --- | --- |
| 集成成本 | 高。Tauri 官方基于 wry/WebView2（Windows）、WKWebView（macOS）、WebKitGTK（Linux），没有 CEF 后端。引入 CEF 需要自研窗口宿主层：创建浏览器子窗口、与 Tauri 主窗口做布局/焦点/DPI 同步、拦截资源加载与 Cookie 存储、桥接 JS 通道。属于数周量级的改造，且要长期跟随上游 Tauri/wry 变化。 |
| 包体积 | CEF 运行时（libcef + 资源）约增加 150–250 MB，接近当前安装包体积的数倍；增量更新与签名流程也要相应改造。 |
| 与 Tauri 共存 | 两套渲染/事件循环并存会带来焦点、快捷键、拖拽、下载、无障碍等方面的持续兼容成本；移动端（iOS）CEF 不可用，仍需保留 WKWebView 路径，形成三套实现。 |
| 维护风险 | CEF 版本升级节奏快，安全补丁需要自行跟进打包；Chromium 版本与 Chrome 桌面版仍不完全一致，不能保证目标站点把 CEF 视为“真正的 Chrome”。 |
| 收益 | 内嵌体验一致，但登录成功率的决定因素是官方授权流程与网络出口，不是内核品牌；外部真实 Chrome 在这两点上都更可靠。 |

## 结论

v0.1.1 **不集成 CEF**，采用：

1. **外部真实 Chrome 优先**：浏览器管理中心检测本机 Chrome/Edge/Brave/Firefox，
   以每账号独立配置目录启动官方登录页（见 `src-tauri/src/browser_manager.rs`）。
2. **WebView2 保留为可选兼容模式**：设置项 `webviewFallback`，用于官方流程只
   支持内嵌回跳的站点。
3. CEF 列为后续可选方案：若未来出现必须内嵌且 WebView2 明确不兼容的官方流程，
   再以独立窗口宿主方式做小范围试点，并重新评估体积与维护成本。

本结论不影响协议层 HTTP 客户端的既有 User-Agent（那是 API 协议兼容用途，
不是浏览器登录冒充）；浏览器登录一律使用真实浏览器，不靠改 UA 冒充 Chrome。
