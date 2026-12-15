pub mod cdp;

use crate::db::{Database, NativeWindowRegistrationConflict};
use crate::models::*;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

#[derive(Debug, Clone)]
pub struct RunningBrowser {
    pub launch_id: Option<uuid::Uuid>,
    pub id: String,
    pub seq: i64,
    pub pid: u32,
    pub ws_endpoint: String,
    pub http_endpoint: String,
}

pub(crate) struct NativeSessionWindow {
    pub id: String,
    pub pid: u32,
    pub launch_id: uuid::Uuid,
    pub exited: bool,
}

#[derive(Default)]
struct BrowserStateStore {
    opening_ids: HashSet<String>,
    opened: HashMap<String, RunningBrowser>,
    external_owners: HashMap<String, WindowOwner>,
}

struct WindowOwner {
    account_id: String,
    native_team_id: Option<String>,
    durable: bool,
}

#[derive(Debug)]
pub(crate) struct NativeStateWriteFailed;

impl fmt::Display for NativeStateWriteFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("无法保存原生窗口登记状态，请重试")
    }
}

impl std::error::Error for NativeStateWriteFailed {}

impl WindowOwner {
    fn legacy(account_id: &str) -> Self {
        Self {
            account_id: account_id.to_owned(),
            native_team_id: None,
            durable: false,
        }
    }

    fn is_native(&self) -> bool {
        self.native_team_id.is_some()
    }

    fn matches_native(&self, user: &UserAccount) -> bool {
        self.account_id == user.id && self.native_team_id.as_deref() == Some(user.team_id.as_str())
    }
}

impl BrowserStateStore {
    fn is_active(&self, id: &str) -> bool {
        self.opening_ids.contains(id) || self.opened.contains_key(id)
    }

    fn matching_native_window(
        &self,
        owner: &UserAccount,
        id: &str,
        pid: u32,
        launch_id: uuid::Uuid,
    ) -> Option<(i64, bool)> {
        let window = self.opened.get(id)?;
        let registered = self.external_owners.get(id)?;
        (pid != 0
            && !launch_id.is_nil()
            && window.id == id
            && window.pid == pid
            && window.launch_id == Some(launch_id)
            && registered.matches_native(owner))
        .then_some((window.seq, registered.durable))
    }
}

