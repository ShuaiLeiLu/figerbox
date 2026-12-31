//! Idle-Window Memory Governor (memory pool auto-hibernation & 1-click wake).
//!
//! Inspired by Moltskin-Browser's MIT MemoryGovernor, adapted natively to FingerBox's
//! Rust `desktop-host` lifecycle:
//! - Tracks per-window last activity timestamp (`touch_activity` on open, focus, or AI/MCP ops).
//! - Background monitor checks every 20s when enabled:
//!   1. Auto-hibernates windows idle longer than `idleHibernateMinutes` (skipping pinned windows
//!      and windows with active manual RPA runs).
//!   2. Enforces `maxConcurrent` resident windows by hibernating the least-recently-used unpinned
//!      window(s).
//! - Before closing an OS Chromium process, snapshots all open HTTP(S) tabs via CDP and saves them
//!   to `data_dir/network/hibernated_windows.json`, then calls `nativeCloseWindow` so FingerBox's
//!   normal live-cookie export & clean shutdown runs automatically.
//! - `wake_window` re-opens the window and restores its saved HTTP(S) tabs via CDP.

use crate::{cdp_client, native_windows, Host, Request as HostRequest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MAX_SAVED_TABS: usize = 20;
const MAX_EVENTS: usize = 30;
const ESTIMATED_MB_PER_WINDOW: u64 = 280;

static FILE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static RUNTIME_STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();

fn file_lock() -> &'static Mutex<()> {
    FILE_LOCK.get_or_init(|| Mutex::new(()))
}

fn runtime() -> &'static Mutex<RuntimeState> {
    RUNTIME_STATE.get_or_init(|| Mutex::new(RuntimeState::default()))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryGovernorConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Maximum concurrent resident Chromium windows (0 = unlimited).
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u32,
    /// Automatically hibernate windows idle for more than N minutes (0 = disabled).
    #[serde(default = "default_idle_minutes")]
    pub idle_hibernate_minutes: u32,
    /// Window IDs protected from automatic hibernation / LRU eviction.
    #[serde(default)]
    pub pinned_window_ids: Vec<String>,
}

fn default_max_concurrent() -> u32 {
    12
}
fn default_idle_minutes() -> u32 {
    30
}

