pub mod cdp;

use crate::db::Database;
use crate::fingerprint::{build_chromium_args, prepare_profile_preferences};
use crate::kernel::KernelManager;
use crate::models::*;
use crate::proxy::{check_proxy_and_geo, ProxyBridgePool, ProxyConfig};
use crate::win32;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::TcpListener as StdTcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::{broadcast, Mutex};
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RunningBrowser {
    pub id: String,
    pub seq: i64,
    pub pid: u32,
    pub debug_port: u16,
    pub ws_endpoint: String,
    pub http_endpoint: String,
    pub proxy_bridge_key: Option<String>,
}

#[derive(Default)]
struct BrowserStateStore {
    opening_ids: HashSet<String>,
    closing_ids: HashSet<String>,
    stop_requested_ids: HashSet<String>,
    opened: HashMap<String, RunningBrowser>,
    external_owners: HashMap<String, String>,
}

#[derive(Clone)]
pub struct BrowserManager {
    db: Arc<Database>,
    kernel: KernelManager,
    proxy_pool: ProxyBridgePool,
    default_cache_dir: PathBuf,
    sse_tx: broadcast::Sender<SseMessage>,
    state: Arc<Mutex<BrowserStateStore>>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenBrowserResult {
    pub id: String,
    pub seq: i64,
    pub pid: u32,
    pub ws: String,
    pub http: String,
    pub driver: String,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBoundsRequest {
    #[serde(default = "default_box")]
    pub r#type: String, // "box" | "diagonal"
    #[serde(default)]
    pub start_x: i32,
    #[serde(default)]
    pub start_y: i32,
    #[serde(default = "default_w")]
    pub width: i32,
    #[serde(default = "default_h")]
    pub height: i32,
    #[serde(default = "default_col")]
    pub col: i32,
    #[serde(default)]
    pub space_x: i32,
    #[serde(default)]
    pub space_y: i32,
    #[serde(default = "default_off")]
    pub offset_x: i32,
    #[serde(default = "default_off")]
    pub offset_y: i32,
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub seqlist: Vec<i64>,
    #[serde(default = "default_asc")]
    pub order_by: String,
}

fn default_box() -> String { "box".into() }
fn default_w() -> i32 { 640 }
fn default_h() -> i32 { 480 }
fn default_col() -> i32 { 3 }
fn default_off() -> i32 { 50 }
fn default_asc() -> String { "asc".into() }

impl BrowserManager {
    pub fn new(
        db: Arc<Database>,
        kernel: KernelManager,
        proxy_pool: ProxyBridgePool,
        default_cache_dir: PathBuf,
        sse_tx: broadcast::Sender<SseMessage>,
    ) -> Self {
        Self {
            db,
            kernel,
            proxy_pool,
            default_cache_dir,
            sse_tx,
            state: Arc::new(Mutex::new(BrowserStateStore::default())),
        }
    }

    pub fn get_cache_root(&self) -> PathBuf {
        self.db
            .get_setting("cache_dir")
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_cache_dir.clone())
    }

    pub fn profile_cache_dir(&self, id: &str) -> PathBuf {
        self.get_cache_root().join(id)
    }

    fn emit(&self, event: &str, data: Value) {
        let _ = self.sse_tx.send(SseMessage {
            event: event.to_string(),
            data,
        });
    }

    fn emit_opening_msg(&self, id: &str, msg: &str, msg_type: &str) {
        self.emit(
            "browser-opening-msg",
            json!({
                "browserId": id,
                "type": msg_type,
                "msg": msg
            }),
        );
    }

    pub async fn record_external_opening(&self, id: &str, msg: &str, msg_type: &str) {
        {
            let mut st = self.state.lock().await;
            if msg_type == "error" {
                st.opening_ids.remove(id);
            } else {
                st.opening_ids.insert(id.to_string());
            }
        }
        self.emit_opening_msg(id, msg, msg_type);
    }

    pub async fn record_external_opened(&self, owner: &str, window: RunningBrowser) {
        {
            let mut st = self.state.lock().await;
            st.opening_ids.remove(&window.id);
            st.closing_ids.remove(&window.id);
            st.external_owners.insert(window.id.clone(), owner.into());
            if st.opened.get(&window.id).is_some_and(|old| old.ws_endpoint == window.ws_endpoint) {
                return;
            }
            st.opened.insert(window.id.clone(), window.clone());
        }
        let _ = self.db.record_profile_open(&window.id);
        self.emit_external_opened(&window);
    }

    fn emit_external_opened(&self, window: &RunningBrowser) {
        self.emit(
            "browser-opened",
            json!({
                "id": window.id,
                "seq": window.seq,
                "pid": window.pid,
                "ws": window.ws_endpoint,
                "http": window.http_endpoint
            }),
        );
    }

    pub async fn sync_external_windows(&self, owner: &str, windows: Vec<RunningBrowser>) {
        let mut state = self.state.lock().await;
        let reported: HashSet<_> = windows.iter().map(|window| window.id.as_str()).collect();
        let closed: Vec<_> = state.external_owners.iter()
            .filter(|(id, user)| user.as_str() == owner && !reported.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in closed {
            state.external_owners.remove(&id);
            if let Some(window) = state.opened.remove(&id) {
                self.emit("browser-closed", json!({ "id": id, "seq": window.seq }));
            }
        }
        for window in windows {
            state.external_owners.insert(window.id.clone(), owner.into());
            state.opening_ids.remove(&window.id);
            if !state.opened.get(&window.id).is_some_and(|old| old.ws_endpoint == window.ws_endpoint) {
                state.opened.insert(window.id.clone(), window.clone());
                self.emit_external_opened(&window);
            }
        }
    }

    pub async fn record_external_closed(
        &self,
        id: &str,
        seq: i64,
        pid: Option<u32>,
        bounds: Option<WindowBoundsRecord>,
    ) {
        {
            let mut st = self.state.lock().await;
            if let (Some(pid), Some(current)) = (pid, st.opened.get(id)) {
                if pid != current.pid {
                    return;
                }
            }
            if let Some(bounds) = bounds.filter(|bounds| bounds.profile_id == id) {
                let _ = self.db.save_window_bounds(&bounds);
            }
            st.external_owners.remove(id);
            st.opened.remove(id);
            st.opening_ids.remove(id);
            st.closing_ids.remove(id);
        }
        self.emit("browser-closed", json!({ "id": id, "seq": seq }));
    }

    pub async fn get_opened_ids(&self) -> Vec<String> {
        let st = self.state.lock().await;
        st.opened.keys().cloned().collect()
    }

    pub async fn get_opening_ids(&self) -> Vec<String> {
        let st = self.state.lock().await;
        st.opening_ids.iter().cloned().collect()
    }

    pub async fn get_opened_list(&self) -> Vec<RunningBrowser> {
        let st = self.state.lock().await;
        st.opened.values().cloned().collect()
    }

    pub async fn get_running(&self, id: &str) -> Option<RunningBrowser> {
        let st = self.state.lock().await;
        st.opened.get(id).cloned()
    }

    pub async fn stop_opening(&self, id: &str) {
        let mut st = self.state.lock().await;
        st.stop_requested_ids.insert(id.to_string());
    }

    /// Mirror BitBrowser `jc.check()` performance monitor guard.
    fn check_perf_guard(&self, seq: i64) -> Result<()> {
        let settings = self
            .db
            .get_app_settings(&self.default_cache_dir.to_string_lossy(), "");
        if !settings.perf_guard_enabled {
            return Ok(());
        }
        let mem = win32::get_memory_usage_percent();
        if mem > settings.max_mem_percent {
            return Err(anyhow!(
                "窗口 {} 启动失败，系统内存使用率 ({}%) 超出阈值 {}%",
                seq,
                mem,
                settings.max_mem_percent
            ));
        }
        let cache_root = self.get_cache_root();
        let _ = std::fs::create_dir_all(&cache_root);
        if let Some(free_gb) = win32::get_disk_free_gb(&cache_root.to_string_lossy()) {
            if free_gb < settings.min_free_disk_gb {
                return Err(anyhow!(
                    "窗口 {} 启动失败，缓存目录剩余空间 ({:.2}GB) 小于 {:.1}GB",
                    seq,
                    free_gb,
                    settings.min_free_disk_gb
                ));
            }
        }
        Ok(())
    }

    /// Open a browser profile (1:1 lifecycle mirror of BitBrowser `Nf` / `Pf` / `Lf`).
    pub async fn open_browser(&self, id: &str, extra_args: Vec<String>) -> Result<OpenBrowserResult> {
        // Check already opened -> bring to front & return existing endpoints
        {
            let mut st = self.state.lock().await;
            if let Some(existing) = st.opened.get(id).cloned() {
                if win32::is_process_alive(existing.pid) {
                    win32::bring_to_front_by_pid(existing.pid);
                    return Ok(OpenBrowserResult {
                        id: existing.id,
                        seq: existing.seq,
                        pid: existing.pid,
                        ws: existing.ws_endpoint,
                        http: existing.http_endpoint,
                        driver: String::new(),
                    });
                } else {
                    st.opened.remove(id);
                }
            }
            if st.opening_ids.contains(id) {
                return Err(anyhow!("浏览器窗口正在启动中，请勿重复打开"));
            }
            if st.closing_ids.contains(id) {
                return Err(anyhow!("浏览器窗口正在关闭中，请稍后重试"));
            }
            st.opening_ids.insert(id.to_string());
            st.stop_requested_ids.remove(id);
        }

        let result = self.open_browser_inner(id, extra_args).await;
        if let Err(ref e) = result {
            let mut st = self.state.lock().await;
            st.opening_ids.remove(id);
            st.stop_requested_ids.remove(id);
            self.emit_opening_msg(id, &e.to_string(), "error");
            self.emit("browser-stop-opening", json!({ "id": id }));
        }
        result
    }

    async fn check_stopped(&self, id: &str) -> Result<()> {
        let st = self.state.lock().await;
        if st.stop_requested_ids.contains(id) {
            return Err(anyhow!("已取消打开窗口"));
        }
        Ok(())
    }

    async fn open_browser_inner(
        &self,
        id: &str,
        extra_args: Vec<String>,
    ) -> Result<OpenBrowserResult> {
        let profile = self
            .db
            .get_profile(id)?
            .ok_or_else(|| anyhow!("未找到窗口配置: {}", id))?;

        // Step 1: Performance guard
        self.check_perf_guard(profile.seq)?;

        // Step 2: Kernel executable check
        self.emit_opening_msg(id, "检查浏览器内核...", "info");
        let chrome_exe = self.kernel.find_chrome_executable().ok_or_else(|| {
            anyhow!("未检测到 C++ 指纹内核 (fingerprint-chromium)，请先在右上角内核设置中一键下载或指定 chrome.exe 路径")
        })?;
        self.check_stopped(id).await?;

        // Step 3: Proxy connectivity & IP Geolocation check
        let proxy_cfg = ProxyConfig {
            proxy_type: profile.proxy_type.clone(),
            host: profile.host.clone(),
            port: profile.port.max(0) as u16,
            username: profile.proxy_user_name.clone(),
            password: profile.proxy_password.clone(),
        };

        let mut geo_result: Option<IpGeoResult> = None;
        let need_ip_check = !proxy_cfg.is_direct()
            || profile.browser_finger_print.is_ip_create_time_zone
            || profile.browser_finger_print.is_ip_create_language
            || profile.browser_finger_print.is_ip_create_position
            || profile.stop_while_net_error
            || profile.stop_while_ip_change
            || profile.stop_while_country_change;

        if need_ip_check {
            self.emit_opening_msg(
                id,
                if proxy_cfg.is_direct() {
                    "正在检测当前网络 IP..."
                } else {
                    "正在检测代理 IP 连通性..."
                },
                "info",
            );
            match check_proxy_and_geo(&proxy_cfg).await {
                Ok(geo) => {
                    if profile.stop_while_ip_change
                        && !profile.last_ip.is_empty()
                        && profile.last_ip != geo.ip
                    {
                        return Err(anyhow!(
                            "IP 已变更（上次: {}，当前: {}），已停止打开",
                            profile.last_ip,
                            geo.ip
                        ));
                    }
                    if profile.stop_while_country_change
                        && !profile.last_country.is_empty()
                        && profile.last_country != geo.country_name
                    {
                        return Err(anyhow!(
                            "IP 所属国家已变更（上次: {}，当前: {}），已停止打开",
                            profile.last_country,
                            geo.country_name
                        ));
                    }
                    let _ = self.db.update_profile_last_ip(
                        id,
                        &geo.ip,
                        &geo.country_name,
                        &geo.country_code,
                    );
                    self.emit(
                        "sync-last-ip",
                        json!({
                            "browserId": id,
                            "lastIp": geo.ip,
                            "lastCountry": geo.country_name,
                            "lastCountryCode": geo.country_code
                        }),
                    );
                    if !proxy_cfg.is_direct() {
                        self.emit_opening_msg(
                            id,
                            &format!("代理连接成功: {} ({})", geo.ip, geo.country_name),
                            "success",
                        );
                    }
                    geo_result = Some(geo);
                }
                Err(e) => {
                    warn!("Proxy/IP check failed for {}: {}", id, e);
                    if profile.stop_while_net_error || !proxy_cfg.is_direct() {
                        return Err(anyhow!("代理/网络检测失败: {}", e));
                    }
                }
            }
        }
        self.check_stopped(id).await?;

        // Step 4: Acquire proxy server argument (direct zero-hop for unauth, or Rust bridge for auth/SSH)
        let mut bridge_key: Option<String> = None;
        let proxy_server_arg: Option<String> = if proxy_cfg.is_direct() {
            None
        } else if proxy_cfg.needs_local_bridge() {
            let (key, local_url) = self.proxy_pool.acquire(id, &proxy_cfg).await?;
            bridge_key = Some(key);
            Some(local_url)
        } else {
            Some(proxy_cfg.direct_chrome_proxy_arg())
        };

        // Step 5: Prepare isolated user-data-dir & Default/Preferences
        self.emit_opening_msg(id, "正在准备独立缓存目录与指纹参数...", "info");
        let user_data_dir = self.profile_cache_dir(id);
        if profile.clear_cache_files_before_launch && user_data_dir.exists() {
            let _ = std::fs::remove_dir_all(&user_data_dir);
        }
        std::fs::create_dir_all(&user_data_dir)?;
        prepare_profile_preferences(&user_data_dir, &profile)?;

        let saved_bounds = self.db.get_window_bounds(id).ok().flatten();
        let debug_port = pick_free_port()?;
        let args = build_chromium_args(
            &profile,
            &user_data_dir,
            debug_port,
            proxy_server_arg.as_deref(),
            geo_result.as_ref(),
            saved_bounds.as_ref(),
            &extra_args,
        );

        self.check_stopped(id).await?;
        self.emit_opening_msg(id, "正在拉起 C++ 指纹浏览器内核...", "info");

        // Step 6: Spawn Chromium kernel directly (zero Node/Puppeteer overhead!)
        info!(
            "Launching profile {} (seq={}) via {:?} on CDP port {}",
            id, profile.seq, chrome_exe, debug_port
        );
        let mut cmd = Command::new(&chrome_exe);
        cmd.args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                if let Some(k) = bridge_key.as_deref() {
                    self.proxy_pool.release(id, k).await;
                }
                return Err(anyhow!("启动 Chromium 内核失败: {}", e));
            }
        };

        let pid = child.id().unwrap_or(0);

        // Step 7: Wait for CDP ready
        let endpoints = match cdp::wait_for_cdp(debug_port, 25_000).await {
            Ok(ep) => ep,
            Err(e) => {
                let _ = child.kill().await;
                if let Some(k) = bridge_key.as_deref() {
                    self.proxy_pool.release(id, k).await;
                }
                return Err(e);
            }
        };

        // Step 8: Apply CDP Geolocation override if configured (position == "1")
        let fp = &profile.browser_finger_print;
        if fp.position == "1" {
            let geo_coords = if fp.is_ip_create_position {
                geo_result.as_ref().map(|g| (g.latitude, g.longitude))
            } else {
                match (fp.lat.parse::<f64>(), fp.lng.parse::<f64>()) {
                    (Ok(la), Ok(lo)) => Some((la, lo)),
                    _ => None,
                }
            };
            if let Some((lat, lon)) = geo_coords {
                let acc = fp.precision_data.parse::<f64>().unwrap_or(100.0);
                let _ = cdp::set_geolocation_on_pages(&endpoints.http_endpoint, lat, lon, acc).await;
            }
        }

        let running = RunningBrowser {
            id: id.to_string(),
            seq: profile.seq,
            pid,
            debug_port,
            ws_endpoint: endpoints.ws_endpoint.clone(),
            http_endpoint: endpoints.http_endpoint.clone(),
            proxy_bridge_key: bridge_key.clone(),
        };

        {
            let mut st = self.state.lock().await;
            st.opening_ids.remove(id);
            st.opened.insert(id.to_string(), running.clone());
        }
        let _ = self.db.record_profile_open(id);

        self.emit(
            "browser-opened",
            json!({
                "id": id,
                "seq": profile.seq,
                "pid": pid,
                "ws": endpoints.ws_endpoint,
                "http": endpoints.http_endpoint
            }),
        );

        // Step 9: Spawn background watcher for process exit -> save bounds, release proxy bridge, notify UI!
        let mgr = self.clone();
        let watch_id = id.to_string();
        tokio::spawn(async move {
            let _ = child.wait().await;
            mgr.handle_process_exited(&watch_id).await;
        });

        Ok(OpenBrowserResult {
            id: id.to_string(),
            seq: profile.seq,
            pid,
            ws: endpoints.ws_endpoint,
            http: endpoints.http_endpoint,
            driver: String::new(),
        })
    }

