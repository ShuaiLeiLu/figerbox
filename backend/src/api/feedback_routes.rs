use super::{auth_routes::AuthUser, AppState};
use crate::auth;
use crate::feedback::{
    constant_time_eq, detect_image_mime, load_resolved_config, mask_secret, normalize_kind,
    normalize_module, normalize_severity, parse_owner_repo, sanitize_filename,
    sync_feedback_to_github, sync_github_issue_states, test_github_connection,
    verify_github_webhook_signature, ResolvedFeedbackConfig, MAX_ATTACHMENTS_PER_FEEDBACK,
    MAX_ATTACHMENT_BYTES, SETTING_FEEDBACK_CONFIG_JSON, SETTING_FEEDBACK_GITHUB_TOKEN,
    SETTING_FEEDBACK_WEBHOOK_SECRET,
};
use crate::models::{ApiResponse, FeedbackEnvInfo, FeedbackGithubConfig, FeedbackRecord};
use axum::{
    body::Bytes,
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Duration as ChronoDuration, Local};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

fn is_feedback_admin(auth: &AuthUser) -> bool {
    auth.user.user_type <= 2 || auth.has_perm("setting:manage")
}

fn sanitize_record_for_user(
    mut rec: FeedbackRecord,
    auth: &AuthUser,
    expose_issue_url: bool,
) -> FeedbackRecord {
    let admin = is_feedback_admin(auth);
    if !admin {
        if rec.user_id != auth.user.id {
            rec.contact.clear();
        }
        if !expose_issue_url {
            rec.github_issue_url.clear();
        }
        if !rec.sync_error.is_empty() {
            rec.sync_error = if rec.sync_status == "disabled" {
                "系统暂未开启 GitHub 自动同步，反馈已保存在站内".to_string()
            } else {
                "同步到 GitHub 暂时失败，系统将自动重试".to_string()
            };
        }
    }
    rec
}

fn build_config_response(resolved: &ResolvedFeedbackConfig, admin: bool) -> Value {
    let base = json!({
        "enabled": resolved.config.enabled,
        "configured": resolved.can_sync_github(),
        "exposeIssueUrl": resolved.config.expose_issue_url,
        "maxAttachments": MAX_ATTACHMENTS_PER_FEEDBACK,
        "maxImageSizeBytes": MAX_ATTACHMENT_BYTES,
        "canManageConfig": admin,
    });
    if !admin {
        return base;
    }
    let mut obj = base.as_object().cloned().unwrap_or_default();
    obj.insert("repo".into(), json!(resolved.config.repo));
    obj.insert("apiBase".into(), json!(resolved.config.api_base));
    obj.insert("proxyUrl".into(), json!(resolved.config.proxy_url));
    obj.insert("publicBaseUrl".into(), json!(resolved.config.public_base_url));
    obj.insert("hasToken".into(), json!(!resolved.github_token.is_empty()));
    obj.insert("tokenHint".into(), json!(mask_secret(&resolved.github_token)));
    obj.insert("tokenSource".into(), json!(resolved.token_source));
    obj.insert("tokenFileError".into(), json!(resolved.token_file_error.clone().unwrap_or_default()));
    obj.insert("hasWebhookSecret".into(), json!(!resolved.webhook_secret.is_empty()));
    obj.insert(
        "webhookSecretHint".into(),
        json!(mask_secret(&resolved.webhook_secret)),
    );
    obj.insert("webhookSecretSource".into(), json!(resolved.webhook_secret_source));
    obj.insert("repoLockedByEnv".into(), json!(resolved.repo_locked_by_env));
    obj.insert("webhookPath".into(), json!("/webhook/github"));
    Value::Object(obj)
}

