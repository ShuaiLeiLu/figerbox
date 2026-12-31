pub mod auth_routes;
pub mod batch_routes;
mod desktop_bridge;
pub mod extension_routes;
pub mod feedback_routes;
pub mod logs_routes;
mod local_profile;
pub mod recycle_routes;
pub mod setting_routes;
pub mod step6_routes;
pub mod v2_routes;

use auth_routes::{AuthRejection, AuthUser};
use desktop_bridge::{api_error, ApiError, Command, DesktopBridge};
use crate::browser::{
    cdp, BrowserManager, NativeSessionWindow, NativeStateWriteFailed, RunningBrowser,
    WindowBoundsRequest,
};
use crate::db::Database;
use crate::fingerprint::{
    build_chromium_args_str, build_profile_preferences_patch, generate_coherent_fingerprint,
    generate_random_fingerprint, validate_fingerprint_compatibility, NoiseMode,
};
use crate::kernel::KernelManager;
use crate::models::*;
use crate::proxy::{check_proxy_and_geo, ProxyConfig};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{sse::{Event, KeepAlive, Sse}, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Database>,
    pub browser: BrowserManager,
    pub desktop: DesktopBridge,
    pub kernel: KernelManager,
    pub sse_tx: broadcast::Sender<SseMessage>,
    pub data_dir: std::path::PathBuf,
    pub default_cache_dir: String,
    pub server_port: u16,
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let router = Router::new()
        // Public Health & Auth
        .route("/health", get(health).post(health))
        .route("/auth/login", post(auth_routes::auth_login))
        .route("/auth/register", post(auth_routes::auth_register))
        .route("/auth/me", get(auth_routes::auth_me).post(auth_routes::auth_me))
        .route("/auth/logout", post(auth_routes::auth_logout))
        .route("/auth/change-password", post(auth_routes::auth_change_password))
        // Team: Employees & Roles (1:1 BitBrowser 员工管理 / 角色管理)
        .route("/user/list", post(auth_routes::user_list))
        .route("/user/add", post(auth_routes::user_add))
        .route("/user/edit", post(auth_routes::user_edit))
        .route("/user/delete", post(auth_routes::user_delete))
        .route("/user/toggle-status", post(auth_routes::user_toggle_status))
        .route("/user/reset-password", post(auth_routes::user_reset_password))
        .route("/role/list", post(auth_routes::role_list).get(auth_routes::role_list))
        .route("/role/add", post(auth_routes::role_add))
        .route("/role/edit", post(auth_routes::role_edit))
        .route("/role/delete", post(auth_routes::role_delete))
        // Profile Sharing & Transfer
        .route("/browser/share", post(auth_routes::browser_share_add))
        .route("/browser/share/list", post(auth_routes::browser_share_list))
        .route("/browser/share/remove", post(auth_routes::browser_share_remove))
        .route("/browser/transfer", post(auth_routes::browser_transfer))
        .route("/browser/gift", post(auth_routes::browser_gift))
        // SSE & Stats
        .route("/sse", get(sse_handler))
        .route("/stats", get(get_stats))
        // Browser Window CRUD & Lifecycle (1:1 BitBrowser local API)
        .route("/browser/list", post(browser_list))
        .route("/browser/detail", post(browser_detail))
        .route("/browser/add", post(browser_save))
        .route("/browser/update", post(browser_save))
        .route("/browser/update/ordinary", post(browser_save_ordinary))
        .route(
            "/browser/local-profile/save",
            post(local_profile::save).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .route("/browser/delete", post(browser_delete))
        .route("/browser/delete/ids", post(browser_delete_ids))
        .route("/browser/delete/plan", post(browser_delete_plan))
        .route("/browser/delete/commit", post(browser_delete_commit))
        .route("/browser/recycle", post(recycle_routes::browser_move_to_recycle))
        .route("/browser/recycle/scoped", post(recycle_routes::browser_move_to_recycle))
        .route("/recycle/list", post(recycle_routes::recycle_list))
        .route("/recycle/recover", post(recycle_routes::recycle_recover))
        .route("/recycle/recover/scoped", post(recycle_routes::recycle_recover))
        .route("/recycle/recover/all", post(recycle_routes::recycle_recover_all))
        .route("/recycle/recover/all/scoped", post(recycle_routes::recycle_recover_all))
        .route("/recycle/delete", post(recycle_routes::recycle_delete))
        .route("/recycle/delete/all", post(recycle_routes::recycle_delete_all))
        .route("/recycle/delete/plan", post(recycle_routes::recycle_delete_plan))
        .route("/recycle/delete/commit", post(recycle_routes::recycle_delete_commit))
        .route("/logs/list", post(logs_routes::logs_list))
        .route("/logs/delete", post(logs_routes::logs_delete))
        .route("/logs/mask", post(logs_routes::logs_mask))
        // Extensions Center (1:1 BitBrowser)
        .route("/extension/list", post(extension_routes::extension_list))
        .route("/extension/add", post(extension_routes::extension_add))
        .route("/extension/toggle", post(extension_routes::extension_toggle))
        .route("/extension/settings", post(extension_routes::extension_settings))
        .route("/extension/delete", post(extension_routes::extension_delete))
        .route("/extension/for-profile", post(extension_routes::extension_for_profile))
        .route("/extension/for-profile/package", post(extension_routes::extension_package_for_profile))
        .route("/extension/package", post(extension_routes::extension_package))
        .route("/browser/cookies/clear-batch", post(recycle_routes::browser_cookies_clear_batch))
        .route("/browser/cookies/clear-plan", post(recycle_routes::browser_cookies_clear_plan))
        // Batch Operations, Clone, Import/Export, Favorites, Tags, Cookie Backup (1:1 BitBrowser)
        .route("/browser/batch-add", post(batch_routes::browser_batch_add))
        .route("/browser/batch-add/ordinary", post(batch_routes::browser_batch_add_ordinary))
        .route("/browser/clone", post(batch_routes::browser_clone))
        .route("/browser/clone/ordinary", post(batch_routes::browser_clone_ordinary))
        .route("/browser/favorite", post(batch_routes::browser_favorite))
        .route("/browser/favorite/scoped", post(batch_routes::browser_favorite))
        .route("/browser/batch-sort", post(batch_routes::browser_batch_sort))
        .route("/browser/remark/batch", post(batch_routes::browser_batch_remark_mode))
        .route("/browser/remark/batch/scoped", post(batch_routes::browser_batch_remark_mode))
        .route("/browser/batch-config", post(batch_routes::browser_batch_config))
        .route("/browser/export", post(batch_routes::browser_export))
        .route("/browser/import", post(batch_routes::browser_import))
        .route("/browser/import/ordinary", post(batch_routes::browser_import_ordinary))
        .route("/browser/cookies/export", post(batch_routes::browser_cookies_export))
        .route("/browser/cookies/import-batch", post(batch_routes::browser_cookies_import_batch))
        .route("/browser/cookies/backup", post(batch_routes::browser_cookies_backup))
        .route("/browser/cookies/restore", post(batch_routes::browser_cookies_restore))
        .route("/tag/list", post(batch_routes::tag_list).get(batch_routes::tag_list))
        .route("/tag/add", post(batch_routes::tag_add))
        .route("/tag/delete", post(batch_routes::tag_delete))
        .route("/group/transfer", post(batch_routes::group_transfer))
        .route("/group/delete/ids", post(batch_routes::group_delete_ids))
        .route("/group/delete/ids/scoped", post(batch_routes::group_delete_ids))
        .route("/browser/open", post(browser_open))
        .route("/browser/batch-open", post(browser_batch_open))
        .route("/browser/stop-opening", post(browser_stop_opening))
        .route("/browser/close", post(browser_close))
        .route("/browser/close/all", post(browser_close_all))
        .route("/browser/bring-to-front", post(browser_bring_to_front))
        .route("/browser/opened/ids", post(browser_opened_ids).get(browser_opened_ids))
        .route("/browser/opened/list", post(browser_opened_list).get(browser_opened_list))
        // Host-agent Docker sync routes (Rust backend computes fingerprint args & persists state)
        .route("/browser/build-args", post(browser_build_args))
        .route("/browser/event/opening", post(browser_event_opening))
        .route("/browser/event/opened", post(browser_event_opened))
        .route("/browser/event/closed", post(browser_event_closed))
        .route("/browser/event/last-ip", post(browser_event_last_ip))
        .route("/browser/bounds/get", post(browser_bounds_get))
        .route("/browser/fingerprint/random", post(browser_fp_random))
        .route("/browser/group/update", post(browser_group_update))
        .route("/browser/group/update/scoped", post(browser_group_update))
        .route("/browser/proxy/update", post(browser_proxy_update))
        .route("/browser/remark/update", post(browser_remark_update))
        .route("/browser/remark/update/scoped", post(browser_remark_update))
        .route("/browser/cookies/get", post(browser_cookies_get))
        .route("/browser/cookies/set", post(browser_cookies_set))
        .route("/browser/cookies/clear", post(browser_cookies_clear))
        .route("/cache/clear", post(cache_clear))
        .route("/cache/clear/plan", post(cache_clear_plan))
        .route("/cache/clear/exceptExtensions", post(cache_clear_except_ext))
        // Group Management (1:1 BitBrowser local API)
        .route("/group/list", post(group_list))
        .route("/group/add", post(group_add))
        .route("/group/edit", post(group_edit))
        .route("/group/delete", post(group_delete))
        .route("/group/detail", post(group_detail))
        .route("/group/add/scoped", post(group_add))
        .route("/group/edit/scoped", post(group_edit))
        .route("/group/delete/scoped", post(group_delete))
        .route("/group/detail/scoped", post(group_detail))
        // Proxy IP Pool Management & Detection
        .route("/proxy/list", post(proxy_list))
        .route("/proxy/add", post(proxy_add))
        .route("/proxy/batch-add", post(proxy_batch_add))
        .route("/proxy/update", post(proxy_update))
        .route("/proxy/delete", post(proxy_delete))
        .route("/proxy/delete/ids", post(proxy_delete_ids))
        .route("/proxy/check", post(proxy_check_by_id))
        .route("/proxy/check-plan", post(proxy_check_plan))
        .route("/proxy/check-result", post(proxy_save_check_result))
        .route("/proxy/publish", post(step6_routes::proxy_publish))
        .route("/proxy/check-duplicate", post(step6_routes::proxy_check_duplicate))
        .route("/proxy/random-assign", post(step6_routes::proxy_random_assign))
        .route("/proxy/extract-api", post(step6_routes::proxy_extract_api))
        .route("/proxy/refresh-url", post(step6_routes::proxy_refresh_url))
        .route("/user/quota", post(step6_routes::user_set_quota))
        .route("/user/batch-status", post(step6_routes::user_batch_status))
        .route("/dashboard/overview", get(step6_routes::dashboard_overview).post(step6_routes::dashboard_overview))
        .route("/utils/totp", post(step6_routes::utils_generate_totp))
        .route("/browser/check-duplicate-username", post(step6_routes::browser_check_dup_username))
        .route("/browser/smart-search", post(step6_routes::browser_smart_search))
        .route("/todo/list", post(step6_routes::todo_list))
        .route("/todo/add", post(step6_routes::todo_add))
        .route("/todo/update", post(step6_routes::todo_update))
        .route("/todo/delete", post(step6_routes::todo_delete))
        // Step 10 (V2.0): Security/2FA, RPA Automation & Cross-Device Profile Sync
        .route("/auth/security", get(v2_routes::security_get).post(v2_routes::security_get))
        .route("/auth/security/update", post(v2_routes::security_update))
        .route("/auth/verify-password", post(v2_routes::verify_password_route))
        .route("/auth/2fa/setup", post(v2_routes::twofa_setup))
        .route("/auth/2fa/enable", post(v2_routes::twofa_enable))
        .route("/auth/2fa/disable", post(v2_routes::twofa_disable))
        .route("/rpa/list", post(v2_routes::rpa_list))
        .route("/rpa/manual/task", post(v2_routes::manual_rpa_task))
        .route("/rpa/manual/claim", post(v2_routes::manual_rpa_claim))
        .route("/rpa/manual/finish", post(v2_routes::manual_rpa_finish))
        .route("/rpa/save", post(v2_routes::rpa_save))
        .route("/rpa/status", post(v2_routes::rpa_status))
        .route("/rpa/delete", post(v2_routes::rpa_delete))
        .route("/rpa/log/add", post(v2_routes::rpa_log_add))
        .route("/rpa/logs", post(v2_routes::rpa_logs_list))
        .route("/sync/profile/push", post(v2_routes::sync_profile_push))
        .route("/sync/profile/plan", post(native_sync_plan))
        .route("/sync/profile/pull", post(v2_routes::sync_profile_pull))
        .route("/sync/profile/clear", post(v2_routes::sync_profile_clear))
        .route("/checkagent", post(check_agent))
        // Settings
        .route("/configs/all", get(configs_all).post(configs_all))
        .route("/configs/kernel-path", get(configs_kernel_path))
        .route("/configs/save", post(configs_save))
        .route("/configs/extended", get(setting_routes::configs_extended_get).post(setting_routes::configs_extended_get))
        .route("/configs/extended/save", post(setting_routes::configs_extended_save))
        .route("/configs/api-token/reset", post(setting_routes::configs_reset_api_token))
        .route("/configs/bookmarks", get(setting_routes::configs_bookmarks_get).post(setting_routes::configs_bookmarks_get))
        .route("/configs/bookmarks/save", post(setting_routes::configs_bookmarks_save))
        .route("/configs/bookmarks/import", post(setting_routes::configs_import_bookmarks))
        // User Feedback & GitHub Issue Sync (Phase 1 + Phase 2)
        .route("/feedback/config", get(feedback_routes::feedback_config_get).post(feedback_routes::feedback_config_get))
        .route("/feedback/config/save", post(feedback_routes::feedback_config_save))
        .route("/feedback/config/test", post(feedback_routes::feedback_config_test))
        .route("/feedback/upload", post(feedback_routes::feedback_upload_image))
        .route("/feedback/attachment/{id}", get(feedback_routes::feedback_get_attachment))
        .route("/feedback/submit", post(feedback_routes::feedback_submit))
        .route("/feedback/list", post(feedback_routes::feedback_list))
        .route("/feedback/retry", post(feedback_routes::feedback_retry))
        .route("/feedback/sync-states", post(feedback_routes::feedback_sync_states))
        .route("/webhook/github", post(feedback_routes::github_webhook));

    let native_windows_enabled = match std::env::var("BIT_NATIVE_WINDOW_PREVIEW") {
        Ok(value) => value == "1",
        Err(std::env::VarError::NotPresent) => true,
        Err(std::env::VarError::NotUnicode(_)) => false,
    };
    let router = if native_windows_enabled {
        router.route("/browser/open/plan", post(browser_open_plan))
            .route("/browser/open/authorize", post(authorize_native_open))
            .route(
                "/browser/batch-open/authorize",
                post(authorize_native_batch_open).layer(DefaultBodyLimit::max(1024 * 1024)),
            )
            .route("/browser/close/authorize", post(authorize_native_closes))
            .route("/browser/close/status", post(native_close_status))
            .route(
                "/browser/native-session/restore",
                post(restore_native_session).layer(DefaultBodyLimit::max(128 * 1024)),
            )
            .route("/browser/event/opened/native", post(native_window_opened))
    } else { router };
    let router = if crate::is_production() {
        router
    } else {
        router
            .route("/internal/desktop/commands", post(desktop_bridge::connect))
            .route("/internal/desktop/reply", post(desktop_bridge::reply))
            .route("/windowbounds", post(window_bounds))
            .route("/windowbounds/flexable", post(window_bounds_flexable))
            .route("/kernel/status", get(kernel_status))
            .route("/kernel/set-path", post(kernel_set_path))
            .route("/kernel/download", post(kernel_download))
    };
    router
        .layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        .layer(cors)
        .with_state(state)
}

async fn health(State(st): State<AppState>) -> (StatusCode, Json<ApiResponse<Value>>) {
    if let Err(error) = st.db.check_connection() {
        tracing::warn!(%error, "PostgreSQL health check failed");
        return (StatusCode::SERVICE_UNAVAILABLE, Json(ApiResponse::err("Database unavailable")));
    }
    (
        StatusCode::OK,
        Json(ApiResponse::ok(json!({
            "status": "ok",
            "service": "bitbrowser-lite-rust",
            "capabilities": { "deletedProfileIds": true },
            "msg": "the server is running good"
        }))),
    )
}

async fn sse_handler(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = st.sse_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(move |msg| {
        let m = msg.ok()?;
        if matches!(m.event.as_str(), "browser-opened" | "browser-closed" | "browser-stop-opening" | "browser-opening-msg" | "sync-last-ip") {
            let id = m.data.get("id").or_else(|| m.data.get("browserId"))?.as_str()?;
            if !auth.has_perm("browser:list") || !st.db.can_access_profile(&auth.user, id).unwrap_or(false) {
                return None;
            }
        }
        if m.event == "feedback-updated" {
            let owner_uid = m.data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
            let owner_tid = m.data.get("teamId").and_then(|v| v.as_str()).unwrap_or("");
            let is_owner = !owner_uid.is_empty() && owner_uid == auth.user.id;
            let is_team_admin = auth.user.user_type <= 2
                && (auth.user.team_id.is_empty() || owner_tid.is_empty() || owner_tid == auth.user.team_id);
            if !is_owner && !is_team_admin {
                return None;
            }
        }
        let mut data = m.data;
        if m.event == "browser-opened" && !auth.has_perm("browser:open") {
            if let Some(object) = data.as_object_mut() {
                object.remove("ws");
                object.remove("http");
            }
        }
        Some(Ok(Event::default().event(m.event).data(data.to_string())))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn get_stats(
    State(st): State<AppState>,
    _auth: AuthUser,
) -> Json<ApiResponse<DashboardStats>> {
    let opened = st.browser.get_opened_ids().await.len() as i64;
    match st.db.get_stats(opened) {
        Ok(s) => Json(ApiResponse::ok(s)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== BROWSER ROUTES ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserListReq {
    #[serde(default)]
    page: i64,
    #[serde(default = "default_page_size")]
    page_size: i64,
    #[serde(default)]
    group_id: String,
    #[serde(default)]
    owner_id: String,
    #[serde(default)]
    scope_tab: String,
    #[serde(default)]
    keyword: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sort_by: String,
    #[serde(default)]
    sort: String,
    #[serde(default)]
    opened: bool,
    #[serde(default)]
    for_cache_cleanup: bool,
}

fn default_page_size() -> i64 { 20 }

fn desktop_cache_dir(st: &AppState, auth: &AuthUser) -> Result<Option<String>, &'static str> {
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    st.db.try_scoped_setting(team, "cache_dir")
        .map(|dir| dir.filter(|s| !s.is_empty() && s != &st.default_cache_dir))
        .map_err(|_| "无法读取窗口缓存目录，请重试")
}

async fn browser_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BrowserListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:list") || (req.for_cache_cleanup && !auth.has_perm("browser:clear:cache")) {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let (opened_ids, opening_ids) = st.browser.window_state_ids().await;
    let kw = if !req.keyword.is_empty() {
        req.keyword.as_str()
    } else {
        req.name.as_str()
    };
    let filter_opened = if req.opened || req.scope_tab == "opened" {
        Some(opened_ids.as_slice())
    } else {
        None
    };

    let query = crate::db::ProfilePage {
        page: req.page,
        page_size: req.page_size,
        group_id: &req.group_id,
        owner_filter: &req.owner_id,
        scope_tab: &req.scope_tab,
        keyword: kw,
        sort_by: &req.sort_by,
        sort_dir: &req.sort,
        opened_ids: filter_opened,
    };
    let status = |id: &String| {
        if opened_ids.contains(id) { 1 } else if opening_ids.contains(id) { 2 } else { 0 }
    };
    let result = if req.for_cache_cleanup {
        st.db.profile_id_page(&auth.user, &query).map(|(ids, total)| {
            let list = ids.iter().map(|id| json!({ "id": id, "status": status(id) })).collect();
            (Value::Array(list), total)
        })
    } else {
        st.db.profile_page(&auth.user, &query).map(|(mut list, total)| {
            for item in &mut list {
                item.status = status(&item.id);
            }
            (json!(list), total)
        })
    };
    match result {
        Ok((list, total)) => {
            let mut result = json!({
                "page": req.page, "pageSize": req.page_size, "totalNum": total, "list": list,
            });
            if req.for_cache_cleanup {
                match desktop_cache_dir(&st, &auth) {
                    Ok(dir) => result["cacheDir"] = json!(dir),
                    Err(msg) => return Json(ApiResponse::err(msg)),
                }
            }
            Json(ApiResponse::ok(result))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
struct IdReq {
    id: String,
}

#[derive(Deserialize)]
struct IdsReq {
    ids: Vec<String>,
}

async fn browser_detail(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<BrowserProfile>> {
    if !st.db.can_access_profile(&auth.user, &req.id).unwrap_or(false) {
        return Json(ApiResponse::err("无权访问该窗口"));
    }
    match st.db.get_profile(&req.id) {
        Ok(Some(mut p)) => {
            if st.browser.get_running(&p.id).await.is_some() {
                p.status = 1;
            }
            Json(ApiResponse::ok(p))
        }
        Ok(None) => Json(ApiResponse::err("窗口不存在")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn browser_save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(profile): Json<BrowserProfile>,
) -> Json<ApiResponse<BrowserProfile>> {
    save_browser_profile(st, auth, profile, false)
}

async fn browser_save_ordinary(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(profile): Json<BrowserProfile>,
) -> Json<ApiResponse<BrowserProfile>> {
    save_browser_profile(st, auth, profile, true)
}

fn save_browser_profile(
    st: AppState,
    auth: AuthUser,
    mut profile: BrowserProfile,
    ordinary: bool,
) -> Json<ApiResponse<BrowserProfile>> {
    let is_new = profile.id.trim().is_empty();
    if is_new {
        if !auth.has_perm("browser:create:single") {
            return Json(ApiResponse::err("无创建窗口权限，请联系账号管理员开通"));
        }
        if let Err(e) = st.db.check_user_browser_quota(&auth.user, 1) {
            return Json(ApiResponse::err(e.to_string()));
        }
    } else {
        if !auth.has_perm("browser:update:single") {
            return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
        }
        if !st.db.can_edit_profile(&auth.user, &profile.id).unwrap_or(false) {
            return Json(ApiResponse::err("无权编辑该窗口，被授权窗口仅支持打开使用"));
        }
    }
    let prev_size = if !is_new {
        st.db.get_profile(&profile.id).ok().flatten().map(|p| {
            (
                p.browser_finger_print.open_width,
                p.browser_finger_print.open_height,
            )
        })
    } else {
        None
    };
    if ordinary {
        profile.username.clear();
        profile.password.clear();
        profile.fa_secret_key.clear();
        profile.cookie.clear();
        if is_new {
            let options = (|| -> serde_json::Result<BrowserFingerPrint> {
                let mut defaults = serde_json::to_value(BrowserFingerPrint::ordinary_window())?;
                if let (Some(defaults), Value::Object(patch)) =
                    (defaults.as_object_mut(), profile.browser_finger_print.ordinary_preferences())
                {
                    defaults.extend(patch);
                }
                serde_json::from_value(defaults)
            })();
            match options {
                Ok(options) => profile.browser_finger_print = options,
                Err(_) => return Json(ApiResponse::err("普通窗口设置无效")),
            }
            profile.allow_multi_open = true;
        }
    } else {
        if profile.browser_finger_print.seed == 0 {
            let mut used = st.db.load_team_hardware_signatures(
                &auth.user,
                (!is_new).then_some(profile.id.as_str()),
            );
            profile.browser_finger_print = generate_coherent_fingerprint(
                Some(&profile.browser_finger_print.os_name),
                NoiseMode::Isolation,
                Some(&mut used),
            );
        }
        if let Err(msg) = validate_fingerprint_compatibility(&profile.browser_finger_print) {
            return Json(ApiResponse::err(msg));
        }
    }
    let result = if is_new {
        st.db.create_profile(&profile, &auth.user, None)
    } else if ordinary {
        st.db.save_ordinary_profile(&profile, &auth.user)
    } else {
        st.db.save_profile(&profile, &auth.user)
    };
    match result {
        Ok(mut saved) => {
            if let Some((old_w, old_h)) = prev_size {
                let new_w = saved.browser_finger_print.open_width.max(400) as i32;
                let new_h = saved.browser_finger_print.open_height.max(300) as i32;
                if old_w != saved.browser_finger_print.open_width
                    || old_h != saved.browser_finger_print.open_height
                {
                    let (left, top) = st
                        .db
                        .get_window_bounds(&saved.id)
                        .ok()
                        .flatten()
                        .map(|b| (b.left, b.top))
                        .unwrap_or((0, 0));
                    let _ = st.db.save_window_bounds(&WindowBoundsRecord {
                        profile_id: saved.id.clone(),
                        left,
                        top,
                        width: new_w,
                        height: new_h,
                    });
                }
            }
            if is_new {
                st.db.record_user_action(
                    &auth.user,
                    "browsers",
                    "创建窗口",
                    &saved.id,
                    &format!("创建窗口 #{} {}", saved.seq, saved.name),
                );
            } else {
                st.db.record_user_action(
                    &auth.user,
                    "browsers",
                    "修改窗口",
                    &saved.id,
                    &format!("修改窗口 #{} {}", saved.seq, saved.name),
                );
            }
            if ordinary {
                saved.username.clear();
                saved.password.clear();
                saved.fa_secret_key.clear();
                saved.cookie.clear();
                saved.proxy_user_name.clear();
                saved.proxy_password.clear();
            }
            Json(ApiResponse::ok(saved))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// Running window PIDs belong to the desktop. Delete persistent data only
// after its owner has confirmed closure; the service may be on another host.
async fn close_for_deletion(st: &AppState, auth: &AuthUser, id: &str) -> Result<(), String> {
    if let Some(owner) = st.browser.owner_before_delete(id).await.map_err(|err| err.to_string())? {
        if owner != auth.user.id {
            return Err("请先在打开该窗口的桌面客户端关闭窗口".into());
        }
        st.desktop.call(&owner, Command::Close { id: id.to_owned() }).await
            .map_err(|(_, response)| response.0.msg.unwrap_or_else(|| "桌面客户端未确认关闭窗口".into()))?;
        if st.browser.owner_before_delete(id).await.map_err(|err| err.to_string())?.is_some() {
            return Err("等待桌面客户端确认关闭，请稍后重试".into());
        }
    }
    Ok(())
}

async fn browser_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if !st.db.can_edit_profile(&auth.user, &req.id).unwrap_or(false) {
        return Json(ApiResponse::err("无权删除该窗口，被授权窗口仅支持打开使用"));
    }
    if let Err(message) = close_for_deletion(&st, &auth, &req.id).await {
        return Json(ApiResponse::err(message));
    }
    match st.browser.delete_profiles_if_closed(&auth.user, std::slice::from_ref(&req.id)).await {
        Ok(removed) if removed.is_empty() => Json(ApiResponse::err("窗口已不存在或权限已变更")),
        Ok(removed) => {
            let _ = st.browser.clear_cache(&removed, false).await;
            st.db.record_user_action(&auth.user, "browsers", "彻底删除窗口", &req.id, "彻底删除窗口");
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteIdsReq {
    ids: Vec<String>,
    #[serde(default)]
    include_deleted_ids: bool,
}

async fn browser_delete_plan(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let mut allowed = match st.db.editable_profile_ids(&auth.user, &req.ids, false) {
        Ok(ids) => ids,
        Err(_) => return Json(ApiResponse::err("无法确认窗口权限")),
    };
    if !req.ids.is_empty() && allowed.is_empty() {
        return Json(ApiResponse::err("无权删除所选窗口"));
    }
    let selected_count = allowed.len();
    st.browser.retain_closed_windows(&mut allowed).await;
    if allowed.len() != selected_count {
        return Json(ApiResponse::err("请先关闭所选窗口后再删除"));
    }
    match desktop_cache_dir(&st, &auth) {
        Ok(dir) => Json(ApiResponse::ok(json!({ "ids": allowed, "cacheDir": dir }))),
        Err(msg) => Json(ApiResponse::err(msg)),
    }
}

async fn browser_delete_commit(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if req.ids.iter().any(|id| !valid_native_profile_id(id)) {
        return Json(ApiResponse::err("窗口 ID 无效"));
    }
    if req.ids.is_empty() {
        return Json(ApiResponse::ok(json!({ "ids": [] })));
    }
    let allowed = match st.db.editable_profile_ids(&auth.user, &req.ids, false) {
        Ok(ids) => ids,
        Err(_) => return Json(ApiResponse::err("无法确认窗口权限")),
    };
    match st.browser.delete_profiles_if_closed(&auth.user, &allowed).await {
        Ok(removed) => {
            // PostgreSQL RETURNING does not promise request order.
            let mut removed: HashSet<_> = removed.into_iter().collect();
            let ids: Vec<_> = allowed.into_iter().filter(|id| removed.remove(id)).collect();
            if !ids.is_empty() {
                let target = if ids.len() == 1 { ids[0].as_str() } else { "" };
                st.db.record_user_action(
                    &auth.user,
                    "browsers",
                    "彻底删除窗口",
                    target,
                    &format!("彻底删除 {} 个窗口", ids.len()),
                );
            }
            Json(ApiResponse::ok(json!({ "ids": ids })))
        }
        Err(_) => Json(ApiResponse::err("无法删除所选窗口，请确认窗口已关闭后重试")),
    }
}

async fn browser_delete_ids(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<DeleteIdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let allowed = match st.db.editable_profile_ids(&auth.user, &req.ids, false) {
        Ok(ids) => ids,
        Err(_) => return Json(ApiResponse::err("无法确认窗口权限")),
    };
    for id in &allowed {
        if let Err(message) = close_for_deletion(&st, &auth, id).await {
            return Json(ApiResponse::err(message));
        }
    }
    match st.browser.delete_profiles_if_closed(&auth.user, &allowed).await {
        Ok(removed) => {
            let _ = st.browser.clear_cache(&removed, false).await;
            if req.include_deleted_ids {
                Json(ApiResponse::ok(json!({ "ids": removed })))
            } else {
                Json(ApiResponse::ok_empty())
            }
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
struct OpenReq {
    id: String,
    #[serde(default)]
    args: Vec<String>,
}

fn lifecycle_permission(auth: &AuthUser, permission: &str) -> Result<(), ApiError> {
    if !auth.has_perm(permission) {
        return Err(api_error(StatusCode::FORBIDDEN, "无操作浏览器窗口权限"));
    }
    Ok(())
}

fn profile_permission(st: &AppState, auth: &AuthUser, id: &str) -> Result<(), ApiError> {
    lifecycle_permission(auth, "browser:open")?;
    if !st.db.can_access_profile(&auth.user, id).unwrap_or(false) {
        return Err(api_error(StatusCode::FORBIDDEN, "无权操作该窗口"));
    }
    Ok(())
}

fn validate_launch_args(args: &[String]) -> Result<(), ApiError> {
    if args.len() > 64 || args.iter().any(|arg| {
        let name = arg.trim().trim_start_matches(['-', '/'])
            .split('=').next().unwrap_or("").to_ascii_lowercase();
        arg.len() > 4096 || arg.contains('\0') || name.starts_with("remote-debugging-") ||
            matches!(name.as_str(), "user-data-dir" | "profile-directory" | "remote-allow-origins")
    }) {
        return Err(api_error(StatusCode::BAD_REQUEST, "启动参数无效，窗口数据目录和调试端口由桌面端管理"));
    }
    Ok(())
}

fn launch_identity(st: &AppState, auth: &AuthUser, id: &str) -> Result<crate::db::NativeWindowPlan, ApiError> {
    lifecycle_permission(auth, "browser:open")?;
    st.db.window_launch_identity(&auth.user, id)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法核对窗口启动配置，请重试"))?
        .ok_or_else(|| api_error(StatusCode::FORBIDDEN, "窗口不存在、已移入回收站或无权操作"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPlanReq {
    id: String,
    #[serde(default)] use_ordinary_settings: bool,
    #[serde(default)] supports_cleanup: bool,
    #[serde(default)] supports_profile_options: bool,
    #[serde(default)] supports_socks5: bool,
    #[serde(default)] supports_proxy_check: bool,
    #[serde(default)] supports_network_guard: bool,
    #[serde(default)] supports_proxy_auth: bool,
    #[serde(default)] supports_ssh: bool,
}

fn proxy_auth_tag(plan: &crate::db::NativeWindowPlan, auth: &AuthUser, id: &str) -> Option<String> {
    use hmac::{Hmac, KeyInit, Mac};
    let credentials = plan.proxy_credentials.as_ref()?;
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(auth.token.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(b"native-window-proxy-auth-v1");
    mac.update(&(id.len() as u64).to_be_bytes());
    mac.update(id.as_bytes());
    mac.update(&(credentials.username.len() as u64).to_be_bytes());
    mac.update(credentials.username.as_bytes());
    mac.update(credentials.password.as_bytes());
    Some(hex::encode(mac.finalize().into_bytes()))
}

fn native_receipt_scope(auth: &AuthUser) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"native-window-exit-v1");
    hash.update((auth.user.team_id.len() as u64).to_be_bytes());
    hash.update(auth.user.team_id.as_bytes());
    hash.update(auth.user.id.as_bytes());
    hex::encode(hash.finalize())
}

async fn authorize_native_open(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    profile_permission(&st, &auth, &req.id)?;
    Ok(Json(ApiResponse::ok(json!({"id":req.id}))))
}

fn valid_native_profile_id(id: &str) -> bool {
    if id.is_empty()
        || id.len() > 128
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return false;
    }
    let name = id.to_ascii_uppercase();
    !matches!(name.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        && !(name.len() == 4
            && (name.starts_with("COM") || name.starts_with("LPT"))
            && name.as_bytes()[3].is_ascii_digit())
}

async fn authorize_native_batch_open(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    lifecycle_permission(&auth, "browser:open")?;
    if req.ids.is_empty() {
        return Ok(Json(ApiResponse::ok(json!({ "ids": [] }))));
    }
    if req.ids.iter().any(|id| !valid_native_profile_id(id)) {
        return Err(api_error(StatusCode::BAD_REQUEST, "窗口 ID 无效"));
    }
    let ids = st
        .db
        .visible_profile_ids(&auth.user, &req.ids, false)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法确认窗口启动权限"))?;
    Ok(Json(ApiResponse::ok(json!({ "ids": ids }))))
}

async fn authorize_native_closes(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<IdsReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    lifecycle_permission(&auth,"browser:open")?;
    let ids = st.db.visible_profile_ids(&auth.user,&req.ids,true)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE,"无法确认窗口权限"))?;
    Ok(Json(ApiResponse::ok(json!({"ids":ids}))))
}

async fn browser_open_plan(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<OpenPlanReq>,
) -> Result<impl IntoResponse, ApiError> {
    if auth.is_api_key() {
        return Err(api_error(StatusCode::FORBIDDEN, "本机启动准备需要桌面登录会话"));
    }
    let response = |body| ([(header::CACHE_CONTROL, "no-store")], Json(body));
    let plan = launch_identity(&st, &auth, &req.id)?;
    if !plan.unsupported_options.is_empty() {
        return Ok(response(ApiResponse::err(format!("窗口代理配置异常（{}），请检查窗口代理设置后重试", plan.unsupported_options))));
    }
    if plan.cleanup.enabled() && !req.supports_cleanup {
        return Ok(response(ApiResponse::err("当前客户端不支持该环境的启动前清理，请使用支持此设置的客户端")));
    }
    if (plan.proxy.is_some() || !plan.flags.is_empty()) && !req.supports_profile_options {
        return Ok(response(ApiResponse::err("当前客户端不支持此环境的代理或窗口启动选项，请升级客户端后重试")));
    }
    if !req.supports_socks5 && plan.proxy.as_ref().is_some_and(|p| p.scheme == crate::native_launch::Scheme::Socks5) {
        return Ok(response(ApiResponse::err("当前客户端不支持 SOCKS5 窗口启动，请升级客户端后重试")));
    }
    if plan.require_proxy_check && !req.supports_proxy_check {
        return Ok(response(ApiResponse::err("此环境要求启动前检查代理连接，请升级客户端后重试")));
    }
    if plan.network_guard.enabled() && !req.supports_network_guard {
        return Ok(response(ApiResponse::err("此环境要求启动前核对 IP 或地区，请升级客户端后重试")));
    }
    if plan.proxy_credentials.is_some() && !req.supports_proxy_auth {
        return Ok(response(ApiResponse::err("此环境使用带认证的代理，请升级客户端后重试")));
    }
    if !req.supports_ssh && plan.proxy.as_ref().is_some_and(|proxy| proxy.scheme == crate::native_launch::Scheme::Ssh) {
        return Ok(response(ApiResponse::err("此环境使用 SSH 隧道，请升级客户端后重试")));
    }
    let mut fp: BrowserFingerPrint = serde_json::from_str(&plan.fingerprint_json).unwrap_or_default();
    if fp.random_fingerprint_on_launch && !req.use_ordinary_settings {
        let randomized = generate_random_fingerprint(Some(fp.os_name.as_str()));
        fp.seed = randomized.seed;
        let _ = st.db.update_profile_fingerprint_on_launch(&auth.user, &req.id, &fp);
    }
    let cache_dir = desktop_cache_dir(&st, &auth)
        .map_err(|msg| api_error(StatusCode::SERVICE_UNAVAILABLE, msg))?;
    let bounds = st.db.get_window_bounds(&req.id)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法读取已保存的窗口位置"))?;
    let position = bounds.as_ref().map(|b| [b.left, b.top]);
    let size = plan.size;
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let settings = st.db.try_scoped_setting(team, "extended_settings_json")
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法读取团队书签配置"))?;
    let settings: Value = serde_json::from_str(settings.as_deref().unwrap_or("{}"))
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "团队书签配置格式异常"))?;
    let (active, _, active_launch_id) = st.browser.native_recovery_status(&req.id, &auth.user).await;
    let window_options = json!({
        "position": position,
        "size": size,
        "muteAudio": plan.mute_audio,
        "disableGpu": plan.disable_gpu,
        "proxy": plan.proxy,
        "flags": plan.flags,
        "blockImages": plan.block_images,
        "restrictAutoplay": plan.restrict_autoplay,
        "preferences": {
            "disableNotifications": plan.disable_notifications,
            "disableClipboard": plan.disable_clipboard,
            "disableTranslatePopup": plan.disable_translate_popup,
            "memorySaver": plan.memory_saver,
            "disablePasswordPrompt": plan.disable_password_prompt,
            "backgroundMode": plan.background_mode,
            "blockGeolocation": plan.block_geolocation,
            "geolocationSetting": plan.geolocation_setting,
            "doNotTrack": plan.do_not_track,
        },
        "bookmarks": setting_routes::extract_bookmarks(&settings),
        "replaceBookmarks": settings["bookmarksMode"] == "replace",
    });
    let mut data = json!({
        "id": req.id, "seq": plan.seq, "profileName": plan.profile_name, "groupName": plan.group_name,
        "remark": plan.remark, "proxyMethod": plan.proxy_method, "lastIp": plan.last_ip, "lastCountry": plan.last_country,
        "platform": plan.platform,
        "coreVersion": plan.core_version, "cacheDir": cache_dir, "url": plan.url,
        "startupUrls": crate::fingerprint::native_startup_urls(&plan.platform, &plan.url),
        "fingerprint": fp,
        "account": {
            "username": plan.username,
            "password": plan.password,
            "faSecretKey": plan.fa_secret_key,
        },
        "legacyCookie": plan.legacy_cookie,
        "proxyBlacklist": settings["proxyBlacklist"].as_str().unwrap_or(""),
        "autoFillCredentials": settings["autoFillCredentials"].as_array().cloned().unwrap_or_default(),
        "proxyAuthTag": proxy_auth_tag(&plan, &auth, &req.id), "proxyCredentials": plan.proxy_credentials,
        "cleanup": plan.cleanup, "requireProxyCheck": plan.require_proxy_check, "networkGuard": plan.network_guard,
        "active": active, "activeLaunchId": active_launch_id.map(|id| id.to_string()),
        "receiptScope": native_receipt_scope(&auth),
        "windowOptions": window_options,
        "launchId": uuid::Uuid::new_v4().to_string()
    });
    if req.use_ordinary_settings {
        data["useOrdinarySettings"] = Value::Bool(true);
    }
    Ok(response(ApiResponse::ok(data)))
}

async fn browser_open(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<OpenReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    profile_permission(&st, &auth, &req.id)?;
    validate_launch_args(&req.args)?;
    let result = st.desktop.call(&auth.user.id, Command::Open { id: req.id, args: req.args }).await?;
    Ok(Json(ApiResponse::ok(result)))
}

async fn browser_batch_open(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    lifecycle_permission(&auth, "browser:open")?;
    for id in &req.ids {
        profile_permission(&st, &auth, id)?;
    }
    st.desktop.call(&auth.user.id, Command::BatchOpen { ids: req.ids }).await?;
    Ok(Json(ApiResponse::ok_empty()))
}

async fn browser_stop_opening(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    profile_permission(&st, &auth, &req.id)?;
    st.desktop.call(&auth.user.id, Command::StopOpening { id: req.id }).await?;
    Ok(Json(ApiResponse::ok_empty()))
}

async fn browser_close(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    profile_permission(&st, &auth, &req.id)?;
    st.desktop.call(&auth.user.id, Command::Close { id: req.id }).await?;
    Ok(Json(ApiResponse::ok_empty()))
}

async fn browser_close_all(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    lifecycle_permission(&auth, "browser:open")?;
    let (mut ids, opening) = st.browser.window_state_ids().await;
    ids.extend(opening);
    ids.retain(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false));
    st.desktop.call(&auth.user.id, Command::CloseMany { ids }).await?;
    Ok(Json(ApiResponse::ok_empty()))
}

async fn browser_bring_to_front(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    profile_permission(&st, &auth, &req.id)?;
    let result = st.desktop.call(&auth.user.id, Command::BringToFront { id: req.id }).await?;
    Ok(Json(ApiResponse::ok(result)))
}

async fn browser_opened_ids(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Result<Json<ApiResponse<Vec<String>>>, ApiError> {
    lifecycle_permission(&auth, "browser:list")?;
    let mut ids = st.browser.get_opened_ids().await;
    ids.retain(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false));
    Ok(Json(ApiResponse::ok(ids)))
}

async fn browser_opened_list(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    lifecycle_permission(&auth, "browser:open")?;
    let list: Vec<Value> = st
        .browser
        .get_opened_list()
        .await
        .into_iter()
        .filter(|b| st.db.can_access_profile(&auth.user, &b.id).unwrap_or(false))
        .map(|b| {
            json!({
                "id": b.id,
                "seq": b.seq,
                "pid": b.pid,
                "ws": b.ws_endpoint,
                "http": b.http_endpoint
            })
        })
        .collect();
    Ok(Json(ApiResponse::ok(Value::Array(list))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuildArgsReq {
    id: String,
    user_data_dir: String,
    debug_port: u16,
    #[serde(default)]
    proxy_server: Option<String>,
    #[serde(default)]
    geo: Option<IpGeoResult>,
    #[serde(default)]
    extra_args: Vec<String>,
}

async fn browser_build_args(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BuildArgsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:open") {
        return Json(ApiResponse::err("无打开窗口权限，请联系账号管理员开通"));
    }
    if !st.db.can_access_profile(&auth.user, &req.id).unwrap_or(false) {
        return Json(ApiResponse::err("无权打开该窗口"));
    }
    let profile = match st.db.get_profile(&req.id) {
        Ok(Some(p)) => p,
        Ok(None) => return Json(ApiResponse::err("窗口不存在")),
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    let saved_bounds = st.db.get_window_bounds(&req.id).ok().flatten();
    let mut args = build_chromium_args_str(
        &profile,
        &req.user_data_dir,
        req.debug_port,
        req.proxy_server.as_deref(),
        req.geo.as_ref(),
        saved_bounds.as_ref(),
        &req.extra_args,
    );
    // Apply global proxyBlacklist (proxy bypass domains) if configured in System Settings
    if req.proxy_server.is_some() {
        let team = crate::is_production().then_some(auth.user.team_id.as_str());
        if let Some(raw_ext) = st.db.get_scoped_setting(team, "extended_settings_json") {
            if let Ok(ext_val) = serde_json::from_str::<Value>(&raw_ext) {
                let blacklist = ext_val
                    .get("proxyBlacklist")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if !blacklist.is_empty() {
                    let rules = blacklist
                        .split(|c| c == ',' || c == '\n' || c == ';')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(";");
                    if !rules.is_empty() {
                        args.retain(|a| !a.starts_with("--proxy-bypass-list="));
                        args.push(format!(
                            "--proxy-bypass-list=localhost;127.0.0.1;[::1];*.localhost;{}",
                            rules
                        ));
                    }
                }
            }
        }
    }
    let preferences_patch = build_profile_preferences_patch(&profile);

    let fp = &profile.browser_finger_print;
    let geolocation = if fp.position == "1" {
        let coords = if fp.is_ip_create_position {
            req.geo.as_ref().map(|g| (g.latitude, g.longitude))
        } else {
            match (fp.lat.parse::<f64>(), fp.lng.parse::<f64>()) {
                (Ok(la), Ok(lo)) => Some((la, lo)),
                _ => None,
            }
        };
        coords.map(|(lat, lon)| {
            json!({
                "latitude": lat,
                "longitude": lon,
                "accuracy": fp.precision_data.parse::<f64>().unwrap_or(100.0)
            })
        })
    } else {
        None
    };

    // Resolve bound proxy from proxy pool if proxyMethod == 3
    let resolved_proxy = if profile.proxy_method == 3 && !profile.proxy_id.is_empty() {
        match st.db.bound_proxy(&auth.user, &profile.proxy_id) {
            Ok(proxy) => Some(proxy),
            Err(e) => return Json(ApiResponse::err(e.to_string())),
        }
    } else {
        None
    };

    Json(ApiResponse::ok(json!({
        "profile": profile,
        "resolvedProxy": resolved_proxy,
        "args": args,
        "preferencesPatch": preferences_patch,
        "geolocation": geolocation,
        "savedBounds": saved_bounds
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventOpeningReq {
    id: String,
    #[serde(default)]
    msg: String,
    #[serde(default = "default_info_str", rename = "type")]
    msg_type: String,
}
fn default_info_str() -> String { "info".into() }

async fn browser_event_opening(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventOpeningReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    st.browser
        .record_external_opening(&req.id, &req.msg, &req.msg_type)
        .await;
    Ok(Json(ApiResponse::ok_empty()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventOpenedReq {
    id: String,
    seq: i64,
    pid: u32,
    ws: String,
    http: String,
}

impl EventOpenedReq {
    fn into_running(self) -> Option<RunningBrowser> {
        let http = url::Url::parse(&self.http).ok()?;
        let ws = url::Url::parse(&self.ws).ok()?;
        if self.pid == 0 || http.scheme() != "http" || ws.scheme() != "ws" ||
            http.host_str() != Some("127.0.0.1") || ws.host_str() != http.host_str() ||
            http.port().is_none() || ws.port() != http.port() ||
            !ws.path().starts_with("/devtools/browser/")
        {
            return None;
        }
        Some(RunningBrowser {
            launch_id: None,
            id: self.id,
            seq: self.seq,
            pid: self.pid,
            ws_endpoint: self.ws,
            http_endpoint: self.http,
        })
    }
}

fn check_desktop_event(st: &AppState, auth: &AuthUser, id: &str) -> Result<(), ApiError> {
    if auth.is_api_key() {
        return Err(api_error(StatusCode::FORBIDDEN, "窗口状态更新需要桌面登录会话"));
    }
    profile_permission(st, auth, id)
}

async fn browser_event_opened(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventOpenedReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    let window = req.into_running()
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "桌面窗口的本机调试地址无效"))?;
    st.browser
        .record_external_opened(&auth.user.id, window)
        .await.map_err(|e| api_error(StatusCode::CONFLICT, e.to_string()))?;
    Ok(Json(ApiResponse::ok_empty()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeOpenedReq {
    id: String, pid: u32, launch_id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    use_ordinary_settings: bool,
    #[serde(default)] recovery_receipt: bool,
    #[serde(default)] ws_endpoint: String,
    #[serde(default)] http_endpoint: String,
    #[serde(default)] cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
    proxy: Option<crate::native_launch::NativeProxy>,
    proxy_auth_tag: Option<String>,
    #[serde(default)] flags: Vec<crate::native_launch::WindowFlag>,
    #[serde(default)] proxy_checked: bool,
    #[serde(default)] network_guard: crate::native_launch::NetworkGuard,
}

async fn native_close_status(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    let (active, opening, active_launch_id) = st.browser.native_recovery_status(&req.id, &auth.user).await;
    let cache_dir = desktop_cache_dir(&st, &auth)
        .map_err(|msg| api_error(StatusCode::SERVICE_UNAVAILABLE, msg))?;
    Ok(Json(ApiResponse::ok(json!({"id":req.id,"closed":!active,"opening":opening,"cacheDir":cache_dir,
        "receiptScope":native_receipt_scope(&auth),"activeLaunchId":active_launch_id.map(|id| id.to_string())}))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeSessionRestoreReq {
    windows: Vec<NativeSessionWindowReq>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeSessionWindowReq {
    id: String,
    pid: u32,
    launch_id: String,
    #[serde(default)]
    exited: bool,
}

async fn restore_native_session(
    State(st): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(req): Json<NativeSessionRestoreReq>,
) -> Result<impl IntoResponse, ApiError> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer "))
        })
        .map(str::trim);
    if auth.is_api_key() || bearer != Some(auth.token.as_str()) {
        return Err(api_error(StatusCode::FORBIDDEN, "恢复窗口需要有效的桌面登录会话"));
    }
    lifecycle_permission(&auth, "browser:open")?;
    if !(1..=128).contains(&req.windows.len()) {
        return Err(api_error(StatusCode::BAD_REQUEST, "请提供 1 至 128 个窗口进行核验"));
    }
    let invalid = || api_error(StatusCode::BAD_REQUEST, "窗口恢复清单存在无效或重复的标识");
    let mut seen = HashSet::with_capacity(req.windows.len());
    let mut candidates = Vec::with_capacity(req.windows.len());
    for window in req.windows {
        if !valid_native_profile_id(&window.id)
            || window.pid == 0
            || !seen.insert(window.id.clone())
        {
            return Err(invalid());
        }
        let launch_id = uuid::Uuid::parse_str(&window.launch_id)
            .ok()
            .filter(|id| !id.is_nil())
            .ok_or_else(invalid)?;
        candidates.push(NativeSessionWindow {
            id: window.id,
            pid: window.pid,
            launch_id,
            exited: window.exited,
        });
    }
    let requested_ids: Vec<_> = candidates.iter().map(|window| window.id.clone()).collect();
    let visible_ids = st
        .db
        .visible_profile_ids(&auth.user, &requested_ids, false)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "暂时无法核对窗口恢复权限"))?
        .into_iter()
        .collect();
    let windows: Vec<_> = st
        .browser
        .confirm_native_session_windows(&auth.user, candidates, &visible_ids)
        .await
        .into_iter()
        .map(|window| json!({
            "id": window.id,
            "pid": window.pid,
            "launchId": window.launch_id.to_string(),
        }))
        .collect();
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ApiResponse::ok(json!({
            "receiptScope": native_receipt_scope(&auth),
            "windows": windows,
        }))),
    ))
}

async fn native_sync_plan(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    if auth.is_api_key() || !st.db.can_access_profile(&auth.user, &req.id)
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法确认窗口权限"))? {
        return Err(api_error(StatusCode::FORBIDDEN, "无权同步该窗口"));
    }
    let cache = desktop_cache_dir(&st, &auth)
        .map_err(|msg| api_error(StatusCode::SERVICE_UNAVAILABLE, msg))?;
    let active = st.browser.is_window_active(&req.id).await;
    Ok(Json(ApiResponse::ok(json!({"id":req.id,"cacheDir":cache,"active":active}))))
}

async fn native_window_opened(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<NativeOpenedReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    if auth.is_api_key() || req.pid == 0 {
        return Err(api_error(StatusCode::FORBIDDEN, "需要有效的桌面进程和登录会话"));
    }
    let plan = launch_identity(&st, &auth, &req.id)?;
    if !plan.unsupported_options.is_empty() || plan.cleanup != req.cleanup || plan.proxy != req.proxy
        || proxy_auth_tag(&plan, &auth, &req.id) != req.proxy_auth_tag
        || plan.flags != req.flags || (plan.require_proxy_check && !req.proxy_checked)
        || plan.network_guard != req.network_guard {
        return Err(api_error(StatusCode::CONFLICT, "窗口启动配置已变化，请关闭后重试"));
    }
    let launch_id = req.launch_id.as_deref().map(uuid::Uuid::parse_str).transpose()
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "启动标识无效"))?;
    if req.recovery_receipt && launch_id.is_none_or(|id| id.is_nil()) {
        return Err(api_error(StatusCode::BAD_REQUEST, "持久化窗口登记需要有效的启动标识"));
    }
    st.browser.record_native_opened(&auth.user, RunningBrowser {
        launch_id,
        id: req.id, seq: plan.seq, pid: req.pid,
        ws_endpoint: req.ws_endpoint,
        http_endpoint: req.http_endpoint,
    }, req.recovery_receipt).await.map_err(|error| window_receipt_error(error, StatusCode::CONFLICT))?;
    Ok(Json(ApiResponse::ok_empty()))
}

fn window_receipt_error(error: anyhow::Error, fallback: StatusCode) -> ApiError {
    if error.is::<NativeStateWriteFailed>() {
        return api_error(StatusCode::SERVICE_UNAVAILABLE, "暂时无法保存窗口状态，请重试");
    }
    api_error(fallback, error.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventClosedReq {
    id: String,
    #[serde(default)]
    seq: i64,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    bounds: Option<WindowBoundsRecord>,
    #[serde(default)]
    confirm_closed: bool,
    launch_id: Option<String>,
}

async fn browser_event_closed(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventClosedReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let launch_id = req.launch_id.as_deref().map(uuid::Uuid::parse_str).transpose();
    let closed = match check_desktop_event(&st, &auth, &req.id) {
        Ok(()) => {
            let launch_id = launch_id.map_err(|_| api_error(StatusCode::BAD_REQUEST, "启动标识无效"))?;
            st.browser
                .record_external_closed(&auth.user, &req.id, req.seq, req.pid, launch_id, req.bounds)
                .await.map_err(|error| window_receipt_error(error, StatusCode::FORBIDDEN))?
        }
        Err(denied) => {
            if auth.is_api_key() || !req.confirm_closed {
                return Err(denied);
            }
            let (Ok(Some(launch_id)), Some(pid)) = (launch_id, req.pid) else {
                return Err(denied);
            };
            if !st.browser.record_owned_native_exit(&auth.user, &req.id, pid, launch_id).await
                .map_err(|error| window_receipt_error(error, StatusCode::FORBIDDEN))? {
                return Err(denied);
            }
            true
        }
    };
    if req.confirm_closed {
        return Ok(Json(ApiResponse::ok(json!({"id": req.id, "closed": closed}))));
    }
    Ok(Json(ApiResponse::ok_empty()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventLastIpReq {
    id: String,
    ip: String,
    #[serde(default)]
    country_name: String,
    #[serde(default)]
    country_code: String,
    expected: Option<crate::native_launch::NetworkGuard>,
    #[serde(default)]
    use_ordinary_settings: bool,
    proxy: Option<crate::native_launch::NativeProxy>,
    proxy_auth_tag: Option<String>,
}

async fn browser_event_last_ip(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventLastIpReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    if req.use_ordinary_settings && req.expected.is_none() {
        return Err(api_error(StatusCode::BAD_REQUEST, "普通模式网络回执缺少待核对的网络规则"));
    }
    let expected = if let Some(guard) = &req.expected {
        let plan = launch_identity(&st, &auth, &req.id)?;
        if req.proxy.is_none() || req.proxy != plan.proxy || plan.network_guard != *guard
            || !plan.unsupported_options.is_empty()
            || proxy_auth_tag(&plan, &auth, &req.id) != req.proxy_auth_tag {
            return Err(api_error(StatusCode::CONFLICT, "窗口代理或网络规则已变更，请重新打开"));
        }
        guard.verify(&req.ip, &req.country_code).map_err(|msg| api_error(StatusCode::CONFLICT, msg))?;
        Some(plan)
    } else { None };
    let updated = st.db.update_profile_last_ip(&auth.user, &req.id, &req.ip, &req.country_name,
        &req.country_code, expected.as_ref())
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "保存窗口网络信息失败"))?;
    let Some((ip, country, code)) = updated else {
        return Err(api_error(StatusCode::CONFLICT, "窗口权限、网络规则或上次检测结果已变化，请重试"));
    };
    let receipt = json!({"id":req.id,"ip":ip,"countryCode":code});
    let _ = st.sse_tx.send(SseMessage {
        event: "sync-last-ip".into(),
        data: json!({
            "browserId": req.id,
            "ip": ip,
            "countryName": country,
            "countryCode": code
        }),
    });
    if req.expected.is_some() {
        Ok(Json(ApiResponse::ok(receipt)))
    } else {
        Ok(Json(ApiResponse::ok_empty()))
    }
}

async fn browser_bounds_get(
    State(st): State<AppState>,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Option<WindowBoundsRecord>>> {
    Json(ApiResponse::ok(st.db.get_window_bounds(&req.id).ok().flatten()))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RandomFpReq {
    #[serde(default)]
    os_name: Option<String>,
    #[serde(default)]
    browser_id: Option<String>,
    #[serde(default)]
    noise_mode: Option<String>,
}

async fn browser_fp_random(
    State(st): State<AppState>,
    auth: Result<AuthUser, auth_routes::AuthRejection>,
    body: Option<Json<RandomFpReq>>,
) -> Json<ApiResponse<BrowserFingerPrint>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    let mode = NoiseMode::from_opt(req.noise_mode.as_deref());
    let mut used = auth.as_ref().ok().map(|a| {
        st.db.load_team_hardware_signatures(&a.user, req.browser_id.as_deref())
    });
    let fp = generate_coherent_fingerprint(req.os_name.as_deref(), mode, used.as_mut());
    if let Some(bid) = req.browser_id.filter(|s| !s.is_empty()) {
        let Ok(auth) = auth else {
            return Json(ApiResponse::err("登录后才能修改已有窗口"));
        };
        if !auth.has_perm("browser:update:single") {
            return Json(ApiResponse::err("无权编辑该窗口"));
        }
        match st.db.update_profile_fingerprint(&auth.user, &bid, &fp) {
            Ok(true) => {}
            Ok(false) => return Json(ApiResponse::err("窗口不存在、已移入回收站或无权编辑")),
            Err(_) => return Json(ApiResponse::err("保存窗口配置失败")),
        }
    }
    Json(ApiResponse::ok(fp))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchGroupReq {
    ids: Vec<String>,
    group_id: String,
}

async fn browser_group_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchGroupReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.update_profile_group(&auth.user, &req.ids, &req.group_id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchProxyReq {
    ids: Vec<String>,
    #[serde(default = "default_pm")]
    proxy_method: i64,
    #[serde(default)]
    proxy_id: String,
    #[serde(default = "default_np")]
    proxy_type: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: i64,
    #[serde(default)]
    proxy_user_name: String,
    #[serde(default)]
    proxy_password: String,
    #[serde(default)]
    enable_socks5_udp: bool,
}
fn default_pm() -> i64 { 2 }
fn default_np() -> String { "noproxy".into() }

async fn browser_proxy_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchProxyReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.update_profile_proxy(
        &auth.user,
        &req.ids,
        req.proxy_method,
        &req.proxy_id,
        &req.proxy_type,
        &req.host,
        req.port,
        &req.proxy_user_name,
        &req.proxy_password,
        req.enable_socks5_udp,
    ) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
struct BatchRemarkReq {
    ids: Vec<String>,
    remark: String,
}

async fn browser_remark_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BatchRemarkReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.update_profile_remark(&auth.user, &req.ids, &req.remark) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CookiesGetReq {
    browser_id: String,
}

async fn browser_cookies_get(
    State(st): State<AppState>,
    Json(req): Json<CookiesGetReq>,
) -> Json<ApiResponse<Value>> {
    let Some(r) = st.browser.get_running(&req.browser_id).await else {
        return Json(ApiResponse::err("浏览器窗口未打开"));
    };
    match cdp::get_all_cookies(&r.http_endpoint).await {
        Ok(c) => Json(ApiResponse::ok(c)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CookiesSetReq {
    browser_id: String,
    cookies: Value,
}

async fn browser_cookies_set(
    State(st): State<AppState>,
    Json(req): Json<CookiesSetReq>,
) -> Json<ApiResponse<Value>> {
    let Some(r) = st.browser.get_running(&req.browser_id).await else {
        return Json(ApiResponse::err("浏览器窗口未打开"));
    };
    match cdp::set_cookies(&r.http_endpoint, req.cookies).await {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn browser_cookies_clear(
    State(st): State<AppState>,
    Json(req): Json<CookiesGetReq>,
) -> Json<ApiResponse<Value>> {
    let Some(r) = st.browser.get_running(&req.browser_id).await else {
        return Json(ApiResponse::err("浏览器窗口未打开"));
    };
    match cdp::clear_cookies(&r.http_endpoint).await {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn cache_clear_plan(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:clear:cache") {
        return Json(ApiResponse::err("无权清理所选窗口的缓存"));
    }
    let mut allowed = match st.db.visible_profile_ids(&auth.user, &req.ids, false) {
        Ok(ids) => ids,
        Err(_) => return Json(ApiResponse::err("无法确认窗口权限")),
    };
    if allowed.len() != req.ids.iter().collect::<std::collections::HashSet<_>>().len() {
        return Json(ApiResponse::err("无权清理所选窗口的缓存或窗口状态已变更"));
    }
    st.browser.retain_closed_windows(&mut allowed).await;
    match desktop_cache_dir(&st, &auth) {
        Ok(dir) => Json(ApiResponse::ok(json!({"ids":allowed,"cacheDir":dir}))),
        Err(msg) => Json(ApiResponse::err(msg)),
    }
}

async fn cache_clear(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Vec<String>>> {
    clear_authorized_cache(&st, &auth, &req.ids, false).await
}

async fn cache_clear_except_ext(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Vec<String>>> {
    clear_authorized_cache(&st, &auth, &req.ids, true).await
}

async fn clear_authorized_cache(
    st: &AppState,
    auth: &AuthUser,
    ids: &[String],
    keep_extensions: bool,
) -> Json<ApiResponse<Vec<String>>> {
    if !auth.has_perm("browser:clear:cache") ||
        !ids.iter().all(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false)) {
        return Json(ApiResponse::err("无权清理所选窗口的缓存"));
    }
    match st.browser.clear_cache(ids, keep_extensions).await {
        Ok(c) => Json(ApiResponse::ok(c)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== GROUP ROUTES ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupListReq {
    #[serde(default)]
    page: i64,
    #[serde(default = "default_group_ps")]
    page_size: i64,
    #[serde(default)]
    keyword: String,
}
fn default_group_ps() -> i64 { 100 }

async fn group_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GroupListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("group:list") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st
        .db
        .list_groups_scoped(&auth.user, req.page, req.page_size, &req.keyword)
    {
        Ok((list, total)) => Json(ApiResponse::ok(json!({
            "page": req.page,
            "pageSize": req.page_size,
            "totalNum": total,
            "list": list
        }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupAddReq {
    group_name: String,
    #[serde(default)]
    sort_num: i64,
    #[serde(default)]
    remark: String,
}

async fn group_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GroupAddReq>,
) -> Json<ApiResponse<Group>> {
    if !auth.has_perm("group:add") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let name = req.group_name.trim();
    if name.is_empty() {
        return Json(ApiResponse::err("分组名称不能为空"));
    }
    if name.chars().count() > 50 {
        return Json(ApiResponse::err("分组名称不能超过 50 个字符"));
    }
    match st.db.add_group(&auth.user, name, req.sort_num, &req.remark) {
        Ok(g) => {
            st.db.record_user_action(
                &auth.user,
                "groups",
                "添加分组",
                &g.id,
                &format!("添加分组「{}」", g.group_name),
            );
            Json(ApiResponse::ok(g))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupEditReq {
    id: String,
    group_name: String,
    #[serde(default)]
    sort_num: i64,
    #[serde(default)]
    remark: String,
}

async fn group_edit(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GroupEditReq>,
) -> Json<ApiResponse<Group>> {
    if !auth.has_perm("group:edit") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let name = req.group_name.trim();
    if name.is_empty() {
        return Json(ApiResponse::err("分组名称不能为空"));
    }
    if name.chars().count() > 50 {
        return Json(ApiResponse::err("分组名称不能超过 50 个字符"));
    }
    match st.db.edit_group(&auth.user, &req.id, name, req.sort_num, &req.remark) {
        Ok(Some(g)) => {
            st.db.record_user_action(
                &auth.user,
                "groups",
                "修改分组",
                &g.id,
                &format!("修改分组「{}」", g.group_name),
            );
            Json(ApiResponse::ok(g))
        }
        Ok(None) => Json(ApiResponse::err("分组不存在或无权修改")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn group_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("group:delete") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_group(&auth.user, req.id) {
        Ok(true) => Json(ApiResponse::ok_empty()),
        Ok(false) => Json(ApiResponse::err("分组不存在或无权删除")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn group_detail(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Group>> {
    if !auth.has_perm("group:list") {
        return Json(ApiResponse::err("无查看分组权限"));
    }
    match st.db.get_group_scoped(&auth.user, &req.id) {
        Ok(Some(g)) => Json(ApiResponse::ok(g)),
        Ok(None) => Json(ApiResponse::err("分组不存在或无权查看")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== PROXY ROUTES ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyListReq {
    #[serde(default)]
    page: i64,
    #[serde(default = "default_page_size")]
    page_size: i64,
    #[serde(default)]
    keyword: String,
    #[serde(default)]
    proxy_type: String,
}

async fn proxy_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("proxy:list") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.list_proxies_for_user(
        &auth.user,
        req.page,
        req.page_size,
        &req.keyword,
        &req.proxy_type,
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

async fn proxy_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(item): Json<ProxyItem>,
) -> Json<ApiResponse<ProxyItem>> {
    if !auth.has_perm("proxy:add") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if item.host.trim().is_empty() || item.port <= 0 {
        return Json(ApiResponse::err("代理主机和端口不能为空"));
    }
    match st.db.add_proxy(&auth.user, &item) {
        Ok(saved) => Json(ApiResponse::ok(saved)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyBatchAddReq {
    #[serde(default = "default_socks5")]
    default_type: String,
    lines: String,
}
fn default_socks5() -> String { "socks5".into() }

async fn proxy_batch_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyBatchAddReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("proxy:add") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let mut added = 0;
    let mut failed = 0;
    for raw_line in req.lines.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(item) = parse_proxy_line(line, &req.default_type) {
            if st.db.add_proxy(&auth.user, &item).is_ok() {
                added += 1;
            } else {
                failed += 1;
            }
        } else {
            failed += 1;
        }
    }
    Json(ApiResponse::ok(json!({ "added": added, "failed": failed })))
}

fn parse_proxy_line(line: &str, default_type: &str) -> Option<ProxyItem> {
    let mut proxy_type = default_type.to_lowercase();
    let mut body = line.trim();
    if let Some((scheme, rest)) = body.split_once("://") {
        let s = scheme.to_lowercase();
        if matches!(s.as_str(), "http" | "https" | "socks5" | "ssh") {
            proxy_type = s;
            body = rest;
        }
    }

    // Support: user:pass@host:port OR host:port:user:pass OR host:port
    let (host, port, user, pass) = if let Some((auth, hp)) = body.split_once('@') {
        let (u, p) = auth.split_once(':').unwrap_or((auth, ""));
        let (h, po) = hp.rsplit_once(':')?;
        (h.to_string(), po.parse::<i64>().ok()?, u.to_string(), p.to_string())
    } else {
        let parts: Vec<&str> = body.split(':').collect();
        if parts.len() < 2 {
            return None;
        }
        let h = parts[0].trim().to_string();
        let po = parts[1].trim().parse::<i64>().ok()?;
        let u = parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default();
        let p = parts.get(3).map(|s| s.trim().to_string()).unwrap_or_default();
        (h, po, u, p)
    };

    if host.is_empty() || port <= 0 || port > 65535 {
        return None;
    }

    Some(ProxyItem {
        id: String::new(),
        name: format!("{}:{}", host, port),
        proxy_type,
        host,
        port,
        proxy_user_name: user,
        proxy_password: pass,
        enable_socks5_udp: false,
        last_ip: String::new(),
        country_name: String::new(),
        country_code: String::new(),
        city: String::new(),
        time_zone: String::new(),
        latitude: None,
        longitude: None,
        languages: String::new(),
        latency_ms: None,
        status: 0,
        remark: String::new(),
        bound_count: 0,
        checked_time: String::new(),
        created_time: String::new(),
        is_public: true,
        allow_member_edit: false,
        tags: String::new(),
    })
}

async fn proxy_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(item): Json<ProxyItem>,
) -> Json<ApiResponse<ProxyItem>> {
    if !auth.has_perm("proxy:edit") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.update_proxy(&auth.user, &item) {
        Ok(Some(saved)) => Json(ApiResponse::ok(saved)),
        Ok(None) => Json(ApiResponse::err("代理不存在")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn proxy_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("proxy:delete") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_proxies(&auth.user, &[req.id]) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn proxy_delete_ids(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("proxy:delete") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.delete_proxies(&auth.user, &req.ids) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn proxy_check_plan(
    State(st): State<AppState>, auth: AuthUser, Json(req): Json<IdReq>,
) -> Json<ApiResponse<ProxyItem>> {
    if auth.is_api_key() || !auth.has_perm("proxy:check") || !auth.has_perm("proxy:list") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    match st.db.read_proxy(&req.id, &auth.user) {
        Ok(Some(proxy)) => Json(ApiResponse::ok(proxy)),
        Ok(None) => Json(ApiResponse::err("代理不存在或无权检测")),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn proxy_check_by_id(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<ProxyItem>> {
    if !auth.has_perm("proxy:check") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let Some(px) = st.db.read_proxy(&req.id, &auth.user).ok().flatten() else {
        return Json(ApiResponse::err("代理不存在"));
    };
    let cfg = ProxyConfig {
        proxy_type: px.proxy_type.clone(),
        host: px.host.clone(),
        port: px.port.max(0) as u16,
        username: px.proxy_user_name.clone(),
        password: px.proxy_password.clone(),
    };
    match check_proxy_and_geo(&cfg).await {
        Ok(geo) => {
            if let Err(e) = st.db.update_proxy_check_result(&auth.user, &req.id, true, Some(&geo)) { return Json(ApiResponse::err(e.to_string())); }
            match st.db.read_proxy(&req.id, &auth.user) {
                Ok(Some(updated)) => Json(ApiResponse::ok(updated)),
                _ => Json(ApiResponse::err("更新代理状态失败")),
            }
        }
        Err(e) => {
            let _ = st.db.update_proxy_check_result(&auth.user, &req.id, false, None);
            Json(ApiResponse::err(e.to_string()))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProxyCheckResultReq {
    id: String,
    ok: bool,
    #[serde(default)]
    geo: Option<IpGeoResult>,
}

async fn proxy_save_check_result(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyCheckResultReq>,
) -> Json<ApiResponse<ProxyItem>> {
    if !auth.has_perm("proxy:check") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if let Err(e) = st.db.update_proxy_check_result(&auth.user, &req.id, req.ok, req.geo.as_ref()) { return Json(ApiResponse::err(e.to_string())); }
    match st.db.read_proxy(&req.id, &auth.user) {
        Ok(Some(updated)) => Json(ApiResponse::ok(updated)),
        _ => Json(ApiResponse::err("代理不存在")),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckAgentReq {
    #[serde(default = "default_np")]
    proxy_type: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: i64,
    #[serde(default)]
    proxy_user_name: String,
    #[serde(default)]
    proxy_password: String,
}

async fn check_agent(_auth: AuthUser, Json(req): Json<CheckAgentReq>) -> Json<ApiResponse<IpGeoResult>> {
    let cfg = ProxyConfig {
        proxy_type: req.proxy_type,
        host: req.host,
        port: req.port.max(0) as u16,
        username: req.proxy_user_name,
        password: req.proxy_password,
    };
    match check_proxy_and_geo(&cfg).await {
        Ok(geo) => Json(ApiResponse::ok(geo)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== WINDOW BOUNDS ROUTES ====================

async fn window_bounds(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(mut layout): Json<WindowBoundsRequest>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    layout.ids = arrangement_window_ids(&st, &auth, &layout.ids, &layout.seqlist).await?;
    if layout.ids.is_empty() {
        return Ok(Json(ApiResponse::ok(json!({ "arranged": 0 }))));
    }
    layout.seqlist.clear();
    let result = st.desktop.call(&auth.user.id, Command::ArrangeCustom { layout }).await?;
    Ok(Json(ApiResponse::ok(result)))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct FlexableBoundsReq {
    #[serde(default)]
    seqlist: Vec<i64>,
    #[serde(default = "default_asc_str")]
    order_by: String,
}
fn default_asc_str() -> String { "asc".into() }

async fn window_bounds_flexable(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<FlexableBoundsReq>>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let request = body.map(|b| b.0).unwrap_or_default();
    let ids = arrangement_window_ids(&st, &auth, &[], &request.seqlist).await?;
    if ids.is_empty() {
        return Ok(Json(ApiResponse::ok(json!({ "arranged": 0 }))));
    }
    let command = Command::ArrangeFlexable { ids, order_by: request.order_by };
    let result = st.desktop.call(&auth.user.id, command).await?;
    Ok(Json(ApiResponse::ok(result)))
}

async fn arrangement_window_ids(
    st: &AppState,
    auth: &AuthUser,
    requested_ids: &[String],
    requested_sequences: &[i64],
) -> Result<Vec<String>, ApiError> {
    lifecycle_permission(auth, "browser:open")?;
    // Explicit IDs are checked even when the requested windows are closed.
    let opened;
    let candidates = if requested_ids.is_empty() {
        opened = st.browser.opened_window_ids(requested_sequences).await;
        opened.as_slice()
    } else {
        requested_ids
    };
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let mut visible = st.db.visible_profile_ids(&auth.user, candidates, true)
        .map_err(|_| api_error(StatusCode::INTERNAL_SERVER_ERROR, "无法确认窗口权限"))?;
    if requested_ids.is_empty() {
        return Ok(visible);
    }
    if requested_ids.iter().collect::<HashSet<_>>().len() != visible.len() {
        return Err(api_error(StatusCode::FORBIDDEN, "无权操作该窗口"));
    }
    st.browser.retain_opened_windows(&mut visible).await;
    Ok(visible)
}

// ==================== KERNEL & CONFIG ROUTES ====================

async fn kernel_status(State(st): State<AppState>) -> Json<ApiResponse<KernelStatus>> {
    Json(ApiResponse::ok(st.kernel.status().await))
}

#[derive(Deserialize)]
struct SetPathReq {
    path: String,
}

async fn kernel_set_path(
    State(st): State<AppState>,
    Json(req): Json<SetPathReq>,
) -> Json<ApiResponse<KernelStatus>> {
    match st.kernel.set_kernel_path(&req.path) {
        Ok(_) => Json(ApiResponse::ok(st.kernel.status().await)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn kernel_download(State(st): State<AppState>) -> Json<ApiResponse<Value>> {
    match st.kernel.start_download_latest().await {
        Ok(_) => Json(ApiResponse::ok(json!({ "started": true }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

fn settings_session(auth: Result<AuthUser, AuthRejection>) -> Result<Option<AuthUser>, AuthRejection> {
    if crate::is_production() {
        auth.map(Some)
    } else {
        Ok(None)
    }
}

async fn configs_all(
    State(st): State<AppState>,
    auth: Result<AuthUser, AuthRejection>,
) -> Result<Json<ApiResponse<AppSettings>>, AuthRejection> {
    let session = settings_session(auth)?;
    let team = session.as_ref().map(|auth| auth.user.team_id.as_str());
    let kpath = st
        .kernel
        .find_chrome_executable()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut cfg = st.db.get_scoped_app_settings(team, &st.default_cache_dir, &kpath);
    cfg.server_port = st.server_port;
    Ok(Json(ApiResponse::ok(cfg)))
}

async fn configs_kernel_path(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let can_manage = auth.has_perm("setting:manage");
    if auth.is_api_key() || !(can_manage || auth.has_perm("browser:open")) {
        return Err(api_error(StatusCode::FORBIDDEN, "无权读取已保存的浏览器内核路径"));
    }
    let team = crate::is_production().then_some(auth.user.team_id.as_str());
    let path = st
        .db
        .try_scoped_setting(team, "kernel_path")
        .map_err(|_| api_error(StatusCode::SERVICE_UNAVAILABLE, "无法读取已保存的浏览器内核路径"))?
        .filter(|path| !path.trim().is_empty());
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ApiResponse::ok(json!({"kernelPath": path, "canManage": can_manage}))),
    ))
}

async fn configs_save(
    State(st): State<AppState>,
    auth: Result<AuthUser, AuthRejection>,
    Json(map): Json<HashMap<String, Value>>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let session = settings_session(auth)
        .map_err(|_| api_error(StatusCode::UNAUTHORIZED, "未登录或登录已失效，请重新登录"))?;
    if session.as_ref().is_some_and(|auth| !auth.has_perm("setting:manage")) {
        return Err(api_error(StatusCode::FORBIDDEN, "无修改系统设置权限"));
    }
    let team = session.as_ref().map(|auth| auth.user.team_id.as_str());
    let mut entries = std::collections::BTreeMap::new();
    for (k, v) in map {
        let val_str = match v {
            Value::String(s) => s,
            Value::Bool(b) => if b { "true".into() } else { "false".into() },
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        };
        let key_norm = match k.as_str() {
            "cacheDir" => "cache_dir",
            "kernelPath" => "kernel_path",
            "batchOpenIntervalMs" => "batch_open_interval_ms",
            "perfGuardEnabled" => "perf_guard_enabled",
            "maxMemPercent" => "max_mem_percent",
            "minFreeDiskGb" => "min_free_disk_gb",
            "serverPort" => "server_port",
            other => other,
        };
        if entries.insert(key_norm.to_owned(), val_str.clone()).is_some_and(|old| old != val_str) {
            return Ok(Json(ApiResponse::err("相同配置项包含不同的值")));
        }
    }
    if st.db.save_app_settings(team, entries).is_err() {
        return Ok(Json(ApiResponse::err("无法保存系统设置，请重试")));
    }
    Ok(Json(ApiResponse::ok_empty()))
}
