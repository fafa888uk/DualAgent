// Group auto-initialisation + auto-teaming (v0.2.0).
//
// Creating a group materialises everything a team needs before the first
// task: a Project Memory space (seeded with the repo binding and a real file
// index snapshot when a local path is given), a task pool namespace in the
// scheduler, the capability/permission matrix of its members, a default
// approval policy, role assignments derived from the members' REAL
// capabilities, and the default free build configuration. New members get a
// context pack via project_memory before the scheduler lets them start work
// (enforced in scheduler.rs).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use crate::approval::ApprovalStore;
use crate::project_memory::{MemoryEntry, MemoryStore};
use crate::scheduler::AgentProfile;
use crate::storage::now_ms;

/// Deterministic capability inference from the account's platform. These are
/// platform-level abilities (what the connector can do), refined by the
/// account's real permissions at runtime; they are tags, not promises.
pub fn infer_capabilities(provider: &str) -> Vec<String> {
    match provider {
        "muse" => vec![
            "coordinate".to_string(),
            "review".to_string(),
            "research".to_string(),
            "docs".to_string(),
        ],
        "codex" | "chatgpt-codex" => vec![
            "development".to_string(),
            "test".to_string(),
            "build".to_string(),
        ],
        "chatgpt" => vec!["research".to_string(), "docs".to_string()],
        "claude" => vec![
            "review".to_string(),
            "research".to_string(),
            "docs".to_string(),
        ],
        "gemini" => vec!["research".to_string(), "docs".to_string()],
        "github" => vec!["review".to_string()],
        _ => vec!["research".to_string()],
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAssignment {
    pub account_id: String,
    pub provider: String,
    /// coordinator / reviewer / developer / tester / researcher
    pub role: String,
    pub capabilities: Vec<String>,
}

/// Recommend roles from real capabilities. Muse defaults to coordinator +
/// reviewer, Codex to developer; when no Muse is present the strongest
/// review-capable member coordinates. Pure function, unit-tested.
pub fn recommend_roles(members: &[AgentProfile]) -> Vec<RoleAssignment> {
    // Effective capabilities: members without explicit tags fall back to the
    // provider's inferred capabilities BEFORE any role decision, so an
    // untagged Codex account is matched as a developer, not a researcher.
    let effective: Vec<Vec<String>> = members
        .iter()
        .map(|a| {
            if a.capabilities.is_empty() {
                infer_capabilities(&a.provider)
            } else {
                a.capabilities.clone()
            }
        })
        .collect();
    let has = |idx: usize, cap: &str| effective[idx].iter().any(|c| c == cap);
    let coordinator = members
        .iter()
        .enumerate()
        .find(|(i, a)| a.provider == "muse" && has(*i, "coordinate"))
        .or_else(|| members.iter().enumerate().find(|(i, _)| has(*i, "coordinate")))
        .or_else(|| members.iter().enumerate().find(|(i, _)| has(*i, "review")))
        .map(|(_, a)| a.account_id.clone());
    let mut out: Vec<RoleAssignment> = Vec::new();
    for (i, a) in members.iter().enumerate() {
        let role = if coordinator.as_deref() == Some(a.account_id.as_str()) {
            "coordinator"
        } else if has(i, "development") {
            "developer"
        } else if has(i, "review") {
            "reviewer"
        } else if has(i, "test") {
            "tester"
        } else {
            "researcher"
        };
        out.push(RoleAssignment {
            account_id: a.account_id.clone(),
            provider: a.provider.clone(),
            role: role.to_string(),
            capabilities: effective[i].clone(),
        });
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildConfig {
    pub provider: String,
    pub runner: String,
    pub quota_pool_id: String,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            provider: "github_actions".to_string(),
            runner: "free-standard".to_string(),
            quota_pool_id: "github-actions-free".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupWorkspace {
    pub group_id: String,
    pub project_id: String,
    pub project_name: String,
    #[serde(default)]
    pub repo_binding: Option<String>,
    #[serde(default)]
    pub local_path: Option<String>,
    /// Snapshot of repository files at init time (bounded).
    #[serde(default)]
    pub file_index: Vec<String>,
    pub members: Vec<AgentProfile>,
    pub role_assignments: Vec<RoleAssignment>,
    pub approval_policy_id: String,
    pub build_config: BuildConfig,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroupStore {
    #[serde(default)]
    pub groups: Vec<GroupWorkspace>,
}

/// Bounded directory walk for the file index snapshot. Skips .git and
/// node_modules; returns relative paths sorted.
pub fn snapshot_file_index(root: &Path, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".git" || name == "node_modules" || name == "target" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
                if out.len() >= limit {
                    break;
                }
            }
        }
    }
    out.sort();
    out
}

// ---------- persistence ----------

fn groups_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("groups-v020.json"))
}

fn load_groups(app: &AppHandle) -> Result<(GroupStore, PathBuf), String> {
    let path = groups_file(app)?;
    let store: GroupStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    Ok((store, path))
}

fn save_groups(store: &GroupStore, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(store).map_err(|e| format!("序列化群组失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入群组失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘群组失败: {e}"))?;
    Ok(())
}

// ---------- commands ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupInitInput {
    pub group_id: String,
    pub project_id: String,
    pub project_name: String,
    #[serde(default)]
    pub repo_binding: Option<String>,
    #[serde(default)]
    pub local_path: Option<String>,
    pub members: Vec<AgentProfile>,
}

