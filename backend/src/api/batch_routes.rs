use super::{api_error, auth_routes::AuthUser, ApiError, AppState};
use crate::db::{LocalProfilePatch, LocalProfileProxyPatch, OrdinaryCloneError};
use crate::fingerprint::{generate_coherent_fingerprint, NoiseMode};
use crate::models::{ApiResponse, BrowserFingerPrint, BrowserProfile, WindowTag};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Deserializer};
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
    #[serde(default)]
    pub proxy_id: String,
    #[serde(default)]
    pub ordinary_window: bool,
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
#[serde(deny_unknown_fields)]
pub(super) struct CloneOrdinaryReq {
    id: String,
    count: i64,
}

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
    #[serde(default)]
    pub ordinary_window: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OrdinaryImportRow {
    id: Option<Value>,
    name: Option<String>,
    group_id: Option<String>,
    platform: Option<String>,
    url: Option<String>,
    tags: Option<String>,
    remark: Option<String>,
    #[serde(default, deserialize_with = "import_integer")]
    proxy_method: Option<i64>,
    proxy_id: Option<String>,
    proxy_type: Option<String>,
    host: Option<String>,
    #[serde(default, deserialize_with = "import_integer")]
    port: Option<i64>,
    proxy_user_name: Option<String>,
    proxy_password: Option<String>,
    #[serde(default, deserialize_with = "import_bool")]
    enable_socks5_udp: Option<bool>,
}

fn import_skip(text: &str) -> bool {
    text.is_empty() || text.eq_ignore_ascii_case("skip")
}

fn import_integer<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::String(text) if import_skip(text.trim()) => Ok(None),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(serde::de::Error::custom),
        Value::Number(number) => number
            .as_i64()
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("代理设置需要整数")),
        _ => Err(serde::de::Error::custom("代理设置需要整数")),
    }
}