    async fn handle_process_exited(&self, id: &str) {
        let removed = {
            let mut st = self.state.lock().await;
            st.closing_ids.remove(id);
            st.opening_ids.remove(id);
            st.opened.remove(id)
        };
        if let Some(info) = removed {
            if let Some(key) = info.proxy_bridge_key.as_deref() {
                self.proxy_pool.release(id, key).await;
            }
            info!("Browser {} (pid={}) exited cleanly", id, info.pid);
            self.emit("browser-closed", json!({ "id": id, "seq": info.seq }));
        }
    }

    /// Staggered async batch open (mirrors BitBrowser `Eh` iterator + `batchOpenInterval`).
    pub async fn batch_open(&self, ids: Vec<String>) {
        let settings = self
            .db
            .get_app_settings(&self.default_cache_dir.to_string_lossy(), "");
        let interval = Duration::from_millis(settings.batch_open_interval_ms.max(200));
        let mgr = self.clone();
        tokio::spawn(async move {
            for (idx, id) in ids.into_iter().enumerate() {
                if idx > 0 {
                    tokio::time::sleep(interval).await;
                }
                let m = mgr.clone();
                tokio::spawn(async move {
                    if let Err(e) = m.open_browser(&id, vec![]).await {
                        error!("Batch open failed for {}: {}", id, e);
                    }
                });
            }
        });
    }

