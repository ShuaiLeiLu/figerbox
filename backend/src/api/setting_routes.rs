use super::{auth_routes::AuthUser, AppState};
use crate::auth;
use crate::models::ApiResponse;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub show_on_bookmark_bar: bool,
    #[serde(default)]
    pub remark: String,
}

fn normalize_bookmark_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        let host = trimmed.split(['/', ':', '?', '#']).next().unwrap_or("");
        if host.contains('.') && !host.starts_with('.') && !host.ends_with('.') {
            format!("https://{trimmed}")
        } else {
            return None;
        }
    };
    let parsed = reqwest::Url::parse(&candidate).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return None;
    }
    Some(parsed.to_string())
}

fn normalize_bookmark_folder(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || matches!(
            lower.as_str(),
            "bookmarks bar" | "bookmarks" | "other bookmarks" | "mobile bookmarks"
        )
        || matches!(trimmed, "书签栏" | "收藏夹栏" | "其他书签" | "移动设备书签")
    {
        String::new()
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_bookmarks_list(items: Vec<BookmarkItem>) -> Vec<BookmarkItem> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen_urls = std::collections::HashSet::new();
    for item in items {
        let Some(url) = normalize_bookmark_url(&item.url) else {
            continue;
        };
        if !seen_urls.insert(url.clone()) {
            continue;
        }
        let title = item.title.trim();
        let title = if title.is_empty() {
            url.clone()
        } else {
            title.to_string()
        };
        let id = item.id.trim();
        let id = if id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            id.to_string()
        };
        out.push(BookmarkItem {
            id,
            title,
            url,
            folder: normalize_bookmark_folder(&item.folder),
            show_on_bookmark_bar: item.show_on_bookmark_bar,
            remark: item.remark.trim().to_string(),
        });
    }
    out
}

