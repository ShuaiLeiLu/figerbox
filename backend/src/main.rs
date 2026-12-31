#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod api;
mod auth;
mod browser;
mod db;
mod feedback;
mod fingerprint;
mod kernel;
mod models;
mod native_launch;
mod proxy;
mod profile_cleanup;
mod profile_snapshot;

use api::{build_router, AppState};
use anyhow::Context;
use browser::BrowserManager;
use db::Database;
use kernel::KernelManager;
use models::SseMessage;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing::info;

fn env_compat(primary: &str, legacy: &str) -> Option<String> {
    std::env::var(primary)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::env::var(legacy)
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
}

fn env_os_compat(primary: &str, legacy: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(primary)
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os(legacy).filter(|v| !v.is_empty()))
}

fn resolve_default_data_dir(base: &PathBuf) -> PathBuf {
    // Preserve existing legacy BitBrowserLite installations transparently; new installs use FingerBox.
    let legacy = base.join("BitBrowserLite");
    if legacy.exists() {
        legacy
    } else {
        base.join("FingerBox")
    }
}

fn is_production() -> bool {
    env_compat("FINGERBOX_ENV", "BIT_ENV").as_deref() == Some("production")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "bitbrowser_backend=info,tower_http=warn".into()),
        )
        .init();

    let mut port: u16 = env_compat("FINGERBOX_BACKEND_PORT", "BIT_BACKEND_PORT")
        .and_then(|s| s.parse().ok())
        .unwrap_or(54545);
    let mut data_dir_arg: Option<PathBuf> =
        env_compat("FINGERBOX_DATA_DIR", "BIT_DATA_DIR").map(PathBuf::from);
    let mut app_root_arg: Option<PathBuf> =
        env_compat("FINGERBOX_APP_ROOT", "BIT_APP_ROOT").map(PathBuf::from);

    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse() {
                    port = p;
                }
                i += 2;
            }
            "--data-dir" if i + 1 < args.len() => {
                data_dir_arg = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--app-root" if i + 1 < args.len() => {
                app_root_arg = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    let app_root = app_root_arg.unwrap_or_else(|| {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    });
    let data_dir = data_dir_arg.unwrap_or_else(|| {
        let base = dirs::data_dir().unwrap_or_else(|| app_root.join("data"));
        resolve_default_data_dir(&base)
    });
    let database_url = if let Some(secret) =
        env_os_compat("FINGERBOX_DATABASE_URL_FILE", "BIT_DATABASE_URL_FILE")
    {
        std::fs::read_to_string(secret).context("Read PostgreSQL connection secret")?
    } else {
        env_compat("FINGERBOX_DATABASE_URL", "BIT_DATABASE_URL")
            .context("Set FINGERBOX_DATABASE_URL (or BIT_DATABASE_URL / *_FILE)")?
    };
    let db = Arc::new(Database::open(database_url.trim()).context("Initialize PostgreSQL database")?);
    let default_cache_dir = data_dir.join("BrowserCache");
    std::fs::create_dir_all(&default_cache_dir)?;

    let (sse_tx, _) = broadcast::channel::<SseMessage>(256);
    let kernel = KernelManager::new(app_root.clone(), data_dir.clone(), db.clone(), sse_tx.clone());
    let browser = BrowserManager::new(db.clone(), default_cache_dir.clone(), sse_tx.clone())
        .context("从 PostgreSQL 恢复原生窗口登记失败")?;

    let bind_host = env_compat("FINGERBOX_BIND_HOST", "BIT_BIND_HOST")
        .unwrap_or_else(|| "0.0.0.0".into());
    let bind_ip: [u8; 4] = if bind_host == "127.0.0.1" {
        [127, 0, 0, 1]
    } else {
        [0, 0, 0, 0]
    };

    // Bind port (auto-increment on EADDRINUSE just like BitBrowser `gA()`)
    let mut listener = None;
    for candidate in port..=(port.saturating_add(50)) {
        let addr = SocketAddr::from((bind_ip, candidate));
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => {
                port = candidate;
                listener = Some(l);
                break;
            }
            Err(_) => continue,
        }
    }
    let listener = listener.ok_or_else(|| anyhow::anyhow!("无法绑定本地 API 端口"))?;

    let state = AppState {
        db: db.clone(),
        browser,
        desktop: Default::default(),
        kernel,
        sse_tx: sse_tx.clone(),
        data_dir: data_dir.clone(),
        default_cache_dir: default_cache_dir.to_string_lossy().into_owned(),
        server_port: port,
    };

    feedback::spawn_background_worker(
        db.clone(),
        sse_tx.clone(),
        data_dir.join("feedback-attachments"),
    );

    let router = build_router(state);
    info!("FingerBox Rust backend listening on http://127.0.0.1:{}", port);
    // Print machine-readable ready line for Electron parent process
    println!("BACKEND_READY port={}", port);

    let shutdown_signal = async {
        let _ = tokio::signal::ctrl_c().await;
        info!("Shutting down Rust service");
    };

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal)
        .await?;

    Ok(())
}

#[cfg(test)]
mod main_config_tests {
    use super::*;

    #[test]
    fn resolve_default_data_dir_prefers_existing_legacy_and_uses_fingerbox_for_fresh() {
        let base = std::env::temp_dir().join(format!(
            "fingerbox-backend-dir-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(resolve_default_data_dir(&base), base.join("FingerBox"));

        std::fs::create_dir_all(base.join("BitBrowserLite")).unwrap();
        assert_eq!(resolve_default_data_dir(&base), base.join("BitBrowserLite"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