#[derive(Clone)]
pub struct BrowserManager {
    db: Arc<Database>,
    default_cache_dir: PathBuf,
    sse_tx: broadcast::Sender<SseMessage>,
    state: Arc<Mutex<BrowserStateStore>>,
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
        default_cache_dir: PathBuf,
        sse_tx: broadcast::Sender<SseMessage>,
    ) -> Result<Self> {
        let mut state = BrowserStateStore::default();
        for registration in db.load_active_native_windows()? {
            anyhow::ensure!(
                !registration.launch_id.is_nil() && registration.pid != 0,
                "数据库中的原生窗口启动身份无效"
            );
            let id = registration.id;
            state.external_owners.insert(
                id.clone(),
                WindowOwner {
                    account_id: registration.account_id,
                    native_team_id: Some(registration.team_id),
                    durable: true,
                },
            );
            state.opened.insert(
                id.clone(),
                RunningBrowser {
                    launch_id: Some(registration.launch_id),
                    id,
                    seq: registration.seq,
                    pid: registration.pid,
                    ws_endpoint: String::new(),
                    http_endpoint: String::new(),
                },
            );
        }
        Ok(Self {
            db,
            default_cache_dir,
            sse_tx,
            state: Arc::new(Mutex::new(state)),
        })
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

    pub async fn record_external_opened(&self, owner: &str, window: RunningBrowser) -> Result<()> {
        {
            let mut st = self.state.lock().await;
            anyhow::ensure!(
                !st.external_owners.get(&window.id).is_some_and(WindowOwner::is_native),
                "窗口已由本机客户端打开"
            );
            st.opening_ids.remove(&window.id);
            st.external_owners.insert(window.id.clone(), WindowOwner::legacy(owner));
            if st.opened.get(&window.id).is_some_and(|old| old.ws_endpoint == window.ws_endpoint) {
                return Ok(());
            }
            st.opened.insert(window.id.clone(), window.clone());
        }
        let _ = self.db.record_profile_open(&window.id);
        self.emit_external_opened(&window);
        Ok(())
    }

    pub async fn record_native_opened(
        &self,
        owner: &UserAccount,
        window: RunningBrowser,
        recovery_receipt: bool,
    ) -> Result<()> {
        anyhow::ensure!(
            window.pid != 0 && window.launch_id.is_none_or(|id| !id.is_nil()),
            "原生窗口启动身份无效"
        );
        let durable_launch = if recovery_receipt {
            Some(window.launch_id.context("缺少可恢复的窗口启动标识")?)
        } else {
            None
        };
        let mut state = self.state.lock().await;
        if let Some(current) = state.opened.get(&window.id) {
            anyhow::ensure!(
                current.pid == window.pid
                    && current.launch_id == window.launch_id
                    && state.external_owners.get(&window.id)
                        .is_some_and(|registered| registered.matches_native(owner)),
                "窗口已由另一个桌面进程打开"
            );
            return Ok(());
        }
        anyhow::ensure!(!state.opening_ids.contains(&window.id), "窗口正在其他桌面进程中启动");
        if let Some(launch_id) = durable_launch {
            if let Err(error) = self.db.store_active_native_window(owner, &window.id, window.pid, launch_id) {
                if error.is::<NativeWindowRegistrationConflict>() {
                    return Err(error);
                }
                return Err(error.context(NativeStateWriteFailed));
            }
        } else {
            self.db.record_profile_open(&window.id).context(NativeStateWriteFailed)?;
        }
        state.external_owners.insert(
            window.id.clone(),
            WindowOwner {
                account_id: owner.id.clone(),
                native_team_id: Some(owner.team_id.clone()),
                durable: durable_launch.is_some(),
            },
        );
        state.opened.insert(window.id.clone(), window.clone());
        self.emit_external_opened(&window);
        Ok(())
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
            .filter(|(id, user)| user.account_id == owner && !user.is_native() && !reported.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in closed {
            state.external_owners.remove(&id);
            if let Some(window) = state.opened.remove(&id) {
                self.emit("browser-closed", json!({ "id": id, "seq": window.seq }));
            }
        }
        for window in windows {
            if state.external_owners.get(&window.id).is_some_and(WindowOwner::is_native) {
                continue;
            }
            state.external_owners.insert(window.id.clone(), WindowOwner::legacy(owner));
            state.opening_ids.remove(&window.id);
            if !state.opened.get(&window.id).is_some_and(|old| old.ws_endpoint == window.ws_endpoint) {
                state.opened.insert(window.id.clone(), window.clone());
                self.emit_external_opened(&window);
            }
        }
    }

    pub async fn record_external_closed(
        &self,
        owner: &UserAccount,
        id: &str,
        seq: i64,
        pid: Option<u32>,
        launch_id: Option<uuid::Uuid>,
        bounds: Option<WindowBoundsRecord>,
    ) -> Result<bool> {
        let mut st = self.state.lock().await;
        let Some(registered_owner) = st.external_owners.get(id) else {
            if st.is_active(id) {
                return Ok(false);
            }
            if let (Some(launch_id), Some(pid)) = (launch_id, pid) {
                if !launch_id.is_nil() && pid != 0 {
                    // An authorized exit can arrive before the corresponding open receipt.
                    return self.clear_durable_native_window(owner, id, pid, launch_id);
                }
            }
            return Ok(true);
        };
        // PIDs can be recycled, and two machines may use the same PID. A
        // receipt for a different launch must not unregister its successor.
        if st.opened.get(id).is_some_and(|w| w.launch_id != launch_id) {
            return Ok(false);
        }
        anyhow::ensure!(registered_owner.account_id == owner.id, "窗口由其他账号的桌面客户端打开");
        if pid.is_none() && registered_owner.is_native() {
            return Ok(false);
        }
        if pid.is_some_and(|pid| st.opened.get(id).is_none_or(|current| pid != current.pid)) {
            return Ok(false);
        }
        let seq = if let (Some(launch_id), Some(pid)) = (launch_id, pid) {
            let Some((seq, durable)) = st.matching_native_window(owner, id, pid, launch_id) else {
                return Ok(false);
            };
            if durable && !self.clear_durable_native_window(owner, id, pid, launch_id)? {
                return Ok(false);
            }
            seq
        } else {
            seq
        };
        if let Some(bounds) = bounds.filter(|bounds| bounds.profile_id == id) {
            let _ = self.db.save_window_bounds(&bounds);
        }
        st.opening_ids.remove(id);
        self.remove_registered_window(&mut st, id, seq);
        Ok(true)
    }

    /// Release the caller's own recorded launch after losing profile access.
    /// Profile data and client-supplied bounds are outside this operation.
    pub async fn record_owned_native_exit(
        &self,
        owner: &UserAccount,
        id: &str,
        pid: u32,
        launch_id: uuid::Uuid,
    ) -> Result<bool> {
        let mut state = self.state.lock().await;
        let Some((seq, durable)) = state.matching_native_window(owner, id, pid, launch_id) else {
            return Ok(false);
        };
        if durable && !self.clear_durable_native_window(owner, id, pid, launch_id)? {
            return Ok(false);
        }
        self.remove_registered_window(&mut state, id, seq);
        Ok(true)
    }

    fn clear_durable_native_window(
        &self,
        owner: &UserAccount,
        id: &str,
        pid: u32,
        launch_id: uuid::Uuid,
    ) -> Result<bool> {
        self.db
            .clear_active_native_window(owner, id, pid, launch_id)
            .context(NativeStateWriteFailed)
    }

    fn remove_registered_window(&self, state: &mut BrowserStateStore, id: &str, seq: i64) {
        state.external_owners.remove(id);
        state.opened.remove(id);
        self.emit("browser-closed", json!({ "id": id, "seq": seq }));
    }

    pub async fn is_window_active(&self, id: &str) -> bool {
        self.state.lock().await.is_active(id)
    }

    pub async fn native_recovery_status(&self, id: &str, owner: &UserAccount) -> (bool, bool, Option<uuid::Uuid>) {
        let state = self.state.lock().await;
        let opening = state.opening_ids.contains(id);
        let active = opening || state.opened.contains_key(id);
        let launch_id = state.opened.get(id)
            .filter(|_| state.external_owners.get(id).is_some_and(|recorded| recorded.matches_native(owner)))
            .and_then(|window| window.launch_id);
        (active, opening, launch_id)
    }

    pub(crate) async fn confirm_native_session_windows(
        &self,
        owner: &UserAccount,
        candidates: Vec<NativeSessionWindow>,
        visible_ids: &HashSet<String>,
    ) -> Vec<NativeSessionWindow> {
        let state = self.state.lock().await;
        candidates
            .into_iter()
            .filter(|window| {
                visible_ids.contains(&window.id)
                    && (state.matching_native_window(owner, &window.id, window.pid, window.launch_id)
                        .is_some() || (window.exited && !state.is_active(&window.id)))
            })
            .collect()
    }

    pub async fn get_opened_ids(&self) -> Vec<String> {
        let st = self.state.lock().await;
        st.opened.keys().cloned().collect()
    }

    pub async fn window_state_ids(&self) -> (Vec<String>, Vec<String>) {
        let st = self.state.lock().await;
        (st.opened.keys().cloned().collect(), st.opening_ids.iter().cloned().collect())
    }

    pub async fn retain_closed_windows(&self, ids: &mut Vec<String>) {
        let state = self.state.lock().await;
        ids.retain(|id| !state.is_active(id));
    }

    pub async fn get_opened_list(&self) -> Vec<RunningBrowser> {
        let st = self.state.lock().await;
        st.opened.values().cloned().collect()
    }

    pub async fn opened_window_ids(&self, sequences: &[i64]) -> Vec<String> {
        let sequences: HashSet<_> = sequences.iter().copied().collect();
        let state = self.state.lock().await;
        state.opened.values()
            .filter(|window| sequences.is_empty() || sequences.contains(&window.seq))
            .map(|window| window.id.clone())
            .collect()
    }

    pub async fn retain_opened_windows(&self, ids: &mut Vec<String>) {
        let state = self.state.lock().await;
        ids.retain(|id| state.opened.contains_key(id));
    }

    pub async fn get_running(&self, id: &str) -> Option<RunningBrowser> {
        let st = self.state.lock().await;
        st.opened.get(id).cloned()
    }

    pub async fn owner_before_delete(&self, id: &str) -> Result<Option<String>> {
        let state = self.state.lock().await;
        if state.opening_ids.contains(id) {
            anyhow::bail!("窗口正在打开，请先停止打开操作再删除");
        }
        Ok(state.external_owners.get(id).map(|owner| owner.account_id.clone()))
    }

    pub async fn cleanup_cookies_if_closed(&self, ids: &[String], plan_only: bool) -> Result<Vec<String>> {
        let state = self.state.lock().await;
        if ids.iter().any(|id| state.is_active(id)) {
            anyhow::bail!("所选窗口正在打开或已打开，请先关闭窗口后再清理");
        }
        self.db.cleanup_cookie_rows(ids, plan_only)
            .map_err(|_| anyhow::anyhow!("清理失败，请检查窗口资料后重试"))
    }

    pub async fn delete_profiles_if_closed(&self, user: &UserAccount, ids: &[String]) -> Result<Vec<String>> {
        let state = self.state.lock().await;
        if ids.iter().any(|id| state.is_active(id)) {
            anyhow::bail!("所选窗口正在打开或已打开，请先关闭窗口后再删除");
        }
        self.db.delete_profiles(user, ids)
    }

    pub async fn move_to_recycle_if_closed(&self, user: &UserAccount, ids: &[String]) -> Result<Vec<String>> {
        let allowed = self.db.editable_profile_ids(user, ids, true)?;
        anyhow::ensure!(!allowed.is_empty(), "无权删除所选窗口");
        let state = self.state.lock().await;
        if allowed.iter().any(|id| state.is_active(id)) {
            anyhow::bail!("所选窗口正在打开或已打开，请先关闭窗口后再移至回收站");
        }
        self.db.soft_delete_profiles(user, &allowed)
    }

    pub async fn gift_profiles_if_closed(
        &self,
        user: &UserAccount,
        ids: &[String],
        target_username: &str,
    ) -> Result<(usize, String, String)> {
        let unique_count = ids.iter().collect::<HashSet<_>>().len();
        let allowed = self.db.editable_profile_ids(user, ids, false)?;
        anyhow::ensure!(
            !ids.is_empty() && allowed.len() == unique_count,
            "所选窗口不存在或无权赠送"
        );
        let state = self.state.lock().await;
        if allowed.iter().any(|id| state.is_active(id)) {
            anyhow::bail!("所选窗口正在打开或已打开，请先关闭窗口后再赠送");
        }
        self.db.gift_profiles(user, &allowed, target_username)
    }

    pub async fn clear_cache(&self, ids: &[String], keep_extensions: bool) -> Result<Vec<String>> {
        let mut cleared = Vec::new();
        for id in ids {
            if self.get_running(id).await.is_some() {
                continue;
            }
            if clear_server_cache(&self.default_cache_dir, id, keep_extensions)? {
                cleared.push(id.clone());
            }
        }
        Ok(cleared)
    }
}

// A user's cache setting identifies a directory on the desktop. Legacy HTTP
// requests may clean only profiles under the deployment-owned BrowserCache.
fn clear_server_cache(root: &std::path::Path, id: &str, keep_extensions: bool) -> Result<bool> {
    use std::{ffi::OsStr, fs, io::ErrorKind};

    anyhow::ensure!(
        !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "无效的窗口 ID"
    );
    let dir = root.canonicalize()?.join(id);
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
        Ok(meta) => anyhow::ensure!(meta.is_dir() && dir.canonicalize()? == dir, "无效的窗口缓存目录"),
    }
    if !keep_extensions {
        fs::remove_dir_all(dir)?;
        return Ok(true);
    }
    const KEEP: &[&str] = &["Extensions", "Preferences", "Secure Preferences",
        "Local Extension Settings", "Sync Extension Settings", "Managed Extension Settings"];
    let default = dir.join("Default");
    match fs::symlink_metadata(&default) {
        Ok(meta) => anyhow::ensure!(meta.is_dir() && default.canonicalize()? == default, "无效的 Default 缓存目录"),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    for (folder, keep) in [(&dir, &["Default"][..]), (&default, KEEP)] {
        let entries = match fs::read_dir(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            other => other?,
        };
        for entry in entries {
            let entry = entry?;
            if keep.iter().any(|name| entry.file_name() == OsStr::new(name)) {
                continue;
            }
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }
    Ok(true)
}

#[cfg(all(test, unix))]
mod cache_tests {
    use super::clear_server_cache;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn cleanup_preserves_extensions_and_never_follows_directory_links() -> anyhow::Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let profile = root.join("test-profile");
        let default = profile.join("Default");
        let neighbor = root.join("neighbor");
        fs::create_dir_all(&neighbor)?;
        fs::write(neighbor.join("data"), b"keep")?;
        fs::create_dir(&profile)?;
        symlink(&neighbor, &default)?;
        assert!(clear_server_cache(&root, "test-profile", true).is_err());
        assert!(clear_server_cache(&root, "../neighbor", false).is_err());
        fs::remove_file(&default)?;
        fs::create_dir_all(default.join("Extensions"))?;
        fs::write(default.join("Preferences"), b"keep")?;
        fs::write(default.join("History"), b"remove")?;
        symlink(&neighbor, default.join("Cache"))?;
        assert!(clear_server_cache(&root, "test-profile", true)?);
        assert!(default.join("Extensions").is_dir());
        assert!(default.join("Preferences").is_file());
        assert!(!default.join("History").exists());
        assert!(clear_server_cache(&root, "test-profile", false)?);
        assert!(!clear_server_cache(&root, "test-profile", false)?);
        assert_eq!(fs::read(neighbor.join("data"))?, b"keep");
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
