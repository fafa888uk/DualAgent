// Network proxy detection + connectivity diagnostics (v0.1.1).
// TLS certificate verification is never disabled in this module.
use serde::Serialize;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpStream;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemProxyInfo {
    /// "environment" | "windows-registry" | "clash-port-probe" | "none"
    pub source: String,
    pub proxy_url: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagStep {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteDiag {
    pub site: String,
    pub host: String,
    pub steps: Vec<DiagStep>,
    pub ok: bool,
    pub suggestion: Option<String>,
}

pub const DIAG_TARGETS: [(&str, &str); 5] = [
    ("Facebook", "www.facebook.com"),
    ("Meta AI (Muse)", "www.meta.ai"),
    ("ChatGPT", "chatgpt.com"),
    ("OpenAI", "api.openai.com"),
    ("通用站点 (示例)", "example.com"),
];

fn env_proxy() -> Option<String> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(v) = std::env::var(key) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_registry_proxy() -> Option<String> {
    let out = std::process::Command::new("reg")
        .args([
            "query",
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings",
            "/v",
            "ProxyServer",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let value = line[idx + 6..].trim();
            if !value.is_empty() {
                // Registry value may be "host:port" or "http=h:p;https=h:p".
                let first = value
                    .split(';')
                    .find_map(|part| {
                        let part = part.trim();
                        if let Some((_, v)) = part.split_once('=') {
                            Some(v.trim().to_string())
                        } else if part.contains(':') {
                            Some(part.to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                if !first.is_empty() {
                    return Some(format!("http://{first}"));
                }
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn windows_registry_proxy() -> Option<String> {
    None
}

/// Common local proxy ports used by Clash Verge Rev and similar tools.
/// These are only *probed* (TCP connect), never assumed to work.
pub const COMMON_LOCAL_PROXY_PORTS: [u16; 5] = [7890, 7897, 1080, 8080, 10809];

pub async fn probe_common_local_proxy() -> Option<String> {
    for port in COMMON_LOCAL_PROXY_PORTS {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if tokio::time::timeout(Duration::from_millis(250), TcpStream::connect(addr))
            .await
            .map(|r| r.is_ok())
            .unwrap_or(false)
        {
            return Some(format!("http://127.0.0.1:{port}"));
        }
    }
    None
}

#[tauri::command]
pub async fn detect_system_proxy() -> Result<SystemProxyInfo, String> {
    if let Some(p) = env_proxy() {
        return Ok(SystemProxyInfo {
            source: "environment".to_string(),
            proxy_url: Some(p),
            detail: "来自环境变量 HTTP_PROXY/HTTPS_PROXY/ALL_PROXY".to_string(),
        });
    }
    if let Some(p) = windows_registry_proxy() {
        return Ok(SystemProxyInfo {
            source: "windows-registry".to_string(),
            proxy_url: Some(p),
            detail: "来自 Windows 系统代理设置（注册表 Internet Settings）".to_string(),
        });
    }
    if let Some(p) = probe_common_local_proxy().await {
        return Ok(SystemProxyInfo {
      source: "clash-port-probe".to_string(),
      proxy_url: Some(p),
      detail: "在本机常见代理端口探测到监听（可能为 Clash Verge Rev 等工具），已自动建议该地址，请用一键诊断确认连通性".to_string(),
    });
    }
    Ok(SystemProxyInfo {
    source: "none".to_string(),
    proxy_url: None,
    detail: "未检测到系统代理或本机代理端口；如使用 Clash Verge Rev，请确认其已运行并开启系统代理或 TUN 模式".to_string(),
  })
}

fn suggestion_for(site: &str, dns_ok: bool, tcp_ok: bool, http_detail: &str) -> Option<String> {
    if !dns_ok {
        return Some("DNS 解析失败：检查代理工具的 DNS 设置或切换 DNS（如开启 Clash 的 Fake-IP/TUN 模式后重试）".to_string());
    }
    if !tcp_ok {
        return Some(
            "TCP 连接失败：确认代理工具正在运行、端口正确；TUN 模式下检查虚拟网卡是否启用"
                .to_string(),
        );
    }
    let lower = http_detail.to_ascii_lowercase();
    if lower.contains("connection closed") || lower.contains("closed") {
        return Some(format!(
      "{site} 出现 ERR_CONNECTION_CLOSED 类错误：连接在 TLS/HTTP 阶段被关闭。常见原因：1) 代理节点不支持或拦截该域名，请切换节点或在代理规则中把该域名设为走代理；2) Clash TUN 模式与系统代理同时开启造成回环，只保留一种接管方式；3) 节点 TLS 指纹被目标站点拒绝，换节点重试；4) 本地杀毒/防火墙拦截，临时放行后复测。"
    ));
    }
    if lower.contains("certificate") || lower.contains("tls") || lower.contains("ssl") {
        return Some("TLS 握手/证书校验失败：检查系统时间是否准确、代理工具是否开启了 TLS 中间人解密（应关闭或正确安装其根证书）；本应用不会关闭证书校验".to_string());
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return Some("请求超时：节点延迟过高或不可达，请切换节点后重试".to_string());
    }
    None
}

async fn diagnose_site(site: &str, host: &str, proxy_url: Option<&str>) -> SiteDiag {
    let mut steps: Vec<DiagStep> = Vec::new();

    // 1) DNS
    let dns =
        tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((host, 443))).await;
    let (dns_ok, dns_detail, resolved) = match dns {
        Ok(Ok(mut iter)) => match iter.next() {
            Some(addr) => (true, format!("解析到 {addr}"), Some(addr)),
            None => (false, "无解析结果".to_string(), None),
        },
        Ok(Err(e)) => (false, format!("解析失败: {e}"), None),
        Err(_) => (false, "解析超时".to_string(), None),
    };
    steps.push(DiagStep {
        name: "DNS 解析".to_string(),
        ok: dns_ok,
        detail: dns_detail,
    });

    // 2) TCP: to the proxy when one is configured, otherwise to the target.
    let tcp_target: Option<SocketAddr> = match proxy_url {
        Some(p) => url::Url::parse(p).ok().and_then(|u| {
            let h = u.host_str()?.to_string();
            let port = u.port_or_known_port().unwrap_or(7890);
            // Only numeric/local hosts are dialed directly here; named proxy hosts
            // are exercised by the HTTP step below.
            h.parse::<std::net::IpAddr>()
                .ok()
                .map(|ip| SocketAddr::new(ip, port))
        }),
        None => resolved,
    };
    let (tcp_ok, tcp_detail) = match tcp_target {
        Some(addr) => {
            match tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(addr)).await {
                Ok(Ok(_)) => (true, format!("已连接 {addr}")),
                Ok(Err(e)) => (false, format!("连接 {addr} 失败: {e}")),
                Err(_) => (false, format!("连接 {addr} 超时")),
            }
        }
        None => (true, "已由 HTTP 步骤覆盖（代理主机名连接）".to_string()),
    };
    steps.push(DiagStep {
        name: "TCP 连接".to_string(),
        ok: tcp_ok,
        detail: tcp_detail,
    });

    // 3+4) TLS handshake + HTTP status via a real HTTPS request with full
    // certificate verification (reqwest default). A failure here is reported
    // verbatim so ERR_CONNECTION_CLOSED-class errors stay visible.
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none());
    if let Some(p) = proxy_url {
        match reqwest::Proxy::all(p) {
            Ok(proxy) => builder = builder.proxy(proxy),
            Err(e) => {
                steps.push(DiagStep {
                    name: "TLS 握手".to_string(),
                    ok: false,
                    detail: format!("代理地址无效: {e}"),
                });
                steps.push(DiagStep {
                    name: "HTTP 状态".to_string(),
                    ok: false,
                    detail: "已跳过".to_string(),
                });
                return SiteDiag {
                    site: site.to_string(),
                    host: host.to_string(),
                    ok: false,
                    suggestion: Some(
                        "代理地址格式无效，请使用 http://、https:// 或 socks5:// 开头的完整地址"
                            .to_string(),
                    ),
                    steps,
                };
            }
        }
    } else {
        builder = builder.no_proxy();
    }
    let http_result = async {
        let client = builder.build().map_err(|e| e.to_string())?;
        client
            .get(format!("https://{host}/"))
            .send()
            .await
            .map_err(|e| e.to_string())
    }
    .await;
    let (http_ok, http_detail) = match http_result {
        Ok(resp) => {
            let status = resp.status();
            (
                status.is_success()
                    || status.is_redirection()
                    || status.as_u16() == 403
                    || status.as_u16() == 404,
                format!("HTTP {status}（TLS 握手成功，证书校验通过）"),
            )
        }
        Err(e) => (false, e),
    };
    steps.push(DiagStep {
        name: "TLS 握手".to_string(),
        ok: http_ok,
        detail: if http_ok {
            "TLS 握手成功且证书有效".to_string()
        } else {
            http_detail.clone()
        },
    });
    steps.push(DiagStep {
        name: "HTTP 状态".to_string(),
        ok: http_ok,
        detail: http_detail.clone(),
    });

    let ok = dns_ok && tcp_ok && http_ok;
    SiteDiag {
        site: site.to_string(),
        host: host.to_string(),
        suggestion: if ok {
            None
        } else {
            suggestion_for(site, dns_ok, tcp_ok, &http_detail)
        },
        steps,
        ok,
    }
}

/// One-click diagnostics. When `proxy_url` is empty, the detected system
/// proxy is used; pass an account's own proxy URL to test that account's
/// route (per-account isolation: this function never mixes proxies).
#[tauri::command]
pub async fn run_network_diagnostics(proxy_url: Option<String>) -> Result<Vec<SiteDiag>, String> {
    let explicit = proxy_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let effective = match explicit {
        Some(p) => Some(p),
        None => detect_system_proxy().await?.proxy_url,
    };
    let mut out = Vec::new();
    for (site, host) in DIAG_TARGETS {
        out.push(diagnose_site(site, host, effective.as_deref()).await);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_cover_required_services() {
        let hosts: Vec<&str> = DIAG_TARGETS.iter().map(|(_, h)| *h).collect();
        assert!(hosts.contains(&"www.facebook.com"));
        assert!(hosts.contains(&"www.meta.ai"));
        assert!(hosts.contains(&"chatgpt.com"));
        assert!(hosts.contains(&"api.openai.com"));
    }

    #[test]
    fn closed_connection_gets_specific_advice() {
        let s = suggestion_for(
            "Facebook",
            true,
            true,
            "error sending request: Connection closed",
        )
        .unwrap();
        assert!(s.contains("ERR_CONNECTION_CLOSED"));
    }
}