pub async fn feedback_config_get(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    let resolved = load_resolved_config(&st.db);
    let admin = is_feedback_admin(&auth);
    Json(ApiResponse::ok(build_config_response(&resolved, admin)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackConfigSaveReq {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub api_base: Option<String>,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub public_base_url: Option<String>,
    #[serde(default)]
    pub expose_issue_url: Option<bool>,
    #[serde(default)]
    pub github_token: Option<String>,
    #[serde(default)]
    pub clear_github_token: bool,
    #[serde(default)]
    pub webhook_secret: Option<String>,
    #[serde(default)]
    pub clear_webhook_secret: bool,
}

fn validate_optional_http_url(label: &str, raw: &str, allow_socks: bool) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parsed = url::Url::parse(&trimmed).map_err(|_| format!("{} 格式无效", label))?;
    let scheme = parsed.scheme();
    let ok = if allow_socks {
        matches!(scheme, "http" | "https" | "socks5" | "socks5h")
    } else {
        matches!(scheme, "http" | "https")
    };
    if !ok {
        return Err(format!("{} 协议不支持: {}", label, scheme));
    }
    Ok(trimmed)
}

pub async fn feedback_config_save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<FeedbackConfigSaveReq>,
) -> Json<ApiResponse<Value>> {
    if !is_feedback_admin(&auth) {
        return Json(ApiResponse::err("无权限修改反馈同步配置，请联系主账号或管理员"));
    }

    let mut cfg = st
        .db
        .get_setting(SETTING_FEEDBACK_CONFIG_JSON)
        .and_then(|raw| serde_json::from_str::<FeedbackGithubConfig>(&raw).ok())
        .unwrap_or_default();

    if let Some(enabled) = req.enabled {
        cfg.enabled = enabled;
    }
    if let Some(repo) = req.repo {
        let trimmed = repo.trim().to_string();
        if parse_owner_repo(&trimmed).is_none() {
            return Json(ApiResponse::err("GitHub 仓库格式必须为 owner/repo（例如 ShuaiLeiLu/figerbox）"));
        }
        cfg.repo = trimmed;
    }
    if let Some(api_base) = req.api_base {
        match validate_optional_http_url("GitHub API 地址", &api_base, false) {
            Ok(v) => {
                cfg.api_base = if v.is_empty() {
                    "https://api.github.com".to_string()
                } else {
                    v
                }
            }
            Err(e) => return Json(ApiResponse::err(e)),
        }
    }
    if let Some(proxy_url) = req.proxy_url {
        match validate_optional_http_url("出站代理地址", &proxy_url, true) {
            Ok(v) => cfg.proxy_url = v,
            Err(e) => return Json(ApiResponse::err(e)),
        }
    }
    if let Some(public_base) = req.public_base_url {
        match validate_optional_http_url("公网访问基址", &public_base, false) {
            Ok(v) => cfg.public_base_url = v,
            Err(e) => return Json(ApiResponse::err(e)),
        }
    }
    if let Some(expose) = req.expose_issue_url {
        cfg.expose_issue_url = expose;
    }

    let json_str = match serde_json::to_string(&cfg) {
        Ok(s) => s,
        Err(e) => return Json(ApiResponse::err(format!("序列化配置失败: {}", e))),
    };
    if let Err(e) = st.db.set_setting(SETTING_FEEDBACK_CONFIG_JSON, &json_str) {
        return Json(ApiResponse::err(format!("保存配置失败: {}", e)));
    }

    if req.clear_github_token {
        let _ = st.db.set_setting(SETTING_FEEDBACK_GITHUB_TOKEN, "");
    } else if let Some(tok) = req.github_token.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        let _ = st.db.set_setting(SETTING_FEEDBACK_GITHUB_TOKEN, &tok);
    }

    if req.clear_webhook_secret {
        let _ = st.db.set_setting(SETTING_FEEDBACK_WEBHOOK_SECRET, "");
    } else if let Some(sec) = req.webhook_secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        let _ = st.db.set_setting(SETTING_FEEDBACK_WEBHOOK_SECRET, &sec);
    }

    st.db.record_user_action(
        &auth.user,
        "setting",
        "更新反馈同步配置",
        &cfg.repo,
        &format!("更新 GitHub 反馈仓库配置为 {} (enabled={})", cfg.repo, cfg.enabled),
    );

    let resolved = load_resolved_config(&st.db);
    Json(ApiResponse::ok(build_config_response(&resolved, true)))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackConfigTestReq {
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub api_base: Option<String>,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub github_token: Option<String>,
}

