use crate::db::Database;
use crate::models::{FeedbackGithubConfig, FeedbackRecord, SseMessage};
use anyhow::{anyhow, Context, Result};
use chrono::{Duration as ChronoDuration, Local};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tracing::{info, warn};

pub const SETTING_FEEDBACK_CONFIG_JSON: &str = "feedback_github_config_json";
pub const SETTING_FEEDBACK_GITHUB_TOKEN: &str = "feedback_github_token";
pub const SETTING_FEEDBACK_WEBHOOK_SECRET: &str = "feedback_github_webhook_secret";

pub const MAX_ATTACHMENTS_PER_FEEDBACK: usize = 4;
pub const MAX_ATTACHMENT_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_BACKGROUND_RETRIES: i64 = 8;

#[derive(Debug, Clone)]
pub struct ResolvedFeedbackConfig {
    pub config: FeedbackGithubConfig,
    pub github_token: String,
    pub token_source: String, // "env" | "db" | "none"
    pub webhook_secret: String,
    pub webhook_secret_source: String, // "env" | "db" | "none"
    pub repo_locked_by_env: bool,
}

impl ResolvedFeedbackConfig {
    pub fn can_sync_github(&self) -> bool {
        self.config.enabled
            && !self.github_token.trim().is_empty()
            && parse_owner_repo(&self.config.repo).is_some()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedGithubIssue {
    pub number: i64,
    pub html_url: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepoCheck {
    pub full_name: String,
    pub private: bool,
    pub has_issues: bool,
    pub html_url: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateSyncSummary {
    pub checked: usize,
    pub updated: usize,
    pub failed: usize,
}

fn read_secret_env(file_var: &str, plain_var: &str) -> Option<String> {
    if let Some(path) = std::env::var_os(file_var) {
        if let Ok(content) = std::fs::read_to_string(path) {
            let trimmed = content.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    std::env::var(plain_var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_optional_env(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn load_resolved_config(db: &Database) -> ResolvedFeedbackConfig {
    let mut cfg = db
        .get_setting(SETTING_FEEDBACK_CONFIG_JSON)
        .and_then(|raw| serde_json::from_str::<FeedbackGithubConfig>(&raw).ok())
        .unwrap_or_default();

    let mut repo_locked_by_env = false;
    if let Some(env_repo) = read_optional_env("BIT_GITHUB_REPO") {
        cfg.repo = env_repo;
        repo_locked_by_env = true;
    }
    if let Some(env_base) = read_optional_env("BIT_GITHUB_API_BASE") {
        cfg.api_base = env_base;
    }
    if let Some(env_proxy) = read_optional_env("BIT_GITHUB_PROXY") {
        cfg.proxy_url = env_proxy;
    }
    if let Some(env_public) = read_optional_env("BIT_PUBLIC_BASE_URL") {
        cfg.public_base_url = env_public;
    }
    if let Some(env_expose) = read_optional_env("BIT_GITHUB_EXPOSE_ISSUE_URL") {
        cfg.expose_issue_url = !matches!(env_expose.to_ascii_lowercase().as_str(), "0" | "false" | "no");
    }

    if cfg.repo.trim().is_empty() {
        cfg.repo = FeedbackGithubConfig::default().repo;
    }
    if cfg.api_base.trim().is_empty() {
        cfg.api_base = FeedbackGithubConfig::default().api_base;
    }
    if cfg.public_base_url.trim().is_empty() {
        cfg.public_base_url = FeedbackGithubConfig::default().public_base_url;
    }
    cfg.api_base = cfg.api_base.trim_end_matches('/').to_string();
    cfg.public_base_url = cfg.public_base_url.trim_end_matches('/').to_string();

    let (github_token, token_source) = if let Some(t) = read_secret_env("BIT_GITHUB_TOKEN_FILE", "BIT_GITHUB_TOKEN") {
        (t, "env".to_string())
    } else if let Some(t) = db
        .get_setting(SETTING_FEEDBACK_GITHUB_TOKEN)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        (t, "db".to_string())
    } else {
        (String::new(), "none".to_string())
    };

    let (webhook_secret, webhook_secret_source) =
        if let Some(s) = read_secret_env("BIT_GITHUB_WEBHOOK_SECRET_FILE", "BIT_GITHUB_WEBHOOK_SECRET") {
            (s, "env".to_string())
        } else if let Some(s) = db
            .get_setting(SETTING_FEEDBACK_WEBHOOK_SECRET)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            (s, "db".to_string())
        } else {
            (String::new(), "none".to_string())
        };

    ResolvedFeedbackConfig {
        config: cfg,
        github_token,
        token_source,
        webhook_secret,
        webhook_secret_source,
        repo_locked_by_env,
    }
}

pub fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}••••{}", head, tail)
}

pub fn parse_owner_repo(repo: &str) -> Option<(&str, &str)> {
    let trimmed = repo.trim().trim_matches('/');
    let mut parts = trimmed.split('/');
    let owner = parts.next()?.trim();
    let name = parts.next()?.trim();
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return None;
    }
    let valid_part = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !valid_part(owner) || !valid_part(name) {
        return None;
    }
    Some((owner, name))
}

pub fn normalize_kind(kind: &str) -> Option<&'static str> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "bug" => Some("bug"),
        "feature" | "enhancement" | "request" => Some("feature"),
        _ => None,
    }
}

pub fn normalize_module(module: &str) -> &'static str {
    match module.trim().to_ascii_lowercase().as_str() {
        "browser" | "browsers" => "browser",
        "fingerprint" => "fingerprint",
        "proxy" | "proxies" => "proxy",
        "synchronizer" | "sync" => "synchronizer",
        "rpa" => "rpa",
        "extensions" | "extension" => "extensions",
        "team" | "employees" => "team",
        "settings" => "settings",
        _ => "other",
    }
}

pub fn normalize_severity(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "blocker" | "critical" | "urgent" => "blocker",
        "major" | "high" => "major",
        _ => "normal",
    }
}