pub fn extract_bookmarks(settings: &Value) -> Vec<BookmarkItem> {
    let raw = settings
        .get("bookmarks")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let parsed: Vec<BookmarkItem> = serde_json::from_value(raw).unwrap_or_default();
    normalize_bookmarks_list(parsed)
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
    match st.db.try_scoped_setting(team, "extended_settings_json") {
        Ok(Some(raw)) => match serde_json::from_str::<serde_json::Map<String, Value>>(&raw) {
            Ok(saved) => merged.as_object_mut().expect("default settings object").extend(saved),
            Err(_) => return Json(ApiResponse::err("已保存的系统设置格式异常")),
        },
        Ok(None) => (),
        Err(_) => return Json(ApiResponse::err("无法读取系统设置，请重试")),
    }
    // Always reflect live token/port/auth state and normalized bookmarks
    if let Some(map) = merged.as_object_mut() {
        let normalized_bookmarks = extract_bookmarks(&Value::Object(map.clone()));
        map.insert("bookmarks".into(), json!(normalized_bookmarks));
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
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let Value::Object(mut patch) = payload else {
        return Json(ApiResponse::err("设置必须为对象"));
    };
    let mut legacy = Vec::new();
    if let Some(path) = patch.get("cacheDir").and_then(Value::as_str) {
        legacy.push(("cache_dir", path.to_owned()));
    }
    for (field, key) in [("batchOpenIntervalMs", "batch_open_interval_ms"), ("maxMemPercent", "max_mem_percent")] {
        if let Some(value) = patch.get(field).and_then(Value::as_u64) {
            legacy.push((key, value.to_string()));
        }
    }
    if let Some(value) = patch.get("perfGuardEnabled").and_then(Value::as_bool) {
        legacy.push(("perf_guard_enabled", if value { "1" } else { "0" }.into()));
    }
    if let Some(value) = patch.get("minFreeDiskGb").and_then(Value::as_f64) {
        legacy.push(("min_free_disk_gb", value.to_string()));
    }
    let auth_enabled = patch.remove("localApiAuthEnabled");
    if can_manage_local_api(&st, &auth) {
        if let Some(enabled) = auth_enabled.as_ref().and_then(Value::as_bool) {
            legacy.push(("local_api_auth_enabled", if enabled { "1" } else { "0" }.into()));
        }
    }
    if let Some(raw_bookmarks) = patch.get("bookmarks").cloned() {
        let parsed: Vec<BookmarkItem> = match serde_json::from_value(raw_bookmarks) {
            Ok(list) => list,
            Err(_) => return Json(ApiResponse::err("收藏夹书签格式异常")),
        };
        patch.insert("bookmarks".into(), json!(normalize_bookmarks_list(parsed)));
    }
    patch.remove("localApiToken");
    patch.remove("localApiPort");
    let defaults = default_extended_settings(&st, team);
    let mut current = match st.db.update_extended_settings(team, defaults, legacy, move |settings| {
        settings.extend(patch);
        Ok(())
    }) {
        Ok(settings) => settings,
        Err(_) => return Json(ApiResponse::err("无法保存系统设置，请重试")),
    };
    current["localApiPort"] = json!(st.server_port);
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
    #[serde(default)]
    pub show_on_bookmark_bar: bool,
}
fn default_merge() -> String { "merge".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBookmarksReq {
    pub bookmarks: Vec<BookmarkItem>,
    #[serde(default)]
    pub mode: Option<String>,
}

fn decode_basic_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

/// Parse standard Chrome exported Netscape HTML bookmarks (`<H3>` folders + `<A HREF="...">Title</A>`).
fn parse_chrome_bookmarks_html(html: &str, show_on_bookmark_bar: bool) -> Vec<BookmarkItem> {
    let mut items = Vec::new();
    let mut folder_stack: Vec<String> = Vec::new();
    let mut pending_folder: Option<String> = None;
    let lower = html.to_lowercase();
    let mut pos = 0usize;

    while pos < lower.len() {
        let Some(lt_rel) = lower[pos..].find('<') else {
            break;
        };
        let tag_start = pos + lt_rel;
        let Some(gt_rel) = lower[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + gt_rel;
        let tag_lower = lower[tag_start + 1..tag_end].trim();

        if tag_lower.starts_with("h3")
            && tag_lower
                .as_bytes()
                .get(2)
                .is_none_or(|b| b.is_ascii_whitespace())
        {
            if let Some(close_rel) = lower[tag_end + 1..].find("</h3>") {
                let raw_name = &html[tag_end + 1..tag_end + 1 + close_rel];
                let decoded = decode_basic_html_entities(raw_name.trim());
                pending_folder = Some(normalize_bookmark_folder(&decoded));
                pos = tag_end + 1 + close_rel + 5;
                continue;
            }
        } else if tag_lower == "dl" || tag_lower.starts_with("dl ") {
            if let Some(name) = pending_folder.take() {
                folder_stack.push(name);
            } else {
                folder_stack.push(String::new());
            }
        } else if tag_lower == "/dl" {
            folder_stack.pop();
            pending_folder = None;
        } else if tag_lower.starts_with("a ") {
            let tag_str = &html[tag_start..tag_end];
            let tag_str_lower = &lower[tag_start..tag_end];
            let mut href = String::new();
            if let Some(h_idx) = tag_str_lower.find("href=") {
                let after = &tag_str[h_idx + 5..];
                if let Some(rest) = after.strip_prefix('"') {
                    if let Some(end_q) = rest.find('"') {
                        href = decode_basic_html_entities(rest[..end_q].trim());
                    }
                } else if let Some(rest) = after.strip_prefix('\'') {
                    if let Some(end_q) = rest.find('\'') {
                        href = decode_basic_html_entities(rest[..end_q].trim());
                    }
                }
            }
            if let Some(close_rel) = lower[tag_end + 1..].find("</a>") {
                let title = decode_basic_html_entities(
                    html[tag_end + 1..tag_end + 1 + close_rel].trim(),
                );
                if let Some(normalized_url) = normalize_bookmark_url(&href) {
                    let current_folder = folder_stack
                        .iter()
                        .rev()
                        .find(|name| !name.is_empty())
                        .cloned()
                        .unwrap_or_default();
                    items.push(BookmarkItem {
                        id: uuid::Uuid::new_v4().to_string(),
                        title: if title.is_empty() {
                            normalized_url.clone()
                        } else {
                            title
                        },
                        url: normalized_url,
                        folder: current_folder,
                        show_on_bookmark_bar,
                        remark: String::new(),
                    });
                }
                pos = tag_end + 1 + close_rel + 4;
                continue;
            }
        }
        pos = tag_end + 1;
    }
    items
}

pub async fn configs_bookmarks_get(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let settings = match st.db.try_scoped_setting(team, "extended_settings_json") {
        Ok(Some(raw)) => match serde_json::from_str::<Value>(&raw) {
            Ok(val) => val,
            Err(_) => return Json(ApiResponse::err("已保存的收藏夹配置格式异常")),
        },
        Ok(None) => json!({}),
        Err(_) => return Json(ApiResponse::err("无法读取收藏夹，请重试")),
    };
    let mode = if settings["bookmarksMode"].as_str() == Some("replace") {
        "replace"
    } else {
        "merge"
    };
    let bookmarks = extract_bookmarks(&settings);
    Json(ApiResponse::ok(json!({
        "mode": mode,
        "count": bookmarks.len(),
        "bookmarks": bookmarks
    })))
}

pub async fn configs_bookmarks_save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SaveBookmarksReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("setting:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无修改收藏夹权限，联系主账号授权！"));
    }
    for item in &req.bookmarks {
        if normalize_bookmark_url(&item.url).is_none() {
            return Json(ApiResponse::err(format!(
                "网址格式无效（仅支持 http/https）：{}",
                item.url
            )));
        }
    }
    let normalized = normalize_bookmarks_list(req.bookmarks);
    let mode_override = req.mode.map(|m| if m == "replace" { "replace" } else { "merge" });
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let defaults = default_extended_settings(&st, team);
    let saved_items = normalized.clone();
    let current = match st.db.update_extended_settings(team, defaults, vec![], move |settings| {
        if let Some(mode) = mode_override {
            settings.insert("bookmarksMode".into(), json!(mode));
        }
        settings.insert("bookmarks".into(), json!(saved_items));
        Ok(())
    }) {
        Ok(settings) => settings,
        Err(_) => return Json(ApiResponse::err("无法保存收藏夹，请重试")),
    };
    let mode = if current["bookmarksMode"].as_str() == Some("replace") {
        "replace"
    } else {
        "merge"
    };
    let final_list = extract_bookmarks(&current);
    st.db.record_user_action(
        &auth.user,
        "setting",
        "更新共享收藏夹",
        "",
        &format!("保存 {} 条共享收藏夹网站（模式: {}）", final_list.len(), mode),
    );
    Json(ApiResponse::ok(json!({
        "mode": mode,
        "count": final_list.len(),
        "bookmarks": final_list
    })))
}