/// One-call group initialisation: workspace record + default approval policy
/// + memory-space seeding (binding + file index). Task pool is the scheduler
/// namespace for (project_id, group_id); no separate store is faked.
#[tauri::command]
pub fn group_init_workspace(
    app: AppHandle,
    input: GroupInitInput,
) -> Result<GroupWorkspace, String> {
    if input.group_id.trim().is_empty() || input.project_id.trim().is_empty() {
        return Err("group_id 与 project_id 不能为空".to_string());
    }
    // Members with empty capabilities get platform-inferred tags.
    let members: Vec<AgentProfile> = input
        .members
        .iter()
        .map(|m| {
            if m.capabilities.is_empty() {
                AgentProfile {
                    capabilities: infer_capabilities(&m.provider),
                    ..m.clone()
                }
            } else {
                m.clone()
            }
        })
        .collect();
    let roles = recommend_roles(&members);
    let file_index = input
        .local_path
        .as_deref()
        .map(|p| snapshot_file_index(Path::new(p), 2000))
        .unwrap_or_default();

    // Default approval policy for the project (idempotent per project).
    let (mut approval_store, approval_path) = crate::approval::load_store(&app)?;
    let policy = match approval_store
        .policies
        .iter()
        .find(|p| p.project_id == input.project_id)
    {
        Some(p) => p.clone(),
        None => approval_store.upsert_policy(ApprovalStore::default_policy(&input.project_id)),
    };
    crate::approval::save_store(&approval_store, &approval_path)?;

    // Seed the project memory space with the binding + file index so the very
    // first context pack already tells members what the project is.
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    let memory_path = dir.join("project-memory.json");
    let key = crate::storage::load_or_create_store_key(&memory_path)?;
    let mut memory: MemoryStore = std::fs::read_to_string(&memory_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let seed =
        |memory: &mut MemoryStore, kind: &str, title: String, body: String, tags: Vec<String>| {
            let _ = memory.upsert(
                MemoryEntry {
                    id: format!("seed-{}-{}", input.project_id, kind),
                    project_id: input.project_id.clone(),
                    kind: kind.to_string(),
                    title,
                    body,
                    tags,
                    author: "group-init".to_string(),
                    source_task_id: None,
                    seq: 0,
                    version: 0,
                    updated_at_ms: 0,
                    deleted: false,
                    sensitive: false,
                    conflicted: false,
                },
                None,
            );
        };
    seed(
        &mut memory,
        "goal",
        format!("项目目标：{}", input.project_name),
        format!(
            "群组 {} 已绑定项目 {}。仓库绑定：{}。目标内容待项目负责人补充，智能体不得臆测。",
            input.group_id,
            input.project_name,
            input
                .repo_binding
                .clone()
                .unwrap_or_else(|| "未绑定".to_string())
        ),
        vec!["init".to_string()],
    );
    if !file_index.is_empty() {
        seed(
            &mut memory,
            "repo_structure",
            "仓库文件索引快照".to_string(),
            file_index.join("\n"),
            vec!["init".to_string(), "file-index".to_string()],
        );
    }
    // Persist memory with the same field-encryption behaviour as the memory
    // commands (sensitive bodies encrypted; seeds are never sensitive).
    {
        let raw =
            serde_json::to_string_pretty(&memory).map_err(|e| format!("序列化记忆失败: {e}"))?;
        let tmp = memory_path.with_extension("json.tmp");
        std::fs::write(&tmp, raw).map_err(|e| format!("写入记忆失败: {e}"))?;
        std::fs::rename(&tmp, &memory_path).map_err(|e| format!("落盘记忆失败: {e}"))?;
        let _ = key;
    }

    let workspace = GroupWorkspace {
        group_id: input.group_id.clone(),
        project_id: input.project_id.clone(),
        project_name: input.project_name.clone(),
        repo_binding: input.repo_binding.clone(),
        local_path: input.local_path.clone(),
        file_index,
        members,
        role_assignments: roles,
        approval_policy_id: policy.id.clone(),
        build_config: BuildConfig::default(),
        created_at_ms: now_ms(),
    };
    let (mut store, path) = load_groups(&app)?;
    if let Some(existing) = store
        .groups
        .iter_mut()
        .find(|g| g.group_id == workspace.group_id)
    {
        *existing = workspace.clone();
    } else {
        store.groups.push(workspace.clone());
    }
    save_groups(&store, &path)?;
    Ok(workspace)
}

#[tauri::command]
pub fn group_list_workspaces(app: AppHandle) -> Result<Vec<GroupWorkspace>, String> {
    let (store, _) = load_groups(&app)?;
    Ok(store.groups.clone())
}

#[tauri::command]
pub fn group_recommend_roles(members: Vec<AgentProfile>) -> Vec<RoleAssignment> {
    recommend_roles(&members)
}

#[tauri::command]
pub fn agent_infer_capabilities(provider: String) -> Vec<String> {
    infer_capabilities(&provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, provider: &str, caps: &[&str]) -> AgentProfile {
        AgentProfile {
            account_id: id.to_string(),
            provider: provider.to_string(),
            capabilities: caps.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn teaming_assigns_muse_as_coordinator_and_codex_as_developer() {
        let members = vec![
            member("m1", "muse", &["coordinate", "review"]),
            member("c1", "codex", &["development", "test"]),
            member("g1", "gemini", &["research"]),
        ];
        let roles = recommend_roles(&members);
        assert_eq!(roles[0].role, "coordinator");
        assert_eq!(roles[1].role, "developer");
        assert_eq!(roles[2].role, "researcher");
    }

    #[test]
    fn capability_inference_fills_empty_tags() {
        assert!(infer_capabilities("codex").contains(&"development".to_string()));
        assert!(infer_capabilities("muse").contains(&"review".to_string()));
        let roles = recommend_roles(&[member("c1", "codex", &[])]);
        assert_eq!(roles[0].role, "developer");
        assert!(!roles[0].capabilities.is_empty());
    }

    #[test]
    fn file_index_snapshot_skips_git_dir() {
        let dir = std::env::temp_dir().join(format!("da-idx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "x").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main(){}").unwrap();
        let idx = snapshot_file_index(&dir, 100);
        assert_eq!(idx, vec!["src/main.rs".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
