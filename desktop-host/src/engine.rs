#[cfg(windows)]
use crate::cache_paths;
use crate::{
    agent_runtime, agent_skills, agent_store, browser_inventory, cdp_rpa, cdp_sync,
    cookie_cleanup, custom_kernel, delete_profiles, download, extension, external_list, kernel,
    local_api, local_cookies, mcp_installer, mcp_server, memory_governor, native_windows,
    page_translator, pre_proxy, proxy_check, remove_kernel, tab_control, tab_transport,
};
#[cfg(unix)]
use crate::{inactive_cache_unix, profile_sync_unix};
#[cfg(windows)]
use crate::{inactive_cache, profile_sync};

use kernel::{Entry, Progress};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env,
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Deserialize)]
pub(crate) struct Request {
    pub(crate) id: String,
    pub(crate) method: String,
    #[serde(default)]
    pub(crate) params: Value,
    #[serde(default)]
    pub(crate) session: String,
    #[serde(default)]
    pub(crate) logged_in: bool,
    #[serde(default)]
    pub(crate) cache_grant: String,
}

pub(crate) struct Host {
    pub(crate) local_api: Arc<local_api::LocalApi>,
    pub(crate) backend: String,
    pub(crate) client: reqwest::blocking::Client,
    pub(crate) direct_client: reqwest::blocking::Client,
    pub(crate) catalog: Vec<Entry>,
    pub(crate) data_dir: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) bundled: Vec<PathBuf>,
    pub(crate) offline_kernels: PathBuf,
    pub(crate) progress: Mutex<BTreeMap<String, Progress>>,
    pub(crate) windows: Mutex<native_windows::Windows>,
    pub(crate) jobs: native_windows::queue::Jobs,
    pub(crate) manual_rpa: native_windows::manual_rpa::Runs,
    pub(crate) cdp_sync: cdp_sync::CdpSynchronizer,
    pub(crate) cdp_rpa: cdp_rpa::CdpRpaRunner,
    pub(crate) agent_runtime: agent_runtime::AgentRuntime,
    pub(crate) manual_tabs: tab_control::TabControl,
    pub(crate) manual_tab_assets: PathBuf,
}

#[derive(Debug)]
pub(crate) struct ServiceResponseError {
    pub(crate) status: reqwest::StatusCode,
    pub(crate) message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KernelPathAuthorization {
    kernel_path: Option<String>,
    can_manage: bool,
}

impl std::fmt::Display for ServiceResponseError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.message)
    }
}

impl std::error::Error for ServiceResponseError {}

fn format_transport_error(err: reqwest::Error) -> String {
    use std::error::Error as _;
    let err = err.without_url();
    let mut detail = err.to_string();
    if let Some(src) = err.source() {
        let s = src.to_string();
        if !s.is_empty() && !detail.contains(&s) {
            detail.push_str(": ");
            detail.push_str(&s);
        }
    }
    detail
}

fn send_service_once(
    client: &reqwest::blocking::Client,
    url: &str,
    session: &str,
    payload: Option<&Value>,
) -> Result<reqwest::blocking::Response, reqwest::Error> {
    let request = match payload {
        Some(value) => client.post(url).json(value),
        None => client.get(url),
    };
    request.bearer_auth(session).send()
}

