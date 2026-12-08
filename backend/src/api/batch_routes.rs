use super::{auth_routes::AuthUser, AppState};
use crate::fingerprint::generate_random_fingerprint;
use crate::models::{ApiResponse, BrowserProfile, WindowTag};
use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchAddReq {
    pub count: i64,
    #[serde(default)]
    pub name_prefix: String,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub os_name: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default = "def_direct")]
    pub proxy_mode: String,
}
fn def_direct() -> String { "direct".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneReq {
    pub id: String,
    #[serde(default = "def_one")]
    pub count: i64,
    #[serde(default = "def_true")]
    pub random_fingerprint: bool,
}
fn def_one() -> i64 { 1 }
fn def_true() -> bool { true }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteReq {
    pub ids: Vec<String>,
    pub is_favorite: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSortReq {
    pub ids: Vec<String>,
    #[serde(default = "def_one")]
    pub start_num: i64,
    #[serde(default)]
    pub reverse: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRemarkModeReq {
    pub ids: Vec<String>,
    pub remark: String,
    #[serde(default)]
    pub append: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchConfigReq {
    pub ids: Vec<String>,
    pub patch: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReq {
    #[serde(default = "def_sel")]
    pub mode: String, // "selected" | "seq" | "group" | "all"
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub min_seq: i64,
    #[serde(default = "def_max_seq")]
    pub max_seq: i64,
}
fn def_sel() -> String { "selected".into() }
fn def_max_seq() -> i64 { 999_999 }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRowsReq {
    pub rows: Vec<Value>,
    #[serde(default)]
    pub update_mode: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieBackupReq {
    pub id: String,
    pub cookie: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieRestoreReq {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeqCookieItem {
    pub seq: i64,
    pub cookie: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchImportCookiesReq {
    pub items: Vec<SeqCookieItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagAddReq {
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Deserialize)]
pub struct TagIdReq {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupTransferReq {
    pub group_id: String,
    pub username: String,
}

#[derive(Deserialize)]
pub struct GroupIdsReq {
    pub ids: Vec<String>,
}

pub async fn browser_batch_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchAddReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:create:single") {
        return Json(ApiResponse::err("无创建窗口权限，请联系账号管理员开通"));
    }
    if let Err(e) = st.db.check_user_browser_quota(&auth.user, req.count) {
        return Json(ApiResponse::err(e.to_string()));
    }
    match st.db.batch_create_profiles(
        &auth.user,
        req.count,
        &req.name_prefix,
        &req.group_id,
        &req.os_name,
        &req.platform,
        &req.url,
        &req.remark,
        &req.tags,
        &req.proxy_mode,
    ) {
        Ok(list) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "批量创建窗口",
                "",
                &format!("批量创建 {} 个窗口（前缀: {}）", list.len(), req.name_prefix),
            );
            Json(ApiResponse::ok(json!({ "count": list.len(), "list": list })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_clone(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CloneReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:create:single") {
        return Json(ApiResponse::err("无创建窗口权限"));
    }
    match st
        .db
        .clone_profile(&auth.user, &req.id, req.count, req.random_fingerprint)
    {
        Ok(list) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "克隆窗口",
                &req.id,
                &format!("克隆 {} 个窗口", list.len()),
            );
            Json(ApiResponse::ok(json!({ "count": list.len(), "list": list })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_favorite(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<FavoriteReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.set_profiles_favorite(&auth.user, &req.ids, req.is_favorite) {
        Ok(count) => Json(ApiResponse::ok(json!({ "updated": count }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_batch_sort(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchSortReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无编辑窗口权限"));
    }
    match st
        .db
        .batch_update_sort(&auth.user, &req.ids, req.start_num, req.reverse)
    {
        Ok(count) => Json(ApiResponse::ok(json!({ "updated": count }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_batch_remark_mode(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchRemarkModeReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无编辑窗口权限"));
    }
    match st
        .db
        .batch_update_remark_mode(&auth.user, &req.ids, &req.remark, req.append)
    {
        Ok(count) => Json(ApiResponse::ok(json!({ "updated": count }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_batch_config(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchConfigReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无编辑窗口权限"));
    }
    match st.db.batch_update_partial_config(&auth.user, &req.ids, &req.patch) {
        Ok(count) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "批量修改配置",
                "",
                &format!("批量更新 {} 个窗口配置", count),
            );
            Json(ApiResponse::ok(json!({ "updated": count })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_export(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExportReq>,
) -> Json<ApiResponse<Vec<BrowserProfile>>> {
    match st.db.list_profiles_for_export(
        &auth.user,
        &req.mode,
        &req.ids,
        &req.group_id,
        req.min_seq,
        req.max_seq,
    ) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_import(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ImportRowsReq>,
) -> Json<ApiResponse<Value>> {
    if req.update_mode {
        if !auth.has_perm("browser:update:single") {
            return Json(ApiResponse::err("无修改窗口权限"));
        }
    } else if !auth.has_perm("browser:create:single") {
        return Json(ApiResponse::err("无创建窗口权限"));
    }
    if req.rows.len() > 1000 {
        return Json(ApiResponse::err("单个文件导入窗口个数不要大于 1000 个"));
    }
    if !req.update_mode {
        if let Err(e) = st.db.check_user_browser_quota(&auth.user, req.rows.len() as i64) {
            return Json(ApiResponse::err(e.to_string()));
        }
    }

    let mut success = 0usize;
    let mut failed = 0usize;
    let mut created_ids: Vec<String> = Vec::new();
    let str_field = |row: &Value, key: &str| -> Option<String> {
        row.get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.eq_ignore_ascii_case("skip"))
    };

    for row in &req.rows {
        if req.update_mode {
            let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if id.is_empty() || !st.db.can_access_profile(&auth.user, id).unwrap_or(false) {
                failed += 1;
                continue;
            }
            let Ok(Some(mut p)) = st.db.get_profile(id) else {
                failed += 1;
                continue;
            };
            if let Some(v) = str_field(row, "name") { if !v.is_empty() { p.name = v; } }
            if let Some(v) = str_field(row, "remark") { p.remark = v; }
            if let Some(v) = str_field(row, "platform") { p.platform = v; }
            if let Some(v) = str_field(row, "url") { p.url = v; }
            if let Some(v) = str_field(row, "username") { p.username = v; }
            if let Some(v) = str_field(row, "password") { p.password = v; }
            if let Some(v) = str_field(row, "cookie") { p.cookie = v; }
            if let Some(v) = str_field(row, "tags") { p.tags = v; }
            if let Some(v) = str_field(row, "proxyType") { if !v.is_empty() { p.proxy_type = v; } }
            if let Some(v) = str_field(row, "host") { p.host = v; }
            if let Some(port) = row.get("port").and_then(|v| v.as_i64()) { p.port = port; }
            if let Some(v) = str_field(row, "proxyUserName") { p.proxy_user_name = v; }
            if let Some(v) = str_field(row, "proxyPassword") { p.proxy_password = v; }
            if st.db.save_profile(&p).is_ok() { success += 1; } else { failed += 1; }
        } else {
            let os = str_field(row, "osName")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Windows".into());
            let fp = generate_random_fingerprint(Some(&os));
            let proxy_id = str_field(row, "proxyId").unwrap_or_default();
            let proxy_method = row
                .get("proxyMethod")
                .and_then(|v| v.as_i64())
                .filter(|m| *m == 2 || *m == 3)
                .unwrap_or_else(|| if proxy_id.is_empty() { 2 } else { 3 });
            let enable_socks5_udp = row
                .get("enableSocks5Udp")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let p = BrowserProfile {
                id: String::new(),
                seq: 0,
                group_id: str_field(row, "groupId").unwrap_or_default(),
                group_name: String::new(),
                name: str_field(row, "name")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "导入窗口".into()),
                tags: str_field(row, "tags").unwrap_or_default(),
                remark: str_field(row, "remark").unwrap_or_default(),
                platform: str_field(row, "platform").unwrap_or_default(),
                username: str_field(row, "username").unwrap_or_default(),
                password: str_field(row, "password").unwrap_or_default(),
                fa_secret_key: str_field(row, "faSecretKey").unwrap_or_default(),
                allow_multi_open: true,
                cookie: str_field(row, "cookie").unwrap_or_default(),
                url: str_field(row, "url").unwrap_or_default(),
                proxy_method,
                proxy_id,
                proxy_type: str_field(row, "proxyType").filter(|s| !s.is_empty()).unwrap_or_else(|| "noproxy".into()),
                host: str_field(row, "host").unwrap_or_default(),
                port: row.get("port").and_then(|v| v.as_i64()).unwrap_or(0),
                proxy_user_name: str_field(row, "proxyUserName").unwrap_or_default(),
                proxy_password: str_field(row, "proxyPassword").unwrap_or_default(),
                enable_socks5_udp,
                last_ip: String::new(),
                last_country: String::new(),
                last_country_code: String::new(),
                stop_while_net_error: false,
                stop_while_ip_change: false,
                stop_while_country_change: false,
                clear_cache_files_before_launch: false,
                browser_finger_print: fp,
                status: 0,
                created_time: String::new(),
                last_open_time: String::new(),
                owner_id: auth.user.id.clone(),
                owner_name: auth.user.username.clone(),
                is_shared: false,
                is_favorite: false,
                sort_num: 0,
            };
            match st.db.save_profile(&p) {
                Ok(saved) => {
                    let _ = st.db.set_profile_owner(&saved.id, &auth.user.team_id, &auth.user.id);
                    created_ids.push(saved.id);
                    success += 1;
                }
                Err(_) => failed += 1,
            }
        }
    }
    st.db.record_user_action(
        &auth.user,
        "browsers",
        if req.update_mode { "批量更新窗口" } else { "批量导入窗口" },
        "",
        &format!("成功 {} 条，失败 {} 条", success, failed),
    );
    Json(ApiResponse::ok(json!({ "success": success, "failed": failed, "createdIds": created_ids })))
}

pub async fn browser_cookies_export(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExportReq>,
) -> Json<ApiResponse<Vec<Value>>> {
    match st.db.list_profiles_for_export(
        &auth.user,
        &req.mode,
        &req.ids,
        &req.group_id,
        req.min_seq,
        req.max_seq,
    ) {
        Ok(list) => {
            let out: Vec<Value> = list
                .into_iter()
                .map(|p| json!({ "id": p.id, "seq": p.seq, "name": p.name, "cookie": p.cookie }))
                .collect();
            Json(ApiResponse::ok(out))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_cookies_import_batch(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchImportCookiesReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无修改窗口权限"));
    }
    let pairs: Vec<(i64, String)> = req.items.into_iter().map(|i| (i.seq, i.cookie)).collect();
    match st.db.batch_import_cookies_by_seq(&auth.user, &pairs) {
        Ok(updated) => Json(ApiResponse::ok(json!({ "updated": updated }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_cookies_backup(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CookieBackupReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.backup_profile_cookie(&auth.user, &req.id, &req.cookie) {
        Ok(b) => Json(ApiResponse::ok(json!(b))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_cookies_restore(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CookieRestoreReq>,
) -> Json<ApiResponse<Value>> {
    if !st.db.can_access_profile(&auth.user, &req.id).unwrap_or(false) {
        return Json(ApiResponse::err("无权操作该窗口"));
    }
    match st.db.get_latest_cookie_backup(&req.id) {
        Ok(Some(b)) => Json(ApiResponse::ok(json!(b))),
        Ok(None) => Json(ApiResponse::err("未备份此窗口Cookie，无需还原")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== TAG ROUTES ====================

pub async fn tag_list(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Vec<WindowTag>>> {
    match st.db.list_tags(&auth.user.team_id) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn tag_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TagAddReq>,
) -> Json<ApiResponse<WindowTag>> {
    match st.db.add_tag(&auth.user.team_id, &req.name, &req.color) {
        Ok(t) => Json(ApiResponse::ok(t)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn tag_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TagIdReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.delete_tag(&auth.user.team_id, &req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== GROUP TRANSFER & BATCH DELETE ====================

pub async fn group_transfer(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GroupTransferReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("group:edit") {
        return Json(ApiResponse::err("无修改分组权限"));
    }
    match st.db.transfer_group_owner(&auth.user, &req.group_id, &req.username) {
        Ok(_) => {
            st.db.record_user_action(
                &auth.user,
                "groups",
                "转移分组归属",
                &req.group_id,
                &format!("转移分组及窗口归属给 {}", req.username),
            );
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn group_delete_ids(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GroupIdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("group:delete") {
        return Json(ApiResponse::err("无删除分组权限"));
    }
    match st.db.batch_delete_groups(&auth.user.team_id, &req.ids) {
        Ok(deleted) => {
            st.db.record_user_action(
                &auth.user,
                "groups",
                "批量删除分组",
                "",
                &format!("批量删除 {} 个分组", deleted),
            );
            Json(ApiResponse::ok(json!({ "deleted": deleted })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}
