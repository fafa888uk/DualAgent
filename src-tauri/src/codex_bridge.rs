// DualAgent changes. See the repository LICENSE and NOTICE.
use reqwest::{Client, Method};
use crate::session_manager::{ManagerSnapshot, SessionManager};
use crate::storage::BridgeGroupMember;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tauri::{State, Webview};
use tokio::sync::Mutex;
use url::Url;

#[cfg(any(target_os = "ios", target_os = "macos", windows))]
const BRIDGE_CREDENTIAL: &str = "io.github.fafa888uk.dualagent.bridge";

#[derive(Clone)]
struct Connection {
  origin: Url,
  token: String,
  http: Client,
}

const BRIDGE_UNREACHABLE: &str = "无法连接 Bridge。请检查网络和 TLS 证书。";
const BRIDGE_RESPONSE_INTERRUPTED: &str = "Bridge 响应中断";

#[derive(Default)]
pub struct BridgeConnection(Mutex<Option<Connection>>);

impl BridgeConnection {
  async fn current(&self) -> Result<Connection, String> {
    let mut connection = self.0.lock().await;
    if let Some(active) = connection.as_ref() {
      return Ok(active.clone());
    }
    let saved = saved_bridge()?.ok_or("请先连接开发设备")?;
    let restored = Connection::from_pairing(&saved)?;
    *connection = Some(restored.clone());
    Ok(restored)
  }
}

fn ensure_manager(webview: &Webview) -> Result<(), String> {
  if webview.label() == "manager" {
    Ok(())
  } else {
    Err("请在 DualAgent 管理页面操作".to_string())
  }
}

impl Connection {
  fn from_pairing(input: &str) -> Result<Self, String> {
    let pairing = Url::parse(input.trim()).map_err(|_| "无效的设备连接串")?;
    if pairing.scheme() != "dualagent"
      || pairing.host_str() != Some("bridge")
      || pairing.path() != ""
      || !pairing.username().is_empty()
      || pairing.password().is_some()
      || pairing.port().is_some()
    {
      return Err("无效的设备连接串".to_string());
    }
    let token = pairing.fragment().ok_or("设备连接串缺少认证信息")?;
    if token.len() != 43 || !safe_id(token) {
      return Err("无效的设备认证信息".to_string());
    }
    let pairs: Vec<_> = pairing.query_pairs().collect();
    if pairs.len() != 1 || pairs[0].0 != "url" {
      return Err("设备连接串缺少地址".to_string());
    }
    let origin = Url::parse(&pairs[0].1).map_err(|_| "无效的 Bridge 地址")?;
    if origin.scheme() != "https"
      || origin.host_str().is_none()
      || origin.path() != "/"
      || origin.query().is_some()
      || origin.fragment().is_some()
      || !origin.username().is_empty()
      || origin.password().is_some()
    {
      return Err("Bridge 必须使用无路径的 HTTPS 地址".to_string());
    }
    let http = Client::builder()
      .no_proxy()
      .redirect(reqwest::redirect::Policy::none())
      .connect_timeout(Duration::from_secs(5))
      .timeout(Duration::from_secs(25))
      .build()
      .map_err(|_| "无法启动安全连接".to_string())?;
    Ok(Self { origin, token: token.to_string(), http })
  }

  async fn request(
    &self,
    method: Method,
    path: &str,
    after: Option<u32>,
    body: Option<Value>,
  ) -> Result<Value, String> {
    let mut url = self.origin.clone();
    url.set_path(path);
    if let Some(after) = after {
      url.query_pairs_mut().append_pair("after", &after.to_string());
    }
    let mut request = self.http.request(method, url).bearer_auth(&self.token);
    if let Some(body) = body {
      request = request.json(&body);
    }
    let mut response = request.send().await.map_err(|_| BRIDGE_UNREACHABLE)?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BRIDGE_RESPONSE_INTERRUPTED)? {
      if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
        return Err("Bridge 响应过大".to_string());
      }
      bytes.extend_from_slice(&chunk);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
      return Err("设备授权无效或已撤销".to_string());
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "无效的 Bridge 响应")?;
    if !status.is_success() {
      return Err(data.get("error").and_then(Value::as_str).unwrap_or("Bridge 请求失败").to_string());
    }
    Ok(data)
  }

  // Task submissions preserve the same task ID when the response is lost.
  async fn request_task(
    &self,
    method: Method,
    path: &str,
    after: Option<u32>,
    body: Option<Value>,
  ) -> Result<Value, String> {
    for delay in [1, 2, 4, 8] {
      match self.request(method.clone(), path, after, body.clone()).await {
        Err(error) if matches!(error.as_str(), BRIDGE_UNREACHABLE | BRIDGE_RESPONSE_INTERRUPTED) => {
          tokio::time::sleep(Duration::from_secs(delay)).await;
        }
        result => return result,
      }
    }
    self.request(method, path, after, body).await
  }
}