impl Host {
    pub(crate) fn settings(&self, session: &str, update: Option<Value>) -> io::Result<Value> {
        use std::sync::OnceLock;
        use std::time::{Duration, Instant};
        static SETTINGS_CACHE: OnceLock<Mutex<std::collections::HashMap<String, (Instant, Value)>>> =
            OnceLock::new();
        let cache = SETTINGS_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));

        if update.is_none() {
            if let Ok(guard) = cache.lock() {
                if let Some((ts, val)) = guard.get(session) {
                    if ts.elapsed() < Duration::from_secs(30) {
                        return Ok(val.clone());
                    }
                }
            }
            let val = self.service_request(session, "/configs/all", None)?;
            if let Ok(mut guard) = cache.lock() {
                guard.insert(session.to_owned(), (Instant::now(), val.clone()));
            }
            return Ok(val);
        }

        let res = self.service_request(session, "/configs/save", update)?;
        if let Ok(mut guard) = cache.lock() {
            guard.remove(session);
        }
        Ok(res)
    }

    pub(crate) fn service_request(
        &self,
        session: &str,
        route: &str,
        payload: Option<Value>,
    ) -> io::Result<Value> {
        if session.is_empty() {
            return Err(io::Error::other("请先登录桌面客户端"));
        }
        if self.backend.is_empty() {
            return Err(io::Error::other("缺少安装包服务地址"));
        }
        let url = format!("{}{route}", self.backend);
        let reply = match send_service_once(&self.client, &url, session, payload.as_ref()) {
            Ok(resp) => resp,
            Err(first_err) => {
                // Retry once on transient connection/stale-keepalive error, then fall back to direct
                // connection (bypassing system proxy) in case a local VPN/system proxy broke connectivity.
                std::thread::sleep(std::time::Duration::from_millis(250));
                match send_service_once(&self.client, &url, session, payload.as_ref()) {
                    Ok(resp) => resp,
                    Err(_) => send_service_once(&self.direct_client, &url, session, payload.as_ref())
                        .map_err(|direct_err| {
                            io::Error::other(format!(
                                "{} (直连重试失败: {})",
                                format_transport_error(first_err),
                                format_transport_error(direct_err)
                            ))
                        })?,
                }
            }
        };
        let status = reply.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            match route {
                "/browser/open/plan" | "/browser/close/status" =>
                    return Err(io::Error::other("服务端未启用当前窗口启停接口，请升级服务端后重试")),
                "/cache/clear/plan" | "/browser/cookies/clear-plan" | "/browser/delete/plan" | "/recycle/delete/plan" =>
                    return Err(io::Error::other("服务端尚未支持此项预检，请升级服务端后重试")),
                "/browser/delete/commit" =>
                    return Err(io::Error::other("服务端尚未支持关闭状态下的窗口删除，请升级服务端后重试")),
                "/configs/kernel-path" =>
                    return Err(io::Error::other("服务端尚未支持确认本机内核路径，请升级服务端后重试")),
                _ => (),
            }
        }
        let body = reply.json::<Value>();
        if !status.is_success() {
            let fallback = format!("服务端操作失败（HTTP {}）", status.as_u16());
            let err = body.ok().and_then(|v| v["msg"].as_str().filter(|s| !s.is_empty()).map(str::to_owned));
            return Err(io::Error::other(ServiceResponseError {status, message: err.unwrap_or(fallback)}));
        }
        let response = body.map_err(|e| io::Error::other(e.without_url()))?;
        if response["success"].as_bool() != Some(true) {
            return Err(io::Error::other(
                response["msg"]
                    .as_str()
                    .unwrap_or("服务端操作失败")
                    .to_owned(),
            ));
        }
        Ok(response["data"].clone())
    }
    pub(crate) fn status(&self, params: &Value) -> Value {
        let preferred = params
            .get("kernelPath")
            .and_then(Value::as_str)
            .map(std::path::Path::new);
        kernel::status(
            &self.catalog,
            &self.data_dir,
            &self.root,
            &self.bundled,
            Some(&self.offline_kernels),
            preferred,
            &self.progress.lock().unwrap(),
        )
    }
    pub(crate) fn current_status(&self, session: &str) -> Value {
        let settings = if session.is_empty() {
            Value::Null
        } else {
            self.settings(session, None).unwrap_or_default()
        };
        self.status(&settings)
    }
    fn set_kernel_path(&self, request: &Request) -> io::Result<Value> {
        if request.session.is_empty() {
            return Err(io::Error::other("请先登录桌面客户端"));
        }
        let path = request.params["kernelPath"]
            .as_str()
            .filter(|path| !path.contains('\0'))
            .map(std::path::Path::new)
            .filter(|path| path.is_absolute())
            .filter(|_| request.params["picked"].as_bool() == Some(true))
            .ok_or_else(|| io::Error::other("请在本机文件选择器中选择浏览器内核"))?;
        let authorization: KernelPathAuthorization = serde_json::from_value(self.service_request(
            &request.session,
            "/configs/kernel-path",
            None,
        )?)?;
        #[cfg(target_os = "macos")]
        let bundle_executable = crate::unix_kernel::bundle_executable(path)?;
        #[cfg(target_os = "macos")]
        let path = bundle_executable.as_deref().unwrap_or(path);
        // Compare the exact executable selected locally, without resolving an
        // untrusted alias or probing the server-provided filesystem path.
        let already_saved = authorization
            .kernel_path
            .as_deref()
            .is_some_and(|saved| path.as_os_str() == std::ffi::OsStr::new(saved));
        if !already_saved && !authorization.can_manage {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "请选择团队已保存的内核文件。更改团队内核路径需要系统设置权限。",
            ));
        }
        let managed = kernel::inventory(&self.catalog, &self.root, &self.bundled)
            .values()
            .any(|kernel| kernel.path == path);
        let selection = if managed {
            None
        } else {
            Some(custom_kernel::prepare_selection(&self.data_dir, path)?)
        };
        let settings = json!({"kernelPath":path});
        if !already_saved {
            self.settings(&request.session, Some(settings.clone()))?;
        }
        if let Some(file) = selection {
            custom_kernel::commit_selection(&self.data_dir, file)?;
        }
        Ok(self.status(&settings))
    }
    pub(crate) fn start_kernel_download(self: &Arc<Self>, major: &str) -> io::Result<()> {
        let index = self
            .catalog
            .iter()
            .position(|e| e.major == major)
            .ok_or_else(|| io::Error::other("不支持此内核版本"))?;
        let bundled_archive = kernel::offline_archive(&self.offline_kernels, major);
        let installed = kernel::inventory(&self.catalog, &self.root, &self.bundled);
        if installed.get(major).is_some_and(|kernel| {
            kernel.source == "downloaded" || bundled_archive.is_none()
        }) {
            let mut progress = self.progress.lock().unwrap();
            if progress.get(major).is_some_and(|state| state.failed) {
                progress.remove(major);
            }
            return Ok(());
        }
        if download::archive_for_platform(&self.catalog[index]).is_none() {
            return Err(io::Error::other("此平台暂未提供该版本的已校验内核包"));
        }
        let mut state = self.progress.lock().unwrap();
        if state.get(major).is_some_and(|s| s.downloading) {
            return Ok(());
        }
        let action = if bundled_archive.is_some() { "离线安装" } else { "下载" };
        state.insert(
            major.to_owned(),
            Progress {
                downloading: true,
                failed: false,
                message: if bundled_archive.is_some() {
                    "正在校验随包内核".into()
                } else {
                    "正在连接内核下载服务".into()
                },
                percent: 0,
            },
        );
        drop(state);
        let host = self.clone();
        let worker = std::thread::Builder::new().spawn(move || {
            let entry = &host.catalog[index];
            let report = |percent| {
                let mut state = host.progress.lock().unwrap();
                if let Some(p) = state.get_mut(&entry.major) {
                    p.percent = percent;
                    p.message = format!("正在安装 Chrome {} · {percent}%", entry.major);
                }
            };
            #[cfg(unix)]
            let result = match bundled_archive {
                Some(input) => download::install_bundled(entry, &input, &host.root, report),
                None => download::install(entry, &host.root, report),
            };
            #[cfg(not(unix))]
            let result = download::install(entry, &host.root, report);
            let finished = match result {
                Ok(_) => Progress {
                    failed: false,
                    downloading: false,
                    percent: 100,
                    message: format!("Chrome {} 内核就绪", entry.major),
                },
                Err(err) => Progress {
                    failed: true,
                    downloading: false,
                    percent: 0,
                    message: format!("Chrome {} {action}失败：{err}", entry.major),
                },
            };
            host.progress
                .lock()
                .unwrap()
                .insert(entry.major.clone(), finished);
        });
        if let Err(err) = worker {
            self.progress.lock().unwrap().insert(
                major.to_owned(),
                Progress {
                    downloading: false,
                    failed: true,
                    percent: 0,
                    message: format!("Chrome {major} {action}失败：无法启动内核准备任务"),
                },
            );
            return Err(io::Error::other(format!("无法启动内核准备任务：{err}")));
        }
        Ok(())
    }

    pub(crate) fn clear_local_profiles(&self, request: &Request) -> io::Result<Value> {
        // Both the shell and Local API share the guard against native opens.
        let _windows = self.windows.lock().unwrap();
        if request.method == "clearCookies" {
            let res = cookie_cleanup::run(self, request)?;
            if let Some(ids) = res.get("ids").and_then(Value::as_array) {
                for id in ids.iter().filter_map(Value::as_str) {
                    let _ = local_cookies::save_local_cookie(&self.data_dir, id, "");
                }
            }
            return Ok(res);
        }
        #[cfg(windows)]
        return inactive_cache::clear_selected(self, request);
        #[cfg(unix)]
        return inactive_cache_unix::clear_selected(self, request);
    }

    pub(crate) fn dispatch(self: &Arc<Self>, request: &Request) -> io::Result<Value> {
        self.local_api.set_logged_in(request.logged_in);
        self.local_api
            .set_session(&request.session, &request.cache_grant);
        // The batch launcher can now run independently of stdin dispatch.
        let _window_guard = matches!(
            request.method.as_str(),
            "clearAllLocalCache"
                | "autoCleanOldCache"
                | "deleteKernel"
                | "cloudSyncPush"
                | "cloudSyncPull"
        )
        .then(|| self.windows.lock().unwrap());
        match request.method.as_str() {
            "detectExternalBrowsers" if request.logged_in => {
                browser_inventory::detect(self.local_api.status())
            }
            "fetchExternalLocalApi" if request.logged_in => external_list::fetch(&request.params),
            "deepCaptureExternalProfiles" if request.logged_in => external_list::deep_capture(&request.params),
            "syncStatus" if request.logged_in => Ok(self.cdp_sync.status()),
            "syncStart" if request.logged_in => cdp_sync::CdpSynchronizer::start(self, request),
            "syncStop" if request.logged_in => Ok(self.cdp_sync.stop()),
            "syncPause" if request.logged_in => Ok(self.cdp_sync.pause(request.params["paused"].as_bool().unwrap_or(false))),
            "syncInputText" if request.logged_in => cdp_sync::CdpSynchronizer::input_text(self, request),
            "syncTabsAction" if request.logged_in => cdp_sync::CdpSynchronizer::tabs_action(self, request),
            "runRpaTask" if request.logged_in => cdp_rpa::CdpRpaRunner::run_task(self, request),
            "stopRpaTask" if request.logged_in => Ok(self.cdp_rpa.stop(request.params["taskId"].as_str().unwrap_or(""))),
            "checkAgent" | "checkProxyById" => proxy_check::run(self, request),
            #[cfg(windows)]
            "cloudSyncPush" | "cloudSyncPull" => profile_sync::run(self, request),
            #[cfg(unix)]
            "cloudSyncPush" | "cloudSyncPull" => profile_sync_unix::run(self, request),
            "nativeResetOpening" => {
                self.cdp_sync.stop();
                self.jobs.reset();
                self.manual_rpa.cancel_all();
                self.windows.lock().unwrap().reset_session(&request.session);
                if let Err(error) = native_windows::restore_session_windows(self, &request.session, None) {
                    eprintln!("暂时无法恢复登录前打开的本机窗口：{error}");
                }
                Ok(json!({}))
            }
            "nativeQueueOpen" | "nativeQueueOpenOrdinary" | "nativeOpeningProgress" | "nativeStopOpening" => {
                native_windows::queue::dispatch(self, request)
            }
            "nativeRunRpa" | "nativeRpaProgress" | "nativeStopRpa" => {
                if request.method == "nativeRunRpa" {
                    let _ = native_windows::restore_session_windows(self, &request.session, None);
                }
                native_windows::manual_rpa::invoke(self, request)
            }
            "nativeOpenExisting"
            | "nativeCloseWindow"
            | "nativeCloseAllWindows"
            | "nativeBringToFront"
            | "nativeListOpened"
            | "exportLiveCookies"
            | "nativeActivateOpened"
            | "nativeOpenUrls"
            | "nativeManualTabs"
            | "nativePreviewMasterTab"
            | "nativeApplyMasterTab"
            | "nativeInsertSyncText"
            | "nativeSyncStatus"
            | "nativeStartSync"
            | "nativeStopSync"
            | "nativePauseSync"
            | "nativeArrangeSyncTargets"
            | "arrangeFlexable"
            | "arrangeCustom" => native_windows::invoke(self, request),
            "nativePrepareQuit" => {
                self.cdp_sync.stop();
                self.local_api.set_quitting(true);
                self.manual_rpa.cancel_all();
                let result = native_windows::invoke(self, request);
                if result.is_err() {
                    self.local_api.set_quitting(false);
                } else {
                    self.manual_rpa.wait_finished(std::time::Duration::from_secs(10));
                }
                result
            }
            "clearCache" | "clearCookies" => self.clear_local_profiles(request),
            "getLocalProfileCookie" => {
                let id = request.params["id"].as_str().unwrap_or("");
                let cookie = local_cookies::get_local_cookie(&self.data_dir, id);
                Ok(json!({ "cookie": cookie }))
            }
            "saveLocalProfileCookie" => {
                let id = request.params["id"].as_str().unwrap_or("");
                let cookie = request.params["cookie"].as_str().unwrap_or("");
                let ok = local_cookies::save_local_cookie(&self.data_dir, id, cookie)?;
                Ok(json!({ "ok": ok }))
            }
            "backupLocalProfileCookie" => {
                let id = request.params["id"].as_str().unwrap_or("");
                let cookie = request.params["cookie"].as_str().unwrap_or("");
                local_cookies::backup_local_cookie(&self.data_dir, id, cookie)
            }
            "restoreLocalProfileCookie" => {
                let id = request.params["id"].as_str().unwrap_or("");
                let profile_dir = self.data_dir.join("BrowserCache").join(id);
                local_cookies::restore_local_cookie(&self.data_dir, Some(&profile_dir), id)
            }
            "deleteProfiles" | "deleteRecycledProfiles" | "emptyRecycleBin" => {
                delete_profiles::run(self, request)
            }
            #[cfg(windows)]
            "clearAllLocalCache" | "autoCleanOldCache" => inactive_cache::run(self, request),
            #[cfg(unix)]
            "clearAllLocalCache" | "autoCleanOldCache" => {
                inactive_cache_unix::clear_inactive(self, request)
            }
            "getLocalApiStatus" => Ok(self.local_api.status()),
            "mcpInfo" => Ok(mcp_server::info(self)),
            "mcpListTools" => {
                let ts = mcp_server::Toolset::parse(request.params["toolset"].as_str());
                Ok(json!({
                    "tools": mcp_server::tool_definitions_for(ts),
                    "sensitiveTools": mcp_server::SENSITIVE_TOOLS,
                    "toolset": ts.as_str(),
                }))
            }
            "mcpDetectClients" => Ok(mcp_installer::detect_clients()),
            "mcpInstallClients" => {
                let ids: Vec<String> = request.params["clients"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let port = self.local_api.status()["port"].as_u64().unwrap_or(54345) as u16;
                let toolset = mcp_server::Toolset::parse(request.params["toolset"].as_str());
                let install_skill = request.params["installSkill"].as_bool().unwrap_or(true);
                let token = request.params["token"].as_str();
                mcp_installer::install_clients(&ids, port, toolset, install_skill, token)
            }
            "mcpUninstallClient" => {
                let id = request.params["clientId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 clientId"))?;
                mcp_installer::uninstall_client(id)
            }
            "mcpListTokens" => Ok(agent_store::list_mcp_tokens(&self.data_dir)),
            "mcpCreateToken" => {
                let name = request.params["name"].as_str().unwrap_or("");
                let toolset = request.params["toolset"].as_str().unwrap_or("safe");
                let draft_only = request.params["draftOnly"].as_bool().unwrap_or(false);
                agent_store::create_mcp_token(&self.data_dir, name, toolset, draft_only)
            }
            "mcpRevokeToken" => {
                let id = request.params["id"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少令牌 id"))?;
                agent_store::revoke_mcp_token(&self.data_dir, id)
            }
            "agentGetConfig" => {
                let cfg = agent_store::load_config(&self.data_dir);
                Ok(json!({
                    "config": agent_store::public_config_json(&cfg),
                    "usage": agent_store::usage_summary(&self.data_dir),
                }))
            }
            "agentSaveConfig" => {
                let cfg = agent_store::save_config_patch(&self.data_dir, &request.params)?;
                Ok(json!({
                    "config": agent_store::public_config_json(&cfg),
                    "usage": agent_store::usage_summary(&self.data_dir),
                }))
            }
            "agentQuickImportProvider" => {
                let raw = request.params["text"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("请提供要识别的粘贴文本"))?;
                agent_store::quick_import_provider(&self.data_dir, raw)
            }
            "agentFetchModels" => agent_store::fetch_provider_models(
                &self.data_dir,
                request.params["baseUrl"].as_str(),
                request.params["apiKey"].as_str(),
                request.params["protocol"].as_str(),
            ),
            "agentSpeedtestProviders" => Ok(agent_store::speedtest_providers(&self.data_dir)),
            "agentCapturePreview" if request.logged_in => {
                let wid = request.params["windowId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                self.agent_runtime.capture_preview(self, &request.session, wid)
            }
            "agentSkillScan" => {
                let p = request.params["path"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少技能目录 path"))?;
                agent_skills::scan_source_dir(p)
            }
            "agentSkillList" => Ok(agent_skills::list_sources(&self.data_dir)),
            "agentSkillSave" => {
                let p = request.params["path"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少技能目录 path"))?;
                let enabled: Vec<String> = request.params["enabled"]
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                agent_skills::upsert_source(&self.data_dir, p, &enabled)
            }
            "agentSkillRemove" => {
                let p = request.params["path"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少技能目录 path"))?;
                agent_skills::remove_source(&self.data_dir, p)
            }
            "agentListThreads" => Ok(json!({ "threads": agent_store::list_threads(&self.data_dir) })),
            "agentGetThread" => {
                let tid = request.params["threadId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 threadId"))?;
                let thread = agent_store::load_thread(&self.data_dir, tid)
                    .ok_or_else(|| io::Error::other("未找到对话记录"))?;
                Ok(serde_json::to_value(thread).map_err(io::Error::other)?)
            }
            "agentDeleteThread" => {
                let tid = request.params["threadId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 threadId"))?;
                let deleted = agent_store::delete_thread(&self.data_dir, tid)?;
                Ok(json!({ "deleted": deleted }))
            }
            "agentGetMemory" => {
                let wid = request.params["windowId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                let mem = agent_store::read_window_memory(&self.data_dir, wid);
                Ok(serde_json::to_value(mem).map_err(io::Error::other)?)
            }
            "agentSaveMemory" => {
                let wid = request.params["windowId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                let mem = agent_store::save_window_memory_patch(
                    &self.data_dir,
                    wid,
                    request.params["persona"].as_str(),
                    request.params["sopPlaybook"].as_str(),
                    request.params["key"].as_str(),
                    request.params["value"].as_str(),
                    request.params["deleteKey"].as_str(),
                    None,
                    None,
                )?;
                Ok(serde_json::to_value(mem).map_err(io::Error::other)?)
            }
            "agentClearMemory" => {
                let wid = request.params["windowId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                let cleared = agent_store::clear_window_memory(&self.data_dir, wid)?;
                Ok(json!({ "cleared": cleared }))
            }
            "agentListMemories" => {
                let list = agent_store::list_window_memories(&self.data_dir);
                Ok(json!({ "memories": list }))
            }
            "agentStartTurn" if request.logged_in => {
                let cache_dir = request.params["chosenCacheDir"].as_str().unwrap_or("");
                self.agent_runtime
                    .start_turn(self, &request.session, cache_dir, &request.params)
            }
            "agentPollRun" => {
                let run_id = request.params["runId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少 runId"))?;
                let cursor = request.params["cursor"].as_u64().unwrap_or(0) as usize;
                self.agent_runtime.poll_run(run_id, cursor)
            }
            "agentRespondGate" => {
                let run_id = request.params["runId"].as_str().unwrap_or("");
                let gate_id = request.params["gateId"].as_str().unwrap_or("");
                let approved = request.params["approved"].as_bool().unwrap_or(false);
                let note = request.params["note"].as_str().unwrap_or("");
                Ok(self.agent_runtime.respond_gate(run_id, gate_id, approved, note))
            }
            "agentStopRun" => {
                let run_id = request.params["runId"].as_str().unwrap_or("");
                Ok(self.agent_runtime.stop_run(run_id))
            }
            "mcpCallTool" if request.logged_in => {
                let name = request.params["name"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少工具名称 name"))?;
                let args = request
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let cache_dir = request.params["chosenCacheDir"].as_str().unwrap_or("");
                Ok(mcp_server::execute_tool(
                    self,
                    &request.session,
                    cache_dir,
                    name,
                    &args,
                ))
            }
            "preProxyGetConfig" => {
                let cfg = pre_proxy::load_config(&self.data_dir);
                Ok(serde_json::to_value(cfg).map_err(io::Error::other)?)
            }
            "preProxySaveConfig" => {
                let cfg = pre_proxy::save_config(&self.data_dir, &request.params)?;
                Ok(serde_json::to_value(cfg).map_err(io::Error::other)?)
            }
            "preProxyTest" => {
                let cfg = if request.params.is_object()
                    && request
                        .params
                        .as_object()
                        .is_some_and(|o| !o.is_empty())
                {
                    let mut base = pre_proxy::load_config(&self.data_dir);
                    if let Some(pt) = request.params["proxyType"].as_str() {
                        base.proxy_type = pt.trim().to_ascii_lowercase();
                    }
                    if let Some(h) = request.params["host"].as_str() {
                        base.host = h.trim().to_owned();
                    }
                    if let Some(p) = request.params["port"].as_u64() {
                        if let Ok(u) = u16::try_from(p) {
                            base.port = u;
                        }
                    }
                    if let Some(u) = request.params["username"].as_str() {
                        base.username = u.trim().to_owned();
                    }
                    if let Some(pw) = request.params["password"].as_str() {
                        base.password = pw.to_owned();
                    }
                    base
                } else {
                    pre_proxy::load_config(&self.data_dir)
                };
                pre_proxy::test_pre_proxy(&cfg)
            }
            "parseProxyText" => {
                let text = request.params["text"].as_str().unwrap_or("");
                let default_scheme = request.params["defaultScheme"].as_str().unwrap_or("socks5");
                Ok(pre_proxy::parse_proxy_text(text, default_scheme))
            }
            "translateGetConfig" => {
                let cfg = page_translator::load_config(&self.data_dir);
                let cache = page_translator::cache_stats(&self.data_dir);
                Ok(json!({ "config": cfg, "cache": cache }))
            }
            "translateSaveConfig" => {
                let cfg = page_translator::save_config(&self.data_dir, &request.params)?;
                let cache = page_translator::cache_stats(&self.data_dir);
                Ok(json!({ "config": cfg, "cache": cache }))
            }
            "translateClearCache" => page_translator::clear_cache(&self.data_dir),
            "translatePage" if request.logged_in => {
                let wid = request.params["windowId"]
                    .as_str()
                    .or_else(|| request.params["id"].as_str())
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                memory_governor::touch_activity(wid);
                page_translator::translate_page(
                    self,
                    &request.session,
                    wid,
                    request.params["targetId"].as_str(),
                    request.params["targetLang"].as_str(),
                    request.params["displayMode"].as_str(),
                    request.params["engine"].as_str(),
                )
            }
            "restorePageTranslation" if request.logged_in => {
                let wid = request.params["windowId"]
                    .as_str()
                    .or_else(|| request.params["id"].as_str())
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                memory_governor::touch_activity(wid);
                page_translator::restore_page_translation(
                    self,
                    &request.session,
                    wid,
                    request.params["targetId"].as_str(),
                )
            }
            "memoryPoolStatus" => Ok(memory_governor::status(self, &request.session)),
            "memoryPoolSaveConfig" => {
                let _ = memory_governor::save_config(&self.data_dir, &request.params)?;
                Ok(memory_governor::status(self, &request.session))
            }
            "memoryPoolTogglePin" | "memoryPoolPin" => {
                let wid = request.params["windowId"]
                    .as_str()
                    .or_else(|| request.params["id"].as_str())
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                memory_governor::toggle_pin(&self.data_dir, wid)
            }
            "memoryPoolFreeze" if request.logged_in => {
                let wid = request.params["windowId"].as_str().unwrap_or("");
                memory_governor::light_freeze_window(self, &request.session, wid)
            }
            "memoryPoolHibernate" if request.logged_in => {
                let wid = request.params["windowId"]
                    .as_str()
                    .or_else(|| request.params["id"].as_str())
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                let reason = request.params["reason"].as_str().unwrap_or("manual");
                memory_governor::hibernate_window(self, &request.session, wid, reason)
            }
            "memoryPoolWake" if request.logged_in => {
                let wid = request.params["windowId"]
                    .as_str()
                    .or_else(|| request.params["id"].as_str())
                    .ok_or_else(|| io::Error::other("缺少 windowId"))?;
                let cache_dir = request.params["chosenCacheDir"].as_str().unwrap_or("");
                memory_governor::wake_window(self, &request.session, cache_dir, wid)
            }
            "deleteKernel" => {
                let version = request.params["version"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("缺少内核版本号"))?;
                let major = version.split('.').next().unwrap_or("");
                let kernels = kernel::inventory(&self.catalog, &self.root, &[]);
                let directory = kernels.get(major).map(|k| k.directory.as_path());
                remove_kernel::remove(&self.root, version, directory)?;
                Ok(self.current_status(&request.session))
            }
            "fetchStoreExtension" => extension::fetch(
                request.params["url"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("请输入商店链接"))?,
                &self.data_dir.join("Extensions"),
            ),
            "inspectExtensionDir" => extension::inspect(
                request.params["path"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("请选择扩展目录"))?,
                &self.data_dir,
            ),
            "kernelStatus" => Ok(self.current_status(&request.session)),
            "setKernelPath" => self.set_kernel_path(request),
            "downloadKernel" => {
                let major = request
                    .params
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("148")
                    .split('.')
                    .next()
                    .unwrap_or("");
                self.start_kernel_download(major)?;
                Ok(json!({"started":true,"major":major}))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "当前本机后台尚未实现此操作",
            )),
        }
    }
}

/// In-process handle to the FingerBox native host engine, allowing the pure-Rust
/// GPUI desktop application to invoke all local browser, proxy, CDP, RPA, MCP,
/// and AI Agent capabilities directly without spawning a JSON-RPC child process.
#[derive(Clone)]
pub struct EmbeddedHost {
    inner: Arc<Host>,
}

impl EmbeddedHost {
    pub fn start(
        data_dir: PathBuf,
        resources_dir: PathBuf,
        backend_url: String,
        local_port: Option<String>,
    ) -> io::Result<Self> {
        let runtime = resources_dir.join("runtime");
        let mut bundled = vec![runtime.join("chrome-bin")];
        bundled.extend(kernel::legacy_kernel_roots());
        let host = Arc::new(Host {
            local_api: local_api::LocalApi::start(local_port, &backend_url),
            backend: backend_url,
            client: reqwest::blocking::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(std::time::Duration::from_secs(6))
                .pool_idle_timeout(std::time::Duration::from_secs(30))
                .timeout(std::time::Duration::from_secs(12))
                .build()
                .map_err(io::Error::other)?,
            direct_client: reqwest::blocking::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(std::time::Duration::from_secs(6))
                .pool_idle_timeout(std::time::Duration::from_secs(30))
                .timeout(std::time::Duration::from_secs(12))
                .build()
                .map_err(io::Error::other)?,
            catalog: kernel::catalog().map_err(io::Error::other)?,
            root: data_dir.join("chrome-bin"),
            data_dir,
            bundled,
            offline_kernels: runtime.join("offline-kernels"),
            progress: Mutex::new(BTreeMap::new()),
            windows: Mutex::default(),
            jobs: Default::default(),
            manual_rpa: Default::default(),
            cdp_sync: Default::default(),
            cdp_rpa: Default::default(),
            agent_runtime: Default::default(),
            manual_tabs: Default::default(),
            manual_tab_assets: runtime.join("manual-tabs"),
        });
        host.local_api.attach(&host);
        native_windows::monitor(&host);
        memory_governor::start_monitor(&host);
        Ok(Self { inner: host })
    }

    pub fn invoke(
        &self,
        method: &str,
        params: Value,
        session: &str,
        cache_grant: &str,
    ) -> io::Result<Value> {
        let req = Request {
            id: String::new(),
            method: method.to_owned(),
            params,
            session: session.to_owned(),
            logged_in: !session.is_empty(),
            cache_grant: cache_grant.to_owned(),
        };
        self.inner.dispatch(&req)
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.inner.data_dir
    }

    pub fn shutdown(&self) {
        self.inner.local_api.set_quitting(true);
        self.inner.manual_rpa.cancel_all();
        native_windows::shutdown(&self.inner);
    }
}

pub fn run_cli_main() -> io::Result<()> {
    if let Some(result) = tab_transport::relay_if_requested() {
        return result;
    }
    {
        let raw_args: Vec<String> = env::args().skip(1).collect();
        let mut port = env::var("FINGERBOX_LOCAL_API_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(54345);
        let mut toolset = mcp_server::Toolset::Full;
        let mut token: Option<String> = None;
        let draft_only = raw_args.iter().any(|a| a == "--draft-only");
        for pair in raw_args.windows(2) {
            if pair[0] == "--port" {
                if let Ok(p) = pair[1].parse::<u16>() {
                    port = p;
                }
            } else if pair[0] == "--toolset" {
                toolset = mcp_server::Toolset::parse(Some(&pair[1]));
            } else if pair[0] == "--token" {
                token = Some(pair[1].clone());
            }
        }
        if raw_args.iter().any(|a| a == "--mcp") {
            return mcp_server::run_stdio_bridge(port, toolset, draft_only, token);
        }
        if raw_args.iter().any(|a| a == "--install-mcp") {
            let mut clients: Vec<String> = Vec::new();
            for pair in raw_args.windows(2) {
                if pair[0] == "--clients" {
                    clients = pair[1]
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
            }
            let res = mcp_installer::install_clients(&clients, port, toolset, true, token.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            return Ok(());
        }
        if let Some(pos) = raw_args.iter().position(|a| a == "--verify") {
            let sub_args = raw_args[pos + 1..].to_vec();
            return crate::verify::run_verify_cli(&sub_args);
        }
        if let Some(pos) = raw_args.iter().position(|a| a == "--cli") {
            let sub_args = raw_args[pos + 1..].to_vec();
            return mcp_installer::run_cli_subcommand(&sub_args, port);
        }
    }
    #[cfg(unix)]
    {
        let mut args = env::args_os().skip(1);
        if args.next().is_some_and(|arg| arg == "--stage-kernel") {
            let (Some(major), Some(archive), Some(root), None) =
                (args.next(), args.next(), args.next(), args.next()) else {
                    return Err(io::Error::other("用法：--stage-kernel <主版本> <本地安装包> <暂存根目录>"));
                };
            let catalog = kernel::catalog().map_err(io::Error::other)?;
            let entry = catalog.iter().find(|entry| major.to_str() == Some(entry.major.as_str()))
                .ok_or_else(|| io::Error::other("不支持此内核版本"))?;
            return download::stage_offline(entry, std::path::Path::new(&archive), std::path::Path::new(&root));
        }
    }
    let data =
        env::var_os("FINGERBOX_DATA_DIR").ok_or_else(|| io::Error::other("未设置用户数据目录"))?;
    let resources = env::var_os("FINGERBOX_RESOURCES_DIR")
        .ok_or_else(|| io::Error::other("未设置应用资源目录"))?;
    let runtime = PathBuf::from(resources).join("runtime");
    let mut bundled = vec![runtime.join("chrome-bin")];
    bundled.extend(kernel::legacy_kernel_roots());
    let backend = env::var("FINGERBOX_BACKEND_URL").unwrap_or_default();
    let local_port = env::var_os("FINGERBOX_LOCAL_API_PORT")
        .map(|value| value.into_string().unwrap_or_default());
    let host = Arc::new(Host {
        local_api: local_api::LocalApi::start(local_port, &backend),
        backend,
        client: reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(6))
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .map_err(io::Error::other)?,
        direct_client: reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(6))
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .map_err(io::Error::other)?,
        catalog: kernel::catalog().map_err(io::Error::other)?,
        data_dir: PathBuf::from(&data),
        root: PathBuf::from(data).join("chrome-bin"),
        bundled,
        offline_kernels: runtime.join("offline-kernels"),
        progress: Mutex::new(BTreeMap::new()),
        windows: Mutex::default(),
        jobs: Default::default(),
        manual_rpa: Default::default(),
        cdp_sync: Default::default(),
        cdp_rpa: Default::default(),
        agent_runtime: Default::default(),
        manual_tabs: Default::default(),
        manual_tab_assets: runtime.join("manual-tabs"),
    });
    host.local_api.attach(&host);
    native_windows::monitor(&host);
    memory_governor::start_monitor(&host);
    let result = (|| {
        let mut output = io::stdout().lock();
        for line in io::stdin().lock().lines() {
            let line = line?;
            let reply = match serde_json::from_str::<Request>(&line) {
                Ok(req) => match host.dispatch(&req) {
                    Ok(result) => json!({"id":req.id,"result":result}),
                    Err(err) => json!({"id":req.id,"error":{"code":"HOST_ERROR","message":err.to_string()}}),
                },
                Err(err) => json!({"id":"","error":{"code":"INVALID_REQUEST","message":err.to_string()}}),
            };
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
        Ok(())
    })();
    host.local_api.set_quitting(true);
    host.manual_rpa.cancel_all();
    native_windows::shutdown(&host);
    result
}
