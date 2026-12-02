// Central task scheduler (v0.2.0).
//
// Tasks have unique ids, dependencies, acceptance criteria, delivery evidence
// and a strict state machine. Decomposition is TEMPLATE-based (analysis ->
// development -> review -> test -> build -> release pipeline, adjusted by
// project type); it is not AI decomposition and is documented as such.
// Reliability: persistent queue, leases + heartbeat (expired leases are
// reclaimed and the task returns to the pool = agent failover), idempotency
// keys, crash recovery (tasks found `running` at load are re-queued, never
// reported as still running), and a global emergency stop.
// Gate: a task cannot be started before a Project Memory context pack has
// been granted to its assignee, and cannot be done without delivery evidence.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::storage::now_ms;

pub const LEASE_MS: u64 = 15 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Queued,
    Assigned,
    Running,
    Paused,
    Blocked,
    Review,
    Failed,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Assigned => "assigned",
            TaskStatus::Running => "running",
            TaskStatus::Paused => "paused",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Review => "review",
            TaskStatus::Failed => "failed",
            TaskStatus::Done => "done",
            TaskStatus::Cancelled => "cancelled",
        }
    }
}

/// Legal transitions of the task state machine.
pub fn can_transition(from: TaskStatus, to: TaskStatus) -> bool {
    use TaskStatus::*;
    matches!(
        (from, to),
        (Queued, Assigned)
            | (Queued, Cancelled)
            | (Assigned, Running)
            | (Assigned, Queued)
            | (Assigned, Cancelled)
            | (Running, Paused)
            | (Running, Blocked)
            | (Running, Review)
            | (Running, Failed)
            | (Running, Cancelled)
            | (Paused, Running)
            | (Paused, Cancelled)
            | (Blocked, Queued)
            | (Blocked, Cancelled)
            | (Review, Done)
            | (Review, Assigned)
            | (Review, Cancelled)
            | (Failed, Queued)
            | (Failed, Cancelled)
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEvent {
    pub at_ms: u64,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub project_id: String,
    #[serde(default)]
    pub group_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Capability required to take this task (development/review/test/...).
    pub required_capability: String,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// 0 = highest.
    #[serde(default)]
    pub priority: u8,
    pub acceptance: String,
    pub status: TaskStatus,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub next_owner: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    #[serde(default)]
    pub lease_expires_at_ms: Option<u64>,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub review_notes: Vec<String>,
    #[serde(default)]
    pub started_at_ms: Option<u64>,
    #[serde(default)]
    pub finished_at_ms: Option<u64>,
    #[serde(default)]
    pub events: Vec<TaskEvent>,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    pub account_id: String,
    /// muse / codex / chatgpt / claude / gemini / external...
    pub provider: String,
    /// Capability tags: coordinate, review, development, test, research, docs, build, release.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkMode {
    Manual,
    Smart,
    Auto,
}

impl Default for WorkMode {
    fn default() -> Self {
        WorkMode::Smart
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerStore {
    #[serde(default)]
    pub tasks: Vec<TaskRecord>,
    /// task_id -> (agent_id, context pack id). Start gate.
    #[serde(default)]
    pub context_grants: HashMap<String, (String, String)>,
    #[serde(default)]
    pub emergency_stopped: bool,
    #[serde(default)]
    pub mode: WorkMode,
    /// Final-results-only push mode (UI level preference, persisted here).
    #[serde(default)]
    pub final_results_only: bool,
}

impl Default for SchedulerStore {
    fn default() -> Self {
        Self {
            tasks: Vec::new(),
            context_grants: HashMap::new(),
            emergency_stopped: false,
            mode: WorkMode::Smart,
            final_results_only: false,
        }
    }
}

impl SchedulerStore {
    fn event(task: &mut TaskRecord, kind: &str, detail: &str) {
        task.events.push(TaskEvent {
            at_ms: now_ms(),
            kind: kind.to_string(),
            detail: detail.to_string(),
        });
    }

    fn task_mut(&mut self, id: &str) -> Result<&mut TaskRecord, String> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("任务不存在: {id}"))
    }

    pub fn create_task(&mut self, mut task: TaskRecord) -> Result<TaskRecord, String> {
        if let Some(key) = &task.idempotency_key {
            if let Some(existing) = self
                .tasks
                .iter()
                .find(|t| t.idempotency_key.as_deref() == Some(key.as_str()))
            {
                return Ok(existing.clone());
            }
        }
        if task.id.trim().is_empty() {
            task.id = Uuid::new_v4().to_string();
        }
        if task.acceptance.trim().is_empty() {
            return Err("任务必须有验收标准".to_string());
        }
        task.status = TaskStatus::Queued;
        task.created_at_ms = now_ms();
        Self::event(&mut task, "created", "任务创建");
        self.tasks.push(task.clone());
        Ok(task)
    }

    /// Template decomposition of a master task into a dependency chain.
    /// project_type adjustments: "library" drops the UI step, anything else
    /// keeps the full pipeline. Release step only when `include_release`.
    pub fn decompose(
        &mut self,
        project_id: &str,
        group_id: Option<&str>,
        master_title: &str,
        description: &str,
        project_type: &str,
        include_release: bool,
    ) -> Vec<TaskRecord> {
        let mut steps: Vec<(&str, &str, String)> = vec![
            (
                "analysis",
                "coordinate",
                format!("分析与方案：{master_title}"),
            ),
            (
                "development",
                "development",
                format!("开发实现：{master_title}"),
            ),
        ];
        if project_type != "library" {
            steps.push(("ui", "development", format!("界面与交互：{master_title}")));
        }
        steps.push(("review", "review", format!("代码审核：{master_title}")));
        steps.push(("test", "test", format!("测试验证：{master_title}")));
        steps.push(("build", "build", format!("编译构建：{master_title}")));
        if include_release {
            steps.push(("release", "release", format!("发布交付：{master_title}")));
        }
        let mut created = Vec::new();
        let mut prev_id: Option<String> = None;
        for (key, capability, title) in steps {
            let task = TaskRecord {
                id: Uuid::new_v4().to_string(),
                project_id: project_id.to_string(),
                group_id: group_id.map(|s| s.to_string()),
                title,
                description: description.to_string(),
                required_capability: capability.to_string(),
                assignee: None,
                depends_on: prev_id.clone().into_iter().collect(),
                priority: 1,
                acceptance: format!("{key} 阶段交付物齐全且证据写入任务记录"),
                status: TaskStatus::Queued,
                evidence: vec![],
                next_owner: None,
                idempotency_key: Some(format!("decompose:{project_id}:{master_title}:{key}")),
                lease_expires_at_ms: None,
                attempts: 0,
                review_notes: vec![],
                started_at_ms: None,
                finished_at_ms: None,
                events: vec![],
                created_at_ms: 0,
            };
            match self.create_task(task) {
                Ok(t) => {
                    prev_id = Some(t.id.clone());
                    created.push(t);
                }
                Err(_) => break,
            }
        }
        created
    }

    fn load_of(&self, account_id: &str) -> usize {
        self.tasks
            .iter()
            .filter(|t| {
                t.assignee.as_deref() == Some(account_id)
                    && matches!(t.status, TaskStatus::Assigned | TaskStatus::Running)
            })
            .count()
    }

    /// Assign every queued task whose dependencies are done. Capability match
    /// first, then lowest load; provider defaults break ties (review prefers
    /// muse, development prefers codex).
    pub fn auto_assign(&mut self, agents: &[AgentProfile]) -> Vec<TaskRecord> {
        let done: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .map(|t| t.id.clone())
            .collect();
        let mut changed = Vec::new();
        let ids: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued && t.assignee.is_none())
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            let (capability, blocked) = {
                let t = &self.tasks.iter().find(|t| t.id == id).unwrap();
                (
                    t.required_capability.clone(),
                    !t.depends_on.iter().all(|d| done.contains(d)),
                )
            };
            if blocked {
                continue;
            }
            let mut candidates: Vec<&AgentProfile> = agents
                .iter()
                .filter(|a| a.capabilities.iter().any(|c| c == &capability))
                .collect();
            if candidates.is_empty() {
                continue;
            }
            candidates.sort_by_key(|a| {
                let preferred = match capability.as_str() {
                    "review" | "coordinate" => a.provider == "muse",
                    "development" | "build" => a.provider == "codex",
                    _ => false,
                };
                (self.load_of(&a.account_id), !preferred)
            });
            let chosen = candidates[0].account_id.clone();
            let task = self.task_mut(&id).unwrap();
            task.assignee = Some(chosen.clone());
            task.status = TaskStatus::Assigned;
            Self::event(task, "assigned", &format!("自动分配给 {chosen}"));
            changed.push(task.clone());
        }
        changed
    }

    pub fn grant_context(&mut self, task_id: &str, agent_id: &str, pack_id: &str) {
        self.context_grants.insert(
            task_id.to_string(),
            (agent_id.to_string(), pack_id.to_string()),
        );
    }

    pub fn transition(
        &mut self,
        task_id: &str,
        to: TaskStatus,
        actor: &str,
        detail: &str,
    ) -> Result<TaskRecord, String> {
        if self.emergency_stopped && to == TaskStatus::Running {
            return Err("紧急停止已激活，禁止启动任务".to_string());
        }
        // Dependency gate for starting work.
        let deps_done = {
            let t = self
                .tasks
                .iter()
                .find(|t| t.id == task_id)
                .ok_or_else(|| format!("任务不存在: {task_id}"))?;
            if to == TaskStatus::Running {
                // Context-pack gate: assignee must hold a context pack grant.
                let assignee = t.assignee.clone().unwrap_or_default();
                match self.context_grants.get(task_id) {
                    Some((agent, _)) if *agent == assignee && !assignee.is_empty() => {}
                    _ => {
                        return Err(
                            "未下发上下文包：成员必须先获取项目上下文包才能开始任务".to_string()
                        )
                    }
                }
            }
            t.depends_on.iter().all(|d| {
                self.tasks
                    .iter()
                    .find(|x| &x.id == d)
                    .map(|x| x.status == TaskStatus::Done)
                    .unwrap_or(false)
            })
        };
        if to == TaskStatus::Running && !deps_done {
            return Err("依赖任务未完成，任务被阻塞".to_string());
        }
        let task = self.task_mut(task_id)?;
        if !can_transition(task.status, to) {
            return Err(format!(
                "非法状态迁移: {} -> {}",
                task.status.as_str(),
                to.as_str()
            ));
        }
        let now = now_ms();
        task.status = to;
        match to {
            TaskStatus::Running => {
                task.started_at_ms = Some(now);
                task.lease_expires_at_ms = Some(now + LEASE_MS);
            }
            TaskStatus::Done | TaskStatus::Cancelled | TaskStatus::Failed => {
                task.finished_at_ms = Some(now);
                task.lease_expires_at_ms = None;
            }
            TaskStatus::Queued => {
                task.lease_expires_at_ms = None;
            }
            _ => {}
        }
        Self::event(task, to.as_str(), &format!("{actor}: {detail}"));
        Ok(task.clone())
    }

    pub fn heartbeat(&mut self, task_id: &str, agent_id: &str) -> Result<TaskRecord, String> {
        let task = self.task_mut(task_id)?;
        if task.status != TaskStatus::Running {
            return Err("只有 running 任务可以心跳".to_string());
        }
        if task.assignee.as_deref() != Some(agent_id) {
            return Err("心跳来自非责任人".to_string());
        }
        task.lease_expires_at_ms = Some(now_ms() + LEASE_MS);
        Ok(task.clone())
    }

    /// Reclaim tasks whose lease expired (agent offline) back to the pool.
    pub fn reclaim_expired(&mut self, now: u64) -> Vec<TaskRecord> {
        let mut out = Vec::new();
        for task in self.tasks.iter_mut() {
            if task.status == TaskStatus::Running {
                if let Some(exp) = task.lease_expires_at_ms {
                    if exp <= now {
                        task.status = TaskStatus::Queued;
                        task.assignee = None;
                        task.lease_expires_at_ms = None;
                        task.attempts += 1;
                        Self::event(task, "lease_expired", "租约超时回收，等待替补智能体");
                        out.push(task.clone());
                    }
                }
            }
        }
        out
    }

    /// On load: tasks persisted as `running` are NOT still running after a
    /// restart. Re-queue them (keeping the assignee's context grant) so work
    /// resumes explicitly instead of being faked as live.
    pub fn recover_on_load(&mut self) -> usize {
        let mut n = 0;
        for task in self.tasks.iter_mut() {
            if task.status == TaskStatus::Running {
                task.status = TaskStatus::Queued;
                task.lease_expires_at_ms = None;
                task.attempts += 1;
                Self::event(task, "recovered", "应用重启恢复：任务回到队列等待续跑");
                n += 1;
            }
        }
        n
    }

    pub fn submit_for_review(
        &mut self,
        task_id: &str,
        evidence: Vec<String>,
        next_owner: Option<String>,
    ) -> Result<TaskRecord, String> {
        if evidence.iter().all(|e| e.trim().is_empty()) {
            return Err("提交审核必须附交付证据".to_string());
        }
        let task = self.task_mut(task_id)?;
        task.evidence = evidence;
        task.next_owner = next_owner;
        drop(task);
        self.transition(task_id, TaskStatus::Review, "worker", "提交审核")
    }

    /// Review gate: approve -> done (evidence already required), reject ->
    /// back to the original assignee with the review notes attached.
    pub fn review(
        &mut self,
        task_id: &str,
        approved: bool,
        notes: &str,
        reviewer: &str,
    ) -> Result<TaskRecord, String> {
        {
            let task = self.task_mut(task_id)?;
            if task.status != TaskStatus::Review {
                return Err("只有 review 状态的任务可以审核".to_string());
            }
            task.review_notes.push(format!("{reviewer}: {notes}"));
        }
        if approved {
            let task = self.task_mut(task_id)?;
            if task.evidence.iter().all(|e| e.trim().is_empty()) {
                return Err("无交付证据的任务不得标记完成".to_string());
            }
            drop(task);
            self.transition(task_id, TaskStatus::Done, reviewer, "审核通过")
        } else {
            self.transition(task_id, TaskStatus::Assigned, reviewer, "审核退回原责任人")
        }
    }

    pub fn emergency_stop(&mut self, actor: &str) -> usize {
        self.emergency_stopped = true;
        let mut n = 0;
        for task in self.tasks.iter_mut() {
            if matches!(
                task.status,
                TaskStatus::Running | TaskStatus::Assigned | TaskStatus::Review
            ) {
                task.status = TaskStatus::Cancelled;
                task.finished_at_ms = Some(now_ms());
                task.lease_expires_at_ms = None;
                Self::event(task, "emergency_stop", &format!("{actor} 触发紧急停止"));
                n += 1;
            }
        }
        n
    }

    pub fn clear_emergency_stop(&mut self) {
        self.emergency_stopped = false;
    }
}