fn safe_id(value: &str) -> bool {
  !value.is_empty() && value.len() <= 64
    && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(any(target_os = "ios", target_os = "macos", windows))]
fn bridge_credential() -> Result<keyring::Entry, String> {
  keyring::Entry::new(BRIDGE_CREDENTIAL, "paired-device")
    .map_err(|_| "无法打开系统凭证保护存储".to_string())
}

#[cfg(any(target_os = "ios", target_os = "macos", windows))]
fn saved_bridge() -> Result<Option<String>, String> {
  match bridge_credential()?.get_password() {
    Ok(pair) => Ok(Some(pair)),
    Err(keyring::Error::NoEntry) => Ok(None),
    Err(_) => Err("系统凭证存储不可用".to_string()),
  }
}

#[cfg(not(any(target_os = "ios", target_os = "macos", windows)))]
fn saved_bridge() -> Result<Option<String>, String> {
  Ok(None)
}

fn save_bridge(pair: &str) -> Result<(), String> {
  #[cfg(any(target_os = "ios", target_os = "macos", windows))]
  bridge_credential()?.set_password(pair).map_err(|_| "无法保存设备授权到系统凭证存储".to_string())?;
  #[cfg(not(any(target_os = "ios", target_os = "macos", windows)))]
  let _ = pair;
  Ok(())
}

fn clear_bridge() -> Result<(), String> {
  #[cfg(any(target_os = "ios", target_os = "macos", windows))]
  match bridge_credential()?.delete_credential() {
    Ok(()) | Err(keyring::Error::NoEntry) => {}
    Err(_) => return Err("无法移除系统凭证存储中的设备授权".to_string()),
  }
  Ok(())
}

#[tauri::command]
pub async fn pair_codex_bridge(
  webview: Webview,
  state: State<'_, BridgeConnection>,
  pairing: String,
) -> Result<Value, String> {
  ensure_manager(&webview)?;
  let mut connection = Connection::from_pairing(&pairing)?;
  let response = connection.request(Method::POST, "/v1/pair", None, None).await?;
  let token = response.get("token").and_then(Value::as_str)
    .filter(|value| value.len() == 43 && safe_id(value)).ok_or("无效的设备授权响应")?;
  let mut stored = Url::parse(pairing.trim()).map_err(|_| "无效的设备连接串")?;
  stored.set_fragment(Some(token));
  save_bridge(stored.as_str())?;
  connection.token = token.to_string();
  *state.0.lock().await = Some(connection);
  response.get("info").cloned().ok_or_else(|| "Bridge 缺少设备信息".to_string())
}

#[tauri::command]
pub async fn restore_codex_bridge(
  webview: Webview,
  state: State<'_, BridgeConnection>,
) -> Result<Option<Value>, String> {
  ensure_manager(&webview)?;
  let Some(pairing) = saved_bridge()? else {
    return Ok(None);
  };
  let connection = Connection::from_pairing(&pairing)?;
  let info = connection.request(Method::GET, "/v1/info", None, None).await?;
  *state.0.lock().await = Some(connection);
  Ok(Some(info))
}

#[tauri::command]
pub async fn forget_codex_bridge(
  webview: Webview,
  state: State<'_, BridgeConnection>,
) -> Result<(), String> {
  ensure_manager(&webview)?;
  clear_bridge()?;
  *state.0.lock().await = None;
  Ok(())
}

#[tauri::command]
pub async fn codex_bridge_operation(
  webview: Webview,
  state: State<'_, BridgeConnection>,
  operation: String,
  id: Option<String>,
  after: Option<u32>,
  body: Option<Value>,
) -> Result<Value, String> {
  ensure_manager(&webview)?;
  let connection = state.current().await?;
  let id = id.as_deref().filter(|value| safe_id(value));
  let (method, path) = match (operation.as_str(), id) {
    ("account", Some(id)) => (Method::GET, format!("/v1/accounts/{id}")),
    ("addAccount", _) => (Method::POST, "/v1/accounts".to_string()),
    ("startLogin", Some(id)) => (Method::POST, format!("/v1/accounts/{id}/login")),
    ("loginState", Some(id)) => (Method::GET, format!("/v1/accounts/{id}/login")),
    ("list", _) => (Method::GET, "/v1/jobs".to_string()),
    ("start", _) => (Method::POST, "/v1/jobs".to_string()),
    ("read", Some(id)) => (Method::GET, format!("/v1/jobs/{id}")),
    ("cancel", Some(id)) => (Method::POST, format!("/v1/jobs/{id}/cancel")),
    _ => return Err("无效的 Bridge 操作".to_string()),
  };
  connection.request(method, &path, after, body).await
}