impl Default for MemoryGovernorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_concurrent: default_max_concurrent(),
            idle_hibernate_minutes: default_idle_minutes(),
            pinned_window_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedTab {
    pub url: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HibernatedWindow {
    pub window_id: String,
    pub seq: i64,
    pub hibernated_at: u64,
    pub reason: String,
    pub saved_tabs: Vec<SavedTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernorEvent {
    pub ts: u64,
    pub action: String,
    pub window_id: String,
    pub reason: String,
    pub tab_count: usize,
}

#[derive(Default)]
struct RuntimeState {
    last_activity: HashMap<String, u64>,
    total_hibernations: u64,
    auto_swaps: u64,
    idle_reclaims: u64,
    estimated_saved_mb: u64,
    recent_events: Vec<GovernorEvent>,
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("network").join("memory_governor.json")
}

fn hibernated_path(data_dir: &Path) -> PathBuf {
    data_dir.join("network").join("hibernated_windows.json")
}

pub fn load_config(data_dir: &Path) -> MemoryGovernorConfig {
    let _g = file_lock().lock().unwrap();
    fs::read(config_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<MemoryGovernorConfig>(&b).ok())
        .unwrap_or_default()
}

pub fn save_config(data_dir: &Path, patch: &Value) -> io::Result<MemoryGovernorConfig> {
    let mut cfg = load_config(data_dir);
    if let Some(v) = patch["enabled"].as_bool() {
        cfg.enabled = v;
    }
    if let Some(n) = patch["maxConcurrent"].as_u64() {
        cfg.max_concurrent = (n as u32).min(200);
    }
    if let Some(m) = patch["idleHibernateMinutes"].as_u64() {
        cfg.idle_hibernate_minutes = (m as u32).min(1440);
    }
    if let Some(arr) = patch["pinnedWindowIds"].as_array() {
        let mut set = HashSet::new();
        let mut next = Vec::new();
        for item in arr {
            if let Some(id) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if set.insert(id.to_owned()) {
                    next.push(id.to_owned());
                }
            }
        }
        cfg.pinned_window_ids = next;
    }
    write_config_file(data_dir, &cfg)?;
    Ok(cfg)
}

fn write_config_file(data_dir: &Path, cfg: &MemoryGovernorConfig) -> io::Result<()> {
    let _g = file_lock().lock().unwrap();
    let path = config_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(cfg).map_err(io::Error::other)?)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn toggle_pin(data_dir: &Path, window_id: &str) -> io::Result<Value> {
    let id = window_id.trim();
    if id.is_empty() {
        return Err(io::Error::other("缺少 windowId"));
    }
    let mut cfg = load_config(data_dir);
    let pinned = if let Some(pos) = cfg.pinned_window_ids.iter().position(|x| x == id) {
        cfg.pinned_window_ids.remove(pos);
        false
    } else {
        cfg.pinned_window_ids.push(id.to_owned());
        true
    };
    write_config_file(data_dir, &cfg)?;
    Ok(json!({
        "windowId": id,
        "pinned": pinned,
        "pinnedWindowIds": cfg.pinned_window_ids,
    }))
}

pub fn load_hibernated(data_dir: &Path) -> BTreeMap<String, HibernatedWindow> {
    let _g = file_lock().lock().unwrap();
    fs::read(hibernated_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<BTreeMap<String, HibernatedWindow>>(&b).ok())
        .unwrap_or_default()
}

fn save_hibernated(data_dir: &Path, map: &BTreeMap<String, HibernatedWindow>) -> io::Result<()> {
    let _g = file_lock().lock().unwrap();
    let path = hibernated_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(map).map_err(io::Error::other)?)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Record recent user or AI activity on a window so it will not be treated as idle.
pub fn touch_activity(window_id: &str) {
    let id = window_id.trim();
    if id.is_empty() {
        return;
    }
    let mut st = runtime().lock().unwrap();
    st.last_activity.insert(id.to_owned(), now_secs());
}

fn push_event(st: &mut RuntimeState, action: &str, window_id: &str, reason: &str, tab_count: usize) {
    st.recent_events.push(GovernorEvent {
        ts: now_secs(),
        action: action.to_owned(),
        window_id: window_id.to_owned(),
        reason: reason.to_owned(),
        tab_count,
    });
    if st.recent_events.len() > MAX_EVENTS {
        let excess = st.recent_events.len() - MAX_EVENTS;
        st.recent_events.drain(0..excess);
    }
}

/// Keep only user-restorable HTTP(S) URLs, dropping internal browser/workbench pages and duplicates.
pub fn filter_restorable_tabs(pages: &[Value]) -> Vec<SavedTab> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in pages {
        if out.len() >= MAX_SAVED_TABS {
            break;
        }
        let url = p
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        if url.contains("127.0.0.1") && url.contains("/workbench") {
            continue;
        }
        if !seen.insert(url.to_owned()) {
            continue;
        }
        let title = p
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        out.push(SavedTab {
            url: url.to_owned(),
            title,
        });
    }
    out
}

