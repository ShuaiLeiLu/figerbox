use super::{auth_routes::AuthUser, AppState};
use crate::models::ApiResponse;
use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdsPayload {
    pub ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecycleListReq {
    #[serde(default)]
    pub page: i64,
    #[serde(default = "default_ps")]
    pub page_size: i64,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub seq: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub date_start: String,
    #[serde(default)]
    pub date_end: String,
    #[serde(default)]
    pub only_self: bool,
}
fn default_ps() -> i64 { 20 }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverReq {
    pub ids: Vec<String>,
    pub group_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverAllReq {
    pub group_id: String,
}

/// Soft-delete selected windows to recycle bin (1:1 BitBrowser moveToRecycle).
pub async fn browser_move_to_recycle(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsPayload>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:recycle") && !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if req.ids.is_empty() {
        return Json(ApiResponse::err("请选择窗口"));
    }
    let opened = st.browser.get_opened_ids().await;
    if req.ids.iter().any(|id| opened.contains(id)) {
        return Json(ApiResponse::err("所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作"));
    }
    let allowed: Vec<String> = req
        .ids
        .into_iter()
        .filter(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false))
        .collect();
    if allowed.is_empty() {
        return Json(ApiResponse::err("无权删除所选窗口"));
    }
    match st.db.soft_delete_profiles(&allowed, &auth.user.id) {
        Ok(ids) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "移至回收站",
                &ids.join(","),
                &format!("将 {} 个浏览器窗口移至回收站", ids.len()),
            );
            Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

/// Clear saved Cookie field in DB for one or multiple windows (1:1 BitBrowser clearBrowserCookies).
pub async fn browser_cookies_clear_batch(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsPayload>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:clear:cache") && !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if req.ids.is_empty() {
        return Json(ApiResponse::err("请选择窗口"));
    }
    let opened = st.browser.get_opened_ids().await;
    if req.ids.iter().any(|id| opened.contains(id)) {
        return Json(ApiResponse::err("所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作"));
    }
    let allowed: Vec<String> = req
        .ids
        .into_iter()
        .filter(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false))
        .collect();
    match st.db.clear_profiles_saved_cookies(&allowed) {
        Ok(ids) => Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn recycle_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RecycleListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("recycle:list") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.list_recycled_profiles_scoped(
        &auth.user,
        req.page,
        req.page_size,
        &req.group_id,
        &req.name,
        &req.seq,
        &req.remark,
        &req.date_start,
        &req.date_end,
        req.only_self,
    ) {
        Ok((list, total)) => Json(ApiResponse::ok(json!({
            "page": req.page,
            "pageSize": req.page_size,
            "totalNum": total,
            "list": list
        }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn recycle_recover(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RecoverReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("recycle:recover:selection") {
        return Json(ApiResponse::err("无恢复窗口权限，联系主账号授权！"));
    }
    match st.db.recover_recycled_profiles(&auth.user, &req.ids, &req.group_id) {
        Ok(ids) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "恢复窗口",
                &ids.join(","),
                &format!("从回收站恢复 {} 个窗口", ids.len()),
            );
            Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn recycle_recover_all(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RecoverAllReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("recycle:recover:all") {
        return Json(ApiResponse::err("无恢复全部窗口权限，联系主账号授权！"));
    }
    match st.db.recover_all_recycled_profiles(&auth.user, &req.group_id) {
        Ok(ids) => Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn recycle_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsPayload>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("recycle:delete:selection") {
        return Json(ApiResponse::err("无彻底删除权限，联系主账号授权！"));
    }
    match st.db.delete_recycled_forever(&auth.user, &req.ids) {
        Ok(ids) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "彻底删除",
                &ids.join(","),
                &format!("从回收站彻底删除 {} 个窗口", ids.len()),
            );
            Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn recycle_delete_all(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("recycle:delete:all") {
        return Json(ApiResponse::err("无清空回收站权限，联系主账号授权！"));
    }
    match st.db.delete_all_recycled_forever(&auth.user) {
        Ok(ids) => Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
