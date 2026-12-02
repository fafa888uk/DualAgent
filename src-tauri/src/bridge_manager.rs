// Local Bridge manager (v0.1.1): one-click init/start/stop/status for the
// Bridge binary bundled with the app, one-time pairing strings with QR
// codes, paired-device listing/revocation, and CLI detection.
// Defaults: loopback-only bind. LAN access requires an explicit user action
// (bridge_local_init with lan_ip) and OS firewall prompts are left to the OS.
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliDetection {
    pub codex: Option<String>,
    pub Muse: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BridgeLocalSettings {
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub lan_ip: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeLocalStatus {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub initialized: bool,
    pub running: bool,
    pub bind: Option<String>,
    pub pid: Option<u32>,
    pub auto_start: bool,
    /// 已保存的局域网 IP 设置（供界面回填）。
    pub lan_ip: Option<String>,
    /// 自动检测到的本机局域网 IP（供界面预填，用户可手动修改）。
    pub detected_lan_ip: Option<String>,
    pub log_tail: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingResult {
    pub pairing: String,
    pub qr_svg: String,
    /// The Bridge pairing record is single-use and expires after 5 minutes.
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedDevice {
    pub id: String,
    pub label: String,
    pub paired_at: Option<String>,
    pub expires_at: Option<String>,
    pub can_authorize: bool,
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RuntimeInfo {
    pid: u32,
    bind: String,
    started_at_ms: u64,
}

fn base_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("bridge-local"))
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(base_dir(app)?.join("manager-settings.json"))
}

fn load_settings(app: &AppHandle) -> BridgeLocalSettings {
    settings_path(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_settings(app: &AppHandle, settings: &BridgeLocalSettings) -> Result<(), String> {
    let path = settings_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let raw = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| format!("保存 Bridge 设置失败: {e}"))
}

fn bridge_binary_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "dualagent-bridge.exe"
    } else {
        "dualagent-bridge"
    }
}

pub fn find_bridge_binary(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("DUALAGENT_BRIDGE_BIN") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    // Bundled resource (staged by CI into resources/bridge/).
    if let Ok(res) = app.path().resource_dir() {
        let p = res.join("bridge").join(bridge_binary_name());
        if p.is_file() {
            return Some(p);
        }
        let p2 = res.join(bridge_binary_name());
        if p2.is_file() {
            return Some(p2);
        }
    }
    // Next to the running executable (portable layout).
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(bridge_binary_name());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    which(bridge_binary_name())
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
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .map(PathBuf::from)
}

fn which_all(name: &str) -> Vec<PathBuf> {
    let finder = if cfg!(target_os = "windows") {
        "where"
    } else {
        "which"
    };
    let Ok(out) = Command::new(finder).arg(name).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// 运行候选程序的 --version 并合并 stdout/stderr，带超时。
/// 桌面 GUI 程序（如 Claude 桌面版）收到 --version 可能直接打开窗口挂起，
/// 超时必须强制结束，不能让检测卡住界面。
fn run_version_output(path: &Path) -> Option<String> {
    let is_script = path
        .extension()
        .map(|e| {
            let e = e.to_string_lossy().to_ascii_lowercase();
            e == "cmd" || e == "bat"
        })
        .unwrap_or(false);
    let mut cmd = if is_script && cfg!(target_os = "windows") {
        // Windows 下 .cmd/.bat 不能被 CreateProcess 直接执行，需经 cmd /C。
        let mut c = Command::new("cmd");
        c.arg("/C").arg(path).arg("--version");
        c
    } else {
        let mut c = Command::new(path);
        c.arg("--version");
        c
    };
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    let timeout = Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child.wait_with_output().ok()?;
                let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                return Some(text);
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    }
}

/// 严格校验候选确实是目标 CLI，而不是同名程序：
/// 文件名必须以工具名开头，且 --version 输出必须包含工具标识
/// （Codex CLI 输出含 “codex”，Muse 输出含 “Muse”）。
/// 仅装了 Claude 桌面版时，其 Claude.exe 的 --version 不会输出
/// “Muse”，因此不会被误识别为 Muse CLI。
fn verify_cli(path: &Path, marker: &str) -> bool {
    let file_ok = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase().starts_with(marker))
        .unwrap_or(false);
    if !file_ok {
        return false;
    }
    match run_version_output(path) {
        Some(out) => out.to_ascii_lowercase().contains(marker),
        None => false,
    }
}

fn detect_cli(names: &[&str], marker: &str) -> Option<String> {
    for name in names {
        for p in which_all(name) {
            if verify_cli(&p, marker) {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// 手动路径覆盖：用户显式设置的环境变量优先于自动检测
/// （DUALAGENT_CODEX_CLI / DUALAGENT_CLAUDE_CLI）。显式指定的路径由
/// 用户负责，不再做 --version 校验；文件不存在时回退到自动检测。
fn env_cli_override(var: &str) -> Option<String> {
    let raw = std::env::var(var).ok()?;
    let p = PathBuf::from(raw.trim());
    if p.is_file() {
        Some(p.to_string_lossy().to_string())
    } else {
        None
    }
}

#[tauri::command]
pub async fn detect_local_clis() -> Result<CliDetection, String> {
    Ok(CliDetection {
        codex: env_cli_override("DUALAGENT_CODEX_CLI")
            .or_else(|| detect_cli(&["codex", "codex.cmd", "codex.exe"], "codex")),
        Muse: env_cli_override("DUALAGENT_CLAUDE_CLI")
            .or_else(|| detect_cli(&["Muse", "claude.cmd", "claude.exe"], "Muse")),
    })
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(base_dir(app)?.join("bridge.json"))
}

fn read_bind(app: &AppHandle) -> Option<String> {
    let raw = fs::read_to_string(config_path(app).ok()?).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    value
        .get("bind")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn runtime_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(base_dir(app)?.join("runtime.json"))
}

fn load_runtime(app: &AppHandle) -> Option<RuntimeInfo> {
    let raw = fs::read_to_string(runtime_path(app).ok()?).ok()?;
    serde_json::from_str(&raw).ok()
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = pid;
        false
    }
}

fn log_tail(app: &AppHandle) -> String {
    let Ok(path) = base_dir(app).map(|d| d.join("bridge.log")) else {
        return String::new();
    };
    let Ok(mut f) = fs::File::open(path) else {
        return String::new();
    };
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    let start = buf.len().saturating_sub(4096);
    String::from_utf8_lossy(&buf[start..]).to_string()
}

#[tauri::command]
pub async fn bridge_local_status(app: AppHandle) -> Result<BridgeLocalStatus, String> {
    let binary = find_bridge_binary(&app);
    let initialized = config_path(&app).map(|p| p.is_file()).unwrap_or(false);
    let runtime = load_runtime(&app);
    let (running, pid) = match &runtime {
        Some(rt) if pid_alive(rt.pid) => (true, Some(rt.pid)),
        _ => (false, None),
    };
    let bind = read_bind(&app);
    let probe = |b: &str| {
        TcpStream::connect_timeout(
            &b.parse()
                .unwrap_or_else(|_| std::net::SocketAddr::from(([127, 0, 0, 1], 7443))),
            Duration::from_millis(400),
        )
        .is_ok()
    };
    // Cross-check with a real TCP probe when we think it is running.
    let mut running = if running {
        if let Some(b) = &bind {
            probe(b)
        } else {
            true
        }
    } else {
        false
    };
    // 本应用之外拉起的实例（如登录自启的 Bridge）没有 runtime.json 记录，
    // 也要识别为已运行：否则再次点“启动”会重复拉起并因端口占用报错。
    // 这类实例 pid 未知，保持 None，停止操作不会误杀它。
    if !running {
        if let Some(b) = &bind {
            if probe(b) {
                running = true;
            }
        }
    }
    let settings = load_settings(&app);
    Ok(BridgeLocalStatus {
        installed: binary.is_some(),
        binary_path: binary.map(|p| p.to_string_lossy().to_string()),
        initialized,
        running,
        bind,
        pid,
        auto_start: settings.auto_start,
        lan_ip: settings.lan_ip,
        detected_lan_ip: crate::sync_bundle::detect_lan_ipv4().map(|ip| ip.to_string()),
        log_tail: log_tail(&app),
        error: None,
    })
}

/// One-click initialization: runs `dualagent-bridge init-local`, which
/// generates a self-signed loopback TLS config (0600 files). The certificate
/// is never silently trusted by the OS; pairing devices confirm trust via
/// the system UI. Pass lan_ip only after the user explicitly enables LAN.
#[tauri::command]
pub async fn bridge_local_init(
    app: AppHandle,
    lan_ip: Option<String>,
) -> Result<BridgeLocalStatus, String> {
    let binary = find_bridge_binary(&app).ok_or_else(|| {
        "未找到随应用分发的 Bridge 程序，请确认安装完整或设置 DUALAGENT_BRIDGE_BIN".to_string()
    })?;
    let dir = base_dir(&app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&binary);
    cmd.args(["init-local", "-dir"]);
    cmd.arg(&dir);
    if let Some(ip) = lan_ip.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.args(["-lan-ip", ip.trim()]);
        let mut settings = load_settings(&app);
        settings.lan_ip = Some(ip.trim().to_string());
        save_settings(&app, &settings)?;
    }
    let out = cmd
        .output()
        .map_err(|e| format!("运行 Bridge 初始化失败: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Bridge 初始化失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    bridge_local_status(app).await
}

fn spawn_bridge(app: &AppHandle) -> Result<RuntimeInfo, String> {
    let binary = find_bridge_binary(app).ok_or_else(|| "未找到 Bridge 程序".to_string())?;
    let cfg = config_path(app)?;
    if !cfg.is_file() {
        return Err("Bridge 尚未初始化，请先执行一键初始化".to_string());
    }
    let dir = base_dir(app)?;
    let log_path = dir.join("bridge.log");
    let log_file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("打开 Bridge 日志失败: {e}"))?;
    let log_err = log_file
        .try_clone()
        .map_err(|e| format!("打开 Bridge 日志失败: {e}"))?;
    let mut child: Child = Command::new(&binary)
        .args(["serve", "-config"])
        .arg(&cfg)
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|e| format!("启动 Bridge 失败: {e}"))?;
    // Give it a moment; if it exits immediately, surface the log tail.
    std::thread::sleep(Duration::from_millis(600));
    if let Ok(Some(status)) = child.try_wait() {
        return Err(format!(
            "Bridge 启动后立即退出（{status}）。日志末尾:\n{}",
            log_tail(app)
        ));
    }
    let runtime = RuntimeInfo {
        pid: child.id(),
        bind: read_bind(app).unwrap_or_else(|| "127.0.0.1:7443".to_string()),
        started_at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    };
    let raw = serde_json::to_string_pretty(&runtime).map_err(|e| e.to_string())?;
    fs::write(runtime_path(app)?, raw).map_err(|e| e.to_string())?;
    // Detach: the child keeps running after this command returns.
    std::mem::forget(child);
    Ok(runtime)
}

#[tauri::command]
pub async fn bridge_local_start(app: AppHandle) -> Result<BridgeLocalStatus, String> {
    let status = bridge_local_status(app.clone()).await?;
    if status.running {
        return Ok(status);
    }
    spawn_bridge(&app)?;
    bridge_local_status(app).await
}

#[tauri::command]
pub async fn bridge_local_stop(app: AppHandle) -> Result<BridgeLocalStatus, String> {
    if let Some(rt) = load_runtime(&app) {
        if pid_alive(rt.pid) {
            #[cfg(unix)]
            {
                let _ = Command::new("kill").arg(rt.pid.to_string()).status();
            }
            #[cfg(target_os = "windows")]
            {
                let _ = Command::new("taskkill")
                    .args(["/PID", &rt.pid.to_string(), "/F"])
                    .status();
            }
        }
        let _ = fs::remove_file(runtime_path(&app)?);
    }
    bridge_local_status(app).await
}

#[tauri::command]
pub async fn bridge_local_restart(app: AppHandle) -> Result<BridgeLocalStatus, String> {
    let _ = bridge_local_stop(app.clone()).await?;
    std::thread::sleep(Duration::from_millis(300));
    bridge_local_start(app).await
}

/// Generates a single-use pairing string (Bridge pairing records expire in
/// 5 minutes) plus a QR SVG for iPhone scanning.
#[tauri::command]
pub async fn bridge_local_pairing(
    app: AppHandle,
    label: String,
    allow_account_login: bool,
) -> Result<PairingResult, String> {
    let binary = find_bridge_binary(&app).ok_or_else(|| "未找到 Bridge 程序".to_string())?;
    let status = bridge_local_status(app.clone()).await?;
    if !status.initialized {
        return Err("Bridge 尚未初始化".to_string());
    }
    let bind = status
        .bind
        .clone()
        .unwrap_or_else(|| "127.0.0.1:7443".to_string());
    let origin = format!("https://{bind}");
    let cfg = config_path(&app)?;
    let mut cmd = Command::new(&binary);
    cmd.args(["device-add", "-config"]);
    cmd.arg(&cfg);
    cmd.args(["-label", label.trim(), "-origin", &origin]);
    if allow_account_login {
        cmd.arg("-allow-account-login");
    }
    let out = cmd.output().map_err(|e| format!("生成配对串失败: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "生成配对串失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let pairing = String::from_utf8_lossy(&out.stdout)
        .lines()
        .last()
        .unwrap_or("")
        .trim()
        .to_string();
    if !pairing.starts_with("dualagent://bridge") {
        return Err("Bridge 返回了无效的配对串".to_string());
    }
    let qr_svg = crate::sync_bundle::render_qr_svg(&pairing)?;
    Ok(PairingResult {
        pairing,
        qr_svg,
        expires_in_secs: 300,
    })
}

fn state_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let raw =
        fs::read_to_string(config_path(app)?).map_err(|e| format!("读取 Bridge 配置失败: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|_| "Bridge 配置格式无效".to_string())?;
    value
        .get("state")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .ok_or_else(|| "Bridge 配置缺少 state 目录".to_string())
}

#[tauri::command]
pub async fn bridge_local_devices(app: AppHandle) -> Result<Vec<PairedDevice>, String> {
    let dir = state_dir(&app)?.join("devices");
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(out);
    };
    let now = chrono_now_iso();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let expires_at = v
            .get("expiresAt")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        let expired = expires_at
            .as_deref()
            .map(|e| e < now.as_str())
            .unwrap_or(false);
        out.push(PairedDevice {
            id: id.to_string(),
            label: v
                .get("label")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            paired_at: v.get("at").and_then(|x| x.as_str()).map(|s| s.to_string()),
            expires_at,
            can_authorize: v
                .get("canAuthorize")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
            expired,
        });
    }
    Ok(out)
}

fn chrono_now_iso() -> String {
    // RFC3339 UTC without external crates: compare lexicographically against
    // stored RFC3339 timestamps produced by Go (same format family).
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[tauri::command]
pub async fn bridge_local_revoke_device(
    app: AppHandle,
    device_id: String,
) -> Result<Vec<PairedDevice>, String> {
    let id = device_id.trim();
    if id.len() != 64 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("设备 ID 无效".to_string());
    }
    let path = state_dir(&app)?.join("devices").join(format!("{id}.json"));
    fs::remove_file(&path).map_err(|e| format!("撤销设备授权失败: {e}"))?;
    bridge_local_devices(app).await
}

/// Enables/disables auto-start of the local Bridge at login. This writes the
/// standard per-user autostart entry for the platform (Windows Run key,
/// macOS LaunchAgent, Linux XDG autostart) pointing at
/// `dualagent-bridge serve -config <bridge.json>`. No elevation is used.
#[tauri::command]
pub async fn set_bridge_autostart(
    app: AppHandle,
    enabled: bool,
) -> Result<BridgeLocalStatus, String> {
    let binary = find_bridge_binary(&app).ok_or_else(|| "未找到 Bridge 程序".to_string())?;
    let cfg = config_path(&app)?;
    let command_line = format!(
        "\"{}\" serve -config \"{}\"",
        binary.to_string_lossy(),
        cfg.to_string_lossy()
    );
    #[cfg(target_os = "windows")]
    {
        if enabled {
            let out = Command::new("reg")
                .args([
                    "add",
                    "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                    "/v",
                    "DualAgentBridge",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &command_line,
                    "/f",
                ])
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err("写入 Windows 启动项失败".to_string());
            }
        } else {
            let _ = Command::new("reg")
                .args([
                    "delete",
                    "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                    "/v",
                    "DualAgentBridge",
                    "/f",
                ])
                .output();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME 未设置".to_string())?;
        let plist = PathBuf::from(home)
            .join("Library/LaunchAgents/io.github.fafa888uk.dualagent.bridge.plist");
        if enabled {
            if let Some(parent) = plist.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>io.github.fafa888uk.dualagent.bridge</string><key>ProgramArguments</key><array><string>{}</string><string>serve</string><string>-config</string><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>",
        binary.to_string_lossy(),
        cfg.to_string_lossy()
      );
            fs::write(&plist, body).map_err(|e| e.to_string())?;
        } else {
            let _ = fs::remove_file(&plist);
        }
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME 未设置".to_string())?;
        let desktop = PathBuf::from(home).join(".config/autostart/dualagent-bridge.desktop");
        if enabled {
            if let Some(parent) = desktop.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let body = format!(
        "[Desktop Entry]\nType=Application\nName=DualAgent Bridge\nExec={command_line}\nX-GNOME-Autostart-enabled=true\n"
      );
            fs::write(&desktop, body).map_err(|e| e.to_string())?;
        } else {
            let _ = fs::remove_file(&desktop);
        }
    }
    let mut settings = load_settings(&app);
    settings.auto_start = enabled;
    save_settings(&app, &settings)?;
    bridge_local_status(app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_known_values() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19723), (2024, 1, 1));
    }

    #[test]
    fn verify_cli_rejects_missing_and_mismatched_files() {
        // 不存在的路径必须校验失败，不能被误报为已检测到 CLI。
        assert!(!verify_cli(Path::new("/nonexistent/claude"), "Muse"));
        assert!(!verify_cli(Path::new("/nonexistent/codex"), "codex"));
        // 文件名与目标工具不一致时直接拒绝（如把 codex 程序当作 Muse）。
        assert!(!verify_cli(Path::new("/nonexistent/codex"), "Muse"));
    }

    #[test]
    fn binary_name_matches_platform() {
        if cfg!(target_os = "windows") {
            assert!(bridge_binary_name().ends_with(".exe"));
        } else {
            assert_eq!(bridge_binary_name(), "dualagent-bridge");
        }
    }
}