pub fn module_display_zh(module: &str) -> &'static str {
    match module {
        "browser" => "浏览器窗口",
        "fingerprint" => "指纹配置",
        "proxy" => "代理 IP",
        "synchronizer" => "同步器",
        "rpa" => "RPA 自动化",
        "extensions" => "扩展中心",
        "team" => "团队与权限",
        "settings" => "系统设置",
        _ => "其他",
    }
}

pub fn severity_display_zh(severity: &str) -> &'static str {
    match severity {
        "blocker" => "阻塞/崩溃",
        "major" => "影响使用",
        _ => "一般",
    }
}

/// Detect supported image formats strictly via magic bytes (never trusting client MIME).
pub fn detect_image_mime(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8
        && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return Some(("image/gif", "gif"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

pub fn sanitize_filename(name: &str, fallback_ext: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("screenshot");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .take(80)
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        format!("screenshot.{}", fallback_ext)
    } else {
        cleaned
    }
}

fn escape_md_table(s: &str) -> String {
    let clean = s.replace(['\r', '\n'], " ").replace('|', "\\|");
    if clean.trim().is_empty() {
        "-".to_string()
    } else {
        clean
    }
}

fn sanitize_md_alt(s: &str) -> String {
    s.replace(['[', ']', '(', ')', '\r', '\n'], "_")
}

/// Build the GitHub REST API payload for creating an Issue.
/// Privacy rule: `record.contact` is intentionally NEVER included in the GitHub Issue body.
pub fn build_github_issue_payload(record: &FeedbackRecord, public_base_url: &str) -> Value {
    let prefix = if record.kind == "bug" { "[Bug]" } else { "[Feature]" };
    let issue_title = format!("{} {}", prefix, record.title.trim());

    let mut labels = vec![
        if record.kind == "bug" {
            "bug".to_string()
        } else {
            "enhancement".to_string()
        },
        "user-feedback".to_string(),
        format!("area:{}", record.module),
    ];
    if record.kind == "bug" {
        labels.push(format!("severity:{}", record.severity));
    }

    let kind_label = if record.kind == "bug" {
        "Bug 反馈"
    } else {
        "功能需求"
    };
    let os_summary = [
        record.env.platform.as_str(),
        record.env.os_release.as_str(),
        record.env.arch.as_str(),
    ]
    .into_iter()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    let submitter = if record.role_name.trim().is_empty() {
        record.username.clone()
    } else {
        format!("{}（{}）", record.username, record.role_name)
    };

    let mut body = String::new();
    body.push_str("### 反馈描述\n\n");
    body.push_str(record.description.trim());
    body.push_str("\n\n");

    if !record.attachments.is_empty() {
        let base = public_base_url.trim().trim_end_matches('/');
        if base.starts_with("https://") || base.starts_with("http://") {
            body.push_str("### 截图附件\n\n");
            for att in &record.attachments {
                let alt = sanitize_md_alt(&att.filename);
                let url = format!(
                    "{}/feedback/attachment/{}?token={}",
                    base, att.id, att.access_token
                );
                body.push_str(&format!("![{}]({})\n\n", alt, url));
            }
        } else {
            body.push_str(&format!(
                "### 截图附件\n\n> 该反馈附带 {} 张截图（未配置 `publicBaseUrl`，请在智纹浏览器客户端内查看）。\n\n",
                record.attachments.len()
            ));
        }
    }

    body.push_str("---\n\n### 环境与元信息\n\n");
    body.push_str("| 项目 | 内容 |\n");
    body.push_str("| --- | --- |\n");
    body.push_str(&format!("| 反馈类型 | {} |\n", kind_label));
    body.push_str(&format!("| 所属模块 | {} (`{}`) |\n", module_display_zh(&record.module), record.module));
    if record.kind == "bug" {
        body.push_str(&format!(
            "| 严重程度 | {} (`{}`) |\n",
            severity_display_zh(&record.severity),
            record.severity
        ));
    }
    body.push_str(&format!("| 提交账号 | {} |\n", escape_md_table(&submitter)));
    body.push_str(&format!("| 客户端版本 | {} |\n", escape_md_table(&record.env.app_version)));
    body.push_str(&format!("| 系统环境 | {} |\n", escape_md_table(&os_summary)));
    body.push_str(&format!("| 指纹内核 | {} |\n", escape_md_table(&record.env.kernel_version)));
    body.push_str(&format!("| 来源页面 | {} |\n", escape_md_table(&record.env.active_tab)));
    body.push_str(&format!("| 内部单号 | `{}` |\n", escape_md_table(&record.id)));
    body.push_str(&format!("| 提交时间 | {} |\n", escape_md_table(&record.created_time)));

    json!({
        "title": issue_title,
        "body": body,
        "labels": labels,
    })
}

fn build_http_client(proxy_url: &str, timeout_secs: u64) -> Result<Client> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("FingerBox-Feedback-Bot/1.0");
    let proxy_trimmed = proxy_url.trim();
    if !proxy_trimmed.is_empty() {
        let proxy = reqwest::Proxy::all(proxy_trimmed)
            .with_context(|| format!("无效的 GitHub 代理地址: {}", proxy_trimmed))?;
        builder = builder.proxy(proxy);
    }
    builder.build().context("构造 GitHub HTTP 客户端失败")
}

#[derive(Deserialize)]
struct GithubIssueResp {
    number: i64,
    html_url: String,
    #[serde(default = "default_open_state")]
    state: String,
}

fn default_open_state() -> String {
    "open".to_string()
}

pub async fn create_github_issue(
    resolved: &ResolvedFeedbackConfig,
    record: &FeedbackRecord,
) -> Result<CreatedGithubIssue> {
    let (owner, repo_name) = parse_owner_repo(&resolved.config.repo)
        .ok_or_else(|| anyhow!("GitHub 仓库格式无效，请使用 owner/repo 格式"))?;
    if resolved.github_token.trim().is_empty() {
        return Err(anyhow!("尚未配置 GitHub Token"));
    }

    let client = build_http_client(&resolved.config.proxy_url, 10)?;
    let url = format!(
        "{}/repos/{}/{}/issues",
        resolved.config.api_base.trim_end_matches('/'),
        owner,
        repo_name
    );
    let payload = build_github_issue_payload(record, &resolved.config.public_base_url);

    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", resolved.github_token.trim()))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(&payload)
        .send()
        .await
        .context("连接 GitHub API 失败")?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| text.chars().take(240).collect());
        return Err(anyhow!("GitHub API 返回 HTTP {}: {}", status.as_u16(), detail));
    }

    let parsed: GithubIssueResp =
        serde_json::from_str(&text).context("解析 GitHub Issue 响应失败")?;
    Ok(CreatedGithubIssue {
        number: parsed.number,
        html_url: parsed.html_url,
        state: parsed.state,
    })
}

