// Free build-quota ledger (v0.2.0).
//
// A LOCAL ledger of free build capacity shared across projects on this
// machine — most importantly the Codemagic 500 macOS minutes/month pool,
// which DualAgent shares with LilaShift. Platforms expose no public
// real-time quota API for these free tiers, so the ledger records builds
// this app dispatches plus manually registered usage by other projects.
// It never fabricates live platform quota numbers: unknown usage stays
// unknown, and the pre-flight check only blocks on what the ledger knows.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::storage::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPool {
    pub id: String,
    /// github_actions / codemagic / azure / local
    pub provider: String,
    /// Monthly budget in minutes. 0 = unlimited (e.g. local builds).
    pub monthly_budget_minutes: u64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    pub id: String,
    pub pool_id: String,
    /// Project that consumed the minutes (DualAgent, LilaShift, ...).
    pub project: String,
    pub minutes: u64,
    /// YYYY-MM bucket the usage belongs to.
    pub month: String,
    /// dispatched = started by this app; manual = registered by the user.
    pub source: String,
    #[serde(default)]
    pub build_ref: String,
    pub recorded_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuotaStore {
    #[serde(default)]
    pub pools: Vec<QuotaPool>,
    #[serde(default)]
    pub usage: Vec<UsageRecord>,
}

/// Current month bucket in UTC (YYYY-MM) from a unix-ms timestamp, computed
/// without a date library (civil-from-days algorithm).
pub fn month_bucket(now: u64) -> String {
    let days = (now / 86_400_000) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}")
}

impl QuotaStore {
    pub fn with_defaults() -> Self {
        Self {
            pools: vec![
                QuotaPool {
                    id: "github-actions-free".to_string(),
                    provider: "github_actions".to_string(),
                    // Public repos: standard runners are free; budget is a soft local
                    // guard against runaway loops, not a platform limit.
                    monthly_budget_minutes: 0,
                    note: "公开仓库标准 Runner 免费；预算 0 表示不设本地上限".to_string(),
                },
                QuotaPool {
                    id: "codemagic-free".to_string(),
                    provider: "codemagic".to_string(),
                    monthly_budget_minutes: 500,
                    note: "免费档 500 macOS 分钟/月，与紫序 LilaShift 共享同一账户额度".to_string(),
                },
            ],
            usage: Vec::new(),
        }
    }

    pub fn used_minutes(&self, pool_id: &str, month: &str) -> u64 {
        self.usage
            .iter()
            .filter(|u| u.pool_id == pool_id && u.month == month)
            .map(|u| u.minutes)
            .sum()
    }

    pub fn used_by_project(&self, pool_id: &str, month: &str, project: &str) -> u64 {
        self.usage
            .iter()
            .filter(|u| u.pool_id == pool_id && u.month == month && u.project == project)
            .map(|u| u.minutes)
            .sum()
    }

    /// Pre-flight check. Blocks when the ledger shows the pool would exceed
    /// its budget, or when another project already holds a conflicting
    /// reservation in the same pool this month beyond the budget.
    pub fn check(
        &self,
        pool_id: &str,
        project: &str,
        estimated_minutes: u64,
        month: &str,
    ) -> Result<QuotaCheck, String> {
        let pool = self
            .pools
            .iter()
            .find(|p| p.id == pool_id)
            .ok_or_else(|| format!("未知额度池: {pool_id}"))?;
        let used = self.used_minutes(pool_id, month);
        let used_by_others = used - self.used_by_project(pool_id, month, project);
        let remaining = pool.monthly_budget_minutes.saturating_sub(used);
        let allowed = pool.monthly_budget_minutes == 0
            || used + estimated_minutes <= pool.monthly_budget_minutes;
        Ok(QuotaCheck {
            pool_id: pool_id.to_string(),
            month: month.to_string(),
            budget_minutes: pool.monthly_budget_minutes,
            used_minutes: used,
            used_by_others,
            remaining_minutes: remaining,
            allowed,
            reason: if allowed {
                "台账额度充足".to_string()
            } else {
                format!(
          "额度池 {} 本月已用 {used} 分钟（含其他项目 {used_by_others} 分钟），再加预估 {estimated_minutes} 分钟将超过预算 {} 分钟",
          pool_id, pool.monthly_budget_minutes
        )
            },
        })
    }

