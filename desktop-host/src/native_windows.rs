#[cfg(windows)]
use crate::cache_paths;
#[cfg(unix)]
use crate::profile_unix::{minimum_kernel_major, profile_in_use, ProfileProcess};
use crate::{kernel, tab_control, Host, Request};
use fingerbox_host::window_options::WindowOptions;
use fingerbox_host::native_launch::{NetworkGuard, ProxyCredentials, Scheme};
use hmac::{Hmac, Mac};
use sha2::Sha256;
mod layout;
pub(super) mod manual_rpa;
pub(crate) mod queue;
mod recovery;
mod scroll_sync;
mod session_restore;
mod synchronizer;
mod tab_actions;
#[cfg(windows)]
use fingerbox_host::profile_windows::{minimum_kernel_major, profile_in_use, ProfileProcess};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::{HashMap, HashSet}, io, path::PathBuf, sync::Arc, thread, time::{Duration, Instant}};

struct Window {
    session: String,
    launch_id: Option<String>,
    receipt_scope: Option<String>,
    receipt_namespace: Option<String>,
    seq: i64,
    pid: Option<u32>,
    ws_endpoint: String,
    http_endpoint: String,
    profile_dir: PathBuf,
    registered: bool,
    open_unconfirmed: bool,
    abandoned_open: bool,
    use_ordinary_settings: bool,
    proxy_checked: bool,
    network_guard: NetworkGuard,
    proxy: Option<fingerbox_host::native_launch::NativeProxy>,
    proxy_auth_tag: Option<String>,
    proxy_credentials_check: Option<ProxyCredentialsCheck>,
    proxy_relay: Option<crate::proxy_relay::Relay>,
    ssh_tunnel: Option<crate::proxy_relay::SshTunnel>,
    flags: Vec<fingerbox_host::native_launch::WindowFlag>,
    bounds: Option<[i32; 4]>,
    pending_receipt: Option<Arc<CloseReceipt>>,
    process: ProfileProcess,
    manual_tabs: Option<Arc<tab_control::Peer>>,
    cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
    #[cfg(windows)]
    win_icon_ticks: u8,
    #[cfg(target_os = "macos")]
    macos_page_seen: bool,
    #[cfg(target_os = "macos")]
    macos_empty_ticks: u8,
    #[cfg(target_os = "macos")]
    macos_registered_at: Option<Instant>,
    #[cfg(target_os = "macos")]
    macos_exit_requested: Option<Instant>,
    #[cfg(target_os = "macos")]
    macos_term_sent: bool,
}

struct CloseReceipt {
    id: String,
    session: String,
    launch_id: Option<String>,
    receipt_namespace: Option<String>,
    seq: i64,
    pid: u32,
    bounds: Option<[i32; 4]>,
    open_unconfirmed: bool,
    delivery: std::sync::Mutex<CloseDelivery>,
}

struct ProxyCredentialsCheck {
    key: [u8; 32],
    signature: [u8; 32],
}