pub async fn test_github_connection(resolved: &ResolvedFeedbackConfig) -> Result<GithubRepoCheck> {
    let (owner, repo_name) = parse_owner_repo(&resolved.config.repo)
        .ok_or_else(|| anyhow!("GitHub 仓库格式无效，请使用 owner/repo 格式"))?;
    if resolved.github_token.trim().is_empty() {
        return Err(anyhow!("尚未配置 GitHub Token"));
    }
    let client = build_http_client(&resolved.config.proxy_url, 10)?;
    let url = format!(
        "{}/repos/{}/{}",
        resolved.config.api_base.trim_end_matches('/'),
        owner,
        repo_name
    );
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", resolved.github_token.trim()))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .context("连接 GitHub API 失败")?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| text.chars().take(240).collect());
        return Err(anyhow!("GitHub API 返回 HTTP {}: {}", status.as_u16(), detail));
    }

    let val: Value = serde_json::from_str(&text).context("解析 GitHub 仓库响应失败")?;
    Ok(GithubRepoCheck {
        full_name: val
            .get("full_name")
            .and_then(|v| v.as_str())
            .unwrap_or(&resolved.config.repo)
            .to_string(),
        private: val.get("private").and_then(|v| v.as_bool()).unwrap_or(false),
        has_issues: val.get("has_issues").and_then(|v| v.as_bool()).unwrap_or(true),
        html_url: val
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

pub fn emit_feedback_updated_sse(sse_tx: &broadcast::Sender<SseMessage>, rec: &FeedbackRecord) {
    let _ = sse_tx.send(SseMessage {
        event: "feedback-updated".to_string(),
        data: json!({
            "id": rec.id,
            "userId": rec.user_id,
            "teamId": rec.team_id,
            "syncStatus": rec.sync_status,
            "githubIssueNumber": rec.github_issue_number,
            "githubIssueState": rec.github_issue_state,
        }),
    });
}

pub async fn sync_feedback_to_github(
    db: &Database,
    sse_tx: &broadcast::Sender<SseMessage>,
    feedback_id: &str,
    increment_retry_on_fail: bool,
) -> Result<FeedbackRecord> {
    let rec = db
        .get_feedback_by_id(feedback_id)?
        .ok_or_else(|| anyhow!("反馈记录不存在"))?;
    if rec.sync_status == "synced" && rec.github_issue_number > 0 {
        return Ok(rec);
    }

    let resolved = load_resolved_config(db);
    if !resolved.can_sync_github() {
        let reason = if !resolved.config.enabled {
            "管理员已关闭 GitHub Issue 自动同步"
        } else if resolved.github_token.trim().is_empty() {
            "后端未配置 GitHub Token（可在系统设置或环境变量 BIT_GITHUB_TOKEN 中配置）"
        } else {
            "GitHub 仓库名称无效"
        };
        let _ = db.update_feedback_sync_failure(&rec.id, "disabled", reason, false);
        let updated = db.get_feedback_by_id(&rec.id)?.unwrap_or(rec);
        emit_feedback_updated_sse(sse_tx, &updated);
        return Ok(updated);
    }

    match create_github_issue(&resolved, &rec).await {
        Ok(created) => {
            db.update_feedback_sync_success(
                &rec.id,
                &resolved.config.repo,
                created.number,
                &created.html_url,
                &created.state,
            )?;
            let updated = db.get_feedback_by_id(&rec.id)?.unwrap_or(rec);
            emit_feedback_updated_sse(sse_tx, &updated);
            Ok(updated)
        }
        Err(err) => {
            let err_text = err.to_string();
            warn!(feedback_id = %rec.id, error = %err_text, "Failed to create GitHub issue for feedback");
            let _ = db.update_feedback_sync_failure(
                &rec.id,
                "failed",
                &err_text,
                increment_retry_on_fail,
            );
            let updated = db.get_feedback_by_id(&rec.id)?.unwrap_or(rec);
            emit_feedback_updated_sse(sse_tx, &updated);
            Ok(updated)
        }
    }
}

pub async fn sync_github_issue_states(
    db: &Database,
    sse_tx: &broadcast::Sender<SseMessage>,
) -> Result<StateSyncSummary> {
    let resolved = load_resolved_config(db);
    if !resolved.can_sync_github() {
        return Ok(StateSyncSummary::default());
    }
    let synced_records = db.list_synced_feedbacks_for_state_check(150)?;
    if synced_records.is_empty() {
        return Ok(StateSyncSummary::default());
    }

    let client = build_http_client(&resolved.config.proxy_url, 12)?;
    let mut by_repo: HashMap<String, Vec<FeedbackRecord>> = HashMap::new();
    for rec in synced_records {
        by_repo
            .entry(rec.github_repo.to_ascii_lowercase())
            .or_default()
            .push(rec);
    }

    let mut summary = StateSyncSummary::default();
    for (_repo_key, records) in by_repo {
        let repo_name = records[0].github_repo.clone();
        let Some((owner, name)) = parse_owner_repo(&repo_name) else {
            continue;
        };

        // Batch fetch recent issues labeled `user-feedback` first (1 API call for up to 100 issues)
        let list_url = format!(
            "{}/repos/{}/{}/issues?labels=user-feedback&state=all&per_page=100",
            resolved.config.api_base.trim_end_matches('/'),
            owner,
            name
        );
        let mut remote_states: HashMap<i64, (String, String)> = HashMap::new();
        if let Ok(resp) = client
            .get(&list_url)
            .header("Authorization", format!("Bearer {}", resolved.github_token.trim()))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(items) = resp.json::<Vec<GithubIssueResp>>().await {
                    for it in items {
                        remote_states.insert(it.number, (it.state, it.html_url));
                    }
                }
            }
        }

        // For any open local record not covered by batch fetch, query individually (capped at 15/run)
        let mut fallback_queries = 0usize;
        let mut seen_numbers: HashSet<i64> = HashSet::new();
        for rec in &records {
            if !seen_numbers.insert(rec.github_issue_number) {
                continue;
            }
            summary.checked += 1;
            let remote = if let Some(hit) = remote_states.get(&rec.github_issue_number) {
                Some(hit.clone())
            } else if fallback_queries < 15 {
                fallback_queries += 1;
                let single_url = format!(
                    "{}/repos/{}/{}/issues/{}",
                    resolved.config.api_base.trim_end_matches('/'),
                    owner,
                    name,
                    rec.github_issue_number
                );
                match client
                    .get(&single_url)
                    .header("Authorization", format!("Bearer {}", resolved.github_token.trim()))
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2022-11-28")
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => resp
                        .json::<GithubIssueResp>()
                        .await
                        .ok()
                        .map(|it| (it.state, it.html_url)),
                    _ => {
                        summary.failed += 1;
                        None
                    }
                }
            } else {
                None
            };

            if let Some((next_state, next_url)) = remote {
                if next_state != rec.github_issue_state
                    || (!next_url.is_empty() && next_url != rec.github_issue_url)
                {
                    if let Ok(Some(updated)) = db.update_feedback_issue_state_by_number(
                        &rec.github_repo,
                        rec.github_issue_number,
                        &next_state,
                        Some(&next_url),
                    ) {
                        summary.updated += 1;
                        emit_feedback_updated_sse(sse_tx, &updated);
                    }
                }
            }
        }
    }

    Ok(summary)
}

