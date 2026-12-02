use super::{auth_routes::AuthUser, AppState};
use crate::auth;
use crate::models::ApiResponse;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoFillCredential {
    pub id: String,
    pub url: String,
    pub username: String,
    pub password: String,
}

fn default_extended_settings(st: &AppState, team: Option<&str>) -> Value {
    let base = st.db.get_scoped_app_settings(team, &st.default_cache_dir, "");
    let (token, auth_enabled) = if team.is_some() {
        (String::new(), false)
    } else {
        let token = st.db.get_setting("local_api_token").filter(|s| !s.is_empty()).unwrap_or_else(|| {
            let token = auth::generate_token()[..32].to_string();
            let _ = st.db.set_setting("local_api_token", &token);
            token
        });
        let enabled = st.db.get_setting("local_api_auth_enabled").as_deref() == Some("1");
        (token, enabled)
    };

    json!({
        "openAtLogin": false,
        "softwareLaunch": "normal",
        "closeAction": "exit",
        "badgeMode": "seq",
        "browserOpenForm": "remember",
        "pageZoom": 100,
        "cacheDir": base.cache_dir,
        "autoDeleteCacheDays": 0,
        "downloadDir": "",
        "downloadMode": "per_window",
        "promptForDownload": false,
        "batchOpenIntervalMs": base.batch_open_interval_ms,
        "perfGuardEnabled": base.perf_guard_enabled,
        "maxMemPercent": base.max_mem_percent,
        "minFreeDiskGb": base.min_free_disk_gb,
        "processProtectMinutes": 0,
        "autoPasteDelayMs": 80,
        "sysProxyMode": "auto",
        "sysProxyPort": 0,
        "extractWaitingMs": 2000,
        "localApiPort": st.server_port,
        "localApiAuthEnabled": auth_enabled,
        "localApiToken": token,
        "defaultWindowPrefs": {
            "stopWhileNetError": false,
            "stopWhileIpChange": false,
            "stopWhileCountryChange": false,
            "clearCacheFilesBeforeLaunch": false,
            "muteAudio": false,
            "disableNotifications": false,
            "disableGpu": false,
            "defaultOs": "Windows",
            "defaultResolution": "1920x1080",
            "defaultWebRTC": "3",
            "defaultCanvas": "0",
            "defaultWebGL": "0",
            "defaultAudio": "0"
        },
        "bookmarksMode": "merge",
        "bookmarks": [],
        "autoFillCredentials": [],
        "proxyBlacklist": "",
        "staticNoProxyRules": []
    })
}

pub async fn configs_extended_get(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let mut merged = default_extended_settings(&st, team);
    if let Some(raw) = st.db.get_scoped_setting(team, "extended_settings_json") {
        if let Ok(Value::Object(saved_map)) = serde_json::from_str::<Value>(&raw) {
            if let Some(base_map) = merged.as_object_mut() {
                for (k, v) in saved_map {
                    base_map.insert(k, v);
                }
            }
        }
    }
    // Always reflect live token/port/auth state
    if let Some(map) = merged.as_object_mut() {
        map.insert("localApiPort".into(), json!(st.server_port));
        let auth_on = team.is_none() && st
            .db
            .get_setting("local_api_auth_enabled")
            .map(|v| v == "1")
            .unwrap_or(false);
        map.insert("localApiAuthEnabled".into(), json!(auth_on));
        map.insert("localApiToken".into(), json!(visible_local_api_token(&st, &auth)));
    }
    Json(ApiResponse::ok(merged))
}

fn can_manage_local_api(st: &AppState, auth: &AuthUser) -> bool {
    !crate::is_production() && !auth.is_api_key() && auth.user.user_type == 1 &&
        st.db.get_primary_owner().ok().flatten().is_some_and(|owner| owner.id == auth.user.id)
}

fn visible_local_api_token(st: &AppState, auth: &AuthUser) -> String {
    if can_manage_local_api(st, auth) {
        return st.db.get_setting("local_api_token").unwrap_or_default();
    }
    String::new()
}

pub async fn configs_extended_save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<Value>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("setting:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无修改系统设置权限，联系主账号授权！"));
    }
    // Merge with existing so partial saves never wipe sibling sections (e.g. bookmarks)
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let mut current = default_extended_settings(&st, team);
    if let Some(raw) = st.db.get_scoped_setting(team, "extended_settings_json") {
        if let Ok(Value::Object(saved_map)) = serde_json::from_str::<Value>(&raw) {
            if let Some(base_map) = current.as_object_mut() {
                for (k, v) in saved_map {
                    base_map.insert(k, v);
                }
            }
        }
    }
    if let (Some(curr_map), Some(new_map)) = (current.as_object_mut(), payload.as_object()) {
        for (k, v) in new_map {
            if matches!(k.as_str(), "localApiToken" | "localApiPort" | "localApiAuthEnabled") {
                continue; // Token only mutated via reset endpoint
            }
            curr_map.insert(k.clone(), v.clone());
        }
    }

    // Sync core legacy settings keys used by launcher & perf guard
    if let Some(v) = current.get("cacheDir").and_then(|x| x.as_str()) {
        let _ = st.db.set_scoped_setting(team, "cache_dir", v);
    }
    if let Some(v) = current.get("batchOpenIntervalMs").and_then(|x| x.as_u64()) {
        let _ = st.db.set_scoped_setting(team, "batch_open_interval_ms", &v.to_string());
    }
    if let Some(v) = current.get("perfGuardEnabled").and_then(|x| x.as_bool()) {
        let _ = st.db.set_scoped_setting(team, "perf_guard_enabled", if v { "1" } else { "0" });
    }
    if let Some(v) = current.get("maxMemPercent").and_then(|x| x.as_u64()) {
        let _ = st.db.set_scoped_setting(team, "max_mem_percent", &v.to_string());
    }
    if let Some(v) = current.get("minFreeDiskGb").and_then(|x| x.as_f64()) {
        let _ = st.db.set_scoped_setting(team, "min_free_disk_gb", &v.to_string());
    }
    if can_manage_local_api(&st, &auth) {
        if let Some(enabled) = payload.get("localApiAuthEnabled").and_then(Value::as_bool) {
            if let Err(err) = st.db.set_setting("local_api_auth_enabled", if enabled { "1" } else { "0" }) {
                return Json(ApiResponse::err(err.to_string()));
            }
        }
    }
    if let Some(map) = current.as_object_mut() {
        map.remove("localApiToken");
        map.remove("localApiAuthEnabled");
    }

    let serialized = serde_json::to_string(&current).unwrap_or_else(|_| "{}".into());
    if let Err(e) = st.db.set_scoped_setting(team, "extended_settings_json", &serialized) {
        return Json(ApiResponse::err(e.to_string()));
    }
    st.db
        .record_user_action(&auth.user, "setting", "保存系统设置", "", "更新系统全局设置");
    current["localApiAuthEnabled"] = json!(team.is_none() && st.db.get_setting("local_api_auth_enabled").as_deref() == Some("1"));
    current["localApiToken"] = json!(visible_local_api_token(&st, &auth));
    Json(ApiResponse::ok(current))
}

