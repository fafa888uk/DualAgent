// DualAgent changes. See the repository LICENSE and NOTICE.
use reqwest::{Client, Method};
use crate::session_manager::{ManagerSnapshot, SessionManager};
use crate::storage::BridgeGroupMember;
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};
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
  certificate_fingerprint: Option<Vec<u8>>,
  http: Client,
}

const BRIDGE_UNREACHABLE: &str = "无法到达 Bridge 地址，请确认手机与电脑在同一网络且 Bridge 已启动";
const BRIDGE_TLS_FAILED: &str = "Bridge 证书验证失败，证书可能已变更，请重新扫码配对";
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

fn hex_value(byte: u8) -> Option<u8> {
  match byte {
    b'0'..=b'9' => Some(byte - b'0'),
    b'a'..=b'f' => Some(byte - b'a' + 10),
    b'A'..=b'F' => Some(byte - b'A' + 10),
    _ => None,
  }
}

fn parse_certificate_fingerprint(value: &str) -> Result<Vec<u8>, String> {
  let bytes = value.as_bytes();
  if bytes.len() != 64 {
    return Err("无效的 Bridge 证书指纹".to_string());
  }
  let mut fingerprint = Vec::with_capacity(32);
  for pair in bytes.chunks_exact(2) {
    let high = hex_value(pair[0]).ok_or("无效的 Bridge 证书指纹")?;
    let low = hex_value(pair[1]).ok_or("无效的 Bridge 证书指纹")?;
    fingerprint.push((high << 4) | low);
  }
  Ok(fingerprint)
}

fn certificate_fingerprint_matches(certificate_der: &[u8], expected: &[u8]) -> bool {
  if expected.len() != 32 {
    return false;
  }
  let actual = Sha256::digest(certificate_der);
  let mut difference = 0u8;
  for (actual_byte, expected_byte) in actual.iter().zip(expected.iter()) {
    difference |= actual_byte ^ expected_byte;
  }
  difference == 0
}

#[derive(Debug)]
struct PinnedBridgeCertificateVerifier {
  expected_host: String,
  expected_fingerprint: Vec<u8>,
  supported_algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl rustls::client::danger::ServerCertVerifier for PinnedBridgeCertificateVerifier {
  fn verify_server_cert(
    &self,
    end_entity: &rustls::pki_types::CertificateDer<'_>,
    _intermediates: &[rustls::pki_types::CertificateDer<'_>],
    server_name: &rustls::pki_types::ServerName<'_>,
    _ocsp_response: &[u8],
    _now: rustls::pki_types::UnixTime,
  ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
    // This verifier is constructed only for one Connection. That Connection
    // disables proxies and redirects and derives every request URL from the
    // paired origin; rustls additionally reports the actual TLS server name
    // here. Both the name and the leaf certificate fingerprint must match.
    if !server_name.as_str().eq_ignore_ascii_case(&self.expected_host)
      || !certificate_fingerprint_matches(end_entity.as_ref(), &self.expected_fingerprint)
    {
      return Err(rustls::Error::InvalidCertificate(
        rustls::CertificateError::UnknownIssuer,
      ));
    }
    Ok(rustls::client::danger::ServerCertVerified::assertion())
  }

  fn verify_tls12_signature(
    &self,
    message: &[u8],
    cert: &rustls::pki_types::CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
  ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported_algorithms)
  }

  fn verify_tls13_signature(
    &self,
    message: &[u8],
    cert: &rustls::pki_types::CertificateDer<'_>,
    dss: &rustls::DigitallySignedStruct,
  ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported_algorithms)
  }

  fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
    self.supported_algorithms.supported_schemes()
  }
}

fn build_http_client(origin: &Url, fingerprint: Option<&[u8]>) -> Result<Client, String> {
  let mut builder = Client::builder()
    .no_proxy()
    .redirect(reqwest::redirect::Policy::none())
    .connect_timeout(Duration::from_secs(5))
    .timeout(Duration::from_secs(25));
  if let Some(fingerprint) = fingerprint {
    let expected_host = origin
      .host_str()
      .ok_or("无效的 Bridge 地址")?
      .to_string();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let supported_algorithms = provider.signature_verification_algorithms;
    let verifier = PinnedBridgeCertificateVerifier {
      expected_host,
      expected_fingerprint: fingerprint.to_vec(),
      supported_algorithms,
    };
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
      .with_safe_default_protocol_versions()
      .map_err(|_| "无法启动安全连接")?
      .dangerous()
      .with_custom_certificate_verifier(Arc::new(verifier))
      .with_no_client_auth();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    builder = builder.tls_backend_preconfigured(tls);
  }
  builder.build().map_err(|_| "无法启动安全连接".to_string())
}

