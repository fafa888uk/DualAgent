// Muse auto-approval policy engine (v0.2.0).
//
// One-time configuration, persistent effect: low-risk operations on an
// allow-list are auto-approved per project + account + operation type +
// risk level; high-risk operations (delete repository, change account
// security, expand permissions, incur cost, exfiltrate secrets) ALWAYS
// require a human, no policy can whitelist them. Every auto-approval writes
// an audit record (object, requester, approver = policy id, basis, result,
// time). Platform-native approvals (GitHub branch protection, OS prompts)
// are never bypassed — this engine only decides DualAgent's own prompts.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::storage::now_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

/// Operation types the engine understands.
pub const OPERATIONS: &[&str] = &[
    "read_code",
    "edit_code",
    "install_dependency",
    "local_test",
    "local_build",
    "git_commit_branch",
    "git_push_branch",
    "pr_operate",
    "free_ci_build",
    "release_per_policy",
    "delete_repository",
    "account_security_change",
    "permission_expand",
    "paid_spend",
    "secret_export",
];

/// Operations that can never be auto-approved, regardless of policy.
pub fn is_hard_blocked(operation: &str) -> bool {
    matches!(
        operation,
        "delete_repository"
            | "account_security_change"
            | "permission_expand"
            | "paid_spend"
            | "secret_export"
    )
}

pub fn default_risk(operation: &str) -> RiskLevel {
    if is_hard_blocked(operation) {
        return RiskLevel::High;
    }
    match operation {
        "read_code" | "local_test" => RiskLevel::Low,
        "release_per_policy" => RiskLevel::Medium,
        _ => RiskLevel::Low,
    }
}

