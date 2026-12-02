use super::{auth_routes::AuthUser, AppState};
use crate::models::ApiResponse;
use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsListReq {
    #[serde(default)]
    pub page: i64,
    #[serde(default = "default_ps")]
    pub page_size: i64,
    /// "action" | "login"
    #[serde(default = "default_kind")]
    pub log_kind: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub date_start: String,
    #[serde(default)]
    pub date_end: String,
}
fn default_ps() -> i64 { 20 }
fn default_kind() -> String { "action".into() }

#[derive(Deserialize)]
pub struct DeleteLogsReq {
    pub ids: Vec<i64>,
}

pub async fn logs_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<LogsListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("logs:list") {
        return Json(ApiResponse::err("无查看操作日志权限，联系主账号授权！"));
    }
    match st.db.list_logs_scoped(
        &auth.user,
        &req.log_kind,
        &req.category,
        &req.user_id,
        &req.content,
        &req.date_start,
        &req.date_end,
        req.page,
        req.page_size,
    ) {
        Ok((list, total, masked)) => Json(ApiResponse::ok(json!({
            "page": req.page,
            "pageSize": req.page_size,
            "totalNum": total,
            "masked": masked,
            "list": list
        }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn logs_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<DeleteLogsReq>,
) -> Json<ApiResponse<Value>> {
    if auth.user.user_type > 2 {
        return Json(ApiResponse::err("仅主账号或管理员可删除日志"));
    }
    match st.db.delete_logs(&auth.user.team_id, &req.ids) {
        Ok(count) => Json(ApiResponse::ok(json!({ "deleted": count }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn logs_mask(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    if auth.user.user_type != 1 {
        return Json(ApiResponse::err("仅主账号可执行屏蔽操作日志"));
    }
    match st.db.set_logs_masked(&auth.user.team_id) {
        Ok(_) => Json(ApiResponse::ok(json!({ "masked": true }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
