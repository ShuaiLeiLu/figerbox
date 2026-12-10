use super::{auth_routes::AuthUser, AppState};
use crate::models::ApiResponse;
use axum::{extract::State, Json};
use rand::seq::SliceRandom;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPublishReq {
    pub ids: Vec<String>,
    pub is_public: bool,
    #[serde(default)]
    pub allow_member_edit: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDupCheckReq {
    pub proxy_type: String,
    pub host: String,
    pub port: i64,
    #[serde(default)]
    pub proxy_user_name: String,
    #[serde(default)]
    pub proxy_password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyRandomAssignReq {
    pub browser_ids: Vec<String>,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub unbound_only: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuotaReq {
    pub id: String,
    pub max_browsers: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserBatchStatusReq {
    pub ids: Vec<String>,
    pub status: i64,
}

pub async fn proxy_publish(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyPublishReq>,
) -> Json<ApiResponse<Value>> {
    if auth.user.user_type > 2 {
        return Json(ApiResponse::err("仅主账号或管理员可设置代理公开状态"));
    }
    match st
        .db
        .set_proxies_public(&auth.user, &req.ids, req.is_public, req.allow_member_edit)
    {
        Ok(updated) => {
            st.db.record_user_action(
                &auth.user,
                "proxies",
                if req.is_public { "公开代理给员工" } else { "取消公开代理" },
                "",
                &format!("调整 {} 条代理公开权限", updated),
            );
            Json(ApiResponse::ok(json!({ "updated": updated })))
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn proxy_check_duplicate(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyDupCheckReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.check_proxy_duplicate(
        &auth.user.team_id,
        &req.proxy_type,
        &req.host,
        req.port,
        &req.proxy_user_name,
        &req.proxy_password,
    ) {
        Ok(dup) => Json(ApiResponse::ok(json!({ "duplicate": dup }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn proxy_random_assign(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ProxyRandomAssignReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:update:single") {
        return Json(ApiResponse::err("无修改窗口权限"));
    }
    let (all_proxies, _) = match st.db.list_proxies_for_user(&auth.user, 0, 5000, "", "") {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    let mut candidates: Vec<_> = all_proxies
        .into_iter()
        .filter(|p| {
            if req.unbound_only && p.bound_count > 0 {
                return false;
            }
            if !req.tag.trim().is_empty() && !p.tags.contains(req.tag.trim()) {
                return false;
            }
            true
        })
        .collect();
    if candidates.is_empty() {
        return Json(ApiResponse::err(if req.unbound_only {
            "暂无未绑定的可用代理IP"
        } else {
            "没有可用的代理IP"
        }));
    }
    {
        let mut rng = rand::thread_rng();
        candidates.shuffle(&mut rng);
    }

    let mut assigned = 0usize;
    for (i, bid) in req.browser_ids.iter().enumerate() {
        if !st.db.can_access_profile(&auth.user, bid).unwrap_or(false) {
            continue;
        }
        let px = &candidates[i % candidates.len()];
        if st
            .db
            .update_profile_proxy(
                &auth.user,
                &[bid.clone()],
                3,
                &px.id,
                &px.proxy_type,
                &px.host,
                px.port,
                &px.proxy_user_name,
                &px.proxy_password,
                px.enable_socks5_udp,
            )
            .is_ok()
        {
            assigned += 1;
        }
    }
    Json(ApiResponse::ok(json!({ "assigned": assigned })))
}

pub async fn user_set_quota(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserQuotaReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.set_user_quota(&auth.user, &req.id, req.max_browsers) {
        Ok(_) => {
            st.db.record_user_action(
                &auth.user,
                "users",
                "设置员工额度",
                &req.id,
                &format!("设置员工可创建窗口额度为 {}", req.max_browsers),
            );
            Json(ApiResponse::ok_empty())
        }
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn user_batch_status(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UserBatchStatusReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("user:manage") && auth.user.user_type > 2 {
        return Json(ApiResponse::err("无员工管理权限"));
    }
    match st.db.batch_toggle_users(&auth.user, &req.ids, req.status) {
        Ok(updated) => Json(ApiResponse::ok(json!({ "updated": updated }))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn dashboard_overview(
    State(st): State<AppState>,
    auth: AuthUser,
) -> Json<ApiResponse<Value>> {
    let opened = st.browser.get_opened_ids().await.len() as i64;
    match st.db.get_dashboard_overview(&auth.user, opened) {
        Ok(v) => Json(ApiResponse::ok(v)),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct TotpReq {
    pub secret: String,
}

pub async fn utils_generate_totp(
    _auth: AuthUser,
    Json(req): Json<TotpReq>,
) -> Json<ApiResponse<Value>> {
    match crate::auth::totp::generate_totp_now(&req.secret) {
        Ok((code, remaining)) => Json(ApiResponse::ok(json!({
            "code": code,
            "remainingSeconds": remaining
        }))),
        Err(e) => Json(ApiResponse::err(e)),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckDupUserReq {
    pub platform: String,
    pub username: String,
    #[serde(default)]
    pub exclude_id: String,
}

pub async fn browser_check_dup_username(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CheckDupUserReq>,
) -> Json<ApiResponse<Value>> {
    let plat = req.platform.trim();
    let uname = req.username.trim();
    if plat.is_empty() || uname.is_empty() {
        return Json(ApiResponse::ok(json!({ "duplicate": false })));
    }
    let (all, _) = match st.db.list_profiles_scoped(&auth.user, 0, 10000, "", "", "all", "", "seq", "asc", None) {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    let dup = all.into_iter().any(|p| {
        p.id != req.exclude_id
            && p.platform.trim().eq_ignore_ascii_case(plat)
            && p.username.trim().eq_ignore_ascii_case(uname)
    });
    Json(ApiResponse::ok(json!({ "duplicate": dup })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractProxyApiReq {
    pub extract_url: String,
    #[serde(default = "def_socks5_proto")]
    pub protocol: String,
}
fn def_socks5_proto() -> String { "socks5".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshProxyUrlReq {
    pub refresh_url: String,
}

/// 1:1 BitBrowser Dynamic API Proxy Extraction (parses ip:port or ip:port:user:pass + checks IP history).
pub async fn proxy_extract_api(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<ExtractProxyApiReq>,
) -> Json<ApiResponse<Value>> {
    let url = req.extract_url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Json(ApiResponse::err("请填写正确的提取链接 URL (http:// 或 https://)"));
    }
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
    {
        Ok(c) => c,
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    let text = match client.get(url).send().await {
        Ok(resp) => match resp.text().await {
            Ok(t) => t,
            Err(e) => return Json(ApiResponse::err(format!("读取提取结果失败: {}", e))),
        },
        Err(e) => return Json(ApiResponse::err(format!("未能请求到数据，请检查API链接: {}", e))),
    };
    let first_line = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && l.contains(':'))
        .unwrap_or("");
    if first_line.is_empty() {
        return Json(ApiResponse::err("未能解析出有效代理IP，请将API返回格式设为 text/txt"));
    }
    let clean = first_line
        .strip_prefix("http://")
        .or_else(|| first_line.strip_prefix("https://"))
        .or_else(|| first_line.strip_prefix("socks5://"))
        .unwrap_or(first_line);
    let parts: Vec<&str> = clean.split(':').collect();
    if parts.len() < 2 {
        return Json(ApiResponse::err("代理提取结果格式错误"));
    }
    let host = parts[0].trim().to_string();
    let Ok(port) = parts[1].trim().parse::<i64>() else {
        return Json(ApiResponse::err("代理提取端口无效"));
    };
    let username = parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default();
    let password = parts.get(3).map(|s| s.trim().to_string()).unwrap_or_default();

    // Check if IP was ever used in this team's profiles
    let used_before = st
        .db
        .list_profiles_scoped(&auth.user, 0, 10000, "", "", "all", &host, "seq", "desc", None)
        .map(|(list, _)| list.iter().any(|p| p.last_ip == host || p.host == host))
        .unwrap_or(false);

    Json(ApiResponse::ok(json!({
        "proxyType": req.protocol,
        "host": host,
        "port": port,
        "proxyUserName": username,
        "proxyPassword": password,
        "usedBefore": used_before
    })))
}

pub async fn proxy_refresh_url(
    _auth: AuthUser,
    Json(req): Json<RefreshProxyUrlReq>,
) -> Json<ApiResponse<Value>> {
    let url = req.refresh_url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Json(ApiResponse::err("请输入有效的刷新 URL"));
    }
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
    {
        Ok(c) => c,
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    match client.get(url).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            Json(ApiResponse::ok(json!({
                "status": status,
                "body": body.chars().take(200).collect::<String>()
            })))
        }
        Err(e) => Json(ApiResponse::err(format!("刷新代理IP失败: {}", e))),
    }
}

// ==================== WINDOW TODOS (1:1 BitBrowser) ====================

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TodoListReq {
    #[serde(default)]
    pub browser_id: String,
    #[serde(default = "def_all_todo")]
    pub status: String,
}
fn def_all_todo() -> String { "all".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoAddReq {
    pub browser_id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "def_p1")]
    pub priority: String,
}
fn def_p1() -> String { "P1".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoUpdateReq {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Deserialize)]
pub struct TodoDeleteReq {
    pub id: String,
}

pub async fn todo_list(
    State(st): State<AppState>,
    auth: AuthUser,
    body: Option<Json<TodoListReq>>,
) -> Json<ApiResponse<Value>> {
    let req = body.map(|b| b.0).unwrap_or_default();
    match st.db.list_todos(&auth.user.team_id, &req.browser_id, &req.status) {
        Ok(list) => Json(ApiResponse::ok(json!(list))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn todo_add(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TodoAddReq>,
) -> Json<ApiResponse<Value>> {
    match st
        .db
        .add_todo(&auth.user, &req.browser_id, &req.title, &req.description, &req.priority)
    {
        Ok(t) => Json(ApiResponse::ok(json!(t))),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn todo_update(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TodoUpdateReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.update_todo(
        &auth.user.team_id,
        &req.id,
        req.title.as_deref(),
        req.description.as_deref(),
        req.priority.as_deref(),
        req.status.as_deref(),
    ) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

pub async fn todo_delete(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TodoDeleteReq>,
) -> Json<ApiResponse<Value>> {
    match st.db.delete_todo(&auth.user.team_id, &req.id) {
        Ok(_) => Json(ApiResponse::ok_empty()),
        Err(e) => Json(ApiResponse::err(e.to_string())),
    }
}

// ==================== SMART SEARCH (Multi-condition AND) ====================

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartSearchCondition {
    pub field: String, // "name" | "remark" | "seq" | "host" | "proxyType" | "tags" | "platform"
    #[serde(default = "def_contains")]
    pub op: String, // "contains" | "eq" | "range"
    pub value: String,
    #[serde(default)]
    pub value_end: String,
}
fn def_contains() -> String { "contains".into() }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartSearchReq {
    #[serde(default)]
    pub page: i64,
    #[serde(default = "def_ss_ps")]
    pub page_size: i64,
    #[serde(default)]
    pub conditions: Vec<SmartSearchCondition>,
}
fn def_ss_ps() -> i64 { 20 }

pub async fn browser_smart_search(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SmartSearchReq>,
) -> Json<ApiResponse<Value>> {
    if !auth.has_perm("browser:list") {
        return Json(ApiResponse::err("无查看窗口权限"));
    }
    let (all, _) = match st
        .db
        .list_profiles_scoped(&auth.user, 0, 10000, "", "", "all", "", "seq", "desc", None)
    {
        Ok(v) => v,
        Err(e) => return Json(ApiResponse::err(e.to_string())),
    };
    let opened = st.browser.get_opened_ids().await;
    let filtered: Vec<_> = all
        .into_iter()
        .filter(|p| {
            req.conditions.iter().all(|c| {
                let v = c.value.trim().to_lowercase();
                if v.is_empty() && c.op != "range" {
                    return true;
                }
                match c.field.as_str() {
                    "seq" => {
                        if c.op == "range" {
                            let a = c.value.trim().parse::<i64>().unwrap_or(0);
                            let b = c.value_end.trim().parse::<i64>().unwrap_or(999_999);
                            p.seq >= a && p.seq <= b
                        } else {
                            p.seq.to_string() == v
                        }
                    }
                    "name" => if c.op == "eq" { p.name.to_lowercase() == v } else { p.name.to_lowercase().contains(&v) },
                    "remark" => p.remark.to_lowercase().contains(&v),
                    "host" => p.host.to_lowercase().contains(&v) || p.last_ip.to_lowercase().contains(&v),
                    "proxyType" => p.proxy_type.to_lowercase() == v,
                    "tags" => p.tags.to_lowercase().contains(&v),
                    "platform" => p.platform.to_lowercase().contains(&v),
                    _ => true,
                }
            })
        })
        .map(|mut p| {
            if opened.contains(&p.id) {
                p.status = 1;
            }
            p
        })
        .collect();
    let total = filtered.len() as i64;
    let offset = (req.page.max(0) * req.page_size.max(1)) as usize;
    let page_list: Vec<_> = filtered
        .into_iter()
        .skip(offset)
        .take(req.page_size.max(1) as usize)
        .collect();
    Json(ApiResponse::ok(json!({
        "page": req.page,
        "pageSize": req.page_size,
        "totalNum": total,
        "list": page_list
    })))
}
