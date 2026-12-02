//! An opt-in read model for the local manager. No credentials, redirects,
//! shell commands, arbitrary origins or changes to the repository.
use serde_json::{json, Value};
use std::time::Duration;
use tauri::AppHandle;

fn slug(binding: &str) -> Option<String> {
    let s = binding.trim().strip_prefix("https://github.com/").unwrap_or(binding.trim()).trim_end_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s);
    let mut parts = s.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next().is_some() || owner.is_empty() || owner.len() > 39 || repo.is_empty() || repo.len() > 100 || matches!(repo, "." | "..") {return None;}
    if !owner.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') ||
       !repo.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)) {return None;}
    Some(format!("{owner}/{repo}"))
}

fn brief(section: &str, data: &Value) -> Value {
    let text = |v: &Value, key: &str| v[key].as_str().map(|s| s.chars().take(220).collect::<String>());
    if section == "repository" {return json!({"name":text(data,"full_name"),"branch":text(data,"default_branch")});}
    let items = if section == "builds" { &data["workflow_runs"] } else {data};
    let rows: Vec<_> = items.as_array().into_iter().flatten()
        .filter(|v| section != "issues" || v.get("pull_request").is_none()).take(8)
        .map(|v| match section {
            "builds" => json!({"title":text(v,"display_title"),"status":text(v,"conclusion").or_else(||text(v,"status")),"branch":text(v,"head_branch"),"date":text(v,"created_at")}),
            "releases" => json!({"title":text(v,"tag_name"),"date":text(v,"published_at"),
                 "assets":v["assets"].as_array().into_iter().flatten().filter_map(|a|text(a,"name")).take(24).collect::<Vec<_>>() }),
            _ => json!({"number":v["number"].as_u64(),"title":text(v,"title"),"status":text(v,"state"),"date":text(v,"updated_at")})
        }).collect();
    json!(rows)
}
#[tauri::command]
pub async fn workspace_github_read(app: AppHandle, project_id: String, section: String) -> Result<Value,String> {
    let suffix = match section.as_str() {
        "repository" => "", "pulls" => "/pulls?state=all&per_page=8",
        "issues" => "/issues?state=all&per_page=30", "builds" => "/actions/runs?per_page=8",
        "releases" => "/releases?per_page=5", _ => return Err("不支持的 GitHub 视图".into())
    };
    let binding = crate::group_workspace::group_list_workspaces(app)?.into_iter()
        .find(|g|g.project_id == project_id).and_then(|g|g.repo_binding)
        .and_then(|b|slug(&b)).ok_or("此项目未绑定有效的 GitHub 仓库")?;
    let client = crate::platform::new_reqwest_client_builder()
        .user_agent("DualAgent-Workspace").timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none()).build().map_err(|e|e.to_string())?;
    let mut res = client.get(format!("https://api.github.com/repos/{binding}{suffix}"))
        .send().await.map_err(|e|format!("读取 GitHub 失败：{e}"))?;
    if !res.status().is_success() {return Err(format!("GitHub HTTP {}：仓库可能不可公开访问，或匿名读取已达到限额。",res.status().as_u16()));}
    let mut bytes=Vec::new();
    while let Some(chunk)=res.chunk().await.map_err(|e|e.to_string())? {
        if bytes.len()+chunk.len()>1024*1024 {return Err("GitHub 响应过大；未展示不完整的记录。".into());}
        bytes.extend_from_slice(&chunk);
    }
    let data:Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let valid = if section == "repository" { data["full_name"].is_string() }
        else if section == "builds" { data["workflow_runs"].is_array() } else { data.is_array() };
    if !valid {return Err("GitHub 返回了无法识别的数据；状态未知。".into());}
    Ok(brief(&section,&data))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn bound_repository_only() {
        assert_eq!(slug("https://github.com/fafa888uk/DualAgent.git").as_deref(),Some("fafa888uk/DualAgent"));
        for bad in ["../x","org/..","org/path/extra","https://example.com/a/b","org/repo?ref=x","x/y#fragment","x/%2e","x/"] {assert!(slug(bad).is_none(),"{bad}");}
    }
    #[test] fn issues_are_not_pull_requests() {
        let data=json!([{"number":2,"title":"issue","state":"open"},{"number":3,"pull_request":{}}]);
        assert_eq!(brief("issues",&data).as_array().unwrap().len(),1);
    }
}
