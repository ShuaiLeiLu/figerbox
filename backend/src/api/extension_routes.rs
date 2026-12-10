use super::{auth_routes::AuthUser, AppState};
use crate::models::{ApiResponse, ExtensionItem};
use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionListReq {
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub status: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAddReq {
    pub name: String,
    #[serde(default = "default_ver")]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_data: String,
    #[serde(default = "default_local")]
    pub source_type: String,
    #[serde(default)]
    pub store_url: String,
    #[serde(default)]
    pub chrome_ext_id: String,
    #[serde(default)]
    pub local_path: String,
    #[serde(default)]
    pub package_base64: String,
}
fn default_ver() -> String { "1.0.0".into() }
fn default_local() -> String { "local".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionToggleReq {
    pub id: String,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSettingsReq {
    pub id: String,
    #[serde(default = "default_all")]
    pub scope: String,
    #[serde(default)]
    pub pin_mode: i64,
    #[serde(default)]
    pub target_browser_ids: Vec<String>,
    #[serde(default)]
    pub target_group_ids: Vec<String>,
}
fn default_all() -> String { "all".into() }

#[derive(Deserialize)]
pub struct ExtIdReq {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtForProfileReq {
    pub profile_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtForProfilePackageReq {
    pub profile_id: String,
    pub id: String,
}

pub async fn extension_list(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<ExtensionListReq>>,
) -> Json<ApiResponse<Vec<ExtensionItem>>> {
    if !auth.has_perm("extensions:index") {
        return Json(ApiResponse::err("无查看扩展中心权限，联系主账号授权！"));
    }
    let req = body.map(|b| b.0).unwrap_or_default();
    match st
        .db
        .list_extensions_scoped(&auth.user.team_id, &req.keyword, req.status)
    {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtensionAddReq>,
) -> Json<ApiResponse<ExtensionItem>> {
    if !auth.has_perm("extensions:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if req.name.trim().is_empty() {
        return Json(ApiResponse::err("请输入扩展名称"));
    }
    match st.db.add_extension(
        &auth.user,
        &req.name,
        &req.version,
        &req.description,
        &req.icon_data,
        &req.source_type,
        &req.store_url,
        &req.chrome_ext_id,
        &req.local_path,
        &req.package_base64,
    ) {
        Ok(ext) => {
            st.db.record_user_action(
                &auth.user,
                "extensions",
                "添加扩展",
                &ext.id,
                &format!("添加扩展「{}」v{}", ext.name, ext.version),
            );
            Json(ApiResponse::ok(ext))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_toggle(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtensionToggleReq>,
) -> Json<ApiResponse<ExtensionItem>> {
    if !auth.has_perm("extensions:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.toggle_extension(&auth.user.team_id, &req.id, req.enabled) {
        Ok(ext) => {
            st.db.record_user_action(
                &auth.user,
                "extensions",
                if req.enabled { "启用扩展" } else { "停用扩展" },
                &ext.id,
                &format!("{}扩展「{}」", if req.enabled { "启用" } else { "停用" }, ext.name),
            );
            Json(ApiResponse::ok(ext))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_settings(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtensionSettingsReq>,
) -> Json<ApiResponse<ExtensionItem>> {
    if !auth.has_perm("extensions:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.update_extension_settings(
        &auth.user.team_id,
        &req.id,
        &req.scope,
        req.pin_mode,
        &req.target_browser_ids,
        &req.target_group_ids,
    ) {
        Ok(ext) => {
            st.db.record_user_action(
                &auth.user,
                "extensions",
                "设置扩展",
                &ext.id,
                &format!("设置扩展「{}」开启范围={}", ext.name, ext.scope),
            );
            Json(ApiResponse::ok(ext))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtIdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("extensions:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_extension(&auth.user, &req.id) {
        Ok(_) => {
            st.db.record_user_action(&auth.user, "extensions", "删除扩展", &req.id, "删除自定义扩展");
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_for_profile(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtForProfileReq>,
) -> Json<ApiResponse<Vec<ExtensionItem>>> {
    if !auth.has_perm("browser:open") {
        return Json(ApiResponse::err("无权读取窗口扩展"));
    }
    match st
        .db
        .get_extensions_for_profile(&auth.user, &req.profile_id)
    {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_package_for_profile(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtForProfilePackageReq>,
) -> Json<ApiResponse<Value>> {
    if auth.is_api_key() || !auth.has_perm("browser:open") {
        return Json(ApiResponse::err("无权读取窗口扩展包"));
    }
    match st.db.get_extensions_for_profile(&auth.user, &req.profile_id) {
        Ok(items) if items.iter().any(|ext| ext.id == req.id && ext.has_package) => (),
        Ok(_) => return Json(ApiResponse::err("此窗口未启用该扩展包")),
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    }
    match st.db.get_extension_package(&auth.user.team_id, &req.id) {
        Ok(Some((_, package))) if !package.is_empty() && package.len() <= 32 * 1024 * 1024 =>
            Json(ApiResponse::ok(json!({"id": req.id, "packageBase64": package}))),
        Ok(Some(_)) => Json(ApiResponse::err("扩展包为空或超出大小限制")),
        Ok(None) => Json(ApiResponse::err("扩展不存在")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn extension_package(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtIdReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.get_extension_package(&auth.user.team_id, &req.id) {
        Ok(Some((local_path, package_b64))) => Json(ApiResponse::ok(json!({
            "localPath": local_path,
            "packageBase64": package_b64
        }))),
        Ok(None) => Json(ApiResponse::err("扩展不存在")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