    pub async fn close_browser(&self, id: &str) -> Result<()> {
        let running = {
            let mut st = self.state.lock().await;
            let r = st.opened.get(id).cloned();
            if r.is_some() {
                st.closing_ids.insert(id.to_string());
            }
            r
        };

        let Some(info) = running else {
            return Ok(());
        };

        // Save last window bounds before closing (mirroring BitBrowser `Vl.Bounds`)
        if let Ok((left, top, width, height)) =
            cdp::get_window_bounds(&info.ws_endpoint, &info.http_endpoint).await
        {
            let _ = self.db.save_window_bounds(&WindowBoundsRecord {
                profile_id: id.to_string(),
                left,
                top,
                width,
                height,
            });
        }

        // Graceful close via CDP `Browser.close`
        let _ = cdp::close_browser_gracefully(&info.ws_endpoint).await;

        // Wait up to 3 seconds for process exit, then force terminate if hung
        for _ in 0..30 {
            if !win32::is_process_alive(info.pid) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        if win32::is_process_alive(info.pid) {
            #[cfg(windows)]
            {
                let mut cmd = Command::new("taskkill");
                cmd.args(["/PID", &info.pid.to_string(), "/T", "/F"])
                    .creation_flags(0x08000000);
                let _ = cmd.output().await;
            }
        }

        self.handle_process_exited(id).await;
        Ok(())
    }

    pub async fn close_all(&self) -> Result<()> {
        let ids = self.get_opened_ids().await;
        for id in ids {
            let _ = self.close_browser(&id).await;
        }
        self.proxy_pool.shutdown_all().await;
        Ok(())
    }

    pub async fn bring_to_front(&self, id: &str) -> Result<bool> {
        let running = self
            .get_running(id)
            .await
            .ok_or_else(|| anyhow!("窗口未打开"))?;
        Ok(win32::bring_to_front_by_pid(running.pid))
    }

    /// Exact 1:1 port of BitBrowser `au(n)` / `setFlexableBounds` grid auto-tiling algorithm!
    pub async fn arrange_flexable(&self, seqlist: &[i64], order_by: &str) -> Result<usize> {
        let mut opened = self.get_opened_list().await;
        if !seqlist.is_empty() {
            opened.retain(|b| seqlist.contains(&b.seq));
        }
        if opened.is_empty() {
            return Ok(0);
        }
        let (cols, rows) = calc_bitbrowser_grid(opened.len());
        let wa = win32::get_primary_work_area();
        let req = WindowBoundsRequest {
            r#type: "box".into(),
            start_x: 0,
            start_y: 0,
            width: wa.width / cols as i32,
            height: wa.height / rows as i32,
            col: cols as i32,
            space_x: 0,
            space_y: 0,
            offset_x: 50,
            offset_y: 50,
            ids: vec![],
            seqlist: seqlist.to_vec(),
            order_by: order_by.to_string(),
        };
        self.arrange_bounds(&req).await
    }

    /// Exact 1:1 port of BitBrowser `setByBox` & `setByDiagonal`!
    pub async fn arrange_bounds(&self, req: &WindowBoundsRequest) -> Result<usize> {
        let mut opened = self.get_opened_list().await;
        if !req.ids.is_empty() {
            opened.retain(|b| req.ids.contains(&b.id));
        } else if !req.seqlist.is_empty() {
            opened.retain(|b| req.seqlist.contains(&b.seq));
        }
        if opened.is_empty() {
            return Ok(0);
        }

        if req.order_by.eq_ignore_ascii_case("desc") {
            opened.sort_by(|a, b| b.seq.cmp(&a.seq));
        } else {
            opened.sort_by(|a, b| a.seq.cmp(&b.seq));
        }

        let wa = win32::get_primary_work_area();
        let col_limit = req.col.max(1);
        let mut pids = Vec::with_capacity(opened.len());

        for (i, b) in opened.iter().enumerate() {
            let (left, top) = if req.r#type == "diagonal" {
                (
                    req.start_x + wa.x + (i as i32) * req.offset_x,
                    req.start_y + wa.y + (i as i32) * req.offset_y,
                )
            } else {
                let row = (i as i32) / col_limit;
                let col = (i as i32) % col_limit;
                (
                    req.start_x + wa.x + col * (req.width + req.space_x),
                    req.start_y + wa.y + row * (req.height + req.space_y),
                )
            };

            let cdp_ok = cdp::set_window_bounds(
                &b.ws_endpoint,
                &b.http_endpoint,
                left,
                top,
                req.width,
                req.height,
            )
            .await
            .is_ok();

            if !cdp_ok {
                win32::set_window_bounds_by_pid(b.pid, left, top, req.width, req.height);
            }
            pids.push(b.pid);
        }

        win32::bring_to_front_batch(&pids);
        Ok(opened.len())
    }