pub async fn feedback_config_test(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<FeedbackConfigTestReq>>,
) -> Json<ApiResponse<Value>> {
    if !is_feedback_admin(&auth) {
        return Json(ApiResponse::err("无权限测试反馈配置"));
    }
    let req = body.map(|b| b.0).unwrap_or_default();
    let mut resolved = load_resolved_config(&st.db);
    if let Some(repo) = req.repo.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        resolved.config.repo = repo;
    }
    if let Some(api_base) = req.api_base.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        resolved.config.api_base = api_base.trim_end_matches('/').to_string();
    }
    if let Some(proxy_url) = req.proxy_url {
        resolved.config.proxy_url = proxy_url.trim().to_string();
    }
    if let Some(tok) = req.github_token.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        resolved.github_token = tok;
    }

    match test_github_connection(&resolved).await {
        Ok(info) => Json(ApiResponse::ok(json!(info))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadFeedbackImageReq {
    #[serde(default)]
    pub filename: String,
    pub data_base64: String,
}

pub async fn feedback_upload_image(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UploadFeedbackImageReq>,
) -> Json<ApiResponse<Value>> {
    let raw_b64 = req.data_base64.trim();
    let b64_payload = match raw_b64.split_once(";base64,") {
        Some((_, tail)) => tail.trim(),
        None => raw_b64,
    };
    if b64_payload.is_empty() {
        return Json(ApiResponse::err("图片内容不能为空"));
    }
    // Quick upper-bound check before decoding base64 (~4/3 expansion)
    if b64_payload.len() > (MAX_ATTACHMENT_BYTES * 4 / 3) + 64 {
        return Json(ApiResponse::err("单张截图不能超过 5 MB"));
    }

    let bytes = match BASE64.decode(b64_payload) {
        Ok(b) => b,
        Err(_) => return Json(ApiResponse::err("图片 Base64 编码无效")),
    };
    if bytes.is_empty() || bytes.len() > MAX_ATTACHMENT_BYTES {
        return Json(ApiResponse::err("图片大小必须在 1 字节至 5 MB 之间"));
    }

    let Some((mime_type, ext)) = detect_image_mime(&bytes) else {
        return Json(ApiResponse::err("仅支持 PNG、JPG、GIF、WebP 格式的截图"));
    };

    let att_id = Uuid::new_v4().to_string();
    let access_token = auth::generate_token()[..32].to_string();
    let safe_name = sanitize_filename(&req.filename, ext);
    let storage_name = format!("{}.{}", att_id, ext);
    let att_dir = st.data_dir.join("feedback-attachments");
    if let Err(e) = std::fs::create_dir_all(&att_dir) {
        return Json(ApiResponse::err(format!("创建附件目录失败: {}", e)));
    }
    let full_path = att_dir.join(&storage_name);
    if let Err(e) = std::fs::write(&full_path, &bytes) {
        return Json(ApiResponse::err(format!("保存截图文件失败: {}", e)));
    }

    match st.db.create_feedback_attachment(
        &att_id,
        &auth.user.id,
        &safe_name,
        mime_type,
        bytes.len() as i64,
        &storage_name,
        &access_token,
    ) {
        Ok(meta) => Json(ApiResponse::ok(json!({
            "attachment": meta,
            "previewPath": format!("/feedback/attachment/{}?token={}", meta.id, meta.access_token),
        }))),
        Err(e) => {
            let _ = std::fs::remove_file(&full_path);
            Json(ApiResponse::err(format!("保存附件元数据失败: {}", e)))
        }
    }
}

pub async fn feedback_get_attachment(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty()
        || !trimmed_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return (StatusCode::BAD_REQUEST, "Invalid attachment id").into_response();
    }

    let stored = match st.db.get_feedback_attachment(trimmed_id) {
        Ok(Some(s)) => s,
        _ => return (StatusCode::NOT_FOUND, "Attachment not found").into_response(),
    };

    let mut authorized = false;
    if let Some(tok) = query.get("token") {
        if !stored.meta.access_token.is_empty()
            && constant_time_eq(tok.trim().as_bytes(), stored.meta.access_token.as_bytes())
        {
            authorized = true;
        }
    }

    if !authorized {
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
            .map(|s| s.trim().to_string())
            .or_else(|| query.get("authToken").map(|s| s.trim().to_string()))
            .unwrap_or_default();
        if !bearer.is_empty() {
            if let Ok(Some(user)) = st.db.authenticate_token(&bearer) {
                if user.id == stored.user_id || user.user_type <= 2 {
                    authorized = true;
                }
            }
        }
    }

    if !authorized {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }

    // Prevent any path traversal: only allow a single filename segment
    let file_name = std::path::Path::new(&stored.storage_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if file_name.is_empty() || file_name != stored.storage_path {
        return (StatusCode::NOT_FOUND, "Invalid storage path").into_response();
    }

    let full_path = st.data_dir.join("feedback-attachments").join(file_name);
    let data = match std::fs::read(&full_path) {
        Ok(d) => d,
        Err(_) => return (StatusCode::NOT_FOUND, "File missing").into_response(),
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, stored.meta.mime_type.as_str()),
            (header::CACHE_CONTROL, "private, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        data,
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitFeedbackReq {
    pub kind: String,
    #[serde(default)]
    pub module: String,
    #[serde(default)]
    pub severity: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub include_env: bool,
    #[serde(default)]
    pub env: Option<FeedbackEnvInfo>,
    #[serde(default)]
    pub attachment_ids: Vec<String>,
}

pub async fn feedback_submit(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SubmitFeedbackReq>,
) -> Json<ApiResponse<Value>> {
    let Some(kind) = normalize_kind(&req.kind) else {
        return Json(ApiResponse::err("反馈类型仅支持 feature（功能需求）或 bug（缺陷报告）"));
    };
    let module = normalize_module(&req.module);
    let severity = if kind == "bug" {
        normalize_severity(&req.severity)
    } else {
        "normal"
    };

    let title = req.title.trim().to_string();
    let description = req.description.trim().to_string();
    let contact = req.contact.trim().chars().take(120).collect::<String>();

    let title_len = title.chars().count();
    if !(2..=120).contains(&title_len) {
        return Json(ApiResponse::err("标题长度需在 2 至 120 个字符之间"));
    }
    let desc_len = description.chars().count();
    if !(4..=8000).contains(&desc_len) {
        return Json(ApiResponse::err("详细描述长度需在 4 至 8000 个字符之间"));
    }
    if req.attachment_ids.len() > MAX_ATTACHMENTS_PER_FEEDBACK {
        return Json(ApiResponse::err(format!(
            "单条反馈最多附带 {} 张截图",
            MAX_ATTACHMENTS_PER_FEEDBACK
        )));
    }

    let now_dt = Local::now();
    let dedup_since = (now_dt - ChronoDuration::minutes(5))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    if let Ok(Some(existing)) = st.db.find_duplicate_feedback(
        &auth.user.id,
        kind,
        &title,
        &description,
        &dedup_since,
    ) {
        let resolved = load_resolved_config(&st.db);
        let sanitized = sanitize_record_for_user(existing, &auth, resolved.config.expose_issue_url);
        return Json(ApiResponse::ok(json!({
            "feedback": sanitized,
            "duplicated": true,
        })));
    }

    let admin = is_feedback_admin(&auth);
    let cooldown_secs = if admin { 10 } else { 20 };
    let hourly_limit = if admin { 30 } else { 10 };
    let short_since = (now_dt - ChronoDuration::seconds(cooldown_secs))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let hour_since = (now_dt - ChronoDuration::hours(1))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    if let Ok((short_cnt, hour_cnt)) =
        st.db.count_recent_feedbacks(&auth.user.id, &short_since, &hour_since)
    {
        if short_cnt >= 1 {
            return Json(ApiResponse::err(format!(
                "提交过于频繁，请 {} 秒后再试",
                cooldown_secs
            )));
        }
        if hour_cnt >= hourly_limit {
            return Json(ApiResponse::err(format!(
                "每小时最多提交 {} 条反馈，请稍后再试",
                hourly_limit
            )));
        }
    }

    let now = now_dt.format("%Y-%m-%d %H:%M:%S").to_string();
    let feedback_id = Uuid::new_v4().to_string();
    let role_name = if !auth.user.role_name.trim().is_empty() {
        auth.user.role_name.clone()
    } else {
        match auth.user.user_type {
            1 => "主账号".to_string(),
            2 => "管理员".to_string(),
            3 => "经理".to_string(),
            _ => "成员".to_string(),
        }
    };

    let env = if req.include_env {
        req.env.unwrap_or_default()
    } else {
        FeedbackEnvInfo::default()
    };

    let record = FeedbackRecord {
        id: feedback_id.clone(),
        team_id: auth.user.team_id.clone(),
        user_id: auth.user.id.clone(),
        username: auth.user.username.clone(),
        role_name,
        kind: kind.to_string(),
        module: module.to_string(),
        severity: severity.to_string(),
        title: title.clone(),
        description,
        contact,
        env,
        attachments: Vec::new(),
        sync_status: "pending".to_string(),
        github_repo: String::new(),
        github_issue_number: 0,
        github_issue_url: String::new(),
        github_issue_state: String::new(),
        sync_error: String::new(),
        retry_count: 0,
        last_sync_time: String::new(),
        created_time: now.clone(),
        updated_time: now,
    };

    if let Err(e) = st.db.insert_feedback(&record) {
        return Json(ApiResponse::err(format!("保存反馈失败: {}", e)));
    }
    if !req.attachment_ids.is_empty() {
        let _ = st
            .db
            .attach_files_to_feedback(&auth.user.id, &feedback_id, &req.attachment_ids);
    }

    st.db.record_user_action(
        &auth.user,
        "app",
        if kind == "bug" { "提交 Bug 反馈" } else { "提交功能需求" },
        &feedback_id,
        &format!("[{}] {}", kind, title),
    );

    let synced = match sync_feedback_to_github(&st.db, &st.sse_tx, &feedback_id, false).await {
        Ok(r) => r,
        Err(_) => st.db.get_feedback_by_id(&feedback_id).ok().flatten().unwrap_or(record),
    };

    let resolved = load_resolved_config(&st.db);
    let sanitized = sanitize_record_for_user(synced, &auth, resolved.config.expose_issue_url);
    Json(ApiResponse::ok(json!({
        "feedback": sanitized,
        "duplicated": false,
    })))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListFeedbackReq {
    #[serde(default)]
    pub page: i64,
    #[serde(default = "default_page_size")]
    pub page_size: i64,
    #[serde(default)]
    pub only_mine: bool,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub sync_status: String,
    #[serde(default)]
    pub issue_state: String,
    #[serde(default)]
    pub keyword: String,
}

fn default_page_size() -> i64 {
    20
}

pub async fn feedback_list(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<ListFeedbackReq>>,
) -> Json<ApiResponse<Value>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    let resolved = load_resolved_config(&st.db);
    match st.db.list_feedbacks_scoped(
        &auth.user,
        req.only_mine,
        &req.kind,
        &req.sync_status,
        &req.issue_state,
        &req.keyword,
        req.page,
        req.page_size,
    ) {
        Ok((list, total)) => {
            let expose = resolved.config.expose_issue_url;
            let sanitized: Vec<FeedbackRecord> = list
                .into_iter()
                .map(|r| sanitize_record_for_user(r, &auth, expose))
                .collect();
            Json(ApiResponse::ok(json!({
                "list": sanitized,
                "totalNum": total,
                "page": req.page.max(0),
                "pageSize": req.page_size.clamp(1, 100),
                "exposeIssueUrl": expose,
            })))
        }
        Err(e) => Json(ApiResponse::err(format!("查询反馈列表失败: {}", e))),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryFeedbackReq {
    pub id: String,
}

pub async fn feedback_retry(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RetryFeedbackReq>,
) -> Json<ApiResponse<Value>> {
    let Some(existing) = st.db.get_feedback_by_id(req.id.trim()).ok().flatten() else {
        return Json(ApiResponse::err("反馈记录不存在"));
    };
    let admin = is_feedback_admin(&auth);
    if !admin && existing.user_id != auth.user.id {
        return Json(ApiResponse::err("无权重试该反馈记录"));
    }
    if admin && !auth.user.team_id.is_empty() && !existing.team_id.is_empty() && existing.team_id != auth.user.team_id {
        return Json(ApiResponse::err("无权操作其他团队的反馈记录"));
    }

    match sync_feedback_to_github(&st.db, &st.sse_tx, &existing.id, true).await {
        Ok(updated) => {
            let resolved = load_resolved_config(&st.db);
            let sanitized = sanitize_record_for_user(updated, &auth, resolved.config.expose_issue_url);
            Json(ApiResponse::ok(json!({ "feedback": sanitized })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn feedback_sync_states(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    if !is_feedback_admin(&auth) {
        return Json(ApiResponse::err("仅主账号或管理员可手动同步 GitHub Issue 状态"));
    }
    match sync_github_issue_states(&st.db, &st.sse_tx).await {
        Ok(summary) => Json(ApiResponse::ok(json!(summary))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

/// Phase 2: GitHub Webhook receiver for real-time Issue state sync (`open` / `closed`).
pub async fn github_webhook(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let resolved = load_resolved_config(&st.db);
    if resolved.webhook_secret.trim().is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "success": false, "msg": "Webhook secret is not configured" })),
        )
            .into_response();
    }

    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_github_webhook_signature(&resolved.webhook_secret, &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "msg": "Invalid webhook signature" })),
        )
            .into_response();
    }

    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    if event == "ping" {
        return (StatusCode::OK, Json(json!({ "success": true, "event": "ping" }))).into_response();
    }
    if event != "issues" {
        return (
            StatusCode::OK,
            Json(json!({ "success": true, "ignored": true, "event": event })),
        )
            .into_response();
    }

    let payload: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "msg": "Invalid JSON payload" })),
            )
                .into_response()
        }
    };

    let action = payload.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let repo_full = payload
        .get("repository")
        .and_then(|r| r.get("full_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let issue_num = payload
        .get("issue")
        .and_then(|i| i.get("number"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let issue_url = payload
        .get("issue")
        .and_then(|i| i.get("html_url"))
        .and_then(|v| v.as_str());
    let next_state = if action == "deleted" {
        "closed"
    } else {
        payload
            .get("issue")
            .and_then(|i| i.get("state"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
    };

    if repo_full.is_empty() || issue_num <= 0 || next_state.is_empty() {
        return (
            StatusCode::OK,
            Json(json!({ "success": true, "updated": false })),
        )
            .into_response();
    }

    match st
        .db
        .update_feedback_issue_state_by_number(repo_full, issue_num, next_state, issue_url)
    {
        Ok(Some(updated)) => {
            crate::feedback::emit_feedback_updated_sse(&st.sse_tx, &updated);
            (
                StatusCode::OK,
                Json(json!({
                    "success": true,
                    "updated": true,
                    "feedbackId": updated.id,
                    "state": updated.github_issue_state,
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::OK,
            Json(json!({ "success": true, "updated": false })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "success": false, "msg": e.to_string() })),
        )
            .into_response(),
    }
}
