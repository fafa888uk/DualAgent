// Browser manager (v0.1.1): detect locally installed browsers, keep a
// per-account isolated browser profile, and launch the *real* external
// browser for official login flows. We never impersonate Chrome by only
// changing the User-Agent, and we never read cookies/passwords/tokens from
// other browsers' profile directories.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Manager, State};

use crate::session_manager::SessionManager;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedBrowser {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub version: Option<String>,
    /// "chromium" | "firefox"
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSettings {
    /// "auto" | "chrome" | "edge" | "firefox" | "brave" | "custom"
    #[serde(default = "default_preferred")]
    pub preferred: String,
    #[serde(default)]
    pub custom_path: Option<String>,
    /// Keep the embedded WebView as an optional compatibility mode.
    #[serde(default = "default_true")]
    pub webview_fallback: bool,
}

fn default_preferred() -> String {
    "auto".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            preferred: default_preferred(),
            custom_path: None,
            webview_fallback: true,
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("browser-settings.json"))
}

pub fn load_browser_settings(app: &AppHandle) -> BrowserSettings {
    let Ok(path) = settings_path(app) else {
        return BrowserSettings::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn candidate_paths(id: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
        let pf86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let rel: &[&str] = match id {
            "chrome" => &["Google\\Chrome\\Application\\chrome.exe"],
            "edge" => &["Microsoft\\Edge\\Application\\msedge.exe"],
            "brave" => &["BraveSoftware\\Brave-Browser\\Application\\brave.exe"],
            "firefox" => &["Mozilla Firefox\\firefox.exe"],
            _ => &[],
        };
        for base in [&pf, &pf86, &local] {
            if base.is_empty() {
                continue;
            }
            for r in rel {
                out.push(PathBuf::from(base).join(r));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let rel = match id {
            "chrome" => "Google Chrome.app/Contents/MacOS/Google Chrome",
            "edge" => "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "brave" => "Brave Browser.app/Contents/MacOS/Brave Browser",
            "firefox" => "Firefox.app/Contents/MacOS/firefox",
            _ => "",
        };
        if !rel.is_empty() {
            out.push(PathBuf::from("/Applications").join(rel));
            if let Some(home) = std::env::var_os("HOME") {
                out.push(PathBuf::from(home).join("Applications").join(rel));
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let names: &[&str] = match id {
            "chrome" => &[
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
            ],
            "edge" => &["microsoft-edge", "microsoft-edge-stable"],
            "brave" => &["brave", "brave-browser"],
            "firefox" => &["firefox"],
            _ => &[],
        };
        for name in names {
            out.push(PathBuf::from("/usr/bin").join(name));
            out.push(PathBuf::from("/usr/local/bin").join(name));
            out.push(PathBuf::from("/snap/bin").join(name));
        }
    }
    out
}

fn which(name: &str) -> Option<PathBuf> {
    let finder = if cfg!(target_os = "windows") {
        "where"
    } else {
        "which"
    };
    let out = Command::new(finder).arg(name).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(PathBuf::from)
}

fn browser_version(path: &Path, kind: &str) -> Option<String> {
    // Firefox prints its version on stdout; Chromium browsers on Windows may
    // print nothing for --version, in which case we honestly report null.
    let out = Command::new(path).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let _ = kind;
    if text.is_empty() {
        None
    } else {
        Some(text.lines().next().unwrap_or("").trim().to_string())
    }
}

pub fn detect_browsers_inner() -> Vec<DetectedBrowser> {
    let defs: [(&str, &str, &str, &[&str]); 4] = [
        (
            "chrome",
            "Google Chrome",
            "chromium",
            &["google-chrome", "chrome", "chrome.exe"],
        ),
        (
            "edge",
            "Microsoft Edge",
            "chromium",
            &["microsoft-edge", "msedge", "msedge.exe"],
        ),
        ("brave", "Brave", "chromium", &["brave", "brave.exe"]),
        (
            "firefox",
            "Mozilla Firefox",
            "firefox",
            &["firefox", "firefox.exe"],
        ),
    ];
    let mut out = Vec::new();
    for (id, name, kind, which_names) in defs {
        let mut found: Option<PathBuf> = candidate_paths(id).into_iter().find(|p| p.is_file());
        if found.is_none() {
            for n in which_names {
                if let Some(p) = which(n) {
                    found = Some(p);
                    break;
                }
            }
        }
        let (path, version) = match &found {
            Some(p) => (
                Some(p.to_string_lossy().to_string()),
                browser_version(p, kind),
            ),
            None => (None, None),
        };
        out.push(DetectedBrowser {
            id: id.to_string(),
            name: name.to_string(),
            path,
            version,
            kind: kind.to_string(),
        });
    }
    out
}

/// Sanitizes an account id into a safe directory name so profiles can never
/// escape the browsers/ root or collide across accounts.
pub fn sanitize_account_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

pub fn account_profile_dir(base: &Path, account_id: &str) -> PathBuf {
    base.join("browsers").join(sanitize_account_id(account_id))
}

/// Builds the argument list for launching a browser with an isolated
/// per-account profile and an optional per-account proxy.
pub fn build_launch_args(
    kind: &str,
    profile_dir: &Path,
    url: &str,
    proxy: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if kind == "firefox" {
        args.push("-profile".to_string());
        args.push(profile_dir.to_string_lossy().to_string());
        args.push("-no-remote".to_string());
    } else {
        args.push(format!("--user-data-dir={}", profile_dir.to_string_lossy()));
        args.push("--no-first-run".to_string());
        if let Some(p) = proxy.filter(|s| !s.trim().is_empty()) {
            args.push(format!("--proxy-server={}", p.trim()));
        }
    }
    args.push(url.to_string());
    args
}

/// For Firefox, proxy settings cannot be passed on the command line; they are
/// written into the isolated profile's user.js instead.
pub fn write_firefox_proxy_prefs(profile_dir: &Path, proxy: Option<&str>) -> Result<(), String> {
    let Some(raw) = proxy.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let parsed = url::Url::parse(raw.trim()).map_err(|_| "代理地址无效".to_string())?;
    let host = parsed.host_str().unwrap_or("127.0.0.1");
    let port = parsed.port_or_known_port().unwrap_or(7890);
    let (ptype, extra) = match parsed.scheme() {
    "socks5" | "socks" => (5, String::new()),
    _ => (
      1,
      format!(
        "user_pref(\"network.proxy.http\", \"{host}\");\nuser_pref(\"network.proxy.http_port\", {port});\nuser_pref(\"network.proxy.ssl\", \"{host}\");\nuser_pref(\"network.proxy.ssl_port\", {port});\n"
      ),
    ),
  };
    let mut body = format!(
    "user_pref(\"network.proxy.type\", {ptype});\nuser_pref(\"network.proxy.socks\", \"{host}\");\nuser_pref(\"network.proxy.socks_port\", {port});\n"
  );
    body.push_str(&extra);
    fs::create_dir_all(profile_dir).map_err(|e| format!("创建浏览器配置目录失败: {e}"))?;
    fs::write(profile_dir.join("user.js"), body)
        .map_err(|e| format!("写入 Firefox 代理配置失败: {e}"))?;
    Ok(())
}

pub fn launch_browser(
    path: &Path,
    kind: &str,
    profile_dir: &Path,
    url: &str,
    proxy: Option<&str>,
) -> Result<(), String> {
    fs::create_dir_all(profile_dir).map_err(|e| format!("创建浏览器配置目录失败: {e}"))?;
    if kind == "firefox" {
        write_firefox_proxy_prefs(profile_dir, proxy)?;
    }
    let args = build_launch_args(kind, profile_dir, url, proxy);
    Command::new(path)
        .args(&args)
        .spawn()
        .map_err(|e| format!("启动外部浏览器失败: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn detect_browsers() -> Result<Vec<DetectedBrowser>, String> {
    Ok(detect_browsers_inner())
}

#[tauri::command]
pub async fn get_browser_settings(app: AppHandle) -> Result<BrowserSettings, String> {
    Ok(load_browser_settings(&app))
}

#[tauri::command]
pub async fn save_browser_settings(
    app: AppHandle,
    settings: BrowserSettings,
) -> Result<BrowserSettings, String> {
    if settings.preferred == "custom" {
        let p = settings
            .custom_path
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        if p.is_empty() || !Path::new(&p).is_file() {
            return Err("自定义浏览器路径无效或文件不存在".to_string());
        }
    }
    let path = settings_path(&app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&path, raw).map_err(|e| format!("保存浏览器设置失败: {e}"))?;
    Ok(settings)
}

/// Opens an official login/authorization URL in the configured external
/// browser with the account's isolated profile and the account's own proxy.
/// Login completion is NOT faked here: callers verify the real state through
/// the existing official status-detection commands afterwards. Sites whose
/// official flow offers no external-browser callback are documented in
/// docs/USER-GUIDE-v0.1.1.md.
#[tauri::command]
pub async fn open_external_login(
    app: AppHandle,
    mgr: State<'_, Arc<SessionManager>>,
    account_uuid: Option<String>,
    url: String,
) -> Result<String, String> {
    let clean = url.trim().to_string();
    if !(clean.starts_with("https://") || clean.starts_with("http://")) {
        return Err("登录地址必须是 http/https 链接".to_string());
    }
    let settings = load_browser_settings(&app);
    let browsers = detect_browsers_inner();
    let pick = |id: &str| browsers.iter().find(|b| b.id == id && b.path.is_some());
    let chosen: (PathBuf, String) = if settings.preferred == "custom" {
        let p = settings.custom_path.clone().unwrap_or_default();
        if !Path::new(&p).is_file() {
            return Err("自定义浏览器路径无效，请在浏览器管理页重新设置".to_string());
        }
        let kind = if p.to_ascii_lowercase().contains("firefox") {
            "firefox"
        } else {
            "chromium"
        };
        (PathBuf::from(p), kind.to_string())
    } else {
        let order: Vec<&str> = if settings.preferred == "auto" {
            vec!["chrome", "edge", "brave", "firefox"]
        } else {
            vec![
                settings.preferred.as_str(),
                "chrome",
                "edge",
                "brave",
                "firefox",
            ]
        };
        let mut found = None;
        for id in order {
            if let Some(b) = pick(id) {
                found = Some((PathBuf::from(b.path.clone().unwrap()), b.kind.clone()));
                break;
            }
        }
        found.ok_or_else(|| {
      "未检测到可用外部浏览器（Chrome/Edge/Brave/Firefox），请安装或在浏览器管理页设置自定义路径"
        .to_string()
    })?
    };

    // Per-account proxy (never shared across accounts) + isolated profile.
    let account_key = account_uuid
        .clone()
        .unwrap_or_else(|| "shared-login".to_string());
    let mut proxy: Option<String> = None;
    if let Some(uuid) = &account_uuid {
        let snapshot = mgr.get_snapshot().await;
        if let Some(account) = snapshot.accounts.iter().find(|a| &a.uuid == uuid) {
            proxy = account.proxy_url.clone();
        }
    }
    let base = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    let profile_dir = account_profile_dir(&base, &account_key);
    launch_browser(&chosen.0, &chosen.1, &profile_dir, &clean, proxy.as_deref())?;
    Ok(format!(
    "已在外部浏览器打开登录页（独立配置目录 {}）。请在浏览器中完成官方登录，回到应用后用“刷新登录状态”确认；若站点不支持外部浏览器回跳，请改用内嵌兼容模式。",
    profile_dir.to_string_lossy()
  ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_path_traversal() {
        assert_eq!(sanitize_account_id("../../etc"), "______etc");
        assert_eq!(sanitize_account_id("abc-123_X"), "abc-123_X");
        assert_eq!(sanitize_account_id(""), "unknown");
    }

    #[test]
    fn chromium_args_include_profile_and_proxy() {
        let dir = Path::new("/tmp/prof-a");
        let args = build_launch_args(
            "chromium",
            dir,
            "https://example.com",
            Some("http://127.0.0.1:7890"),
        );
        assert!(args.iter().any(|a| a == "--user-data-dir=/tmp/prof-a"));
        assert!(args
            .iter()
            .any(|a| a == "--proxy-server=http://127.0.0.1:7890"));
        assert_eq!(args.last().map(|s| s.as_str()), Some("https://example.com"));
    }

    #[test]
    fn firefox_args_use_profile_flag() {
        let dir = Path::new("/tmp/prof-b");
        let args = build_launch_args("firefox", dir, "https://example.com", None);
        assert_eq!(args[0], "-profile");
        assert!(args.iter().all(|a| !a.starts_with("--proxy-server")));
    }

    #[test]
    fn profiles_are_isolated_per_account() {
        let base = Path::new("/data");
        assert_ne!(
            account_profile_dir(base, "acc-1"),
            account_profile_dir(base, "acc-2")
        );
    }
}
