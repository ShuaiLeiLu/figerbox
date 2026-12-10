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
    match st.browser.move_to_recycle_if_closed(&auth.user, &req.ids).await {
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
    cookie_cleanup(&st, &auth, req, false).await
}

pub async fn browser_cookies_clear_plan(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsPayload>,
) -> Json<ApiResponse<Value>> {
    cookie_cleanup(&st, &auth, req, true).await
}

async fn cookie_cleanup(st: &AppState, auth: &AuthUser, req: IdsPayload, plan_only: bool) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:clear:cache") && !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if req.ids.is_empty() {
        return Json(ApiResponse::err("请选择窗口"));
    }
    let allowed: Vec<String> = req
        .ids
        .into_iter()
        .filter(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false))
        .collect();
    match st.browser.cleanup_cookies_if_closed(&allowed, plan_only).await {
        Ok(ids) if plan_only => {
            let dir = match super::desktop_cache_dir(st, auth) {
                Ok(value) => value,
                Err(msg) => return Json(ApiResponse::err(msg)),
            };
            Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len(), "cacheDir": dir })))
        }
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
    match st.db.recover_recycled_profiles(&auth.user, Some(&req.ids), &req.group_id) {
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
    match st.db.recover_recycled_profiles(&auth.user, None, &req.group_id) {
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
    match st.db.delete_recycled_forever(&auth.user, Some(&req.ids), true) {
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
    match st.db.delete_recycled_forever(&auth.user, None, false) {
        Ok(ids) => Json(ApiResponse::ok(json!({ "ids": ids, "count": ids.len() }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct DesktopRecycleDelete {
    ids: Vec<String>,
    all: bool,
}

pub async fn recycle_delete_plan(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<DesktopRecycleDelete>,
) -> Json<ApiResponse<Value>> {
    if !can_delete_recycled(&auth, req.all) {
        return Json(ApiResponse::err("无回收站删除权限"));
    }
    let dir = match super::desktop_cache_dir(&st, &auth) {
        Ok(dir) => dir,
        Err(msg) => return Json(ApiResponse::err(msg)),
    };
    match st.db.recycled_versions(&auth.user, (!req.all).then_some(req.ids.as_slice())) {
        Ok(versions) => Json(ApiResponse::ok(json!({"count":versions.len(),"ids":versions.keys().collect::<Vec<_>>(),"versions":versions,"cacheDir":dir}))),
        Err(_) => Json(ApiResponse::err("无法读取回收站清单")),
    }
}

#[derive(Deserialize)]
pub struct DesktopRecycleCommit {
    versions: std::collections::BTreeMap<String,String>,
    all: bool,
}

pub async fn recycle_delete_commit(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<DesktopRecycleCommit>,
) -> Json<ApiResponse<Value>> {
    if !can_delete_recycled(&auth, req.all) {
        return Json(ApiResponse::err("无回收站删除权限"));
    }
    match st.db.delete_recycled_versions(&auth.user, &req.versions, !req.all) {
        Ok(ids) => {
            st.db.record_user_action(&auth.user, "browsers", "彻底删除", "", &format!("从回收站彻底删除 {} 个窗口", ids.len()));
            Json(ApiResponse::ok(json!({"count":ids.len(),"ids":ids})))
        }
        Err(_) => Json(ApiResponse::err("无法处理回收站删除请求")),
    }
}

fn can_delete_recycled(auth: &AuthUser, all: bool) -> bool {
    auth.has_perm(if all { "recycle:delete:all" } else { "recycle:delete:selection" })
}
