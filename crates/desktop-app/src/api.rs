//! Pure-Rust HTTP API client for `bitbrowser-backend` (ported from `src/api.ts`).

use crate::models::*;
use reqwest::blocking::Client;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{sync::RwLock, time::Duration};

pub struct BackendClient {
    http: Client,
    base_url: RwLock<String>,
    token: RwLock<String>,
}

#[allow(dead_code)]
impl BackendClient {
    pub fn new(base_url: String, token: String) -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(18))
            .pool_max_idle_per_host(8)
            .pool_idle_timeout(Duration::from_secs(60))
            .tcp_nodelay(true)
            .http2_adaptive_window(true)
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            base_url: RwLock::new(base_url.trim_end_matches('/').to_owned()),
            token: RwLock::new(token),
        }
    }

    pub fn base_url(&self) -> String {
        self.base_url.read().unwrap().clone()
    }

    pub fn set_base_url(&self, url: &str) {
        *self.base_url.write().unwrap() = url.trim().trim_end_matches('/').to_owned();
    }

    pub fn token(&self) -> String {
        self.token.read().unwrap().clone()
    }

    pub fn set_token(&self, token: &str) {
        *self.token.write().unwrap() = token.trim().to_owned();
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str, skip_auth: bool) -> Result<T, String> {
        self.request::<Value, T>("GET", path, None, skip_auth)
    }

    pub fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        skip_auth: bool,
    ) -> Result<T, String> {
        self.request("POST", path, Some(body), skip_auth)
    }

    fn request<B: Serialize, T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&B>,
        skip_auth: bool,
    ) -> Result<T, String> {
        let base = self.base_url();
        let url = format!("{base}{path}");
        let tok = self.token();

        let mut req = match method {
            "GET" => self.http.get(&url),
            _ => self.http.post(&url),
        };
        if !skip_auth && !tok.is_empty() {
            req = req.bearer_auth(&tok);
        }
        if let Some(b) = body {
            req = req.json(b);
        } else if method == "POST" {
            req = req.json(&json!({}));
        }

        let resp = req
            .send()
            .map_err(|e| format!("无法连接服务端，请检查网络或服务地址（{e}）"))?;
        let status = resp.status();
        if status.as_u16() == 401 && !skip_auth {
            return Err("登录已失效，请重新登录".into());
        }
        let parsed: ApiResponse<T> = resp
            .json()
            .map_err(|e| format!("服务端响应解析失败（HTTP {}）：{e}", status.as_u16()))?;
        if !parsed.success {
            return Err(parsed.msg.unwrap_or_else(|| format!("请求失败 ({path})")));
        }
        parsed
            .data
            .ok_or_else(|| format!("服务端未返回数据 ({path})"))
    }

    // ---- Auth ----
    pub fn login(
        &self,
        username: &str,
        password: &str,
        totp_code: Option<&str>,
    ) -> Result<Value, String> {
        self.post(
            "/auth/login",
            &json!({
                "username": username,
                "password": password,
                "totpCode": totp_code.filter(|s| !s.is_empty()),
            }),
            true,
        )
    }

    pub fn register(&self, username: &str, password: &str, name: &str) -> Result<Value, String> {
        self.post(
            "/auth/register",
            &json!({ "username": username, "password": password, "name": name }),
            true,
        )
    }

    pub fn me(&self) -> Result<UserAccount, String> {
        self.get("/auth/me", false)
    }

    pub fn logout(&self) -> Result<Value, String> {
        self.post("/auth/logout", &json!({}), false)
    }

    pub fn change_password(&self, old_password: &str, new_password: &str) -> Result<Value, String> {
        self.post(
            "/auth/change-password",
            &json!({ "oldPassword": old_password, "newPassword": new_password }),
            false,
        )
    }

    // ---- Dashboard ----
    pub fn dashboard_overview(&self) -> Result<DashboardOverview, String> {
        self.get("/dashboard/overview", false)
    }

    // ---- Browsers ----
    pub fn list_browsers(
        &self,
        page: usize,
        page_size: usize,
        group_id: &str,
        keyword: &str,
        opened_only: Option<bool>,
    ) -> Result<PagedResult<BrowserProfile>, String> {
        let mut body = json!({
            "page": page,
            "pageSize": page_size,
            "groupId": group_id,
            "keyword": keyword,
        });
        if let Some(o) = opened_only {
            body["opened"] = json!(o);
        }
        self.post("/browser/list", &body, false)
    }

    pub fn save_browser(&self, payload: &Value) -> Result<BrowserProfile, String> {
        self.post("/browser/update", payload, false)
    }

    pub fn batch_create_browsers(&self, payload: &Value) -> Result<Value, String> {
        self.post("/browser/batch-add", payload, false)
    }

    pub fn clone_browser(&self, id: &str, count: usize, random_fp: bool) -> Result<Value, String> {
        self.post(
            "/browser/clone",
            &json!({ "id": id, "count": count, "randomFingerprint": random_fp }),
            false,
        )
    }

    pub fn recycle_browsers(&self, ids: &[String]) -> Result<Value, String> {
        self.post("/browser/recycle", &json!({ "ids": ids }), false)
    }

    pub fn random_fingerprint(&self, os_name: &str) -> Result<BrowserFingerPrint, String> {
        self.post(
            "/browser/fingerprint/random",
            &json!({ "osName": os_name }),
            false,
        )
    }

    pub fn set_favorite(&self, ids: &[String], fav: bool) -> Result<Value, String> {
        self.post(
            "/browser/favorite",
            &json!({ "ids": ids, "isFavorite": fav }),
            false,
        )
    }

    pub fn batch_update_group(&self, ids: &[String], group_id: &str) -> Result<Value, String> {
        self.post(
            "/browser/group/update",
            &json!({ "ids": ids, "groupId": group_id }),
            false,
        )
    }

    // ---- Groups ----
    pub fn list_groups(&self) -> Result<PagedResult<Group>, String> {
        self.post("/group/list", &json!({ "page": 0, "pageSize": 200 }), false)
    }

    pub fn add_group(&self, name: &str, sort_num: i64, remark: &str) -> Result<Group, String> {
        self.post(
            "/group/add",
            &json!({ "groupName": name, "sortNum": sort_num, "remark": remark }),
            false,
        )
    }

    pub fn delete_group(&self, id: &str) -> Result<Value, String> {
        self.post("/group/delete", &json!({ "id": id }), false)
    }

    // ---- Proxies ----
    pub fn list_proxies(&self, keyword: &str) -> Result<PagedResult<ProxyItem>, String> {
        self.post(
            "/proxy/list",
            &json!({ "page": 0, "pageSize": 200, "keyword": keyword }),
            false,
        )
    }

    pub fn add_proxy(&self, payload: &Value) -> Result<ProxyItem, String> {
        self.post("/proxy/add", payload, false)
    }

    pub fn batch_add_proxies(&self, default_type: &str, lines: &str) -> Result<Value, String> {
        self.post(
            "/proxy/batch-add",
            &json!({ "defaultType": default_type, "lines": lines }),
            false,
        )
    }

    pub fn delete_proxy(&self, id: &str) -> Result<Value, String> {
        self.post("/proxy/delete", &json!({ "id": id }), false)
    }

    // ---- RPA ----
    pub fn list_rpa_tasks(&self) -> Result<Vec<RpaTask>, String> {
        self.post("/rpa/list", &json!({}), false)
    }

    pub fn save_rpa_task(&self, payload: &Value) -> Result<RpaTask, String> {
        self.post("/rpa/save", payload, false)
    }

    pub fn delete_rpa_tasks(&self, ids: &[String]) -> Result<Value, String> {
        self.post("/rpa/delete", &json!({ "ids": ids }), false)
    }

    pub fn list_rpa_logs(&self, task_id: &str) -> Result<Vec<RpaLogItem>, String> {
        self.post("/rpa/logs", &json!({ "taskId": task_id }), false)
    }

    // ---- Extensions ----
    pub fn list_extensions(&self, keyword: &str) -> Result<Vec<ExtensionItem>, String> {
        self.post("/extension/list", &json!({ "keyword": keyword }), false)
    }

    pub fn toggle_extension(&self, id: &str, enabled: bool) -> Result<ExtensionItem, String> {
        self.post("/extension/toggle", &json!({ "id": id, "enabled": enabled }), false)
    }

    pub fn delete_extension(&self, id: &str) -> Result<Value, String> {
        self.post("/extension/delete", &json!({ "id": id }), false)
    }

    pub fn add_extension(&self, payload: &Value) -> Result<ExtensionItem, String> {
        self.post("/extension/add", payload, false)
    }

    // ---- Bookmarks ----
    pub fn get_bookmarks(&self) -> Result<Value, String> {
        self.get("/configs/bookmarks", false)
    }

    pub fn save_bookmarks(&self, bookmarks: &[BookmarkItem], mode: &str) -> Result<Value, String> {
        self.post(
            "/configs/bookmarks/save",
            &json!({ "bookmarks": bookmarks, "mode": mode }),
            false,
        )
    }

    // ---- Team / Employees & Roles ----
    pub fn list_users(&self, keyword: &str) -> Result<Vec<UserAccount>, String> {
        self.post("/user/list", &json!({ "keyword": keyword }), false)
    }

    pub fn add_employee(&self, payload: &Value) -> Result<UserAccount, String> {
        self.post("/user/add", payload, false)
    }

    pub fn toggle_user_status(&self, id: &str, status: i32) -> Result<Value, String> {
        self.post("/user/toggle-status", &json!({ "id": id, "status": status }), false)
    }

    pub fn delete_employee(&self, id: &str) -> Result<Value, String> {
        self.post("/user/delete", &json!({ "id": id }), false)
    }

    pub fn list_roles(&self) -> Result<Vec<Role>, String> {
        self.post("/role/list", &json!({}), false)
    }

    // ---- Recycle Bin ----
    pub fn list_recycle(&self) -> Result<PagedResult<RecycledProfile>, String> {
        self.post("/recycle/list", &json!({ "page": 0, "pageSize": 100 }), false)
    }

    pub fn recover_recycle(&self, ids: &[String], group_id: &str) -> Result<Value, String> {
        self.post(
            "/recycle/recover",
            &json!({ "ids": ids, "groupId": group_id }),
            false,
        )
    }

    // ---- Logs ----
    pub fn list_logs(
        &self,
        log_kind: &str,
        keyword: &str,
    ) -> Result<PagedResult<OperationLogItem>, String> {
        self.post(
            "/logs/list",
            &json!({ "page": 0, "pageSize": 80, "logKind": log_kind, "content": keyword }),
            false,
        )
    }

    // ---- Settings ----
    pub fn get_extended_settings(&self) -> Result<ExtendedSettings, String> {
        self.get("/configs/extended", false)
    }

    pub fn save_extended_settings(&self, payload: &Value) -> Result<ExtendedSettings, String> {
        self.post("/configs/extended/save", payload, false)
    }

    pub fn reset_local_api_token(&self) -> Result<Value, String> {
        self.post("/configs/api-token/reset", &json!({}), false)
    }

    // ---- Feedback ----
    pub fn list_feedbacks(&self) -> Result<Value, String> {
        self.post("/feedback/list", &json!({ "page": 0, "pageSize": 40 }), false)
    }

    pub fn submit_feedback(&self, payload: &Value) -> Result<Value, String> {
        self.post("/feedback/submit", payload, false)
    }
}