#[derive(Default)]
struct CloseDelivery {
    acknowledged: bool,
    retry_after: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Windows {
    entries: HashMap<String, Window>,
    synchronizer: synchronizer::Synchronizer,
    master_tab_preview: Option<tab_actions::MasterPreview>,
    restore_session: Option<Arc<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPlan {
    id: String,
    launch_id: Option<String>,
    receipt_scope: Option<String>,
    seq: i64,
    #[serde(default)]
    profile_name: String,
    #[serde(default)]
    group_name: String,
    #[serde(default)]
    remark: String,
    #[serde(default)]
    proxy_method: i64,
    #[serde(default)]
    last_ip: String,
    #[serde(default)]
    last_country: String,
    #[serde(default)]
    platform: String,
    core_version: String,
    cache_dir: Option<PathBuf>,
    url: String,
    startup_urls: Option<Vec<String>>,
    #[serde(default)]
    fingerprint: Option<crate::fingerprint_launch::FingerprintConfig>,
    #[serde(default)]
    account: Option<crate::fingerprint_launch::AccountInfo>,
    #[serde(default)]
    legacy_cookie: String,
    #[serde(default)]
    proxy_blacklist: String,
    #[serde(default)]
    auto_fill_credentials: Vec<crate::fingerprint_launch::AutoFillCredential>,
    #[serde(default)]
    require_proxy_check: bool,
    network_guard: Option<NetworkGuard>,
    proxy_auth_tag: Option<String>,
    proxy_credentials: Option<ProxyCredentials>,
    #[serde(default)]
    window_options: WindowOptions,
    #[serde(default)]
    cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
    #[serde(default)]
    active: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchLimits {
    perf_guard_enabled: bool,
    max_mem_percent: u32,
    kernel_path: Option<PathBuf>,
}

impl LaunchLimits {
    fn check(&self, seq: i64) -> io::Result<()> {
        #[cfg(windows)]
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        if !self.perf_guard_enabled {
            return Ok(());
        }
        #[cfg(unix)]
        let used = crate::profile_unix::memory_percent()?;
        #[cfg(windows)]
        let used = {
            let mut memory = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if unsafe { GlobalMemoryStatusEx(&mut memory) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let total = u128::from(memory.ullTotalPhys);
            if total == 0 || memory.ullAvailPhys > memory.ullTotalPhys {
                return Err(io::Error::other("无法取得系统内存使用率"));
            }
            ((total - u128::from(memory.ullAvailPhys)) * 100 + total / 2) / total
        };
        let limit = if self.max_mem_percent == 0 {
            90
        } else {
            self.max_mem_percent
        };
        if used > u128::from(limit) {
            return Err(io::Error::other(format!(
                "内存使用率过高 ({used}% > {limit}%)，已阻止启动窗口 #{seq}"
            )));
        }
        Ok(())
    }
}

fn confirmed_status(id: &str, receipt: &Value) -> io::Result<bool> {
    if receipt["id"].as_str() == Some(id) {
        if let Some(closed) = receipt["closed"].as_bool() {
            if !closed && receipt["opening"] == true {
                return Err(io::Error::other("窗口正在启动，请取消启动或等待启动完成后关闭"));
            }
            return Ok(closed);
        }
    }
    Err(io::Error::other("服务端未确认该窗口的关闭状态"))
}

fn require_closed(closed: bool) -> io::Result<()> {
    if closed {
        Ok(())
    } else {
        Err(io::Error::other(
            "服务端尚未确认窗口关闭，请稍后重试。若窗口仍在其他客户端运行，请在原客户端关闭。",
        ))
    }
}

fn with_ordinary_settings(mut payload: Value, enabled: bool) -> Value {
    if enabled {
        payload["useOrdinarySettings"] = Value::Bool(true);
    }
    payload
}

fn tab_urls(params: &Value) -> io::Result<Vec<reqwest::Url>> {
    let invalid = || io::Error::other("请输入 1 至 100 个 HTTP 或 HTTPS 网址");
    let items = params["urls"]
        .as_array()
        .filter(|items| (1..=100).contains(&items.len()))
        .ok_or_else(invalid)?;
    let mut urls = Vec::with_capacity(items.len());
    let mut encoded_size = 0;
    for (index, item) in items.iter().enumerate() {
        let invalid_url = || io::Error::other(format!("第 {} 个网址无效，请使用普通 HTTP 或 HTTPS 网址", index + 1));
        let url = item.as_str()
            .filter(|value| value.len() <= 4096)
            .and_then(fingerbox_host::window_options::user_page_url)
            .ok_or_else(invalid_url)?;
        encoded_size += url.as_str().len() + 3;
        if encoded_size > 16_000 {
            return Err(io::Error::other("网址总长度超出限制，请分批打开"));
        }
        urls.push(url);
    }
    Ok(urls)
}

impl ProxyCredentialsCheck {
    fn new(credentials: &ProxyCredentials) -> io::Result<Self> {
        let mut key = [0; 32];
        getrandom::fill(&mut key)
            .map_err(|_| io::Error::other("无法生成本机代理配置校验凭据"))?;
        let signature = Self::mac(&key, credentials).finalize().into_bytes().into();
        Ok(Self { key, signature })
    }

    fn mac(key: &[u8; 32], credentials: &ProxyCredentials) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts a 32-byte key");
        mac.update(b"fingerbox.window.proxy-check.v1");
        mac.update(&(credentials.username.len() as u64).to_be_bytes());
        mac.update(credentials.username.as_bytes());
        mac.update(credentials.password.as_bytes());
        mac
    }

    fn matches(&self, credentials: &ProxyCredentials) -> bool {
        Self::mac(&self.key, credentials).verify_slice(&self.signature).is_ok()
    }
}

impl Window {
    fn restoration_candidate(&self, id: &str, session: &str) -> Option<session_restore::Candidate> {
        if self.session == session || (!self.registered && self.pending_receipt.is_none()) {
            return None;
        }
        Some(session_restore::Candidate {
            id: id.to_owned(),
            pid: self.pid?,
            launch_id: self.launch_id.clone()?,
            receipt_scope: self.receipt_scope.clone()?,
            exited: self.pending_receipt.is_some(),
        })
    }

    fn report_open(&mut self, host: &Host, id: &str, pid: u32, scope: Option<&str>) -> io::Result<()> {
        if self.receipt_namespace.is_none() {
            if let (Some(scope), Some(launch_id)) = (scope, self.launch_id.as_deref()) {
                match recovery::save(host, scope, id, launch_id, self.seq, &self.process) {
                    Ok(namespace) => self.receipt_namespace = Some(namespace),
                    Err(error) => eprintln!("无法保存本机窗口关闭回执：{error}"),
                }
            }
        }
        if !self.process.running()? {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "浏览器在登记窗口前已退出"));
        }
        self.open_unconfirmed = true;
        host.service_request(
            &self.session,
            "/browser/event/opened/native",
            Some(with_ordinary_settings(json!({"id":id,"pid":pid,"launchId":self.launch_id,"recoveryReceipt":self.receipt_namespace.is_some(),
                "wsEndpoint":self.ws_endpoint,"httpEndpoint":self.http_endpoint,
                "cleanup":self.cleanup,"proxy":self.proxy,
                "proxyAuthTag":self.proxy_auth_tag,"flags":self.flags,"proxyChecked":self.proxy_checked,"networkGuard":self.network_guard}),
                self.use_ordinary_settings)),
        )?;
        self.open_unconfirmed = false;
        Ok(())
    }

    fn cleanup_failed_open(&mut self, host: &Host, id: &str, reason: &io::Error) -> io::Result<()> {
        self.abandoned_open = true;
        self.close(host, id).and_then(require_closed)
            .map_err(|error| io::Error::other(format!("{reason}。清理本次启动时出错：{error}")))
    }

    fn close(&mut self, host: &Host, id: &str) -> io::Result<bool> {
        if !self.abandoned_open && (!self.ws_endpoint.is_empty() || !self.http_endpoint.is_empty()) {
            if let Ok(cookies) = crate::cdp_client::export_live_cookies(&self.ws_endpoint, &self.http_endpoint) {
                if !cookies.is_empty() {
                    if let Ok(serialized) = serde_json::to_string(&cookies) {
                        if crate::local_cookies::save_local_cookie(&host.data_dir, id, &serialized).is_ok() {
                            let hash = crate::local_cookies::cookie_hash(&serialized);
                            let _ = std::fs::write(self.profile_dir.join(".fingerbox_cookie_hash"), hash);
                        }
                    }
                }
            }
        }
        if let Some(bounds) = self.process.bounds() {
            self.bounds = Some(bounds);
        }
        self.process.close()?;
        self.close_receipt(host, id)
    }

    fn close_receipt(&mut self, host: &Host, id: &str) -> io::Result<bool> {
        match self.prepare_close_receipt(id) {
            Some(receipt) => receipt.send(host, false),
            None => Ok(true),
        }
    }

    fn prepare_close_receipt(&mut self, id: &str) -> Option<Arc<CloseReceipt>> {
        if let Some(peer) = self.manual_tabs.take() {
            peer.disable();
        }
        self.ssh_tunnel = None;
        self.proxy_relay = None;
        let pid = self.pid?;
        Some(Arc::clone(self.pending_receipt.get_or_insert_with(|| {
            Arc::new(CloseReceipt {
                id: id.to_owned(),
                session: self.session.clone(),
                launch_id: self.launch_id.clone(),
                receipt_namespace: self.receipt_namespace.clone(),
                seq: self.seq,
                pid,
                bounds: self.bounds,
                open_unconfirmed: self.open_unconfirmed,
                delivery: Default::default(),
            })
        })))
    }
}

impl CloseReceipt {
    fn send(&self, host: &Host, automatic: bool) -> io::Result<bool> {
        // Manual closes and the monitor share this delivery. In particular,
        // a legacy close must finish before the same ID can be reopened.
        let mut delivery = self.delivery.lock().unwrap();
        if delivery.acknowledged {
            return Ok(true);
        }
        if automatic && delivery.retry_after.is_some_and(|retry| Instant::now() < retry) {
            return Ok(false);
        }
        delivery.retry_after = Some(Instant::now() + Duration::from_secs(5));
        let bounds = self.bounds.map(|[left, top, width, height]| {
            json!({"profileId":self.id,"left":left,"top":top,"width":width,"height":height})
        });
        let response = host.service_request(
            &self.session,
            "/browser/event/closed",
            Some(json!({"id":self.id,"seq":self.seq,"pid":self.pid,"launchId":self.launch_id,"confirmClosed":true,"bounds":bounds})),
        ).map_err(|error| io::Error::other(format!(
            "本机窗口已关闭，服务端尚未确认；可重试关闭。{error}"
        )))?;
        // Older services return null on successful delivery. The local
        // child handle has already confirmed exit in that case.
        let closed = if self.launch_id.is_none() && response.is_null() {
            true
        } else {
            confirmed_status(&self.id, &response)?
        };
        if !closed {
            return Ok(false);
        }
        // An open request with a lost response can commit after a close that
        // observed no registration. Keep proof in case the launch appears.
        if !self.open_unconfirmed {
            if let (Some(namespace), Some(launch_id)) = (self.receipt_namespace.as_deref(), self.launch_id.as_deref()) {
                if let Err(error) = recovery::remove(namespace, &self.id, launch_id) {
                    eprintln!("无法移除已处理的本机窗口关闭回执：{error}");
                }
            }
        }
        delivery.acknowledged = true;
        Ok(true)
    }
}

impl Windows {
    pub(super) fn reset_synchronizer(&mut self) {
        self.synchronizer.reset();
        self.master_tab_preview = None;
    }

    pub(super) fn reset_session(&mut self, session: &str) {
        self.reset_synchronizer();
        self.restore_session = (!session.is_empty()).then(|| Arc::new(session.to_owned()));
    }

    fn opened_ids(&mut self, session: &str) -> HashSet<String> {
        self.entries.iter_mut()
            .filter(|(_, window)| window.session == session && window.registered)
            .filter_map(|(id, window)| matches!(window.process.running(), Ok(true)).then(|| id.clone()))
            .collect()
    }

    fn sync_targets(&mut self, request: &Request) -> io::Result<Vec<String>> {
        self.sync_targets_in(&request.session, request.params["requireGroup"].as_bool() == Some(true))
    }

    fn sync_targets_in(&mut self, session: &str, require_group: bool) -> io::Result<Vec<String>> {
        let opened = self.opened_ids(session);
        if let Some(ids) = self.synchronizer.targets(session, &opened)? {
            return Ok(ids);
        }
        if require_group {
            return Err(io::Error::other("同步组已结束，请刷新窗口列表后重试"));
        }
        if opened.is_empty() {
            return Err(io::Error::other("没有已打开的窗口"));
        }
        let mut ids: Vec<_> = opened.into_iter().collect();
        ids.sort_unstable_by(|a, b| self.entries[a].seq.cmp(&self.entries[b].seq).then_with(|| a.cmp(b)));
        Ok(ids)
    }

