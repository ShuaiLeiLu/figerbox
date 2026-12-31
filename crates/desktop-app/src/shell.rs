//! Native desktop shell utilities ported from Go (`desktop/main.go`, `window_settings.go`, `process_*.go`):
//! - Single-instance file lock
//! - Data & resources directory discovery
//! - Persistent local window behavior & saved accounts store
//! - Local session token persistence

use crate::models::SavedAccount;
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

pub const APP_VERSION: &str = match option_env!("FINGERBOX_VERSION_OVERRIDE") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBehavior {
    #[serde(default)]
    pub close_action: String, // "exit" | "tray"
    #[serde(default)]
    pub software_launch: String, // "normal" | "maximized" | "tray"
}

impl WindowBehavior {
    pub fn load(data_dir: &Path) -> Self {
        let p = data_dir.join("window-behavior.json");
        fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let target = data_dir.join("window-behavior.json");
        let tmp = data_dir.join(".window-behavior.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, target)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAuthStore {
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub active_token: String,
    #[serde(default)]
    pub saved_accounts: Vec<SavedAccount>,
    #[serde(default)]
    pub chosen_cache_dir: String,
}

impl LocalAuthStore {
    pub fn load(data_dir: &Path) -> Self {
        let p = data_dir.join("desktop-session.json");
        fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let target = data_dir.join("desktop-session.json");
        let tmp = data_dir.join(".desktop-session.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, target)
    }
}

pub fn resolve_data_dir() -> PathBuf {
    let args: Vec<String> = env::args().skip(1).collect();
    for i in 0..args.len() {
        if let Some(val) = args[i].strip_prefix("--user-data-dir=") {
            if !val.is_empty() {
                return PathBuf::from(val);
            }
        } else if args[i] == "--user-data-dir" && i + 1 < args.len() {
            return PathBuf::from(&args[i + 1]);
        }
    }
    if let Ok(env_dir) = env::var("FINGERBOX_DATA_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir);
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FingerBox")
}

pub fn resolve_resources_dir() -> PathBuf {
    if let Ok(env_dir) = env::var("FINGERBOX_RESOURCES_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("production.json").is_file() {
                return dir.to_path_buf();
            }
            if let Some(parent) = dir.parent() {
                let mac_res = parent.join("Resources");
                if mac_res.join("production.json").is_file() {
                    return mac_res;
                }
            }
        }
    }
    // Development workspace fallback
    let dev_cfg = PathBuf::from("config");
    if dev_cfg.join("production.json").is_file() {
        return dev_cfg;
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn default_backend_url(resources_dir: &Path) -> String {
    if let Ok(v) = env::var("FINGERBOX_BACKEND_URL") {
        if !v.trim().is_empty() {
            return v.trim().trim_end_matches('/').to_owned();
        }
    }
    for candidate in [
        resources_dir.join("production.json"),
        PathBuf::from("config/production.json"),
    ] {
        if let Ok(raw) = fs::read_to_string(&candidate) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(u) = val["backendUrl"].as_str() {
                    let trimmed = u.trim().trim_end_matches('/');
                    if !trimmed.is_empty() {
                        return trimmed.to_owned();
                    }
                }
            }
        }
    }
    "https://47.102.96.126/fingerbox".to_owned()
}

/// Cross-platform single-instance lock guard (stays alive until process exit).
pub struct SingleInstanceGuard {
    _file: File,
}

impl SingleInstanceGuard {
    pub fn acquire(data_dir: &Path) -> Option<Self> {
        let _ = fs::create_dir_all(data_dir);
        let lock_path = data_dir.join("fingerbox.instance.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(lock_path)
            .ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc != 0 {
                return None;
            }
        }
        Some(Self { _file: file })
    }
}