pub fn spawn_background_worker(
    db: Arc<Database>,
    sse_tx: broadcast::Sender<SseMessage>,
    attachments_dir: PathBuf,
) {
    tokio::spawn(async move {
        let mut tick_count: u64 = 0;
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        // Skip immediate startup tick so boot stays instant
        interval.tick().await;
        loop {
            interval.tick().await;
            tick_count = tick_count.wrapping_add(1);

            // 1. Retry pending/failed feedbacks when GitHub is configured
            let resolved = load_resolved_config(&db);
            if resolved.can_sync_github() {
                if let Ok(pending) = db.list_retryable_feedbacks(MAX_BACKGROUND_RETRIES, 10) {
                    for item in pending {
                        let _ = sync_feedback_to_github(&db, &sse_tx, &item.id, true).await;
                    }
                }
            }

            // 2. Every 5 minutes: sync GitHub Issue states (fallback for environments without webhook)
            if tick_count % 5 == 0 && resolved.can_sync_github() {
                if let Ok(summary) = sync_github_issue_states(&db, &sse_tx).await {
                    if summary.updated > 0 {
                        info!(
                            checked = summary.checked,
                            updated = summary.updated,
                            "Synced GitHub issue states for user feedbacks"
                        );
                    }
                }
            }

            // 3. Every 60 minutes: clean up orphan screenshot uploads older than 24 hours
            if tick_count % 60 == 0 {
                let cutoff = (Local::now() - ChronoDuration::hours(24))
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string();
                if let Ok(paths) = db.cleanup_orphan_attachments(&cutoff) {
                    for p in paths {
                        let full = attachments_dir.join(&p);
                        let _ = std::fs::remove_file(full);
                    }
                }
            }
        }
    });
}