// ---------- persistence ----------

fn scheduler_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("scheduler.json"))
}

fn load_store(app: &AppHandle) -> Result<(SchedulerStore, PathBuf), String> {
    let path = scheduler_file(app)?;
    let mut store: SchedulerStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    if store.recover_on_load() > 0 {
        save_store(&store, &path)?;
    }
    Ok((store, path))
}

fn save_store(store: &SchedulerStore, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {e}"))?;
    }
    let raw =
        serde_json::to_string_pretty(store).map_err(|e| format!("序列化调度数据失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入调度数据失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘调度数据失败: {e}"))?;
    Ok(())
}

// ---------- Tauri commands ----------

#[tauri::command]
pub fn scheduler_create_task(app: AppHandle, task: TaskRecord) -> Result<TaskRecord, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.create_task(task)?;
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_decompose(
    app: AppHandle,
    project_id: String,
    group_id: Option<String>,
    master_title: String,
    description: String,
    project_type: String,
    include_release: bool,
    agents: Vec<AgentProfile>,
) -> Result<Vec<TaskRecord>, String> {
    let (mut store, path) = load_store(&app)?;
    let mut out = store.decompose(
        &project_id,
        group_id.as_deref(),
        &master_title,
        &description,
        &project_type,
        include_release,
    );
    store.auto_assign(&agents);
    save_store(&store, &path)?;
    out = out
        .iter()
        .map(|t| {
            store
                .tasks
                .iter()
                .find(|x| x.id == t.id)
                .cloned()
                .unwrap_or_else(|| t.clone())
        })
        .collect();
    Ok(out)
}