    pub async fn clear_cache(&self, ids: &[String], keep_extensions: bool) -> Result<Vec<String>> {
        let mut cleared = Vec::new();
        for id in ids {
            if self.get_running(id).await.is_some() {
                continue;
            }
            let dir = self.profile_cache_dir(id);
            if !dir.exists() {
                continue;
            }
            if !keep_extensions {
                let _ = std::fs::remove_dir_all(&dir);
                cleared.push(id.clone());
            } else {
                // Mirror BitBrowser `Yf`: keep Extensions, Preferences, Secure Preferences, *Extension Settings
                let keep_set = [
                    "Extensions",
                    "Preferences",
                    "Secure Preferences",
                    "Local Extension Settings",
                    "Sync Extension Settings",
                    "Managed Extension Settings",
                ];
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for e in entries.flatten() {
                        if e.file_name() != "Default" {
                            let p = e.path();
                            if p.is_dir() {
                                let _ = std::fs::remove_dir_all(&p);
                            } else {
                                let _ = std::fs::remove_file(&p);
                            }
                        }
                    }
                }
                let def = dir.join("Default");
                if let Ok(entries) = std::fs::read_dir(&def) {
                    for e in entries.flatten() {
                        let name = e.file_name();
                        let name_str = name.to_string_lossy();
                        if !keep_set.iter().any(|k| *k == name_str) {
                            let p = e.path();
                            if p.is_dir() {
                                let _ = std::fs::remove_dir_all(&p);
                            } else {
                                let _ = std::fs::remove_file(&p);
                            }
                        }
                    }
                }
                cleared.push(id.clone());
            }
        }
        Ok(cleared)
    }
}

/// Exact BitBrowser grid calculation `iu()` / `au(n)` extracted via REA.
fn calc_bitbrowser_grid(n: usize) -> (usize, usize) {
    if n <= 1 {
        return (1, 1);
    }
    if n == 2 {
        return (2, 1);
    }
    let mut table: HashMap<usize, (usize, usize)> = HashMap::new();
    for k in 2..=32 {
        table.insert(k * k, (k, k));
        table.insert(k * (k - 1), (k, k - 1));
        if k >= 3 {
            table.insert(k * (k - 2), (k, k - 2));
        }
    }
    let mut m = n;
    while m <= 1024 {
        if let Some(&pair) = table.get(&m) {
            return pair;
        }
        m += 1;
    }
    let cols = (n as f64).sqrt().ceil() as usize;
    let rows = (n + cols - 1) / cols;
    (cols, rows)
}

fn pick_free_port() -> Result<u16> {
    let listener = StdTcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}