    pub fn record_usage(
        &mut self,
        pool_id: &str,
        project: &str,
        minutes: u64,
        source: &str,
        build_ref: &str,
    ) -> UsageRecord {
        let rec = UsageRecord {
            id: Uuid::new_v4().to_string(),
            pool_id: pool_id.to_string(),
            project: project.to_string(),
            minutes,
            month: month_bucket(now_ms()),
            source: source.to_string(),
            build_ref: build_ref.to_string(),
            recorded_at_ms: now_ms(),
        };
        self.usage.push(rec.clone());
        rec
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaCheck {
    pub pool_id: String,
    pub month: String,
    pub budget_minutes: u64,
    pub used_minutes: u64,
    pub used_by_others: u64,
    pub remaining_minutes: u64,
    pub allowed: bool,
    pub reason: String,
}

// ---------- persistence + commands ----------

fn quota_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    Ok(dir.join("build-quota.json"))
}

fn load_store(app: &AppHandle) -> Result<(QuotaStore, PathBuf), String> {
    let path = quota_file(app)?;
    let store: QuotaStore = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(QuotaStore::with_defaults);
    Ok((store, path))
}

fn save_store(store: &QuotaStore, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {e}"))?;
    }
    let raw =
        serde_json::to_string_pretty(store).map_err(|e| format!("序列化额度台账失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入额度台账失败: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("落盘额度台账失败: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn quota_list_pools(app: AppHandle) -> Result<Vec<QuotaPool>, String> {
    let (store, _) = load_store(&app)?;
    Ok(store.pools.clone())
}

#[tauri::command]
pub fn quota_check(
    app: AppHandle,
    pool_id: String,
    project: String,
    estimated_minutes: u64,
) -> Result<QuotaCheck, String> {
    let (store, _) = load_store(&app)?;
    store.check(
        &pool_id,
        &project,
        estimated_minutes,
        &month_bucket(now_ms()),
    )
}

#[tauri::command]
pub fn quota_record_usage(
    app: AppHandle,
    pool_id: String,
    project: String,
    minutes: u64,
    source: String,
    build_ref: Option<String>,
) -> Result<UsageRecord, String> {
    let (mut store, path) = load_store(&app)?;
    let rec = store.record_usage(
        &pool_id,
        &project,
        minutes,
        &source,
        build_ref.as_deref().unwrap_or(""),
    );
    save_store(&store, &path)?;
    Ok(rec)
}

#[tauri::command]
pub fn quota_list_usage(
    app: AppHandle,
    pool_id: Option<String>,
) -> Result<Vec<UsageRecord>, String> {
    let (store, _) = load_store(&app)?;
    Ok(store
        .usage
        .iter()
        .filter(|u| pool_id.as_deref().map(|p| u.pool_id == p).unwrap_or(true))
        .cloned()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_bucket_known_dates() {
        assert_eq!(month_bucket(0), "1970-01");
        // 2026-12-02T00:00:00Z = 1796169600000 ms
        assert_eq!(month_bucket(1_796_169_600_000), "2026-12");
        // 2027-01-01T00:00:00Z
        assert_eq!(month_bucket(1_798_761_600_000), "2027-01");
    }

    #[test]
    fn check_blocks_when_shared_pool_would_overflow() {
        let mut s = QuotaStore::with_defaults();
        // LilaShift already consumed 480 of the shared 500 Codemagic minutes.
        let mut rec = s.record_usage("codemagic-free", "LilaShift", 480, "manual", "build-5");
        rec.month = "2026-12".to_string();
        s.usage[0] = rec;
        let blocked = s
            .check("codemagic-free", "DualAgent", 30, "2026-12")
            .unwrap();
        assert!(!blocked.allowed);
        assert_eq!(blocked.used_by_others, 480);
        let ok = s
            .check("codemagic-free", "DualAgent", 15, "2026-12")
            .unwrap();
        assert!(ok.allowed);
        assert_eq!(ok.remaining_minutes, 20);
    }

    #[test]
    fn unlimited_pool_never_blocks() {
        let s = QuotaStore::with_defaults();
        let c = s
            .check("github-actions-free", "DualAgent", 9999, "2026-12")
            .unwrap();
        assert!(c.allowed);
    }

    #[test]
    fn unknown_pool_errors() {
        let s = QuotaStore::with_defaults();
        assert!(s.check("nope", "DualAgent", 1, "2026-12").is_err());
    }
}