    fn close_selected(
        &mut self,
        host: &Host,
        quitting: bool,
        selected: impl Fn(&str, &Window) -> bool,
    ) -> io::Result<Vec<String>> {
        let mut closed = Vec::new();
        let mut failures = Vec::new();
        self.entries.retain(|id, window| {
            if !selected(id, window) {
                return true;
            }
            match window.close(host, id) {
                Ok(true) => {
                    closed.push(id.clone());
                    false
                }
                Ok(false) => {
                    if !quitting {
                        failures.push(format!("窗口 #{} 的关闭尚未确认，请稍后重试", window.seq));
                    }
                    true
                }
                Err(error) => {
                    failures.push(format!("窗口 #{}：{error}", window.seq));
                    true
                }
            }
        });
        if let Some(first) = failures.first() {
            return Err(io::Error::other(format!(
                "已关闭 {} 个本机窗口，{} 个未确认。{first}",
                closed.len(),
                failures.len()
            )));
        }
        Ok(closed)
    }
}

pub(super) fn restore_session_windows(host: &Host, session: &str, only: Option<&str>) -> io::Result<()> {
    let (epoch, candidates) = {
        let windows = host.windows.lock().unwrap();
        let Some(epoch) = windows.restore_session.as_ref().filter(|current| current.as_str() == session) else {
            return Ok(());
        };
        let candidates = windows.entries.iter()
            .filter(|(id, _)| only.is_none_or(|selected| selected == id.as_str()))
            .filter(|(id, _)| !host.manual_rpa.reserves_window(id))
            .filter_map(|(id, window)| window.restoration_candidate(id, session))
            .collect::<Vec<_>>();
        (Arc::clone(epoch), candidates)
    };
    let confirmed = session_restore::confirm(host, session, &candidates)?;
    if confirmed.is_empty() {
        return Ok(());
    }
    let mut windows = host.windows.lock().unwrap();
    if !windows.restore_session.as_ref().is_some_and(|current| Arc::ptr_eq(current, &epoch)) {
        return Ok(());
    }
    for candidate in confirmed {
        let id = &candidate.id;
        if host.manual_rpa.reserves_window(id) {
            continue;
        }
        if let Some(window) = windows.entries.get_mut(id) {
            if window.restoration_candidate(id, session).as_ref() == Some(&candidate) {
                window.session = session.to_owned();
                // An existing in-flight delivery keeps its old Arc. A retry
                // for the same instance will use the newly validated session.
                window.pending_receipt = None;
            }
        }
    }
    Ok(())
}

fn arrange_synchronized(windows: &mut Windows, request: &Request, ids: Vec<String>) -> io::Result<Value> {
    let layout = Request {
        id: request.id.clone(),
        method: "arrangeFlexable".into(),
        params: json!({"ids":ids}),
        session: request.session.clone(),
        logged_in: request.logged_in,
        cache_grant: String::new(),
    };
    layout::arrange(windows, &layout, |_, _| true)
}

fn can_load_manual_tabs(_path: &std::path::Path) -> bool {
    // Pure-Rust CDP now handles all tab control, text sync, scroll sync, and RPA directly.
    false
}

#[derive(Clone)]
pub(crate) struct OpenedEndpoint {
    pub seq: i64,
    pub ws: String,
    pub http: String,
    pub proxy_url: Option<String>,
}

pub(crate) fn opened_cdp_endpoints(host: &Host, session: &str) -> HashMap<String, OpenedEndpoint> {
    let mut windows = host.windows.lock().unwrap();
    let mut out = HashMap::new();
    for (id, w) in &mut windows.entries {
        if w.session == session && w.registered && w.process.running().unwrap_or(false) {
            let proxy_url = w
                .proxy_relay
                .as_ref()
                .map(|r| r.url())
                .or_else(|| w.ssh_tunnel.as_ref().map(|t| t.url()))
                .or_else(|| w.proxy.as_ref().map(|p| p.to_string()));
            out.insert(
                id.clone(),
                OpenedEndpoint {
                    seq: w.seq,
                    ws: w.ws_endpoint.clone(),
                    http: w.http_endpoint.clone(),
                    proxy_url,
                },
            );
        }
    }
    out
}

/// Snapshot all currently opened windows across active sessions (used by the Memory Governor).
pub(crate) fn all_opened_windows(host: &Host) -> Vec<(String, String, OpenedEndpoint)> {
    let mut windows = host.windows.lock().unwrap();
    let mut out = Vec::new();
    for (id, w) in &mut windows.entries {
        if w.registered && w.process.running().unwrap_or(false) {
            let proxy_url = w
                .proxy_relay
                .as_ref()
                .map(|r| r.url())
                .or_else(|| w.ssh_tunnel.as_ref().map(|t| t.url()))
                .or_else(|| w.proxy.as_ref().map(|p| p.to_string()));
            out.push((
                id.clone(),
                w.session.clone(),
                OpenedEndpoint {
                    seq: w.seq,
                    ws: w.ws_endpoint.clone(),
                    http: w.http_endpoint.clone(),
                    proxy_url,
                },
            ));
        }
    }
    out
}

pub(super) fn invoke(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
    match request.method.as_str() {
        "nativePrepareQuit" => host.jobs.reset(),
        "nativeCloseAllWindows" => {
            host.jobs.cancel(&request.session, None);
            host.manual_rpa.cancel_session(&request.session, None);
        }
        "nativeCloseWindow" => {
            if let Some(id) = request.params["id"].as_str() {
                host.jobs.cancel(&request.session, Some(id));
                host.manual_rpa.cancel_session(&request.session, Some(id));
            }
        }
        _ => {}
    }
    invoke_cancellable(host, request, None, &|_| {})
}

fn invoke_cancellable(
    host: &Arc<Host>,
    request: &Request,
    cancel: Option<&AtomicBool>,
    progress: &dyn Fn(String),
) -> io::Result<Value> {
    invoke_with_kernel(host, request, cancel, true, false, progress)
}

fn invoke_with_kernel(
    host: &Arc<Host>,
    request: &Request,
    cancel: Option<&AtomicBool>,
    allow_download: bool,
    use_ordinary_settings: bool,
    progress: &dyn Fn(String),
) -> io::Result<Value> {
    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Acquire));
    if request.method == "nativePrepareQuit" {
        // Private shell shutdown, never exposed by Shell.Invoke. Each close
        // reports under the session that originally opened that profile.
        let mut windows = host.windows.lock().unwrap();
        windows.reset_session("");
        let ids = windows.close_selected(host, true, |_, _| true)?;
        return Ok(json!({"closed":ids.len()}));
    }
    if request.session.is_empty() {
        return Err(io::Error::other("请先登录桌面客户端"));
    }
    match request.method.as_str() {
        "nativeOpenExisting" | "nativeOpenForRpa" | "nativeCloseWindow" | "nativeBringToFront" => {
            if let Some(id) = request.params["id"].as_str()
                .filter(|id| fingerbox_host::profile_selection::valid_id(id))
            {
                if request.method != "nativeCloseWindow" {
                    crate::memory_governor::touch_activity(id);
                }
                restore_session_windows(host, &request.session, Some(id))?;
            }
        }
        "nativeListOpened" | "nativeCloseAllWindows" => {
            // Existing windows in the active session remain manageable when
            // the service cannot confirm the restoration of another window.
            let _ = restore_session_windows(host, &request.session, None);
        }
        _ => {}
    }
    if matches!(request.method.as_str(), "nativeManualTabs" | "nativePreviewMasterTab" |
        "nativeApplyMasterTab" | "nativeInsertSyncText")
    {
        return tab_actions::invoke(host, request);
    }
    let mut windows = host.windows.lock().unwrap();
    if matches!(request.method.as_str(), "nativeSyncStatus" | "nativeStartSync" | "nativeStopSync" | "nativePauseSync") {
        let opened = windows.opened_ids(&request.session);
        let Windows { synchronizer, entries, .. } = &mut *windows;
        let mut status = synchronizer.run(&request.method, &request.session, &request.params, &opened, entries)?;
        if request.method != "nativeSyncStatus" {
            windows.master_tab_preview = None;
        }
        if request.method == "nativeStartSync" && request.params["autoArrange"].as_bool() == Some(true) {
            let result = windows.sync_targets(request)
                .and_then(|ids| arrange_synchronized(&mut windows, request, ids));
            if let Err(error) = result {
                status["arrangeWarning"] = json!(error.to_string());
            }
        }
        return Ok(status);
    }
    if request.method == "nativeListOpened" {
        let mut opened = Vec::new();
        for (id, w) in &mut windows.entries {
            if w.session == request.session && w.registered && w.process.running()? {
                opened.push(json!({"id":id,"seq":w.seq,"pid":w.pid,"http":w.http_endpoint,"ws":w.ws_endpoint}));
            }
        }
        opened.sort_by_key(|w| w["seq"].as_i64());
        return Ok(json!({"windows":opened}));
    }
    if request.method == "exportLiveCookies" {
        let id = request.params["id"].as_str().unwrap_or("");
        if let Some(w) = windows.entries.get_mut(id) {
            if w.session == request.session && w.registered && w.process.running()? {
                if let Ok(cookies) = crate::cdp_client::export_live_cookies(&w.ws_endpoint, &w.http_endpoint) {
                    let serialized = serde_json::to_string(&cookies)?;
                    if !cookies.is_empty() {
                        let _ = crate::local_cookies::save_local_cookie(&host.data_dir, id, &serialized);
                    }
                    return Ok(json!({"cookie": serialized, "live": true}));
                }
            }
        }
        let cookie = crate::local_cookies::get_local_cookie(&host.data_dir, id);
        return Ok(json!({"cookie": cookie, "live": false}));
    }
    if request.method == "nativeActivateOpened" {
        let selected = windows.sync_targets(request)?;
        let mut activated = 0;
        let mut failed = 0;
        for id in selected {
            let Some(window) = windows.entries.get_mut(&id) else {
                failed += 1;
                continue;
            };
            match window.process.bring_to_front() {
                Ok(true) => activated += 1,
                _ => failed += 1,
            }
        }
        return Ok(json!({"activated":activated,"failed":failed}));
    }
    if request.method == "nativeOpenUrls" {
        let urls = tab_urls(&request.params)?;
        let targets = windows.sync_targets(request)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        let mut confirmed = 0;
        let mut failed = 0;
        let mut first_failure = None;
        for id in targets {
            let Some(window) = windows.entries.get_mut(&id) else {
                failed += 1;
                continue;
            };
            let timeout = deadline.saturating_duration_since(std::time::Instant::now());
            let result = if timeout.is_zero() {
                Err(io::Error::other("本次批量操作等待超时"))
            } else {
                window.process.open_urls(&urls, timeout.min(Duration::from_secs(1)))
            };
            match result {
                Ok(()) => confirmed += 1,
                Err(error) => {
                    failed += 1;
                    first_failure.get_or_insert_with(|| format!("窗口 #{}：{error}", window.seq));
                }
            }
        }
        return Ok(json!({"confirmed":confirmed,"failed":failed,"firstFailure":first_failure}));
    }
    if request.method == "nativeArrangeSyncTargets" {
        let ids = windows.sync_targets(request)?;
        return arrange_synchronized(&mut windows, request, ids);
    }
    if matches!(request.method.as_str(), "arrangeFlexable" | "arrangeCustom") {
        return layout::arrange(&mut windows, request, |_, _| true);
    }
    if request.method == "nativeCloseAllWindows" {
        let ids = windows.close_selected(host, false, |_, w| w.session == request.session)?;
        return Ok(json!({"ids":ids}));
    }
    let id = request.params["id"]
        .as_str()
        .filter(|s| fingerbox_host::profile_selection::valid_id(s))
        .ok_or_else(|| io::Error::other("窗口 ID 无效"))?;
    if windows
        .entries
        .get(id)
        .is_some_and(|entry| entry.session != request.session)
    {
        return Err(io::Error::other("窗口属于另一个桌面会话"));
    }
    if request.method == "nativeCloseWindow" || request.method == "nativeBringToFront" {
        let owned = windows.entries.get_mut(id);
        if request.method == "nativeBringToFront" {
            let window = owned.ok_or_else(|| io::Error::other("当前桌面会话未打开该窗口"))?;
            if !window.process.bring_to_front()? {
                return Err(io::Error::other("窗口已关闭或系统未允许切换前台"));
            }
            return Ok(json!({"focused":true}));
        }
        let closed = if let Some(window) = owned {
            let closed = window.close(host, id)?;
            if closed {
                windows.entries.remove(id);
            }
            closed
        } else {
            let read_status = || host.service_request(
                &request.session,
                "/browser/close/status",
                Some(json!({"id":id})),
            );
            let mut status = read_status()?;
            if !confirmed_status(id, &status)? && recovery::confirm_old_exit(host, &request.session, id, &status)? {
                status = read_status()?;
            }
            require_closed(confirmed_status(id, &status)?)?;
            let configured = status
                .get("cacheDir")
                .ok_or_else(|| io::Error::other("服务端未返回窗口资料目录配置"))?;
            #[cfg(unix)]
            let root = {
                let configured = crate::profile_paths_unix::cache_root(&host.data_dir, configured)?;
                crate::profile_paths_unix::existing_profile_root(&host.data_dir, &configured, id)?
            };
            #[cfg(windows)]
            let root = cache_paths::cache_root(
                &host.data_dir,
                configured,
                request.params["chosenCacheDir"].as_str(),
            )?;
            !profile_in_use(&root.join(id))
        };
        require_closed(closed)?;
        return Ok(json!({"id":id,"closed":true}));
    }
    if cancelled() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
    }
    let extra_flags: Vec<fingerbox_host::native_launch::WindowFlag> = match request.params.get("args") {
        Some(args) if !args.is_null() => {
            if !args.as_array().is_some_and(|items| items.len() <= 64) {
                return Err(io::Error::other("启动参数须为最多 64 项的数组"));
            }
            serde_json::from_value(args.clone()).map_err(|_| io::Error::other("启动参数无效"))?
        }
        _ => Vec::new(),
    };
    // The close receipt can change whether the server considers the profile active.
    if let Some(window) = windows.entries.get_mut(id) {
        if window.abandoned_open || !window.process.running()? {
            let closed = if window.abandoned_open {
                window.close(host, id)?
            } else {
                window.close_receipt(host, id)?
            };
            require_closed(closed)?;
            windows.entries.remove(id);
        }
    }
    let read_plan = || {
        let capabilities = json!({"id":id,"supportsCleanup":true,"supportsProfileOptions":true,"supportsSocks5":true,
            "supportsProxyCheck":true,"supportsNetworkGuard":true,"supportsProxyAuth":true,"supportsSsh":true});
        let data = host.service_request(
            &request.session,
            "/browser/open/plan",
            Some(with_ordinary_settings(capabilities, use_ordinary_settings)),
        )?;
        let returned_mode = data.get("useOrdinarySettings");
        if (use_ordinary_settings || returned_mode.is_some())
            && returned_mode.and_then(Value::as_bool) != Some(use_ordinary_settings)
        {
            return Err(io::Error::other("服务端未确认普通设置启动，请升级服务端后重试"));
        }
        Ok(data)
    };
    let mut data = read_plan()?;
    if !windows.entries.contains_key(id) && data["active"].as_bool() == Some(true)
        && recovery::confirm_old_exit(host, &request.session, id, &data)?
    {
        data = read_plan()?;
    }
    if data.get("cacheDir").is_none() {
        return Err(io::Error::other("启动计划缺少资料目录配置"));
    }
    let active_launch_id = data.get("activeLaunchId").cloned();
    let mut plan: OpenPlan = serde_json::from_value(data)?;
    if plan.id != id {
        return Err(io::Error::other("服务端返回了不同的窗口 ID"));
    }
    if plan.proxy_credentials.is_some() != plan.proxy_auth_tag.is_some() {
        return Err(io::Error::other("启动计划的代理认证信息不完整"));
    }
    if let Some(window) = windows.entries.get_mut(id) {
        if let Some(pid) = window.pid.filter(|_| window.registered) {
            // Only an older response that omitted the field lacks this check.
            if plan.active && active_launch_id.as_ref().is_some_and(|active| {
                !active.as_str().is_some_and(|launch| window.launch_id.as_deref() == Some(launch))
            }) {
                return Err(io::Error::other("服务器已登记该窗口的另一个运行实例，请先从原客户端关闭。"));
            }
            if window.use_ordinary_settings != use_ordinary_settings {
                return Err(io::Error::other("窗口正以另一种设置运行，请先关闭窗口再重新打开"));
            }
            let same_credentials = match (&window.proxy_credentials_check, &plan.proxy_credentials) {
                (None, None) => true,
                (Some(check), Some(credentials)) => check.matches(credentials),
                _ => false,
            };
            if window.proxy != plan.window_options.proxy || window.flags != plan.window_options.flags
                || !same_credentials {
                return Err(io::Error::other("窗口的代理或启动参数已变更，请先关闭窗口再重新打开"));
            }
            if !window.process.running()? {
                return Err(io::Error::other("窗口刚刚退出，请重新打开"));
            }
            if window.ssh_tunnel.as_ref().is_some_and(|tunnel| !tunnel.running()) {
                return Err(io::Error::other("窗口的 SSH 隧道已断开，请关闭窗口后重新打开"));
            }
            if !plan.active {
                window.proxy_auth_tag = plan.proxy_auth_tag;
                window.report_open(host, id, pid, plan.receipt_scope.as_deref())?;
            }
            return Ok(json!({"id":id,"seq":window.seq,"pid":pid,"ws":window.ws_endpoint,"http":window.http_endpoint}));
        }
    } else if plan.active {
        return Err(io::Error::other("窗口正在启动或已由其他客户端打开，请在原客户端关闭"));
    }
    let limits: LaunchLimits = serde_json::from_value(host.settings(&request.session, None)?)?;
    limits.check(plan.seq)?;
    #[cfg(unix)]
    let (root, legacy) = {
        let configured = crate::profile_paths_unix::cache_root(&host.data_dir, &json!(plan.cache_dir))?;
        crate::profile_paths_unix::resolve_profile_root(&host.data_dir, &configured, id)?
    };
    #[cfg(windows)]
    let root = cache_paths::cache_root(
        &host.data_dir,
        &json!(plan.cache_dir),
        request.params["chosenCacheDir"].as_str(),
    )?;
    let minimum = minimum_kernel_major(&root.join(id))?;
    let (kernel_path, kernel_major, kernel_version) = match kernel::select_for_profile(host, &plan.core_version, minimum, limits.kernel_path.as_deref())? {
        kernel::LaunchKernel::Installed(path, major, version) => (path, major, version),
        kernel::LaunchKernel::Download(major) => {
            if !allow_download {
                return Err(io::Error::other(format!("内核安装后启动配置已变化或 Chrome {major} 不可用，请重试")));
            }
            // Downloads are shared with the settings page. Cancel only this
            // launch's wait and never keep the running-window lock during I/O.
            drop(windows);
            host.start_kernel_download(&major)?;
            loop {
                if cancelled() {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
                }
                {
                    let state = host.progress.lock().unwrap();
                    match state.get(&major) {
                        Some(p) if p.downloading => progress(format!("准备 Chrome {major} · {}%", p.percent)),
                        Some(p) if p.failed => return Err(io::Error::other(p.message.clone())),
                        _ => break,
                    }
                }
                thread::sleep(Duration::from_millis(150));
            }
            // Authorization, cache location, version markers and process
            // ownership may all have changed while waiting for the installer.
            progress(format!("Chrome {major} 就绪，正在打开"));
            return invoke_with_kernel(host, request, cancel, false, use_ordinary_settings, progress);
        }
    };
    let startup_urls = plan.startup_urls.unwrap_or_else(|| {
        plan.url.split([',', '\r', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
    });
    let urls = startup_urls.iter()
        .map(|s| reqwest::Url::parse(s).map_err(|_| io::Error::other("启动网址无效")))
        .collect::<io::Result<Vec<_>>>()?;
    if cancelled() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
    }
    let saved_flags = plan.window_options.flags.clone();
    let proxy_credentials_check = plan.proxy_credentials.as_ref()
        .map(ProxyCredentialsCheck::new).transpose()?;
    plan.window_options.flags.extend(extra_flags);
    let mut guard = plan.network_guard.clone().unwrap_or_default();
    let mut proxy_checked = false;
    let mut resolved_geo: Option<crate::proxy::geo::IpGeoResult> = None;
    let mut ssh_tunnel = None;
    let needs_geo_for_fp = !use_ordinary_settings
        && plan.fingerprint.as_ref().is_some_and(|fp| {
            fp.is_ip_create_time_zone || fp.is_ip_create_language || fp.is_ip_create_position
        });
    let was_closed = !windows.entries.contains_key(id);
    if was_closed {
        // Release the global windows mutex during network pre-flight (SSH tunnel, proxy GeoIP,
        // and team extension sync) so monitor/list/close operations on other windows never stall,
        // and run proxy check + extension sync in parallel.
        drop(windows);
        if let Some(proxy) = plan.window_options.proxy.as_ref().filter(|p| p.scheme == Scheme::Ssh) {
            progress("正在连接 SSH 隧道".into());
            let tunnel = crate::proxy_relay::SshTunnel::start(proxy, plan.proxy_credentials.as_ref(), &cancelled)?;
            plan.window_options.proxy_relay_url = Some(tunnel.url());
            plan.proxy_credentials = None;
            ssh_tunnel = Some(tunnel);
        }
        let proxy_for_check = plan
            .window_options
            .proxy
            .as_ref()
            .filter(|_| plan.require_proxy_check || plan.network_guard.is_some() || needs_geo_for_fp);
        if proxy_for_check.is_none() && (plan.require_proxy_check || guard.enabled()) {
            return Err(io::Error::other("启动计划缺少待检测的代理"));
        }
        let allow_geo_cache = !plan.require_proxy_check && plan.network_guard.is_none();
        let has_saved_fp_geo = !plan.last_ip.is_empty()
            && plan
                .fingerprint
                .as_ref()
                .is_some_and(|fp| !fp.time_zone.trim().is_empty());
        // If the profile already has saved exit IP + timezone and neither strict proxy check nor
        // network guard is enabled, never block browser launch for 5-12s on overseas GeoIP APIs:
        // use disk/memory cache (0ms) or wait at most 1.5s, warming the cache in the background.
        let geo_max_wait = if allow_geo_cache && has_saved_fp_geo {
            Duration::from_millis(1500)
        } else {
            Duration::from_secs(12)
        };
        let mut ext_options = WindowOptions::default();
        let (proxy_result, ext_result) = thread::scope(|s| {
            let ext_handle = s.spawn(|| {
                crate::extension::prepare_for_profile(
                    host,
                    &request.session,
                    id,
                    &mut ext_options,
                    &cancelled,
                )
            });
            let proxy_res = if let Some(proxy) = proxy_for_check {
                progress("正在检测代理与扩展".into());
                Some(if let Some(tunnel) = &ssh_tunnel {
                    crate::proxy_check::lookup_ssh(tunnel.port(), &cancelled)
                } else {
                    let (username, password) = plan
                        .proxy_credentials
                        .as_ref()
                        .map_or(("", ""), |c| (c.username.as_str(), c.password.as_str()));
                    crate::proxy_check::lookup_with_options(
                        &host.data_dir,
                        json!({"proxyType":proxy.scheme,"host":proxy.host,"port":proxy.port,
                            "proxyUserName":username,"proxyPassword":password}),
                        &cancelled,
                        allow_geo_cache,
                        geo_max_wait,
                    )
                })
            } else {
                progress("正在准备窗口扩展".into());
                None
            };
            let ext_res = ext_handle
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("扩展准备线程异常退出")));
            (proxy_res, ext_res)
        });
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
        }
        if let Err(err) = ext_result {
            if err.kind() == io::ErrorKind::Interrupted {
                return Err(err);
            }
            eprintln!("无法准备窗口扩展: {err}");
        } else {
            plan.window_options
                .extension_paths
                .extend(ext_options.extension_paths);
            plan.window_options
                .pin_extensions
                .extend(ext_options.pin_extensions);
            plan.window_options
                .unpin_extensions
                .extend(ext_options.unpin_extensions);
        }
        if let (Some(proxy), Some(result)) = (proxy_for_check, proxy_result) {
            match result {
                Err(e) if plan.require_proxy_check => {
                    return Err(io::Error::other(format!(
                        "代理连接检测失败，已按环境设置停止打开：{e}"
                    )))
                }
                Err(_) => (),
                Ok(geo) => {
                    proxy_checked = true;
                    guard
                        .verify(&geo.ip, &geo.country_code)
                        .map_err(io::Error::other)?;
                    if plan.network_guard.is_some() {
                        let payload = json!({
                            "id":id, "ip":geo.ip, "countryCode":geo.country_code, "countryName":geo.country_name,
                            "expected":guard, "proxy":proxy, "proxyAuthTag":plan.proxy_auth_tag
                        });
                        let saved = host.service_request(
                            &request.session,
                            "/browser/event/last-ip",
                            Some(with_ordinary_settings(payload, use_ordinary_settings)),
                        )?;
                        if saved["id"].as_str() != Some(id) {
                            return Err(io::Error::other("服务端未确认此窗口的网络信息"));
                        }
                        if let Some(previous) = &mut guard.previous_ip {
                            *previous = saved["ip"]
                                .as_str()
                                .ok_or_else(|| io::Error::other("网络回执缺少 IP"))?
                                .to_owned();
                        }
                        if let Some(previous) = &mut guard.previous_country {
                            *previous = saved["countryCode"]
                                .as_str()
                                .ok_or_else(|| io::Error::other("网络回执缺少地区"))?
                                .to_owned();
                        }
                    }
                    resolved_geo = Some(geo);
                }
            }
        }
        windows = host.windows.lock().unwrap();
        if windows.entries.contains_key(id) {
            return Err(io::Error::other("窗口已在其他操作中启动，请刷新列表"));
        }
    }
    if cancelled() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
    }
    let geolocation_override = if !use_ordinary_settings {
        if let Some(fp) = &plan.fingerprint {
            plan.window_options.fingerprint_args = crate::fingerprint_launch::build_fingerprint_flags(
                fp,
                kernel_major,
                kernel_version.as_deref(),
                resolved_geo.as_ref(),
                plan.window_options.proxy.is_some(),
            );
            crate::fingerprint_launch::resolve_geolocation(fp, resolved_geo.as_ref())
        } else {
            None
        }
    } else {
        None
    };
    if plan.window_options.proxy.is_some() {
        plan.window_options.proxy_bypass_list = Some(
            crate::fingerprint_launch::build_proxy_bypass_list(&plan.proxy_blacklist),
        );
    }
    if !windows.entries.contains_key(id) {
        let pure_stealth = plan.window_options.disable_builtin_extensions
            || std::env::var("FINGERBOX_PURE_STEALTH")
                .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));
        if !use_ordinary_settings && !pure_stealth {
            if let Ok(Some(autofill_dir)) = crate::fingerprint_launch::prepare_autofill_extension(
                &host.data_dir,
                id,
                &plan.platform,
                &plan.url,
                plan.account.as_ref(),
                &plan.auto_fill_credentials,
            ) {
                plan.window_options.extension_paths.push(autofill_dir);
            }
        }
        if request.method != "nativeOpenForRpa" && !pure_stealth {
            if let Ok(bookmark_ext_dir) =
                crate::fingerprint_launch::prepare_bookmark_new_tab_extension(&host.data_dir)
            {
                plan.window_options.extension_paths.push(bookmark_ext_dir);
            }
        }
    }
    let debug_port = if !windows.entries.contains_key(id) {
        crate::cdp_client::pick_free_port().ok()
    } else {
        None
    };
    plan.window_options.debug_port = debug_port;
    if cancelled() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
    }
    let pre_cfg = crate::pre_proxy::load_config(&host.data_dir);
    let proxy_relay = if !windows.entries.contains_key(id) {
        let credentials = plan.proxy_credentials.take();
        let need_pre = plan.window_options.proxy.as_ref().is_some_and(|p| {
            p.scheme != Scheme::Ssh && pre_cfg.is_active_for_target(p.host.as_str())
        });
        if credentials.is_some() || need_pre {
            let proxy = plan.window_options.proxy.as_ref().ok_or_else(|| io::Error::other("缺少代理地址"))?;
            let relay = crate::proxy_relay::Relay::start_with_pre_proxy(
                proxy,
                credentials,
                if need_pre { Some(pre_cfg) } else { None },
            )?;
            plan.window_options.proxy_relay_url = Some(relay.url());
            Some(relay)
        } else {
            None
        }
    } else {
        plan.proxy_credentials.take();
        None
    };
    let manual_tabs = if !windows.entries.contains_key(id) && can_load_manual_tabs(&host.manual_tab_assets) {
        match host.manual_tabs.new_peer() {
            Ok(peer) => {
                plan.window_options.manual_tab_env = Some(peer.environment());
                plan.window_options.extension_paths.push(host.manual_tab_assets.clone());
                Some(peer)
            }
            Err(error) => {
                eprintln!("无法准备手动标签页管理：{error}");
                None
            }
        }
    } else {
        None
    };
    let opened_here = !windows.entries.contains_key(id);
    let profile_dir = root.join(id);
    let launch_urls = if opened_here && !use_ordinary_settings && request.method != "nativeOpenForRpa" {
        let open_urls = crate::workbench_page::collect_open_urls(&plan.platform, &plan.url);
        let primary_url = open_urls.first().cloned().unwrap_or_default();
        let has_proxy = plan.window_options.proxy.is_some();
        let proxy_type = plan
            .window_options
            .proxy
            .as_ref()
            .map(|p| match p.scheme {
                Scheme::Http => "http",
                Scheme::Https => "https",
                Scheme::Socks5 => "socks5",
                Scheme::Ssh => "ssh",
            })
            .unwrap_or("noproxy")
            .to_owned();
        let proxy_source_label = if plan.proxy_method == 3 { "代理池" } else { "自有代理" }.to_owned();
        let ip = resolved_geo
            .as_ref()
            .map(|g| g.ip.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| plan.last_ip.clone());
        let country_name = resolved_geo
            .as_ref()
            .map(|g| g.country_name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| plan.last_country.clone());
        let city = resolved_geo
            .as_ref()
            .map(|g| g.city.clone())
            .unwrap_or_default();
        let time_zone = resolved_geo
            .as_ref()
            .map(|g| g.time_zone.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| plan.fingerprint.as_ref().map(|fp| fp.time_zone.clone()))
            .unwrap_or_default();
        let local_cookie_raw = {
            let local = crate::local_cookies::get_local_cookie(&host.data_dir, id);
            if !local.trim().is_empty() { local } else { plan.legacy_cookie.clone() }
        };
        let fallback_url = if !plan.url.trim().is_empty() { plan.url.as_str() } else { plan.platform.as_str() };
        let local_cookie_count = if local_cookie_raw.trim().is_empty() {
            0
        } else {
            crate::local_cookies::parse_cookies_for_cdp(&local_cookie_raw, fallback_url).len()
        };
        let wb = crate::workbench_page::WorkbenchData {
            id: id.to_owned(),
            seq: plan.seq,
            name: plan.profile_name.clone(),
            group_name: plan.group_name.clone(),
            remark: plan.remark.clone(),
            platform: plan.platform.clone(),
            username: plan.account.as_ref().map(|a| a.username.clone()).unwrap_or_default(),
            fa_secret_key: plan.account.as_ref().map(|a| a.fa_secret_key.clone()).unwrap_or_default(),
            open_urls,
            primary_url,
            has_proxy,
            proxy_type,
            proxy_source_label,
            proxy_ok: !has_proxy || !ip.is_empty(),
            ip,
            country_name,
            city,
            time_zone,
            core_version: kernel_major.to_string(),
            os_name: plan
                .fingerprint
                .as_ref()
                .map(|fp| fp.os_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Windows".into()),
            local_cookie_count,
            bookmarks: plan.window_options.bookmarks.clone(),
        };
        match crate::workbench_page::write_workbench_page(&host.data_dir, &wb)
            .ok()
            .and_then(|path| reqwest::Url::from_file_path(path).ok())
        {
            Some(wb_url) => vec![wb_url],
            None => urls,
        }
    } else {
        urls
    };
    let window = match windows.entries.entry(id.to_owned()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => entry.insert(Window {
            session: request.session.clone(),
            launch_id: plan.launch_id,
            receipt_scope: plan.receipt_scope.clone(),
            receipt_namespace: None,
            seq: plan.seq,
            pid: None,
            ws_endpoint: String::new(),
            http_endpoint: String::new(),
            profile_dir: profile_dir.clone(),
            registered: false,
            open_unconfirmed: false,
            abandoned_open: false,
            use_ordinary_settings,
            proxy_checked,
            network_guard: guard,
            proxy: plan.window_options.proxy.clone(),
            proxy_auth_tag: plan.proxy_auth_tag,
            proxy_credentials_check,
            proxy_relay,
            ssh_tunnel,
            flags: saved_flags,
            bounds: None,
            pending_receipt: None,
            manual_tabs,
            cleanup: plan.cleanup,
            #[cfg(windows)]
            win_icon_ticks: 0,
            #[cfg(target_os = "macos")]
            macos_page_seen: false,
            #[cfg(target_os = "macos")]
            macos_empty_ticks: 0,
            #[cfg(target_os = "macos")]
            macos_registered_at: None,
            #[cfg(target_os = "macos")]
            macos_exit_requested: None,
            #[cfg(target_os = "macos")]
            macos_term_sent: false,
            process: ProfileProcess::start(
                &root,
                id,
                &kernel_path,
                kernel_major,
                &launch_urls,
                &plan.window_options,
                #[cfg(unix)]
                legacy.as_ref(),
                #[cfg(unix)]
                |fresh, parent, profile, default| {
                    crate::cookie_cleanup_unix::before_launch(
                        &host.data_dir,
                        &root,
                        id,
                        fresh,
                        legacy.is_some(),
                        plan.cleanup,
                        parent,
                        profile,
                        default,
                    )
                },
                #[cfg(windows)]
                |fresh| {
                    crate::cookie_cleanup::before_launch(
                        &host.data_dir,
                        &root,
                        id,
                        fresh,
                        plan.cleanup,
                    )
                },
            )?,
        }),
    };
    let pid = match window.process.wait_ready_until(&cancelled) {
        Ok(pid) if !cancelled() => pid,
        result => {
            let reason = result.err().unwrap_or_else(|| io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
            window.cleanup_failed_open(host, id, &reason)?;
            windows.entries.remove(id);
            return Err(reason);
        }
    };
    #[cfg(windows)]
    {
        let _ = window.process.apply_window_icon(&host.data_dir);
    }
    if opened_here {
        if let Some(port) = debug_port {
            if let Ok((ws, http)) = crate::cdp_client::wait_for_cdp(port, &cancelled) {
                window.ws_endpoint = ws.clone();
                window.http_endpoint = http.clone();
                if let Some((lat, lon, acc)) = geolocation_override {
                    let _ = crate::cdp_client::set_geolocation(&http, lat, lon, acc);
                }
                let local_cookie = crate::local_cookies::get_local_cookie(&host.data_dir, id);
                let effective_cookie = if !local_cookie.trim().is_empty() {
                    local_cookie
                } else {
                    plan.legacy_cookie.trim().to_owned()
                };
                if !effective_cookie.is_empty() {
                    let marker_path = profile_dir.join(".fingerbox_cookie_hash");
                    let next_hash = crate::local_cookies::cookie_hash(&effective_cookie);
                    let prev_hash = std::fs::read_to_string(&marker_path).unwrap_or_default();
                    if prev_hash.trim() != next_hash {
                        let fallback_url = if !plan.url.trim().is_empty() {
                            plan.url.as_str()
                        } else {
                            plan.platform.as_str()
                        };
                        let cookies = crate::local_cookies::parse_cookies_for_cdp(&effective_cookie, fallback_url);
                        if let Ok(injected) = crate::cdp_client::inject_cookies(&ws, &http, &cookies) {
                            if injected > 0 {
                                let _ = std::fs::write(&marker_path, &next_hash);
                            }
                        }
                    }
                }
            }
        }
        if !plan.window_options.starts_maximized_or_fullscreen() {
            if let Some([width, height]) = plan.window_options.window_size() {
                let cdp_resized = !window.ws_endpoint.is_empty()
                    && !window.http_endpoint.is_empty()
                    && crate::cdp_client::set_window_bounds(
                        &window.ws_endpoint,
                        &window.http_endpoint,
                        plan.window_options.window_position(),
                        [width, height],
                    )
                    .unwrap_or(false);
                if !cdp_resized {
                    let current = window.process.bounds();
                    if current.is_none_or(|[_, _, cur_w, cur_h]| cur_w != width || cur_h != height) {
                        let [x, y] = current
                            .map(|[cur_x, cur_y, _, _]| [cur_x, cur_y])
                            .or_else(|| plan.window_options.window_position())
                            .unwrap_or([0, 0]);
                        let _ = window.process.place([x, y, width, height]);
                    }
                }
            }
        }
    }
    if !window.registered {
        window.pid = Some(pid);
        if let Err(error) = window.report_open(host, id, pid, plan.receipt_scope.as_deref()) {
            window.cleanup_failed_open(host, id, &error)?;
            windows.entries.remove(id);
            return Err(error);
        }
        window.registered = true;
        #[cfg(target_os = "macos")]
        {
            window.macos_registered_at = Some(Instant::now());
        }
        if cancelled() {
            let reason = io::Error::new(io::ErrorKind::Interrupted, "已取消启动");
            window.cleanup_failed_open(host, id, &reason)?;
            windows.entries.remove(id);
            return Err(reason);
        }
    }
    if request.method == "nativeOpenForRpa" && opened_here {
        return Ok(json!({"id":id,"seq":window.seq,"pid":pid,"launchId":window.launch_id,"openedHere":true,"ws":window.ws_endpoint,"http":window.http_endpoint}));
    }
    Ok(json!({"id":id,"seq":window.seq,"pid":pid,"ws":window.ws_endpoint,"http":window.http_endpoint}))
}

pub(super) fn local_close_all(
    host: &Host,
    session: &str,
    authorize: impl FnOnce(
        &std::collections::HashSet<String>,
    ) -> io::Result<std::collections::HashSet<String>>,
) -> io::Result<Value> {
    let mut windows = host.windows.lock().unwrap();
    let pending = host.jobs.pending_ids(session);
    let mut candidates = pending.clone();
    candidates.extend(host.manual_rpa.pending_ids(session));
    candidates.extend(
        windows
            .entries
            .iter()
            .filter(|(_, w)| w.session == session)
            .map(|(id, _)| id.clone()),
    );
    let allowed = authorize(&candidates)?;
    if !allowed.is_subset(&candidates) {
        return Err(io::Error::other("服务端返回了其他窗口"));
    }
    for id in pending.intersection(&allowed) {
        host.jobs.cancel(session, Some(id));
    }
    for id in &allowed {
        host.manual_rpa.cancel_session(session, Some(id));
    }
    windows.close_selected(host, false, |id, w| {
        w.session == session && allowed.contains(id)
    })?;
    Ok(json!({}))
}

pub(super) fn local_window_action(
    host: &Host,
    request: &Request,
    authorized: impl Fn(&str, u32) -> bool,
) -> io::Result<Value> {
    let mut windows = host.windows.lock().unwrap();
    if request.method == "closeBySequences" {
        let seqs = request.params["seqs"]
            .as_array()
            .ok_or_else(|| io::Error::other("请提供窗口序号数组 seqs"))?;
        let selected = seqs
            .iter()
            .map(|v| {
                v.as_i64()
                    .or_else(|| v.as_str()?.trim().parse().ok())
                    .ok_or_else(|| io::Error::other("窗口序号必须是整数"))
            })
            .collect::<io::Result<std::collections::HashSet<i64>>>()?;
        let closed = windows
            .close_selected(host, false, |id, w| {
                let selected = w.session == request.session
                    && w.registered
                    && selected.contains(&w.seq)
                    && w.pid.is_some_and(|pid| authorized(id, pid));
                if selected {
                    host.manual_rpa.cancel_session(&request.session, Some(id));
                }
                selected
            })?
            .len();
        return Ok(json!({"closed":closed}));
    }
    if matches!(
        request.method.as_str(),
        "nativeBringToFront" | "nativeCloseWindow"
    ) {
        let id = request.params["id"].as_str().unwrap_or("");
        if request.method == "nativeCloseWindow" && !windows.entries.contains_key(id) {
            if host.jobs.is_pending(&request.session, id) || host.manual_rpa.pending_ids(&request.session).contains(id) {
                return Err(io::Error::other("窗口正在本机启动队列中，请取消启动后重试"));
            }
            return Ok(json!({}));
        }
        let w = windows
            .entries
            .get_mut(id)
            .filter(|w| {
                w.session == request.session
                    && w.registered
                    && w.pid.is_some_and(|pid| authorized(id, pid))
            })
            .ok_or_else(|| io::Error::other("当前账号未打开该窗口"))?;
        if request.method == "nativeBringToFront" {
            return w.process.bring_to_front().map(Value::Bool);
        }
        host.manual_rpa.cancel_session(&request.session, Some(id));
        require_closed(w.close(host, id)?)?;
        windows.entries.remove(id);
        return Ok(json!({}));
    }
    return layout::arrange(&mut windows, request, authorized);
}

pub(super) fn monitor(host: &Arc<Host>) {
    let weak = Arc::downgrade(host);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(750));
        let Some(host) = weak.upgrade() else { break };

        // On macOS, closing the last browser window with the red close button
        // or Cmd+W keeps Chromium alive with zero open windows. Detect when a
        // launched profile has no remaining page targets and gracefully exit it
        // so the Dock icon disappears and FingerBox marks the window closed.
        #[cfg(target_os = "macos")]
        {
            let candidates: Vec<(String, String, Option<u32>, Option<String>)> = host
                .windows
                .lock()
                .unwrap()
                .entries
                .iter()
                .filter(|(_, w)| {
                    w.registered
                        && w.pending_receipt.is_none()
                        && !w.abandoned_open
                        && !w.http_endpoint.is_empty()
                })
                .map(|(id, w)| {
                    (
                        id.clone(),
                        w.http_endpoint.clone(),
                        w.pid,
                        w.launch_id.clone(),
                    )
                })
                .collect();

            let mut results = Vec::with_capacity(candidates.len());
            for (id, http, pid, launch_id) in candidates {
                if let Ok(has_pages) = crate::cdp_client::has_open_pages(&http) {
                    results.push((id, pid, launch_id, has_pages));
                }
            }

            let mut export_and_exit: Vec<(String, Option<u32>, Option<String>, String, String, PathBuf)> =
                Vec::new();
            {
                let mut windows = host.windows.lock().unwrap();
                for (id, pid, launch_id, has_pages) in results {
                    let Some(w) = windows.entries.get_mut(&id) else {
                        continue;
                    };
                    if w.pid != pid || w.launch_id != launch_id || w.pending_receipt.is_some() {
                        continue;
                    }
                    if has_pages {
                        w.macos_page_seen = true;
                        w.macos_empty_ticks = 0;
                        w.macos_exit_requested = None;
                        w.macos_term_sent = false;
                        continue;
                    }
                    w.macos_empty_ticks = w.macos_empty_ticks.saturating_add(1);
                    let ready_to_close = w.macos_empty_ticks >= 2
                        && (w.macos_page_seen
                            || w.macos_registered_at
                                .is_some_and(|t| t.elapsed() >= Duration::from_secs(5)));
                    if !ready_to_close {
                        continue;
                    }
                    match w.macos_exit_requested {
                        None => {
                            w.macos_exit_requested = Some(Instant::now());
                            export_and_exit.push((
                                id,
                                pid,
                                launch_id,
                                w.ws_endpoint.clone(),
                                w.http_endpoint.clone(),
                                w.profile_dir.clone(),
                            ));
                        }
                        Some(requested_at)
                            if !w.macos_term_sent
                                && requested_at.elapsed() >= Duration::from_secs(5) =>
                        {
                            w.macos_term_sent = true;
                            let _ = w.process.request_exit(true);
                        }
                        _ => {}
                    }
                }
            }

            for (id, pid, launch_id, ws, http, profile_dir) in export_and_exit {
                if !ws.is_empty() || !http.is_empty() {
                    if let Ok(cookies) = crate::cdp_client::export_live_cookies(&ws, &http) {
                        if !cookies.is_empty() {
                            if let Ok(serialized) = serde_json::to_string(&cookies) {
                                if crate::local_cookies::save_local_cookie(
                                    &host.data_dir,
                                    &id,
                                    &serialized,
                                )
                                .is_ok()
                                {
                                    let hash = crate::local_cookies::cookie_hash(&serialized);
                                    let _ = std::fs::write(
                                        profile_dir.join(".fingerbox_cookie_hash"),
                                        hash,
                                    );
                                }
                            }
                        }
                    }
                }
                let mut windows = host.windows.lock().unwrap();
                if let Some(w) = windows.entries.get_mut(&id) {
                    if w.pid == pid && w.launch_id == launch_id && w.macos_empty_ticks >= 2 {
                        let _ = w.process.request_exit(false);
                    }
                }
            }
        }

        let mut opened = 0;
        let mut receipts = Vec::new();
        host.windows.lock().unwrap().entries.retain(|id, w| match w.process.running() {
            Ok(true) => {
                #[cfg(windows)]
                if w.win_icon_ticks < 6 {
                    let _ = w.process.apply_window_icon(&host.data_dir);
                    w.win_icon_ticks = w.win_icon_ticks.saturating_add(1);
                }
                opened += 1;
                true
            }
            Ok(false) => match w.prepare_close_receipt(id) {
                Some(receipt) => {
                    receipts.push(receipt);
                    true
                }
                None => false,
            },
            Err(_) => true,
        });
        host.local_api.set_opened_count(opened);
        for receipt in receipts {
            if !matches!(receipt.send(&host, true), Ok(true)) {
                continue;
            }
            let mut windows = host.windows.lock().unwrap();
            if windows.entries.get(&receipt.id).is_some_and(|w| {
                w.session == receipt.session
                    && w.launch_id == receipt.launch_id
                    && w.pid == Some(receipt.pid)
                    && w.pending_receipt.as_ref().is_some_and(|r| Arc::ptr_eq(r, &receipt))
            }) {
                windows.entries.remove(&receipt.id);
            }
        }
    });
}

pub(super) fn shutdown(host: &Host) {
    host.jobs.reset();
    let mut windows = host.windows.lock().unwrap();
    windows.reset_session("");
    for (id, window) in &mut windows.entries {
        let _ = window.close(host, id);
    }
}