pub async fn configs_reset_api_token(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    if !can_manage_local_api(&st, &auth) {
        return Json(ApiResponse::err("无重置 Local API Token 权限"));
    }
    let new_token = auth::generate_token()[..32].to_string();
    if let Err(e) = st.db.set_setting("local_api_token", &new_token) {
        return Json(ApiResponse::err(e.to_string()));
    }
    st.db
        .record_user_action(&auth.user, "setting", "重置API Token", "", "重置 Local API 鉴权 Token");
    Json(ApiResponse::ok(json!({ "localApiToken": new_token })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBookmarksReq {
    pub html: String,
    #[serde(default = "default_merge")]
    pub mode: String,
}
fn default_merge() -> String { "merge".into() }

/// Parse standard Chrome exported Netscape HTML bookmarks (`<A HREF="...">Title</A>`).
fn parse_chrome_bookmarks_html(html: &str) -> Vec<BookmarkItem> {
    let mut items = Vec::new();
    let lower = html.to_lowercase();
    let mut pos = 0usize;
    while let Some(a_rel) = lower[pos..].find("<a ") {
        let a_start = pos + a_rel;
        let Some(tag_end_rel) = lower[a_start..].find('>') else {
            break;
        };
        let tag_end = a_start + tag_end_rel;
        let tag_str = &html[a_start..tag_end];
        let tag_lower = &lower[a_start..tag_end];

        let mut href = String::new();
        if let Some(h_idx) = tag_lower.find("href=") {
            let after = &tag_str[h_idx + 5..];
            if let Some(rest) = after.strip_prefix('"') {
                if let Some(end_q) = rest.find('"') {
                    href = rest[..end_q].trim().to_string();
                }
            } else if let Some(rest) = after.strip_prefix('\'') {
                if let Some(end_q) = rest.find('\'') {
                    href = rest[..end_q].trim().to_string();
                }
            }
        }

        let Some(close_rel) = lower[tag_end + 1..].find("</a>") else {
            pos = tag_end + 1;
            continue;
        };
        let title = html[tag_end + 1..tag_end + 1 + close_rel].trim().to_string();
        if (href.starts_with("http://") || href.starts_with("https://")) && !title.is_empty() {
            items.push(BookmarkItem {
                title,
                url: href,
                folder: "书签栏".into(),
            });
        }
        pos = tag_end + 1 + close_rel + 4;
    }
    items
}

pub async fn configs_import_bookmarks(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ImportBookmarksReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("setting:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无修改系统设置权限"));
    }
    let parsed = parse_chrome_bookmarks_html(&req.html);
    if parsed.is_empty() {
        return Json(ApiResponse::err("未在 HTML 文件中识别到有效 Chrome 书签"));
    }

    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let mut current = default_extended_settings(&st, team);
    if let Some(raw) = st.db.get_scoped_setting(team, "extended_settings_json") {
        if let Ok(Value::Object(saved_map)) = serde_json::from_str::<Value>(&raw) {
            if let Some(base_map) = current.as_object_mut() {
                for (k, v) in saved_map {
                    base_map.insert(k, v);
                }
            }
        }
    }

    let mode = if req.mode == "replace" { "replace" } else { "merge" };
    let mut final_list: Vec<BookmarkItem> = if mode == "merge" {
        serde_json::from_value(current.get("bookmarks").cloned().unwrap_or(json!([])))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    for bm in parsed {
        if !final_list.iter().any(|x| x.url == bm.url) {
            final_list.push(bm);
        }
    }

    if let Some(map) = current.as_object_mut() {
        map.insert("bookmarksMode".into(), json!(mode));
        map.insert("bookmarks".into(), json!(final_list));
    }
    let serialized = serde_json::to_string(&current).unwrap_or_else(|_| "{}".into());
    let _ = st.db.set_scoped_setting(team, "extended_settings_json", &serialized);
    st.db.record_user_action(
        &auth.user,
        "setting",
        "导入Chrome书签",
        "",
        &format!("导入 {} 条 Chrome 书签（模式: {}）", final_list.len(), mode),
    );
    Json(ApiResponse::ok(json!({
        "mode": mode,
        "count": final_list.len(),
        "bookmarks": final_list
    })))
}