fn import_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::Bool(flag) => Ok(Some(flag)),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "" | "skip" => Ok(None),
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            _ => Err(serde::de::Error::custom("代理 UDP 设置需要布尔值")),
        },
        _ => Err(serde::de::Error::custom("代理 UDP 设置需要布尔值")),
    }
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
        &req.proxy_id,
        req.ordinary_window,
    ) {
        Ok(list) => {
            st.db.record_user_action(
                &auth.user,
                "browsers",
                "批量创建窗口",
                "",
                &format!("批量创建 {} 个窗口（前缀: {}）", list.len(), req.name_prefix),
            );
            if req.ordinary_window {
                let created: Vec<_> = list.iter().map(|profile| json!({
                    "id": profile.id,
                    "seq": profile.seq,
                    "name": profile.name,
                    "groupId": profile.group_id,
                    "groupName": profile.group_name,
                    "remark": profile.remark,
                    "tags": profile.tags,
                    "platform": profile.platform,
                    "url": profile.url,
                    "createdTime": profile.created_time,
                })).collect();
                Json(ApiResponse::ok(json!({ "count": created.len(), "list": created })))
            } else {
                Json(ApiResponse::ok(json!({ "count": list.len(), "list": list })))
            }
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn browser_batch_add_ordinary(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(mut req): Json<BatchAddReq>,
) -> Json<ApiResponse<Value>> {
    req.ordinary_window = true;
    browser_batch_add(State(st), auth, Json(req)).await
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

pub(super) async fn browser_clone_ordinary(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CloneOrdinaryReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    if !auth.has_perm("browser:create:single") {
        return Err(api_error(StatusCode::FORBIDDEN, "无创建窗口权限"));
    }
    if !super::valid_native_profile_id(&req.id) || !(1..=100).contains(&req.count) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "窗口 ID 无效或克隆数量不在 1 - 100 范围内",
        ));
    }
    let list = st
        .db
        .clone_ordinary_profiles(&auth.user, &req.id, req.count)
        .map_err(|error| match error.downcast_ref::<OrdinaryCloneError>() {
            Some(error @ OrdinaryCloneError::Inaccessible) => {
                api_error(StatusCode::NOT_FOUND, error.to_string())
            }
            Some(error @ OrdinaryCloneError::Quota) => {
                api_error(StatusCode::FORBIDDEN, error.to_string())
            }
            Some(error) => api_error(StatusCode::CONFLICT, error.to_string()),
            None => api_error(StatusCode::INTERNAL_SERVER_ERROR, "普通窗口克隆失败"),
        })?;
    st.db.record_user_action(
        &auth.user,
        "browsers",
        "克隆普通窗口",
        &req.id,
        &format!("克隆 {} 个普通窗口", list.len()),
    );
    Ok(Json(ApiResponse::ok(json!({ "count": list.len(), "list": list }))))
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
        Ok(0) if !req.ids.is_empty() => Json(ApiResponse::err("无权编辑所选窗口")),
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
        Ok(0) if !req.ids.is_empty() => Json(ApiResponse::err("无权编辑所选窗口")),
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
        Ok(0) if !req.ids.is_empty() => Json(ApiResponse::err("无权编辑所选窗口")),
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

    let mut used_sigs = if req.ordinary_window {
        std::collections::HashMap::new()
    } else {
        st.db.load_team_hardware_signatures(&auth.user, None)
    };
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
            if id.is_empty() || !st.db.can_edit_profile(&auth.user, id).unwrap_or(false) {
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
            if req.ordinary_window {
                if let Some(v) = str_field(row, "groupId") { p.group_id = v; }
            }
            if !req.ordinary_window {
                if let Some(v) = str_field(row, "username") { p.username = v; }
                if let Some(v) = str_field(row, "password") { p.password = v; }
                if let Some(v) = str_field(row, "faSecretKey") { p.fa_secret_key = v; }
                if let Some(v) = str_field(row, "cookie") { p.cookie = v; }
            }
            if let Some(v) = str_field(row, "tags") { p.tags = v; }
            if let Some(v) = str_field(row, "proxyType") { if !v.is_empty() { p.proxy_type = v; } }
            if let Some(v) = str_field(row, "host") { p.host = v; }
            if let Some(port) = row.get("port").and_then(|v| v.as_i64()) { p.port = port; }
            if let Some(v) = str_field(row, "proxyUserName") { p.proxy_user_name = v; }
            if let Some(v) = str_field(row, "proxyPassword") { p.proxy_password = v; }
            if st.db.save_profile(&p, &auth.user).is_ok() { success += 1; } else { failed += 1; }
        } else {
            let legacy_value = |key| {
                if req.ordinary_window {
                    String::new()
                } else {
                    str_field(row, key).unwrap_or_default()
                }
            };
            let fp = if req.ordinary_window {
                BrowserFingerPrint::ordinary_window()
            } else {
                let os = str_field(row, "osName").filter(|s| !s.is_empty());
                generate_coherent_fingerprint(
                    Some(os.as_deref().unwrap_or("Windows")),
                    NoiseMode::Isolation,
                    Some(&mut used_sigs),
                )
            };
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
                username: legacy_value("username"),
                password: legacy_value("password"),
                fa_secret_key: legacy_value("faSecretKey"),
                allow_multi_open: true,
                cookie: legacy_value("cookie"),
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
            match st.db.create_profile(&p, &auth.user, None) {
                Ok(saved) => {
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

pub async fn browser_import_ordinary(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ImportRowsReq>,
) -> Json<ApiResponse<Value>> {
    let (permission, denied) = if req.update_mode {
        ("browser:update:single", "无修改窗口权限")
    } else {
        ("browser:create:single", "无创建窗口权限")
    };
    if !auth.has_perm(permission) {
        return Json(ApiResponse::err(denied));
    }
    if req.rows.len() > 1000 {
        return Json(ApiResponse::err("单个文件导入窗口个数不要大于 1000 个"));
    }
    if !req.update_mode {
        if let Err(error) = st.db.check_user_browser_quota(&auth.user, req.rows.len() as i64) {
            return Json(ApiResponse::err(error.to_string()));
        }
    }

    let total = req.rows.len();
    let mut success = 0;
    let mut created_ids = Vec::new();
    for row in req.rows {
        let Some((id, patch, proxy)) = ordinary_import_patch(row, req.update_mode) else {
            continue;
        };
        let proxy = (!proxy.is_empty()).then_some(proxy);
        if let Ok(saved) = st.db.save_csv_profile(&auth.user, id, patch, proxy) {
            success += 1;
            if !req.update_mode {
                created_ids.push(saved.id);
            }
        }
    }
    let failed = total - success;
    st.db.record_user_action(
        &auth.user,
        "browsers",
        if req.update_mode { "批量更新窗口" } else { "批量导入窗口" },
        "",
        &format!("成功 {success} 条，失败 {failed} 条"),
    );
    Json(ApiResponse::ok(json!({ "success": success, "failed": failed, "createdIds": created_ids })))
}

fn ordinary_import_patch(
    value: Value,
    update: bool,
) -> Option<(Option<String>, LocalProfilePatch, LocalProfileProxyPatch)> {
    use super::local_profile::{browser_urls, optional_text, persisted_url, platform_is_address};

    let row: OrdinaryImportRow = serde_json::from_value(value).ok()?;
    let trim = |value: Option<String>| {
        value
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.eq_ignore_ascii_case("skip"))
    };
    let text =
        |value, limit, multiline| optional_text(trim(value), "CSV 字段", limit, multiline).ok();
    let id = if update {
        let id = row.id.as_ref()?.as_str()?.trim();
        Some(super::valid_native_profile_id(id).then(|| id.to_owned())?)
    } else {
        None
    };
    let group_id = trim(row.group_id);
    let proxy_id = trim(row.proxy_id);
    if [group_id.as_deref(), proxy_id.as_deref()]
        .into_iter()
        .flatten()
        .any(|id| !id.is_empty() && !super::valid_native_profile_id(id))
        || row.proxy_method.is_some_and(|method| !matches!(method, 2 | 3))
        || row.port.is_some_and(|port| !(0..=65535).contains(&port))
    {
        return None;
    }
    let mut name = text(row.name, 256, false)?.filter(|name| !name.is_empty());
    if !update && name.is_none() {
        name = Some("导入窗口".into());
    }
    let mut platform = text(row.platform, 512, false)?;
    if let Some(address) = platform.as_mut().filter(|value| platform_is_address(value)) {
        *address = persisted_url(address)?;
    }
    let url = trim(row.url)
        .map(|url| {
            browser_urls(
                url.split([',', '\r', '\n'])
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect(),
            )
        })
        .transpose()
        .ok()?;
    let patch = LocalProfilePatch {
        name,
        platform,
        url,
        group_id,
        tags: text(row.tags, 4096, false)?,
        remark: text(row.remark, 4096, true)?,
    };
    let proxy = LocalProfileProxyPatch {
        method: row.proxy_method,
        id: proxy_id,
        kind: text(row.proxy_type, 20, false)?
            .filter(|kind| !kind.is_empty())
            .map(|kind| kind.to_ascii_lowercase()),
        host: text(row.host, 255, false)?,
        port: row.port,
        username: text(row.proxy_user_name, 1024, false)?,
        password: text(row.proxy_password, 1024, false)?,
        udp: row.enable_socks5_udp,
    };
    Some((id, patch, proxy))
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
    match st.db.batch_delete_groups(&auth.user, &req.ids) {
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