#[tauri::command]
pub async fn register_bridge_group_member(
  webview: Webview,
  state: State<'_, BridgeConnection>,
  manager: State<'_, Arc<SessionManager>>,
  account: String,
  project: String,
) -> Result<ManagerSnapshot, String> {
  ensure_manager(&webview)?;
  if !safe_id(&account) || !safe_id(&project) {
    return Err("无效的 Codex 账号或项目".to_string());
  }
  let connection = state.current().await?;
  let info = connection.request(Method::GET, "/v1/info", None, None).await?;
  let name = |key: &str, id: &str| -> Result<String, String> {
    info[key].as_array().and_then(|items| {
      items.iter().find(|item| item["id"].as_str() == Some(id))
    }).and_then(|item| item["name"].as_str()).map(str::to_string)
      .ok_or_else(|| "开发设备未登记该账号或项目".to_string())
  };
  let alias = format!("{} · {}", name("accounts", &account)?, name("projects", &project)?);
  let check = connection.request(Method::GET, &format!("/v1/accounts/{account}"), None, None).await?;
  let engine = check["engine"].as_str().unwrap_or("codex").to_string();
  if engine != "muse" && check["account"].is_null() {
    return Err("请先在电脑上授权此 Codex 账号".to_string());
  }
  let member = BridgeGroupMember { origin: connection.origin.to_string(), account, project, engine };
  manager.register_bridge_member(alias, member).await
}

pub async fn execute_group_turn<F: FnMut(String)>(
  state: &BridgeConnection,
  target: &BridgeGroupMember,
  prompt: &str,
  mut on_progress: F,
) -> Result<String, String> {
  let connection = state.current().await?;
  if connection.origin.as_str() != target.origin || !safe_id(&target.account) || !safe_id(&target.project) {
    return Err("请连接该群聊成员原有的开发设备".to_string());
  }
  if prompt.len() > 32 * 1024 {
    return Err("群聊上下文超过 Codex Bridge 单次请求上限".to_string());
  }
  let id = uuid::Uuid::new_v4().simple().to_string();
  let payload = json!({ "id": id, "account": target.account, "project": target.project, "prompt": prompt, "engine": target.engine });
  connection.request_task(Method::POST, "/v1/jobs", None, Some(payload)).await?;
  let path = format!("/v1/jobs/{id}");
  let mut cursor = 0;
  let mut message = String::new();
  let mut changes = String::new();
  let mut terminal = String::new();
  let mut failure = None;
  let deadline = tokio::time::Instant::now() + Duration::from_secs(121 * 60);
  loop {
    let payload = connection.request_task(Method::GET, &path, Some(cursor), None).await?;
    let events = payload["events"].as_array().ok_or("无法读取群聊任务输出")?;
    let next = payload["cursor"].as_u64().ok_or("无法读取群聊任务进度")?;
    let next = u32::try_from(next).map_err(|_| "无效的群聊任务进度")?;
    for event in events {
      match (event["kind"].as_str(), event["text"].as_str()) {
        (Some("message"), Some(delta)) => message.push_str(delta),
        (Some("error"), Some(detail)) => failure = Some(detail.to_string()),
        (Some("diff"), Some(diff)) => changes = diff.chars().take(3200).collect(),
        (Some("terminal" | "command"), Some(output)) => {
          if terminal.len() < 6000 {
            terminal.push_str(&output.chars().take(1200).collect::<String>());
            terminal.push('\n');
          }
        }
        _ => {}
      }
    }
    if cursor != next && !message.is_empty() {
      if message.len() > 256 * 1024 {
        return Err("群聊回复超过显示上限，请在任务面板查看结果".to_string());
      }
      on_progress(message.clone());
    }
    cursor = next;
    match payload["job"]["state"].as_str() {
      Some("completed") => {
        message.push_str(&format!("\n\n开发任务 ID `{id}`"));
        if let Some(branch) = payload["job"]["branch"].as_str() {
          message.push_str(&format!(" · 分支 `{branch}`"));
        }
        if !changes.is_empty() {
          message.push_str("\n\n文件差异（节选）\n```diff\n");
          message.push_str(&changes);
          message.push_str("\n```");
        }
        if !terminal.is_empty() {
          message.push_str("\n\n终端记录（节选）\n```text\n");
          message.push_str(&terminal);
          message.push_str("\n```");
        }
        return Ok(message);
      }
      Some("running" | "queued") if tokio::time::Instant::now() < deadline => {
        tokio::time::sleep(Duration::from_millis(1500)).await;
      }
      status => return Err(failure.unwrap_or_else(|| format!("开发任务状态 {}", status.unwrap_or("unknown")))),
    }
  }
}
