pub mod auth_routes;
pub mod batch_routes;
mod desktop_bridge;
pub mod extension_routes;
pub mod feedback_routes;
pub mod logs_routes;
pub mod recycle_routes;
pub mod setting_routes;
pub mod step6_routes;
pub mod v2_routes;

use auth_routes::{AuthRejection, AuthUser};
use desktop_bridge::{api_error, ApiError, Command, DesktopBridge};
use crate::browser::{cdp, BrowserManager, RunningBrowser, WindowBoundsRequest};
use crate::db::Database;
use crate::fingerprint::{
    build_chromium_args_str, build_profile_preferences_patch, generate_random_fingerprint,
};
use crate::kernel::KernelManager;
use crate::models::*;
use crate::proxy::{check_proxy_and_geo, ProxyConfig};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
    Json, Router,
};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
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
        // SSE & Stats
        .route("/sse", get(sse_handler))
        .route("/stats", get(get_stats))
        // Browser Window CRUD & Lifecycle (1:1 BitBrowser local API)
        .route("/browser/list", post(browser_list))
        .route("/browser/detail", post(browser_detail))
        .route("/browser/add", post(browser_save))
        .route("/browser/update", post(browser_save))
        .route("/browser/delete", post(browser_delete))
        .route("/browser/delete/ids", post(browser_delete_ids))
        .route("/browser/recycle", post(recycle_routes::browser_move_to_recycle))
        .route("/recycle/list", post(recycle_routes::recycle_list))
        .route("/recycle/recover", post(recycle_routes::recycle_recover))
        .route("/recycle/recover/all", post(recycle_routes::recycle_recover_all))
        .route("/recycle/delete", post(recycle_routes::recycle_delete))
        .route("/recycle/delete/all", post(recycle_routes::recycle_delete_all))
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
        .route("/extension/package", post(extension_routes::extension_package))
        .route("/browser/cookies/clear-batch", post(recycle_routes::browser_cookies_clear_batch))
        // Batch Operations, Clone, Import/Export, Favorites, Tags, Cookie Backup (1:1 BitBrowser)
        .route("/browser/batch-add", post(batch_routes::browser_batch_add))
        .route("/browser/clone", post(batch_routes::browser_clone))
        .route("/browser/favorite", post(batch_routes::browser_favorite))
        .route("/browser/batch-sort", post(batch_routes::browser_batch_sort))
        .route("/browser/remark/batch", post(batch_routes::browser_batch_remark_mode))
        .route("/browser/batch-config", post(batch_routes::browser_batch_config))
        .route("/browser/export", post(batch_routes::browser_export))
        .route("/browser/import", post(batch_routes::browser_import))
        .route("/browser/cookies/export", post(batch_routes::browser_cookies_export))
        .route("/browser/cookies/import-batch", post(batch_routes::browser_cookies_import_batch))
        .route("/browser/cookies/backup", post(batch_routes::browser_cookies_backup))
        .route("/browser/cookies/restore", post(batch_routes::browser_cookies_restore))
        .route("/tag/list", post(batch_routes::tag_list).get(batch_routes::tag_list))
        .route("/tag/add", post(batch_routes::tag_add))
        .route("/tag/delete", post(batch_routes::tag_delete))
        .route("/group/transfer", post(batch_routes::group_transfer))
        .route("/group/delete/ids", post(batch_routes::group_delete_ids))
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
        .route("/browser/proxy/update", post(browser_proxy_update))
        .route("/browser/remark/update", post(browser_remark_update))
        .route("/browser/cookies/get", post(browser_cookies_get))
        .route("/browser/cookies/set", post(browser_cookies_set))
        .route("/browser/cookies/clear", post(browser_cookies_clear))
        .route("/cache/clear", post(cache_clear))
        .route("/cache/clear/exceptExtensions", post(cache_clear_except_ext))
        // Group Management (1:1 BitBrowser local API)
        .route("/group/list", post(group_list))
        .route("/group/add", post(group_add))
        .route("/group/edit", post(group_edit))
        .route("/group/delete", post(group_delete))
        .route("/group/detail", post(group_detail))
        // Proxy IP Pool Management & Detection
        .route("/proxy/list", post(proxy_list))
        .route("/proxy/add", post(proxy_add))
        .route("/proxy/batch-add", post(proxy_batch_add))
        .route("/proxy/update", post(proxy_update))
        .route("/proxy/delete", post(proxy_delete))
        .route("/proxy/delete/ids", post(proxy_delete_ids))
        .route("/proxy/check", post(proxy_check_by_id))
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
        .route("/rpa/save", post(v2_routes::rpa_save))
        .route("/rpa/status", post(v2_routes::rpa_status))
        .route("/rpa/delete", post(v2_routes::rpa_delete))
        .route("/rpa/log/add", post(v2_routes::rpa_log_add))
        .route("/rpa/logs", post(v2_routes::rpa_logs_list))
        .route("/sync/profile/push", post(v2_routes::sync_profile_push))
        .route("/sync/profile/pull", post(v2_routes::sync_profile_pull))
        .route("/sync/profile/clear", post(v2_routes::sync_profile_clear))
        .route("/checkagent", post(check_agent))
        // Settings
        .route("/configs/all", get(configs_all).post(configs_all))
        .route("/configs/save", post(configs_save))
        .route("/configs/extended", get(setting_routes::configs_extended_get).post(setting_routes::configs_extended_get))
        .route("/configs/extended/save", post(setting_routes::configs_extended_save))
        .route("/configs/api-token/reset", post(setting_routes::configs_reset_api_token))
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
}