#[tauri::command]
pub fn scheduler_list_tasks(
    app: AppHandle,
    project_id: Option<String>,
) -> Result<Vec<TaskRecord>, String> {
    let (store, _) = load_store(&app)?;
    Ok(store
        .tasks
        .iter()
        .filter(|t| {
            project_id
                .as_deref()
                .map(|p| t.project_id == p)
                .unwrap_or(true)
        })
        .cloned()
        .collect())
}

#[tauri::command]
pub fn scheduler_auto_assign(
    app: AppHandle,
    agents: Vec<AgentProfile>,
) -> Result<Vec<TaskRecord>, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.auto_assign(&agents);
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_grant_context(
    app: AppHandle,
    task_id: String,
    agent_id: String,
    pack_id: String,
) -> Result<bool, String> {
    let (mut store, path) = load_store(&app)?;
    store.grant_context(&task_id, &agent_id, &pack_id);
    save_store(&store, &path)?;
    Ok(true)
}

#[tauri::command]
pub fn scheduler_transition(
    app: AppHandle,
    task_id: String,
    to: String,
    actor: String,
    detail: Option<String>,
) -> Result<TaskRecord, String> {
    let target = match to.as_str() {
        "queued" => TaskStatus::Queued,
        "assigned" => TaskStatus::Assigned,
        "running" => TaskStatus::Running,
        "paused" => TaskStatus::Paused,
        "blocked" => TaskStatus::Blocked,
        "review" => TaskStatus::Review,
        "failed" => TaskStatus::Failed,
        "done" => TaskStatus::Done,
        "cancelled" => TaskStatus::Cancelled,
        _ => return Err(format!("未知状态: {to}")),
    };
    let (mut store, path) = load_store(&app)?;
    let out = store.transition(&task_id, target, &actor, detail.as_deref().unwrap_or(""))?;
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_heartbeat(
    app: AppHandle,
    task_id: String,
    agent_id: String,
) -> Result<TaskRecord, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.heartbeat(&task_id, &agent_id)?;
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_submit_review(
    app: AppHandle,
    task_id: String,
    evidence: Vec<String>,
    next_owner: Option<String>,
) -> Result<TaskRecord, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.submit_for_review(&task_id, evidence, next_owner)?;
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_review(
    app: AppHandle,
    task_id: String,
    approved: bool,
    notes: String,
    reviewer: String,
) -> Result<TaskRecord, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.review(&task_id, approved, &notes, &reviewer)?;
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_reclaim(app: AppHandle) -> Result<Vec<TaskRecord>, String> {
    let (mut store, path) = load_store(&app)?;
    let out = store.reclaim_expired(now_ms());
    save_store(&store, &path)?;
    Ok(out)
}

#[tauri::command]
pub fn scheduler_emergency_stop(app: AppHandle, actor: String) -> Result<usize, String> {
    let (mut store, path) = load_store(&app)?;
    let n = store.emergency_stop(&actor);
    save_store(&store, &path)?;
    Ok(n)
}

#[tauri::command]
pub fn scheduler_clear_emergency_stop(app: AppHandle) -> Result<bool, String> {
    let (mut store, path) = load_store(&app)?;
    store.clear_emergency_stop();
    save_store(&store, &path)?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulerSettings {
    pub mode: WorkMode,
    pub final_results_only: bool,
    pub emergency_stopped: bool,
}

#[tauri::command]
pub fn scheduler_get_settings(app: AppHandle) -> Result<SchedulerSettings, String> {
    let (store, _) = load_store(&app)?;
    Ok(SchedulerSettings {
        mode: store.mode,
        final_results_only: store.final_results_only,
        emergency_stopped: store.emergency_stopped,
    })
}

#[tauri::command]
pub fn scheduler_set_mode(
    app: AppHandle,
    mode: String,
    final_results_only: Option<bool>,
) -> Result<SchedulerSettings, String> {
    let (mut store, path) = load_store(&app)?;
    store.mode = match mode.as_str() {
        "manual" => WorkMode::Manual,
        "smart" => WorkMode::Smart,
        "auto" => WorkMode::Auto,
        _ => return Err(format!("未知工作模式: {mode}")),
    };
    if let Some(v) = final_results_only {
        store.final_results_only = v;
    }
    save_store(&store, &path)?;
    Ok(SchedulerSettings {
        mode: store.mode,
        final_results_only: store.final_results_only,
        emergency_stopped: store.emergency_stopped,
    })
}

/// Auto mode only: advance low-risk queued work (assign + start when the
/// context grant exists). Manual/Smart modes never start tasks on their own.
#[tauri::command]
pub fn scheduler_auto_advance(
    app: AppHandle,
    agents: Vec<AgentProfile>,
) -> Result<Vec<TaskRecord>, String> {
    let (mut store, path) = load_store(&app)?;
    if store.mode != WorkMode::Auto {
        return Ok(Vec::new());
    }
    if store.emergency_stopped {
        return Ok(Vec::new());
    }
    store.auto_assign(&agents);
    let startable: Vec<String> = store
        .tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Assigned)
        .map(|t| t.id.clone())
        .collect();
    let mut out = Vec::new();
    for id in startable {
        if let Ok(t) = store.transition(&id, TaskStatus::Running, "scheduler", "自动执行模式推进")
        {
            out.push(t);
        }
    }
    save_store(&store, &path)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, cap: &str) -> TaskRecord {
        TaskRecord {
            id: String::new(),
            project_id: "p1".to_string(),
            group_id: None,
            title: title.to_string(),
            description: String::new(),
            required_capability: cap.to_string(),
            assignee: None,
            depends_on: vec![],
            priority: 1,
            acceptance: "有证据".to_string(),
            status: TaskStatus::Queued,
            evidence: vec![],
            next_owner: None,
            idempotency_key: None,
            lease_expires_at_ms: None,
            attempts: 0,
            review_notes: vec![],
            started_at_ms: None,
            finished_at_ms: None,
            events: vec![],
            created_at_ms: 0,
        }
    }

    fn agents() -> Vec<AgentProfile> {
        vec![
            AgentProfile {
                account_id: "claude-1".to_string(),
                provider: "muse".to_string(),
                capabilities: vec!["coordinate".into(), "review".into()],
            },
            AgentProfile {
                account_id: "codex-1".to_string(),
                provider: "codex".to_string(),
                capabilities: vec!["development".into(), "test".into(), "build".into()],
            },
        ]
    }

    #[test]
    fn state_machine_rejects_illegal_transition() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("a", "development")).unwrap();
        assert!(s.transition(&t.id, TaskStatus::Done, "x", "").is_err());
        assert!(s.transition(&t.id, TaskStatus::Running, "x", "").is_err());
    }

    #[test]
    fn dependencies_block_assignment_and_start() {
        let mut s = SchedulerStore::default();
        let first = s.create_task(task("first", "development")).unwrap();
        let mut second = task("second", "development");
        second.depends_on = vec![first.id.clone()];
        let second = s.create_task(second).unwrap();
        let assigned = s.auto_assign(&agents());
        assert!(assigned.iter().all(|t| t.id != second.id));
        assert_eq!(
            s.tasks.iter().find(|t| t.id == second.id).unwrap().status,
            TaskStatus::Queued
        );
    }

    #[test]
    fn role_matching_prefers_capability_and_provider_defaults() {
        let mut s = SchedulerStore::default();
        s.create_task(task("审核", "review")).unwrap();
        s.create_task(task("开发", "development")).unwrap();
        s.auto_assign(&agents());
        let review = s
            .tasks
            .iter()
            .find(|t| t.required_capability == "review")
            .unwrap();
        let dev = s
            .tasks
            .iter()
            .find(|t| t.required_capability == "development")
            .unwrap();
        assert_eq!(review.assignee.as_deref(), Some("claude-1"));
        assert_eq!(dev.assignee.as_deref(), Some("codex-1"));
    }

    #[test]
    fn context_pack_grant_is_required_before_start() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("dev", "development")).unwrap();
        s.auto_assign(&agents());
        assert!(s
            .transition(&t.id, TaskStatus::Running, "codex-1", "")
            .is_err());
        s.grant_context(&t.id, "codex-1", "pack-1");
        let running = s
            .transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        assert_eq!(running.status, TaskStatus::Running);
        assert!(running.lease_expires_at_ms.is_some());
    }

    #[test]
    fn lease_expiry_reclaims_task_for_failover() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("dev", "development")).unwrap();
        s.auto_assign(&agents());
        s.grant_context(&t.id, "codex-1", "pack-1");
        s.transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        let reclaimed = s.reclaim_expired(now_ms() + LEASE_MS + 1);
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].status, TaskStatus::Queued);
        assert!(reclaimed[0].assignee.is_none());
        assert_eq!(reclaimed[0].attempts, 1);
    }

    #[test]
    fn idempotency_key_prevents_duplicates() {
        let mut s = SchedulerStore::default();
        let mut t = task("dev", "development");
        t.idempotency_key = Some("k-1".to_string());
        let a = s.create_task(t.clone()).unwrap();
        let b = s.create_task(t).unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(s.tasks.len(), 1);
    }

    #[test]
    fn review_gate_requires_evidence_and_rejects_back_to_assignee() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("dev", "development")).unwrap();
        s.auto_assign(&agents());
        s.grant_context(&t.id, "codex-1", "pack-1");
        s.transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        assert!(s.submit_for_review(&t.id, vec![], None).is_err());
        s.submit_for_review(&t.id, vec!["commit abc".to_string()], None)
            .unwrap();
        let rejected = s.review(&t.id, false, "缺少测试", "claude-1").unwrap();
        assert_eq!(rejected.status, TaskStatus::Assigned);
        assert_eq!(rejected.assignee.as_deref(), Some("codex-1"));
        // Resubmit and approve.
        s.grant_context(&t.id, "codex-1", "pack-2");
        s.transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        s.submit_for_review(&t.id, vec!["commit abc + tests".to_string()], None)
            .unwrap();
        let done = s.review(&t.id, true, "ok", "claude-1").unwrap();
        assert_eq!(done.status, TaskStatus::Done);
    }

    #[test]
    fn emergency_stop_cancels_active_and_blocks_start() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("dev", "development")).unwrap();
        s.auto_assign(&agents());
        s.grant_context(&t.id, "codex-1", "pack-1");
        s.transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        assert_eq!(s.emergency_stop("user"), 1);
        assert_eq!(s.tasks[0].status, TaskStatus::Cancelled);
        let t2 = s.create_task(task("dev2", "development")).unwrap();
        s.auto_assign(&agents());
        s.grant_context(&t2.id, "codex-1", "pack-3");
        assert!(s
            .transition(&t2.id, TaskStatus::Running, "codex-1", "")
            .is_err());
    }

    #[test]
    fn restart_recovery_requeues_running_tasks() {
        let mut s = SchedulerStore::default();
        let t = s.create_task(task("dev", "development")).unwrap();
        s.auto_assign(&agents());
        s.grant_context(&t.id, "codex-1", "pack-1");
        s.transition(&t.id, TaskStatus::Running, "codex-1", "")
            .unwrap();
        assert_eq!(s.recover_on_load(), 1);
        assert_eq!(s.tasks[0].status, TaskStatus::Queued);
    }

    #[test]
    fn decompose_builds_dependency_chain() {
        let mut s = SchedulerStore::default();
        let out = s.decompose("p1", None, "做功能X", "desc", "app", true);
        assert_eq!(out.len(), 7);
        assert!(out[0].depends_on.is_empty());
        assert_eq!(out[1].depends_on, vec![out[0].id.clone()]);
        assert_eq!(out[6].required_capability, "release");
        // Idempotent: decomposing again creates no duplicates.
        let again = s.decompose("p1", None, "做功能X", "desc", "app", true);
        assert_eq!(again.len(), 7);
        assert_eq!(s.tasks.len(), 7);
    }
}