/// The default low-risk allow-list granted by the standard policy template.
pub fn default_allowlist() -> Vec<String> {
    [
        "read_code",
        "edit_code",
        "install_dependency",
        "local_test",
        "local_build",
        "git_commit_branch",
        "git_push_branch",
        "pr_operate",
        "free_ci_build",
        "release_per_policy",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalPolicy {
    pub id: String,
    pub project_id: String,
    /// None = applies to any account in the project.
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub allowed_operations: Vec<String>,
    /// Highest risk auto-approved under this policy.
    #[serde(default)]
    pub max_risk: RiskLevel,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub created_at_ms: u64,
}

impl Default for RiskLevel {
    fn default() -> Self {
        RiskLevel::Low
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRecord {
    pub id: String,
    pub project_id: String,
    pub operation: String,
    pub object: String,
    pub requester: String,
    /// Policy id when auto-approved, "human" when decided manually,
    /// "hard-block" when refused outright.
    pub approver: String,
    pub basis: String,
    /// approved / denied / manual_required
    pub result: String,
    pub at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecision {
    /// auto_approved / manual_required / denied
    pub outcome: String,
    pub policy_id: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApprovalStore {
    #[serde(default)]
    pub policies: Vec<ApprovalPolicy>,
    #[serde(default)]
    pub audit: Vec<AuditRecord>,
}

impl ApprovalStore {
    pub fn default_policy(project_id: &str) -> ApprovalPolicy {
        ApprovalPolicy {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.to_string(),
            account_id: None,
            allowed_operations: default_allowlist(),
            max_risk: RiskLevel::Low,
            enabled: true,
            created_at_ms: now_ms(),
        }
    }

    pub fn upsert_policy(&mut self, mut policy: ApprovalPolicy) -> ApprovalPolicy {
        // Hard-blocked operations can never enter an allow-list.
        policy.allowed_operations.retain(|op| !is_hard_blocked(op));
        if policy.id.trim().is_empty() {
            policy.id = Uuid::new_v4().to_string();
        }
        if policy.created_at_ms == 0 {
            policy.created_at_ms = now_ms();
        }
        if let Some(existing) = self.policies.iter_mut().find(|p| p.id == policy.id) {
            *existing = policy.clone();
        } else {
            self.policies.push(policy.clone());
        }
        policy
    }

    pub fn revoke_policy(&mut self, policy_id: &str) -> bool {
        if let Some(p) = self.policies.iter_mut().find(|p| p.id == policy_id) {
            p.enabled = false;
            return true;
        }
        false
    }

    /// Decide an operation. Always appends an audit record.
    pub fn decide(
        &mut self,
        project_id: &str,
        account_id: &str,
        operation: &str,
        object: &str,
    ) -> ApprovalDecision {
        let risk = default_risk(operation);
        let (outcome, policy_id, reason) = if is_hard_blocked(operation) {
            (
                "manual_required".to_string(),
                None,
                "高风险操作永远需要人工授权，策略不能白名单化".to_string(),
            )
        } else if !OPERATIONS.contains(&operation) {
            (
                "manual_required".to_string(),
                None,
                "未知操作类型，转人工确认".to_string(),
            )
        } else {
            match self.policies.iter().find(|p| {
                p.enabled
                    && p.project_id == project_id
                    && p.account_id
                        .as_deref()
                        .map(|a| a == account_id)
                        .unwrap_or(true)
                    && p.allowed_operations.iter().any(|op| op == operation)
                    && risk_rank(risk) <= risk_rank(p.max_risk)
            }) {
                Some(p) => (
                    "auto_approved".to_string(),
                    Some(p.id.clone()),
                    format!("命中策略 {} 的预授权白名单", p.id),
                ),
                None => (
                    "manual_required".to_string(),
                    None,
                    "无匹配的预授权策略，转人工确认".to_string(),
                ),
            }
        };
        self.audit.push(AuditRecord {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.to_string(),
            operation: operation.to_string(),
            object: object.to_string(),
            requester: account_id.to_string(),
            approver: policy_id.clone().unwrap_or_else(|| {
                if outcome == "manual_required" && is_hard_blocked(operation) {
                    "hard-block".to_string()
                } else {
                    "human".to_string()
                }
            }),
            basis: reason.clone(),
            result: if outcome == "auto_approved" {
                "approved".to_string()
            } else {
                outcome.clone()
            },
            at_ms: now_ms(),
        });
        ApprovalDecision {
            outcome,
            policy_id,
            reason,
        }
    }
}

fn risk_rank(r: RiskLevel) -> u8 {
    match r {
        RiskLevel::Low => 0,
        RiskLevel::Medium => 1,
        RiskLevel::High => 2,
    }
}

// ---------- persistence + commands ----------

pub(crate) fn approval_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("approval-policies.json"))
}

pub(crate) fn load_store(app: &AppHandle) -> Result<(ApprovalStore, PathBuf), String> {
    let path = approval_file(app)?;
    let store: ApprovalStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    Ok((store, path))
}

pub(crate) fn save_store(store: &ApprovalStore, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(store).map_err(|e| format!("序列化策略失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入策略失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘策略失败: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn approval_list_policies(
    app: AppHandle,
    project_id: Option<String>,
) -> Result<Vec<ApprovalPolicy>, String> {
    let (store, _) = load_store(&app)?;
    Ok(store
        .policies
        .iter()
        .filter(|p| {
            project_id
                .as_deref()
                .map(|x| p.project_id == x)
                .unwrap_or(true)
        })
        .cloned()
        .collect())
}

#[tauri::command]
pub fn approval_upsert_policy(
    app: AppHandle,
    policy: ApprovalPolicy,
) -> Result<ApprovalPolicy, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.upsert_policy(policy);
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn approval_ensure_default_policy(
    app: AppHandle,
    project_id: String,
) -> Result<ApprovalPolicy, String> {
    let (mut store, path) = load_store(&app)?;
    if let Some(p) = store.policies.iter().find(|p| p.project_id == project_id) {
        return Ok(p.clone());
    }
    let policy = ApprovalStore::default_policy(&project_id);
    let out = store.upsert_policy(policy);
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn approval_revoke_policy(app: AppHandle, policy_id: String) -> Result<bool, String> {
    let (mut store, path) = load_store(&app)?;
    let ok = store.revoke_policy(&policy_id);
    save_store(&store, &path)?;
    Ok(ok)
}

#[tauri::command]
pub fn approval_decide(
    app: AppHandle,
    project_id: String,
    account_id: String,
    operation: String,
    object: String,
) -> Result<ApprovalDecision, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.decide(&project_id, &account_id, &operation, &object);
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn approval_list_audit(
    app: AppHandle,
    project_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<AuditRecord>, String> {
    let (store, _) = load_store(&app)?;
    let mut out: Vec<AuditRecord> = store
        .audit
        .iter()
        .filter(|a| {
            project_id
                .as_deref()
                .map(|x| a.project_id == x)
                .unwrap_or(true)
        })
        .cloned()
        .collect();
    out.reverse();
    out.truncate(limit.unwrap_or(200));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlisted_low_risk_operation_is_auto_approved_with_audit() {
        let mut s = ApprovalStore::default();
        let p = s.upsert_policy(ApprovalStore::default_policy("proj"));
        let d = s.decide("proj", "codex-1", "edit_code", "src/main.ts");
        assert_eq!(d.outcome, "auto_approved");
        assert_eq!(d.policy_id.as_deref(), Some(p.id.as_str()));
        assert_eq!(s.audit.len(), 1);
        assert_eq!(s.audit[0].approver, p.id);
        assert_eq!(s.audit[0].result, "approved");
    }

    #[test]
    fn high_risk_operations_are_never_auto_approved() {
        let mut s = ApprovalStore::default();
        let mut policy = ApprovalStore::default_policy("proj");
        policy.allowed_operations = OPERATIONS.iter().map(|s| s.to_string()).collect();
        policy.max_risk = RiskLevel::High;
        s.upsert_policy(policy);
        for op in [
            "delete_repository",
            "account_security_change",
            "permission_expand",
            "paid_spend",
            "secret_export",
        ] {
            let d = s.decide("proj", "codex-1", op, "repo");
            assert_eq!(d.outcome, "manual_required", "{op}");
        }
        // The stored allow-list must have the hard-blocked ops stripped.
        assert!(s.policies[0]
            .allowed_operations
            .iter()
            .all(|op| !is_hard_blocked(op)));
    }

    #[test]
    fn unlisted_operation_requires_manual_and_revoked_policy_stops_approving() {
        let mut s = ApprovalStore::default();
        let p = s.upsert_policy(ApprovalStore::default_policy("proj"));
        let d = s.decide("proj", "codex-1", "release_per_policy", "v1");
        // release is Medium risk, default policy caps at Low.
        assert_eq!(d.outcome, "manual_required");
        assert!(s.revoke_policy(&p.id));
        let d2 = s.decide("proj", "codex-1", "edit_code", "src/main.ts");
        assert_eq!(d2.outcome, "manual_required");
        assert_eq!(s.audit.len(), 2);
    }
}