fn default_page_size() -> i64 { 20 }

async fn browser_list(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<BrowserListReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:list") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let opened_ids = st.browser.get_opened_ids().await;
    let opening_ids = st.browser.get_opening_ids().await;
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

    match st.db.list_profiles_scoped(
        &auth.user,
        req.page,
        req.page_size,
        &req.group_id,
        &req.owner_id,
        &req.scope_tab,
        kw,
        &req.sort_by,
        &req.sort,
        filter_opened,
    ) {
        Ok((mut list, total)) => {
            for item in &mut list {
                if opened_ids.contains(&item.id) {
                    item.status = 1;
                } else if opening_ids.contains(&item.id) {
                    item.status = 2;
                } else {
                    item.status = 0;
                }
            }
            Json(ApiResponse::ok(json!({
                "page": req.page,
                "pageSize": req.page_size,
                "totalNum": total,
                "list": list
            })))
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
    Json(mut profile): Json<BrowserProfile>,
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
        if !st.db.can_access_profile(&auth.user, &profile.id).unwrap_or(false) {
            return Json(ApiResponse::err("无权编辑该窗口"));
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
    if profile.browser_finger_print.seed == 0 {
        profile.browser_finger_print = generate_random_fingerprint(Some(&profile.browser_finger_print.os_name));
    }
    match st.db.save_profile(&profile) {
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
                let _ = st
                    .db
                    .set_profile_owner(&saved.id, &auth.user.team_id, &auth.user.id);
                saved.owner_id = auth.user.id.clone();
                saved.owner_name = auth.user.username.clone();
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
            Json(ApiResponse::ok(saved))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn browser_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    if !st.db.can_access_profile(&auth.user, &req.id).unwrap_or(false) {
        return Json(ApiResponse::err("无权删除该窗口"));
    }
    let _ = st.browser.close_browser(&req.id).await;
    let _ = st.browser.clear_cache(&[req.id.clone()], false).await;
    match st.db.delete_profiles(&[req.id.clone()]) {
        Ok(_) => {
            st.db.record_user_action(&auth.user, "browsers", "彻底删除窗口", &req.id, "彻底删除窗口");
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn browser_delete_ids(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:delete:forever") {
        return Json(ApiResponse::err("无操作权限，联系主账号授权！"));
    }
    let allowed: Vec<String> = req
        .ids
        .into_iter()
        .filter(|id| st.db.can_access_profile(&auth.user, id).unwrap_or(false))
        .collect();
    for id in &allowed {
        let _ = st.browser.close_browser(id).await;
    }
    let _ = st.browser.clear_cache(&allowed, false).await;
    match st.db.delete_profiles(&allowed) {
        Ok(_) => Json(ApiResponse::ok_empty()),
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
    let mut ids = st.browser.get_opened_ids().await;
    ids.extend(st.browser.get_opening_ids().await);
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
        st.db.get_proxy(&profile.proxy_id).ok().flatten()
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
            id: self.id,
            seq: self.seq,
            pid: self.pid,
            debug_port: 0,
            ws_endpoint: self.ws,
            http_endpoint: self.http,
            proxy_bridge_key: None,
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
        .await;
    Ok(Json(ApiResponse::ok_empty()))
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
}

async fn browser_event_closed(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventClosedReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    st.browser
        .record_external_closed(&req.id, req.seq, req.pid, req.bounds)
        .await;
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
}

async fn browser_event_last_ip(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<EventLastIpReq>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    check_desktop_event(&st, &auth, &req.id)?;
    let _ = st
        .db
        .update_profile_last_ip(&req.id, &req.ip, &req.country_name, &req.country_code);
    let _ = st.sse_tx.send(SseMessage {
        event: "sync-last-ip".into(),
        data: json!({
            "browserId": req.id,
            "ip": req.ip,
            "countryName": req.country_name,
            "countryCode": req.country_code
        }),
    });
    Ok(Json(ApiResponse::ok_empty()))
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
}

async fn browser_fp_random(
    State(st): State<AppState>,
    body: Option<Json<RandomFpReq>>,
) -> Json<ApiResponse<BrowserFingerPrint>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    let fp = generate_random_fingerprint(req.os_name.as_deref());
    if let Some(bid) = req.browser_id.filter(|s| !s.is_empty()) {
        if let Ok(Some(mut profile)) = st.db.get_profile(&bid) {
            profile.browser_finger_print = fp.clone();
            let _ = st.db.save_profile(&profile);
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
    match st.db.update_profile_group(&req.ids, &req.group_id) {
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
    match st.db.update_profile_remark(&req.ids, &req.remark) {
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

async fn cache_clear(
    State(st): State<AppState>,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Vec<String>>> {
    match st.browser.clear_cache(&req.ids, false).await {
        Ok(c) => Json(ApiResponse::ok(c)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn cache_clear_except_ext(
    State(st): State<AppState>,
    Json(req): Json<IdsReq>,
) -> Json<ApiResponse<Vec<String>>> {
    match st.browser.clear_cache(&req.ids, true).await {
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
    match st.db.add_group(name, req.sort_num, &req.remark) {
        Ok(g) => {
            let _ = st.db.set_group_owner(&g.id, &auth.user.team_id, &auth.user.id);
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
    match st.db.edit_group(&req.id, name, req.sort_num, &req.remark) {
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
        Ok(None) => Json(ApiResponse::err("分组不存在")),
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
    match st.db.delete_group(&req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

async fn group_detail(
    State(st): State<AppState>,
    Json(req): Json<IdReq>,
) -> Json<ApiResponse<Group>> {
    match st.db.get_group(&req.id) {
        Ok(Some(g)) => Json(ApiResponse::ok(g)),
        Ok(None) => Json(ApiResponse::err("分组不存在")),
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
    match st.db.add_proxy(&item) {
        Ok(saved) => {
            let _ = st
                .db
                .set_proxy_owner(&saved.id, &auth.user.team_id, &auth.user.id);
            Json(ApiResponse::ok(saved))
        }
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
            if let Ok(saved) = st.db.add_proxy(&item) {
                let _ = st
                    .db
                    .set_proxy_owner(&saved.id, &auth.user.team_id, &auth.user.id);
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
    match st.db.update_proxy(&item) {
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
    match st.db.delete_proxies(&[req.id]) {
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
    match st.db.delete_proxies(&req.ids) {
        Ok(_) => Json(ApiResponse::ok_empty()),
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
    let Some(px) = st.db.get_proxy(&req.id).ok().flatten() else {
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
            let _ = st.db.update_proxy_check_result(&req.id, true, Some(&geo));
            match st.db.get_proxy(&req.id) {
                Ok(Some(updated)) => Json(ApiResponse::ok(updated)),
                _ => Json(ApiResponse::err("更新代理状态失败")),
            }
        }
        Err(e) => {
            let _ = st.db.update_proxy_check_result(&req.id, false, None);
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
    let _ = st
        .db
        .update_proxy_check_result(&req.id, req.ok, req.geo.as_ref());
    match st.db.get_proxy(&req.id) {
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
    for id in requested_ids {
        profile_permission(st, auth, id)?;
    }
    let opened = st.browser.get_opened_list().await;
    Ok(opened.into_iter()
        .filter(|window| {
            if !requested_ids.is_empty() {
                return requested_ids.contains(&window.id);
            }
            (requested_sequences.is_empty() || requested_sequences.contains(&window.seq))
                && st.db.can_access_profile(&auth.user, &window.id).unwrap_or(false)
        })
        .map(|window| window.id)
        .collect())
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
        if let Err(e) = st.db.set_scoped_setting(team, key_norm, &val_str) {
            return Ok(Json(ApiResponse::err(e.to_string())));
        }
    }
    Ok(Json(ApiResponse::ok_empty()))
}