// ==================== PURE-RUST SHA-256 & HMAC-SHA256 ====================
// Zero external crate dependencies (consistent with `auth/totp.rs`).

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        k[..32].copy_from_slice(&hashed);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut o_pad = [0x5cu8; 64];
    let mut i_pad = [0x36u8; 64];
    for i in 0..64 {
        o_pad[i] ^= k[i];
        i_pad[i] ^= k[i];
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend_from_slice(&i_pad);
    inner.extend_from_slice(message);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&o_pad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_github_webhook_signature(secret: &str, payload: &[u8], header_value: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    let Some(sig_hex) = header_value.trim().strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(sig_hex.trim()) else {
        return false;
    };
    let expected = hmac_sha256(secret.as_bytes(), payload);
    constant_time_eq(&expected, &provided)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FeedbackAttachment, FeedbackEnvInfo};
    use axum::{
        http::HeaderMap,
        routing::{get, post},
        Json, Router,
    };
    use std::sync::Mutex;

    #[test]
    fn test_sha256_and_hmac_rfc_vectors() {
        // FIPS 180-4 "abc"
        assert_eq!(
            hex::encode(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        assert_eq!(
            hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn test_github_webhook_signature_verification() {
        let secret = "It's a Secret to Everybody";
        let payload = b"Hello, World!";
        // Official GitHub webhook docs test vector
        let valid = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(verify_github_webhook_signature(secret, payload, valid));
        assert!(!verify_github_webhook_signature(
            secret,
            payload,
            "sha256=0000000000000000000000000000000000000000000000000000000000000000"
        ));
        assert!(!verify_github_webhook_signature("", payload, valid));
    }

    #[test]
    fn test_detect_image_mime_magic_bytes() {
        assert_eq!(
            detect_image_mime(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
            Some(("image/png", "png"))
        );
        assert_eq!(
            detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP"),
            Some(("image/webp", "webp"))
        );
        assert_eq!(detect_image_mime(b"<html>not an image</html>"), None);
    }

    #[test]
    fn test_issue_payload_privacy_and_screenshots() {
        let rec = FeedbackRecord {
            id: "fb-123".into(),
            team_id: "team-1".into(),
            user_id: "u-1".into(),
            username: "alice".into(),
            role_name: "成员".into(),
            kind: "bug".into(),
            module: "proxy".into(),
            severity: "major".into(),
            title: "SOCKS5 检测超时".into(),
            description: "点击检测后 10 秒无响应".into(),
            contact: "secret-private-email@example.com".into(),
            env: FeedbackEnvInfo {
                app_version: "1.0.0".into(),
                platform: "win32".into(),
                arch: "x64".into(),
                os_release: "10.0.22631".into(),
                kernel_version: "Chrome 148".into(),
                active_tab: "proxies".into(),
            },
            attachments: vec![FeedbackAttachment {
                id: "att-1".into(),
                feedback_id: "fb-123".into(),
                filename: "error.png".into(),
                mime_type: "image/png".into(),
                size_bytes: 1024,
                access_token: "tok-xyz".into(),
                created_time: "2026-12-08 10:00:00".into(),
            }],
            sync_status: "pending".into(),
            github_repo: String::new(),
            github_issue_number: 0,
            github_issue_url: String::new(),
            github_issue_state: String::new(),
            sync_error: String::new(),
            retry_count: 0,
            last_sync_time: String::new(),
            created_time: "2026-12-08 10:00:00".into(),
            updated_time: "2026-12-08 10:00:00".into(),
        };

        let payload = build_github_issue_payload(&rec, "https://47.102.96.126/fingerbox/");
        assert_eq!(payload["title"], "[Bug] SOCKS5 检测超时");
        let body = payload["body"].as_str().unwrap();
        // Private contact MUST NOT leak into GitHub Issue body
        assert!(!body.contains("secret-private-email@example.com"));
        // Screenshot link MUST be embedded with access token
        assert!(body.contains("![error.png](https://47.102.96.126/fingerbox/feedback/attachment/att-1?token=tok-xyz)"));
        // Labels must include bug, user-feedback, area:proxy, severity:major
        let labels: Vec<&str> = payload["labels"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(labels, vec!["bug", "user-feedback", "area:proxy", "severity:major"]);
    }

    #[tokio::test]
    async fn test_create_github_issue_against_mock_server() {
        let captured = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let app = Router::new()
            .route(
                "/repos/{owner}/{repo}/issues",
                post({
                    let captured = captured.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        let captured = captured.clone();
                        async move {
                            let auth = headers
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_string();
                            captured.lock().unwrap().push((auth, body));
                            Json(json!({
                                "number": 42,
                                "html_url": "https://github.com/ShuaiLeiLu/figerbox/issues/42",
                                "state": "open"
                            }))
                        }
                    }
                }),
            )
            .route(
                "/repos/{owner}/{repo}",
                get(|| async {
                    Json(json!({
                        "full_name": "ShuaiLeiLu/figerbox",
                        "private": false,
                        "has_issues": true,
                        "html_url": "https://github.com/ShuaiLeiLu/figerbox"
                    }))
                }),
            )
            .with_state(());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let resolved = ResolvedFeedbackConfig {
            config: FeedbackGithubConfig {
                enabled: true,
                repo: "ShuaiLeiLu/figerbox".into(),
                api_base: format!("http://{}", addr),
                proxy_url: String::new(),
                public_base_url: "https://example.com/fingerbox".into(),
                expose_issue_url: true,
            },
            github_token: "ghp_test_token_123456".into(),
            token_source: "env".into(),
            webhook_secret: String::new(),
            webhook_secret_source: "none".into(),
            repo_locked_by_env: false,
        };

        let check = test_github_connection(&resolved).await.unwrap();
        assert_eq!(check.full_name, "ShuaiLeiLu/figerbox");
        assert!(check.has_issues);

        let rec = FeedbackRecord {
            id: "fb-999".into(),
            team_id: "t1".into(),
            user_id: "u1".into(),
            username: "tester".into(),
            role_name: "主账号".into(),
            kind: "feature".into(),
            module: "rpa".into(),
            severity: "normal".into(),
            title: "支持 RPA 定时调度".into(),
            description: "希望每天定时触发任务".into(),
            contact: "private@test.com".into(),
            env: FeedbackEnvInfo::default(),
            attachments: vec![],
            sync_status: "pending".into(),
            github_repo: String::new(),
            github_issue_number: 0,
            github_issue_url: String::new(),
            github_issue_state: String::new(),
            sync_error: String::new(),
            retry_count: 0,
            last_sync_time: String::new(),
            created_time: "2026-12-08 10:30:00".into(),
            updated_time: "2026-12-08 10:30:00".into(),
        };

        let created = create_github_issue(&resolved, &rec).await.unwrap();
        assert_eq!(created.number, 42);
        assert_eq!(created.state, "open");
        assert_eq!(
            created.html_url,
            "https://github.com/ShuaiLeiLu/figerbox/issues/42"
        );

        let calls = captured.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "Bearer ghp_test_token_123456");
        assert_eq!(calls[0].1["title"], "[Feature] 支持 RPA 定时调度");
        assert!(!calls[0].1["body"].as_str().unwrap().contains("private@test.com"));

        server.abort();
    }
}