/// Pure eviction planner used by the background monitor and unit tests.
/// Returns `(window_id, reason)` pairs to hibernate.
pub fn pick_eviction_candidates(
    cfg: &MemoryGovernorConfig,
    running: &[(String, u64)], // (window_id, last_activity_secs)
    now: u64,
) -> Vec<(String, &'static str)> {
    if !cfg.enabled || running.is_empty() {
        return Vec::new();
    }
    let pinned: HashSet<&str> = cfg.pinned_window_ids.iter().map(String::as_str).collect();
    let mut candidates: Vec<(&str, u64)> = running
        .iter()
        .filter(|(id, _)| !pinned.contains(id.as_str()))
        .map(|(id, ts)| (id.as_str(), *ts))
        .collect();
    // Oldest activity first
    candidates.sort_by_key(|(_, ts)| *ts);

    let mut chosen: Vec<(String, &'static str)> = Vec::new();
    let mut chosen_set: HashSet<&str> = HashSet::new();

    if cfg.idle_hibernate_minutes > 0 {
        let idle_cutoff = (cfg.idle_hibernate_minutes as u64) * 60;
        for &(id, ts) in &candidates {
            if now.saturating_sub(ts) >= idle_cutoff {
                chosen.push((id.to_owned(), "idle"));
                chosen_set.insert(id);
            }
        }
    }

    if cfg.max_concurrent > 0 {
        let remaining = running.len().saturating_sub(chosen.len());
        if remaining > cfg.max_concurrent as usize {
            let need = remaining - cfg.max_concurrent as usize;
            let mut added = 0;
            for &(id, _) in &candidates {
                if added >= need {
                    break;
                }
                if chosen_set.insert(id) {
                    chosen.push((id.to_owned(), "lru_cap"));
                    added += 1;
                }
            }
        }
    }
    chosen
}

/// Tier-1 Light Freeze: instruct Chromium via CDP to enter frozen/low-memory lifecycle
/// state on all open tabs without killing the process (instant sub-100ms resume).
pub fn light_freeze_window(host: &Arc<Host>, session: &str, window_id: &str) -> io::Result<Value> {
    let id = window_id.trim();
    if id.is_empty() {
        return Err(io::Error::other("缺少 windowId"));
    }
    let endpoints = native_windows::opened_cdp_endpoints(host, session);
    let ep = endpoints
        .get(id)
        .ok_or_else(|| io::Error::other(format!("窗口 {id} 当前未处于运行状态")))?;
    let pages = if !ep.http.is_empty() {
        cdp_client::list_pages(&ep.http).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut frozen_tabs = 0usize;
    for page in &pages {
        if let Some(ws) = page.get("webSocketDebuggerUrl").and_then(Value::as_str) {
            let _ = cdp_client::cdp_send(
                ws,
                "HeapProfiler.collectGarbage",
                json!({}),
                Duration::from_secs(2),
            );
            if cdp_client::cdp_send(
                ws,
                "Page.setWebLifecycleState",
                json!({ "state": "frozen" }),
                Duration::from_secs(2),
            )
            .is_ok()
            {
                frozen_tabs += 1;
            }
        }
    }
    {
        let mut st = runtime().lock().unwrap();
        push_event(&mut st, "light_freeze", id, "tier1_cdp_freeze", frozen_tabs);
    }
    Ok(json!({
        "frozen": true,
        "windowId": id,
        "frozenTabs": frozen_tabs,
    }))
}

pub fn hibernate_window(
    host: &Arc<Host>,
    session: &str,
    window_id: &str,
    reason: &str,
) -> io::Result<Value> {
    let id = window_id.trim();
    if id.is_empty() {
        return Err(io::Error::other("缺少 windowId"));
    }
    let endpoints = native_windows::opened_cdp_endpoints(host, session);
    let ep = endpoints
        .get(id)
        .ok_or_else(|| io::Error::other(format!("窗口 {id} 当前未处于运行状态")))?;

    // 1. Snapshot open HTTP(S) tabs via CDP before closing the Chromium process
    let saved_tabs = if !ep.http.is_empty() {
        cdp_client::list_pages(&ep.http)
            .map(|pages| filter_restorable_tabs(&pages))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // 2. Gracefully close the window via FingerBox's normal path (exports live cookies & notifies server)
    let close_req = HostRequest {
        id: String::new(),
        method: "nativeCloseWindow".into(),
        params: json!({ "id": id }),
        session: session.to_owned(),
        logged_in: true,
        cache_grant: String::new(),
    };
    let close_res = native_windows::invoke(host, &close_req)?;

    // 3. Persist hibernated tab snapshot so 1-click wake can restore exact pages
    let rec = HibernatedWindow {
        window_id: id.to_owned(),
        seq: ep.seq,
        hibernated_at: now_secs(),
        reason: reason.to_owned(),
        saved_tabs: saved_tabs.clone(),
    };
    let mut all = load_hibernated(&host.data_dir);
    all.insert(id.to_owned(), rec.clone());
    save_hibernated(&host.data_dir, &all)?;

    {
        let mut st = runtime().lock().unwrap();
        st.total_hibernations = st.total_hibernations.saturating_add(1);
        if reason == "idle" {
            st.idle_reclaims = st.idle_reclaims.saturating_add(1);
        } else if reason == "lru_cap" {
            st.auto_swaps = st.auto_swaps.saturating_add(1);
        }
        st.estimated_saved_mb = st.estimated_saved_mb.saturating_add(ESTIMATED_MB_PER_WINDOW);
        st.last_activity.remove(id);
        push_event(&mut st, "hibernate", id, reason, saved_tabs.len());
    }

    Ok(json!({
        "hibernated": true,
        "windowId": id,
        "seq": ep.seq,
        "reason": reason,
        "savedTabs": saved_tabs,
        "closeResult": close_res,
    }))
}

pub fn wake_window(
    host: &Arc<Host>,
    session: &str,
    cache_dir: &str,
    window_id: &str,
) -> io::Result<Value> {
    let id = window_id.trim();
    if id.is_empty() {
        return Err(io::Error::other("缺少 windowId"));
    }
    let mut all = load_hibernated(&host.data_dir);
    let saved = all.get(id).cloned();

    // Launch window via normal nativeQueueOpen pipeline
    let open_req = HostRequest {
        id: String::new(),
        method: "nativeQueueOpen".into(),
        params: json!({
            "ids": [id],
            "chosenCacheDir": cache_dir,
        }),
        session: session.to_owned(),
        logged_in: true,
        cache_grant: String::new(),
    };
    let queued = native_windows::queue::dispatch(host, &open_req)?;
    let ticket = queued["ticket"]
        .as_str()
        .ok_or_else(|| io::Error::other("未能创建窗口唤醒任务"))?;
    let opened = host.jobs.wait_for_one(session, ticket)?;
    touch_activity(id);

    // Restore saved HTTP(S) tabs via CDP
    let mut restored_tabs = 0usize;
    if let Some(ref rec) = saved {
        if !rec.saved_tabs.is_empty() {
            if let Some(ep) = native_windows::opened_cdp_endpoints(host, session).get(id) {
                if !ep.ws.is_empty() {
                    for tab in &rec.saved_tabs {
                        if cdp_client::cdp_send(
                            &ep.ws,
                            "Target.createTarget",
                            json!({ "url": tab.url }),
                            Duration::from_secs(4),
                        )
                        .is_ok()
                        {
                            restored_tabs += 1;
                        }
                    }
                }
            }
        }
        all.remove(id);
        let _ = save_hibernated(&host.data_dir, &all);
    }

    {
        let mut st = runtime().lock().unwrap();
        push_event(&mut st, "wake", id, "manual_wake", restored_tabs);
    }

    Ok(json!({
        "woken": true,
        "windowId": id,
        "restoredTabs": restored_tabs,
        "opened": opened,
    }))
}

pub fn status(host: &Host, session: &str) -> Value {
    let cfg = load_config(&host.data_dir);
    let pinned_set: HashSet<&str> = cfg.pinned_window_ids.iter().map(String::as_str).collect();
    let endpoints = if session.is_empty() {
        HashMap::new()
    } else {
        native_windows::opened_cdp_endpoints(host, session)
    };
    let now = now_secs();
    let (running, metrics, events) = {
        let mut st = runtime().lock().unwrap();
        let mut rows: Vec<Value> = endpoints
            .iter()
            .map(|(id, ep)| {
                let last = *st.last_activity.entry(id.clone()).or_insert(now);
                json!({
                    "windowId": id,
                    "seq": ep.seq,
                    "idleSeconds": now.saturating_sub(last),
                    "pinned": pinned_set.contains(id.as_str()),
                })
            })
            .collect();
        rows.sort_by_key(|r| r["seq"].as_i64().unwrap_or(0));
        let m = json!({
            "totalHibernations": st.total_hibernations,
            "autoSwaps": st.auto_swaps,
            "idleReclaims": st.idle_reclaims,
            "estimatedSavedMb": st.estimated_saved_mb,
        });
        (rows, m, st.recent_events.clone())
    };

    let hibernated: Vec<HibernatedWindow> = load_hibernated(&host.data_dir).into_values().collect();
    json!({
        "config": cfg,
        "runningCount": running.len(),
        "hibernatedCount": hibernated.len(),
        "running": running,
        "hibernated": hibernated,
        "metrics": metrics,
        "recentEvents": events,
    })
}

/// Start background Memory Governor monitor thread (ticks every 20 seconds).
pub fn start_monitor(host: &Arc<Host>) {
    let host = Arc::clone(host);
    let _ = thread::Builder::new()
        .name("memory-governor".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_secs(20));
            let cfg = load_config(&host.data_dir);
            if !cfg.enabled {
                continue;
            }
            let opened = native_windows::all_opened_windows(&host);
            if opened.is_empty() {
                continue;
            }
            let now = now_secs();
            let mut session_by_id: HashMap<String, String> = HashMap::new();
            let running_activity: Vec<(String, u64)> = {
                let mut st = runtime().lock().unwrap();
                opened
                    .into_iter()
                    .filter(|(id, _, _)| !host.manual_rpa.reserves_window(id))
                    .map(|(id, session, _)| {
                        session_by_id.insert(id.clone(), session);
                        let last = *st.last_activity.entry(id.clone()).or_insert(now);
                        (id, last)
                    })
                    .collect()
            };

            let evictions = pick_eviction_candidates(&cfg, &running_activity, now);
            for (win_id, reason) in evictions {
                if let Some(session) = session_by_id.get(&win_id) {
                    let _ = hibernate_window(&host, session, &win_id, reason);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_restorable_tabs_keeps_http_and_deduplicates() {
        let pages = vec![
            json!({ "url": "chrome://newtab/", "title": "New Tab" }),
            json!({ "url": "about:blank", "title": "" }),
            json!({ "url": "http://127.0.0.1:54345/workbench", "title": "Workbench" }),
            json!({ "url": "https://example.com/a", "title": "Example A" }),
            json!({ "url": "https://example.com/a", "title": "Duplicate" }),
            json!({ "url": "https://github.com/org/repo", "title": "GitHub" }),
        ];
        let kept = filter_restorable_tabs(&pages);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].url, "https://example.com/a");
        assert_eq!(kept[1].url, "https://github.com/org/repo");
    }

    #[test]
    fn eviction_planner_respects_pins_idle_and_lru_cap() {
        let cfg = MemoryGovernorConfig {
            enabled: true,
            max_concurrent: 2,
            idle_hibernate_minutes: 30,
            pinned_window_ids: vec!["w1".into()],
        };
        let now = 10_000;
        let running = vec![
            ("w1".into(), now - 3600), // oldest, but pinned -> MUST NOT evict
            ("w2".into(), now - 2400), // idle 40m -> evict ("idle")
            ("w3".into(), now - 600),  // idle 10m -> LRU excess -> evict ("lru_cap")
            ("w4".into(), now - 60),   // recent -> keep
        ];
        let chosen = pick_eviction_candidates(&cfg, &running, now);
        assert_eq!(
            chosen,
            vec![("w2".to_owned(), "idle"), ("w3".to_owned(), "lru_cap")]
        );
    }

    #[test]
    fn config_and_pin_toggle_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "fb_memgov_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let saved = save_config(
            &dir,
            &json!({ "enabled": true, "maxConcurrent": 8, "idleHibernateMinutes": 20 }),
        )
        .unwrap();
        assert!(saved.enabled);
        assert_eq!(saved.max_concurrent, 8);
        assert_eq!(saved.idle_hibernate_minutes, 20);

        let r1 = toggle_pin(&dir, "win_a").unwrap();
        assert_eq!(r1["pinned"], true);
        let r2 = toggle_pin(&dir, "win_a").unwrap();
        assert_eq!(r2["pinned"], false);
        let _ = fs::remove_dir_all(&dir);
    }
}
