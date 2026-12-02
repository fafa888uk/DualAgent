// Project Memory Engine (v0.2.0).
//
// Persistent, per-project shared memory so every agent in a group starts a
// task with the same context instead of a blank slate. Entries are versioned,
// carry a per-project monotonic sequence number for incremental sync, and
// concurrent edits are surfaced as conflicts instead of being silently
// overwritten. Entries flagged `sensitive` are stored with the same enc:v1:
// AES-256-GCM field encryption used for account secrets (storage.rs).
//
// Retrieval for context packs is keyword/tag matching over title, body and
// tags. It is intentionally NOT marketed as semantic search.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::storage::{decrypt_secret, encrypt_secret, load_or_create_store_key, now_ms};

pub const MEMORY_KINDS: &[&str] = &[
    "goal",
    "requirement",
    "version",
    "architecture",
    "repo_structure",
    "branch_pr",
    "task_done",
    "task_active",
    "task_todo",
    "known_error",
    "attempted_fix",
    "test_result",
    "build_result",
    "review",
    "next_step",
    "knowledge",
    "handover",
    "note",
];

/// Kinds always included in a context pack, newest entry per kind.
const PINNED_KINDS: &[&str] = &["goal", "version", "architecture", "next_step"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Account/agent id that wrote the entry.
    pub author: String,
    #[serde(default)]
    pub source_task_id: Option<String>,
    /// Per-project monotonic sequence, assigned by the store on write.
    #[serde(default)]
    pub seq: u64,
    /// Entry version, incremented on every accepted write.
    #[serde(default)]
    pub version: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub sensitive: bool,
    /// True when a conflicting write was rejected and kept for manual merge.
    #[serde(default)]
    pub conflicted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRecord {
    pub entry_id: String,
    pub project_id: String,
    /// Version the losing writer based its edit on.
    pub base_version: u64,
    /// Version that won.
    pub current_version: u64,
    pub author: String,
    pub rejected_title: String,
    pub rejected_body: String,
    pub detected_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoverReport {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub author: String,
    #[serde(default)]
    pub changed_files: Vec<String>,
    #[serde(default)]
    pub commits: Vec<String>,
    #[serde(default)]
    pub pull_requests: Vec<String>,
    #[serde(default)]
    pub test_results: Vec<String>,
    #[serde(default)]
    pub pending_reviews: Vec<String>,
    pub next_owner: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub created_at_ms: u64,
}

impl HandoverReport {
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
      "# 交接报告 / Handover — task {}\n\n- 项目 / Project: {}\n- 作者 / Author: {}\n- 下一步责任人 / Next owner: {}\n",
      self.task_id, self.project_id, self.author, self.next_owner
    );
        let section = |out: &mut String, name: &str, items: &[String]| {
            if !items.is_empty() {
                out.push_str(&format!("\n## {name}\n"));
                for item in items {
                    out.push_str(&format!("- {item}\n"));
                }
            }
        };
        section(&mut out, "改动文件 / Changed files", &self.changed_files);
        section(&mut out, "提交 / Commits", &self.commits);
        section(&mut out, "PR", &self.pull_requests);
        section(&mut out, "测试结果 / Test results", &self.test_results);
        section(
            &mut out,
            "待审核事项 / Pending reviews",
            &self.pending_reviews,
        );
        if !self.notes.is_empty() {
            out.push_str(&format!("\n## 备注 / Notes\n{}\n", self.notes));
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPack {
    pub pack_id: String,
    pub project_id: String,
    pub generated_for: String,
    #[serde(default)]
    pub for_task_id: Option<String>,
    /// Plain-text digest of pinned kinds (goal/version/architecture/next step).
    pub summary: String,
    pub entries: Vec<MemoryEntry>,
    /// Highest seq included, so the agent can delta-sync afterwards.
    pub watermark_seq: u64,
    pub generated_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMemory {
    pub project_id: String,
    #[serde(default)]
    pub entries: Vec<MemoryEntry>,
    #[serde(default)]
    pub conflicts: Vec<ConflictRecord>,
    #[serde(default)]
    pub handovers: Vec<HandoverReport>,
    #[serde(default)]
    pub next_seq: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemoryStore {
    #[serde(default)]
    pub projects: HashMap<String, ProjectMemory>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertOutcome {
    pub entry: MemoryEntry,
    pub conflict: bool,
}

impl MemoryStore {
    pub fn project_mut(&mut self, project_id: &str) -> &mut ProjectMemory {
        self.projects
            .entry(project_id.to_string())
            .or_insert_with(|| ProjectMemory {
                project_id: project_id.to_string(),
                ..Default::default()
            })
    }

    /// Insert or update an entry. `base_version` is the version the writer read
    /// before editing; when it does not match the stored version the write is
    /// rejected, recorded as a conflict, and the stored entry is flagged.
    pub fn upsert(
        &mut self,
        mut entry: MemoryEntry,
        base_version: Option<u64>,
    ) -> Result<UpsertOutcome, String> {
        if entry.project_id.trim().is_empty() {
            return Err("project_id 不能为空".to_string());
        }
        if !MEMORY_KINDS.contains(&entry.kind.as_str()) {
            return Err(format!("未知记忆类型: {}", entry.kind));
        }
        if entry.id.trim().is_empty() {
            entry.id = Uuid::new_v4().to_string();
        }
        let now = now_ms();
        let project = self.project_mut(&entry.project_id.clone());
        if let Some(existing) = project
            .entries
            .iter_mut()
            .find(|e| e.id == entry.id && !e.deleted)
        {
            let expected = base_version.unwrap_or(existing.version);
            if expected != existing.version {
                project.conflicts.push(ConflictRecord {
                    entry_id: existing.id.clone(),
                    project_id: existing.project_id.clone(),
                    base_version: expected,
                    current_version: existing.version,
                    author: entry.author.clone(),
                    rejected_title: entry.title.clone(),
                    rejected_body: entry.body.clone(),
                    detected_at_ms: now,
                });
                existing.conflicted = true;
                let flagged = existing.clone();
                return Ok(UpsertOutcome {
                    entry: flagged,
                    conflict: true,
                });
            }
            project.next_seq += 1;
            existing.title = entry.title;
            existing.body = entry.body;
            existing.tags = entry.tags;
            existing.kind = entry.kind;
            existing.author = entry.author;
            existing.source_task_id = entry.source_task_id;
            existing.sensitive = entry.sensitive;
            existing.version += 1;
            existing.seq = project.next_seq;
            existing.updated_at_ms = now;
            existing.conflicted = false;
            return Ok(UpsertOutcome {
                entry: existing.clone(),
                conflict: false,
            });
        }
        project.next_seq += 1;
        entry.seq = project.next_seq;
        entry.version = 1;
        entry.updated_at_ms = now;
        entry.deleted = false;
        project.entries.push(entry.clone());
        Ok(UpsertOutcome {
            entry,
            conflict: false,
        })
    }

    pub fn delete(&mut self, project_id: &str, entry_id: &str) -> bool {
        let Some(project) = self.projects.get_mut(project_id) else {
            return false;
        };
        if let Some(e) = project.entries.iter_mut().find(|e| e.id == entry_id) {
            project.next_seq += 1;
            e.deleted = true;
            e.seq = project.next_seq;
            e.version += 1;
            e.updated_at_ms = now_ms();
            return true;
        }
        false
    }

    /// Incremental sync: every change (including tombstones) after `since_seq`.
    pub fn delta(&self, project_id: &str, since_seq: u64) -> Vec<MemoryEntry> {
        let Some(project) = self.projects.get(project_id) else {
            return Vec::new();
        };
        let mut out: Vec<MemoryEntry> = project
            .entries
            .iter()
            .filter(|e| e.seq > since_seq)
            .cloned()
            .collect();
        out.sort_by_key(|e| e.seq);
        out
    }

    pub fn list(&self, project_id: &str, kind: Option<&str>) -> Vec<MemoryEntry> {
        let Some(project) = self.projects.get(project_id) else {
            return Vec::new();
        };
        let mut out: Vec<MemoryEntry> = project
            .entries
            .iter()
            .filter(|e| !e.deleted)
            .filter(|e| kind.map(|k| e.kind == k).unwrap_or(true))
            .cloned()
            .collect();
        out.sort_by_key(|e| e.seq);
        out
    }

    /// Keyword/tag retrieval. Score = tag hits * 3 + title hits * 2 + body hits.
    pub fn search(&self, project_id: &str, query: &str, limit: usize) -> Vec<MemoryEntry> {
        let terms: Vec<String> = query
            .split(|c: char| c.is_whitespace() || c == ',' || c == '，')
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if terms.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(i64, MemoryEntry)> = self
            .list(project_id, None)
            .into_iter()
            .map(|e| {
                let title = e.title.to_lowercase();
                let body = e.body.to_lowercase();
                let mut score = 0i64;
                for term in &terms {
                    if e.tags.iter().any(|t| t.to_lowercase().contains(term)) {
                        score += 3;
                    }
                    if title.contains(term) {
                        score += 2;
                    }
                    if body.contains(term) {
                        score += 1;
                    }
                }
                (score, e)
            })
            .filter(|(s, _)| *s > 0)
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.seq.cmp(&a.1.seq)));
        scored.into_iter().take(limit).map(|(_, e)| e).collect()
    }

    pub fn build_context_pack(
        &self,
        project_id: &str,
        agent_id: &str,
        task_id: Option<&str>,
        query: Option<&str>,
    ) -> ContextPack {
        let all = self.list(project_id, None);
        let mut picked: Vec<MemoryEntry> = Vec::new();
        let mut summary_parts: Vec<String> = Vec::new();
        for kind in PINNED_KINDS {
            if let Some(latest) = all.iter().filter(|e| e.kind == *kind).max_by_key(|e| e.seq) {
                summary_parts.push(format!(
                    "[{}] {}: {}",
                    latest.kind, latest.title, latest.body
                ));
                if !picked.iter().any(|e| e.id == latest.id) {
                    picked.push(latest.clone());
                }
            }
        }
        // Recent activity always travels with the pack.
        let mut recent: Vec<MemoryEntry> = all.clone();
        recent.sort_by_key(|e| std::cmp::Reverse(e.seq));
        for e in recent.into_iter().take(10) {
            if !picked.iter().any(|p| p.id == e.id) {
                picked.push(e);
            }
        }
        if let Some(q) = query {
            for e in self.search(project_id, q, 10) {
                if !picked.iter().any(|p| p.id == e.id) {
                    picked.push(e);
                }
            }
        }
        let watermark = picked.iter().map(|e| e.seq).max().unwrap_or(0);
        ContextPack {
            pack_id: Uuid::new_v4().to_string(),
            project_id: project_id.to_string(),
            generated_for: agent_id.to_string(),
            for_task_id: task_id.map(|s| s.to_string()),
            summary: if summary_parts.is_empty() {
                "（项目记忆为空：尚无目标/版本/架构/下一步条目）".to_string()
            } else {
                summary_parts.join("\n")
            },
            entries: picked,
            watermark_seq: watermark,
            generated_at_ms: now_ms(),
        }
    }

    pub fn submit_handover(
        &mut self,
        mut report: HandoverReport,
    ) -> Result<HandoverReport, String> {
        if report.project_id.trim().is_empty() || report.task_id.trim().is_empty() {
            return Err("交接报告缺少 project_id 或 task_id".to_string());
        }
        if report.id.trim().is_empty() {
            report.id = Uuid::new_v4().to_string();
        }
        if report.created_at_ms == 0 {
            report.created_at_ms = now_ms();
        }
        let body = report.to_markdown();
        let entry = MemoryEntry {
            id: format!("handover-{}", report.id),
            project_id: report.project_id.clone(),
            kind: "handover".to_string(),
            title: format!("交接报告 task {}", report.task_id),
            body,
            tags: vec!["handover".to_string()],
            author: report.author.clone(),
            source_task_id: Some(report.task_id.clone()),
            seq: 0,
            version: 0,
            updated_at_ms: 0,
            deleted: false,
            sensitive: false,
            conflicted: false,
        };
        self.upsert(entry, None)?;
        let project = self.project_mut(&report.project_id.clone());
        project.handovers.push(report.clone());
        Ok(report)
    }
}

// ---------- persistence ----------

fn memory_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("project-memory.json"))
}

fn load_store(app: &AppHandle) -> Result<(MemoryStore, PathBuf, [u8; 32]), String> {
    let path = memory_file(app)?;
    let key = load_or_create_store_key(&path)?;
    let mut store: MemoryStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    // Decrypt sensitive bodies in memory; they are re-encrypted on save.
    for project in store.projects.values_mut() {
        for entry in project.entries.iter_mut() {
            if entry.sensitive {
                if let Ok(plain) = decrypt_secret(&key, &entry.body) {
                    entry.body = plain;
                }
            }
        }
    }
    Ok((store, path, key))
}

fn save_store(store: &MemoryStore, path: &Path, key: &[u8; 32]) -> Result<(), String> {
    let mut stored = store.clone();
    for project in stored.projects.values_mut() {
        for entry in project.entries.iter_mut() {
            if entry.sensitive && !entry.body.starts_with(crate::storage::SECRET_PREFIX) {
                entry.body = encrypt_secret(key, &entry.body)?;
            }
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(&stored).map_err(|e| format!("序列化记忆失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入记忆失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘记忆失败: {e}"))?;
    Ok(())
}

// ---------- Tauri commands ----------

#[tauri::command]
pub fn memory_upsert(
    app: AppHandle,
    entry: MemoryEntry,
    base_version: Option<u64>,
) -> Result<UpsertOutcome, String> {
    let (mut store, path, key) = load_store(&app)?;
    let out = store.upsert(entry, base_version)?;
    save_store(&store, &path, &key)?;
    Ok(out)
}

#[tauri::command]
pub fn memory_delete(app: AppHandle, project_id: String, entry_id: String) -> Result<bool, String> {
    let (mut store, path, key) = load_store(&app)?;
    let ok = store.delete(&project_id, &entry_id);
    save_store(&store, &path, &key)?;
    Ok(ok)
}

#[tauri::command]
pub fn memory_list(
    app: AppHandle,
    project_id: String,
    kind: Option<String>,
) -> Result<Vec<MemoryEntry>, String> {
    let (store, _, _) = load_store(&app)?;
    Ok(store.list(&project_id, kind.as_deref()))
}

#[tauri::command]
pub fn memory_delta(
    app: AppHandle,
    project_id: String,
    since_seq: u64,
) -> Result<Vec<MemoryEntry>, String> {
    let (store, _, _) = load_store(&app)?;
    Ok(store.delta(&project_id, since_seq))
}

#[tauri::command]
pub fn memory_conflicts(app: AppHandle, project_id: String) -> Result<Vec<ConflictRecord>, String> {
    let (store, _, _) = load_store(&app)?;
    Ok(store
        .projects
        .get(&project_id)
        .map(|p| p.conflicts.clone())
        .unwrap_or_default())
}

#[tauri::command]
pub fn memory_context_pack(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    task_id: Option<String>,
    query: Option<String>,
) -> Result<ContextPack, String> {
    let (store, _, _) = load_store(&app)?;
    Ok(store.build_context_pack(&project_id, &agent_id, task_id.as_deref(), query.as_deref()))
}

#[tauri::command]
pub fn memory_submit_handover(
    app: AppHandle,
    report: HandoverReport,
) -> Result<HandoverReport, String> {
    let (mut store, path, key) = load_store(&app)?;
    let out = store.submit_handover(report)?;
    save_store(&store, &path, &key)?;
    Ok(out)
}

#[tauri::command]
pub fn memory_list_handovers(
    app: AppHandle,
    project_id: String,
) -> Result<Vec<HandoverReport>, String> {
    let (store, _, _) = load_store(&app)?;
    Ok(store
        .projects
        .get(&project_id)
        .map(|p| p.handovers.clone())
        .unwrap_or_default())
}

#[tauri::command]
pub fn memory_export_markdown(app: AppHandle, project_id: String) -> Result<String, String> {
    let (store, _, _) = load_store(&app)?;
    let mut out = format!("# 项目记忆 / Project Memory — {project_id}\n");
    for entry in store.list(&project_id, None) {
        out.push_str(&format!(
            "\n## [{}] {} (v{}, seq {}, by {})\n\n{}\n",
            entry.kind, entry.title, entry.version, entry.seq, entry.author, entry.body
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(project: &str, kind: &str, title: &str, body: &str) -> MemoryEntry {
        MemoryEntry {
            id: String::new(),
            project_id: project.to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            tags: vec![],
            author: "agent-a".to_string(),
            source_task_id: None,
            seq: 0,
            version: 0,
            updated_at_ms: 0,
            deleted: false,
            sensitive: false,
            conflicted: false,
        }
    }

    #[test]
    fn delta_sync_returns_only_newer_entries() {
        let mut store = MemoryStore::default();
        let a = store
            .upsert(entry("p1", "goal", "目标", "做完平台"), None)
            .unwrap();
        store.upsert(entry("p1", "note", "n1", "x"), None).unwrap();
        let all = store.delta("p1", 0);
        assert_eq!(all.len(), 2);
        let inc = store.delta("p1", a.entry.seq);
        assert_eq!(inc.len(), 1);
        assert_eq!(inc[0].title, "n1");
        // Tombstones travel in deltas too.
        assert!(store.delete("p1", &a.entry.id));
        let inc2 = store.delta("p1", a.entry.seq);
        assert!(inc2.iter().any(|e| e.deleted && e.id == a.entry.id));
    }

    #[test]
    fn concurrent_edit_is_flagged_as_conflict_not_overwritten() {
        let mut store = MemoryStore::default();
        let a = store
            .upsert(entry("p1", "goal", "目标", "原文"), None)
            .unwrap()
            .entry;
        let mut edit = a.clone();
        edit.body = "并发修改".to_string();
        let out = store.upsert(edit, Some(99)).unwrap();
        assert!(out.conflict);
        assert_eq!(store.list("p1", None)[0].body, "原文");
        assert_eq!(store.projects["p1"].conflicts.len(), 1);
        // Correct base version applies cleanly.
        let mut edit2 = a.clone();
        edit2.body = "正常修改".to_string();
        let out2 = store.upsert(edit2, Some(a.version)).unwrap();
        assert!(!out2.conflict);
        assert_eq!(out2.entry.body, "正常修改");
        assert_eq!(out2.entry.version, a.version + 1);
    }

    #[test]
    fn context_pack_contains_pinned_kinds_and_search_hits() {
        let mut store = MemoryStore::default();
        store
            .upsert(entry("p1", "goal", "目标", "双端协同"), None)
            .unwrap();
        let mut e = entry("p1", "known_error", "编译错误", "port_or_known_port 不可用");
        e.tags = vec!["ci".to_string()];
        store.upsert(e, None).unwrap();
        let pack = store.build_context_pack("p1", "codex-1", Some("t1"), Some("编译"));
        assert!(pack.summary.contains("双端协同"));
        assert!(pack.entries.iter().any(|x| x.kind == "goal"));
        assert!(pack.entries.iter().any(|x| x.kind == "known_error"));
        assert!(pack.watermark_seq > 0);
    }

    #[test]
    fn handover_roundtrip_writes_memory_entry() {
        let mut store = MemoryStore::default();
        let report = HandoverReport {
            id: String::new(),
            project_id: "p1".to_string(),
            task_id: "t-9".to_string(),
            author: "codex-1".to_string(),
            changed_files: vec!["src/main.ts".to_string()],
            commits: vec!["abc1234".to_string()],
            pull_requests: vec![],
            test_results: vec!["go test ok".to_string()],
            pending_reviews: vec!["检查代理逻辑".to_string()],
            next_owner: "claude-1".to_string(),
            notes: String::new(),
            created_at_ms: 0,
        };
        let saved = store.submit_handover(report).unwrap();
        assert!(!saved.id.is_empty());
        let handovers = store.list("p1", Some("handover"));
        assert_eq!(handovers.len(), 1);
        assert!(handovers[0].body.contains("abc1234"));
        assert_eq!(store.projects["p1"].handovers.len(), 1);
    }

    #[test]
    fn unknown_kind_is_rejected() {
        let mut store = MemoryStore::default();
        assert!(store.upsert(entry("p1", "bogus", "t", "b"), None).is_err());
    }
}