fn error_chain(error: &reqwest::Error) -> String {
  let mut text = format!("{error} {error:?}");
  let mut source: Option<&(dyn std::error::Error + 'static)> =
    Some(error as &(dyn std::error::Error + 'static));
  for _ in 0..8 {
    let Some(current) = source else { break };
    let Some(next) = current.source() else { break };
    text.push(' ');
    text.push_str(&next.to_string());
    text.push(' ');
    text.push_str(&format!("{next:?}"));
    source = Some(next);
  }
  text.to_ascii_lowercase()
}

fn classify_bridge_request_error(error: &reqwest::Error) -> String {
  let chain = error_chain(error);
  if ["certificate", "cert", "rustls", "tls", "ssl", "handshake"]
    .iter()
    .any(|marker| chain.contains(marker))
  {
    BRIDGE_TLS_FAILED.to_string()
  } else {
    BRIDGE_UNREACHABLE.to_string()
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
    let mut origin_value = None;
    let mut certificate_fingerprint = None;
    for (key, value) in pairing.query_pairs() {
      match key.as_ref() {
        "url" if origin_value.is_none() => origin_value = Some(value.into_owned()),
        "fp" if certificate_fingerprint.is_none() => {
          certificate_fingerprint = Some(parse_certificate_fingerprint(&value)?);
        }
        _ => return Err("无效的设备连接串".to_string()),
      }
    }
    let origin_value = origin_value.ok_or("设备连接串缺少地址")?;
    let origin = Url::parse(&origin_value).map_err(|_| "无效的 Bridge 地址")?;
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
    let http = build_http_client(&origin, certificate_fingerprint.as_deref())?;
    Ok(Self {
      origin,
      token: token.to_string(),
      certificate_fingerprint,
      http,
    })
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
    let mut response = request
      .send()
      .await
      .map_err(|error| classify_bridge_request_error(&error))?;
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

#[cfg(test)]
mod tests {
  use super::*;

  const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const FP: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

  fn pairing(query: &str) -> String {
    format!("dualagent://bridge?{query}#{TOKEN}")
  }

  #[test]
  fn pairing_without_fingerprint_keeps_legacy_path() {
    let connection = Connection::from_pairing(&pairing(
      "url=https%3A%2F%2F192.168.3.6%3A50959",
    ))
    .unwrap();
    assert_eq!(connection.origin.as_str(), "https://192.168.3.6:50959/");
    assert_eq!(connection.token, TOKEN);
    assert_eq!(connection.certificate_fingerprint, None);
  }

  #[test]
  fn pairing_with_fingerprint_saves_pin_for_restore() {
    let value = pairing(&format!(
      "fp={FP}&url=https%3A%2F%2F192.168.3.6%3A50959"
    ));
    let connection = Connection::from_pairing(&value).unwrap();
    let expected: Vec<u8> = (0u8..32).collect();
    assert_eq!(connection.certificate_fingerprint.as_deref(), Some(expected.as_slice()));

    // pair_codex_bridge stores the full pairing URL after replacing only its
    // fragment with the long-lived token, so restoring it must parse the
    // same query and rebuild the same pinned client.
    let mut stored = Url::parse(&value).unwrap();
    stored.set_fragment(Some(TOKEN));
    let restored = Connection::from_pairing(stored.as_str()).unwrap();
    assert_eq!(restored.certificate_fingerprint, connection.certificate_fingerprint);
    assert_eq!(restored.origin, connection.origin);
  }

  #[test]
  fn pairing_rejects_unknown_duplicate_and_malformed_fingerprints() {
    assert!(Connection::from_pairing(&pairing(
      "url=https%3A%2F%2F192.168.3.6%3A50959&unexpected=1"
    ))
    .is_err());
    assert!(Connection::from_pairing(&pairing(&format!(
      "url=https%3A%2F%2F192.168.3.6%3A50959&fp={FP}&fp={FP}"
    )))
    .is_err());
    assert!(Connection::from_pairing(&pairing(
      "url=https%3A%2F%2F192.168.3.6%3A50959&fp=xyz"
    ))
    .is_err());
  }

  #[test]
  fn fingerprint_parser_accepts_uppercase_hex() {
    let parsed = parse_certificate_fingerprint(&FP.to_ascii_uppercase()).unwrap();
    assert_eq!(parsed, (0u8..32).collect::<Vec<_>>());
  }

  #[test]
  fn fingerprint_comparison_uses_leaf_der_sha256() {
    let certificate = b"test leaf certificate der";
    let expected = Sha256::digest(certificate).to_vec();
    assert!(certificate_fingerprint_matches(certificate, &expected));
    let mut wrong = expected.clone();
    wrong[31] ^= 1;
    assert!(!certificate_fingerprint_matches(certificate, &wrong));
    assert!(!certificate_fingerprint_matches(certificate, &expected[..31]));
  }

  #[test]
  fn split_error_messages_are_distinct() {
    assert_ne!(BRIDGE_UNREACHABLE, BRIDGE_TLS_FAILED);
    assert!(!BRIDGE_UNREACHABLE.contains("TLS"));
    assert!(BRIDGE_TLS_FAILED.contains("证书"));
  }
}
