use super::{api_error, auth_routes::AuthUser, ApiError, AppState};
use crate::auth::totp;
use crate::models::ApiResponse;
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

// ==================== PERSONAL SECURITY & 2FA ====================

pub async fn security_get(State(st): State<AppState>, auth: AuthUser) -> Json<ApiResponse<Value>> {
    match st.db.get_user_security(&auth.user.id) {
        Ok(v) => Json(ApiResponse::ok(v)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityUpdateReq {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub require_delete_pwd: Option<bool>,
    #[serde(default)]
    pub require_transfer_pwd: Option<bool>,
}

pub async fn security_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SecurityUpdateReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.update_user_security(
        &auth.user.id,
        req.name.as_deref(),
        req.email.as_deref(),
        req.require_delete_pwd,
        req.require_transfer_pwd,
    ) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct VerifyPwdReq {
    pub password: String,
}

pub async fn verify_password_route(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<VerifyPwdReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.verify_user_password(&auth.user.id, &req.password) {
        Ok(valid) => Json(ApiResponse::ok(json!({ "valid": valid }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn twofa_setup(auth: AuthUser) -> Json<ApiResponse<Value>> {
    let secret = totp::generate_base32_secret();
    let otpauth_url = format!(
        "otpauth://totp/FingerBox:{}?secret={}&issuer=FingerBox",
        auth.user.username, secret
    );
    Json(ApiResponse::ok(json!({
        "secret": secret,
        "otpauthUrl": otpauth_url
    })))
}

#[derive(Deserialize)]
pub struct Enable2faReq {
    pub secret: String,
    pub code: String,
}

pub async fn twofa_enable(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<Enable2faReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.enable_user_2fa(&auth.user.id, &req.secret, &req.code) {
        Ok(_) => {
            st.db
                .record_user_action(&auth.user, "users", "开启2FA", &auth.user.id, "开启登录双重验证");
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn twofa_disable(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<VerifyPwdReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.disable_user_2fa(&auth.user.id, &req.password) {
        Ok(_) => {
            st.db
                .record_user_action(&auth.user, "users", "关闭2FA", &auth.user.id, "关闭登录双重验证");
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== RPA AUTOMATION & COOKIE ROBOT ====================

pub async fn rpa_list(State(st): State<AppState>, auth: AuthUser) -> Json<ApiResponse<Value>> {
    match st.db.list_rpa_tasks(&auth.user.team_id) {
        Ok(list) => Json(ApiResponse::ok(json!(list))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

fn manual_rpa_session(auth: &AuthUser, headers: &HeaderMap) -> Result<(), ApiError> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer ")))
        .map(str::trim);
    if auth.is_api_key() || bearer != Some(auth.token.as_str()) {
        return Err(api_error(StatusCode::UNAUTHORIZED, "请使用有效的桌面登录会话"));
    }
    Ok(())
}

fn manual_rpa_tag(auth: &AuthUser, req: &ManualRpaRunReq) -> Result<String, ApiError> {
    use hmac::{Hmac, KeyInit, Mac};

    let run_id = Uuid::parse_str(&req.run_id)
        .ok()
        .filter(|id| id.get_version() == Some(uuid::Version::Random))
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "无效的手动任务运行编号"))?;
    if req.manual_revision.len() != 64
        || !req
            .manual_revision
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(api_error(StatusCode::BAD_REQUEST, "无效的手动任务修订标识"));
    }
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(run_id.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(b"manual-rpa-claim-v3");
    for part in [&auth.user.team_id, &auth.user.id, &req.id, &req.manual_revision] {
        mac.update(&(part.len() as u64).to_be_bytes());
        mac.update(part.as_bytes());
    }
    Ok(hex::encode(mac.finalize().into_bytes()))
}

#[derive(Deserialize)]
pub struct ManualRpaTaskReq {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualRpaRunReq {
    pub id: String,
    pub run_id: String,
    pub manual_revision: String,
}

pub async fn manual_rpa_task(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(req): Json<ManualRpaTaskReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    manual_rpa_session(&auth, &headers)?;
    if !auth.has_perm("browser:open") {
        return Err(api_error(StatusCode::FORBIDDEN, "无操作浏览器窗口权限"));
    }
    let task = st
        .db
        .get_manual_rpa_task(&auth.user, &req.id)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "暂时无法读取手动任务"))?
        .ok_or_else(|| {
            api_error(
                StatusCode::CONFLICT,
                "任务不可用。手动任务须绑定 1 至 100 个不重复且有权操作的窗口，并包含 1 至 100 个有效的打开网页、等待、滚动、点击或填写步骤",
            )
        })?;
    Ok(Json(ApiResponse::ok(task)))
}

pub async fn manual_rpa_claim(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(req): Json<ManualRpaRunReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    manual_rpa_session(&auth, &headers)?;
    if !auth.has_perm("browser:open") {
        return Err(api_error(StatusCode::FORBIDDEN, "无操作浏览器窗口权限"));
    }
    let tag = manual_rpa_tag(&auth, &req)?;
    let task = st
        .db
        .claim_manual_rpa_task(&auth.user, &req.id, &tag, &req.manual_revision)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "暂时无法领取手动任务"))?
        .ok_or_else(|| {
            api_error(
                StatusCode::CONFLICT,
                "无法领取手动任务。任务可能正在运行、已更改或已不可用",
            )
        })?;
    Ok(Json(ApiResponse::ok(task)))
}

pub async fn manual_rpa_finish(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(req): Json<ManualRpaRunReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    manual_rpa_session(&auth, &headers)?;
    let tag = manual_rpa_tag(&auth, &req)?;
    let finished = st
        .db
        .finish_manual_rpa_task(&auth.user.team_id, &req.id, &tag, &req.manual_revision)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "暂时无法确认手动任务结束"))?;
    if !finished {
        return Err(api_error(StatusCode::CONFLICT, "任务已不可用，或运行编号与修订状态不匹配"));
    }
    Ok(Json(ApiResponse::ok_empty()))
}

pub async fn rpa_save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<Value>,
) -> Json<ApiResponse<Value>> {
    match st.db.save_rpa_task(&auth.user, &payload) {
        Ok(task) => {
            let tname = task.get("name").and_then(|v| v.as_str()).unwrap_or("");
            st.db
                .record_user_action(&auth.user, "app", "保存RPA任务", "", &format!("保存 RPA 任务「{}」", tname));
            Json(ApiResponse::ok(task))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct RpaStatusReq {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub touch_run: bool,
}

pub async fn rpa_status(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RpaStatusReq>,
) -> Json<ApiResponse<Value>> {
    match st
        .db
        .update_rpa_status(&auth.user.team_id, &req.id, &req.status, req.touch_run)
    {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct RpaDeleteReq {
    pub ids: Vec<String>,
}

pub async fn rpa_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RpaDeleteReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.delete_rpa_tasks(&auth.user.team_id, &req.ids) {
        Ok(deleted) => Json(ApiResponse::ok(json!({ "deleted": deleted }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaLogAddReq {
    pub task_id: String,
    #[serde(default)]
    pub browser_id: String,
    #[serde(default)]
    pub browser_seq: i64,
    #[serde(default = "def_ok")]
    pub status: String,
    pub content: String,
}
fn def_ok() -> String { "success".into() }

pub async fn rpa_log_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RpaLogAddReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.add_rpa_log(
        &auth.user.team_id,
        &req.task_id,
        &req.browser_id,
        req.browser_seq,
        &req.status,
        &req.content,
    ) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaLogListReq {
    pub task_id: String,
}

pub async fn rpa_logs_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RpaLogListReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.list_rpa_logs(&auth.user.team_id, &req.task_id) {
        Ok(list) => Json(ApiResponse::ok(json!(list))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== CROSS-DEVICE PROFILE CLOUD SYNC ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushReq {
    pub profile_id: String,
    pub data_base64: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullReq {
    pub profile_id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncClearReq {
    #[serde(default)]
    pub profile_id: Option<String>,
}

pub async fn sync_profile_push(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SyncPushReq>,
) -> Json<ApiResponse<Value>> {
    // Older empty bundles can still be read, but cannot replace a saved snapshot.
    if !crate::profile_snapshot::decode(&req.data_base64).is_ok_and(|files| !files.is_empty()) {
        return Json(ApiResponse::err("快照缺少有效的书签或偏好设置，已有云端快照已保留"));
    }
    match st
        .db
        .push_profile_sync_blob(&auth.user, &req.profile_id, &req.data_base64)
    {
        Ok(res) => Json(ApiResponse::ok(res)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn sync_profile_pull(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SyncPullReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.pull_profile_sync_blob(&auth.user, &req.profile_id) {
        Ok(Some(res)) => Json(ApiResponse::ok(res)),
        Ok(None) => Json(ApiResponse::ok(json!(null))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn sync_profile_clear(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<SyncClearReq>>,
) -> Json<ApiResponse<Value>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    match st
        .db
        .clear_profile_sync_blob(&auth.user, req.profile_id.as_deref())
    {
        Ok(cleared) => Json(ApiResponse::ok(json!({ "cleared": cleared }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