pub async fn configs_import_bookmarks(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ImportBookmarksReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("setting:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无修改系统设置权限"));
    }
    let parsed = parse_chrome_bookmarks_html(&req.html, req.show_on_bookmark_bar);
    if parsed.is_empty() {
        return Json(ApiResponse::err("未在 HTML 文件中识别到有效 Chrome 书签"));
    }

    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let mode = if req.mode == "replace" { "replace" } else { "merge" };
    let defaults = default_extended_settings(&st, team);
    let current = match st.db.update_extended_settings(team, defaults, vec![], move |settings| {
        let mut list: Vec<BookmarkItem> = if mode == "merge" {
            let existing: Vec<BookmarkItem> = serde_json::from_value(settings["bookmarks"].clone())?;
            normalize_bookmarks_list(existing)
        } else {
            Vec::new()
        };
        for bookmark in parsed {
            if !list.iter().any(|existing| existing.url == bookmark.url) {
                list.push(bookmark);
            }
        }
        settings.insert("bookmarksMode".into(), json!(mode));
        settings.insert("bookmarks".into(), json!(list));
        Ok(())
    }) {
        Ok(settings) => settings,
        Err(_) => return Json(ApiResponse::err("无法保存书签，请检查现有书签资料后重试")),
    };
    let final_list = extract_bookmarks(&current);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chrome_bookmarks_html_with_folders_and_default_bar_visibility() {
        let html = r#"
<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p>
  <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">书签栏</H3>
  <DL><p>
    <DT><A HREF="https://ads.google.com/?a=1&amp;b=2">Google Ads</A>
    <DT><H3>广告平台</H3>
    <DL><p>
      <DT><A HREF="https://business.facebook.com/">Meta Business</A>
    </DL><p>
  </DL><p>
</DL><p>
"#;
        let items = parse_chrome_bookmarks_html(html, false);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Google Ads");
        assert_eq!(items[0].url, "https://ads.google.com/?a=1&b=2");
        assert_eq!(items[0].folder, "");
        assert!(!items[0].show_on_bookmark_bar);
        assert!(!items[0].id.is_empty());

        assert_eq!(items[1].title, "Meta Business");
        assert_eq!(items[1].url, "https://business.facebook.com/");
        assert_eq!(items[1].folder, "广告平台");
        assert!(!items[1].show_on_bookmark_bar);
    }

    #[test]
    fn normalizes_bookmarks_and_rejects_non_http_urls() {
        let items = normalize_bookmarks_list(vec![
            BookmarkItem {
                id: String::new(),
                title: "  Gmail  ".into(),
                url: "mail.google.com".into(),
                folder: "书签栏".into(),
                show_on_bookmark_bar: false,
                remark: " 常用 ".into(),
            },
            BookmarkItem {
                id: String::new(),
                title: "XSS".into(),
                url: "javascript:alert(1)".into(),
                folder: String::new(),
                show_on_bookmark_bar: true,
                remark: String::new(),
            },
        ]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://mail.google.com/");
        assert_eq!(items[0].title, "Gmail");
        assert_eq!(items[0].folder, "");
        assert_eq!(items[0].remark, "常用");
        assert!(!items[0].show_on_bookmark_bar);
        assert!(!items[0].id.is_empty());
    }
}
