extern crate self as fingerbox_host;

pub mod profile_bookmarks;
pub mod profile_version;
pub mod window_options;
#[path = "../../backend/src/native_launch.rs"]
pub mod native_launch;
pub mod profile_selection;
#[cfg(windows)]
pub mod cache_paths;
#[cfg(windows)]
mod process_identity_windows;
#[cfg(windows)]
pub mod profile_windows;

pub(crate) mod agent_runtime;
pub(crate) mod agent_skills;
pub(crate) mod agent_store;
pub(crate) mod browser_inventory;
pub(crate) mod cache_inventory;
pub(crate) mod cdp_agent;
pub(crate) mod cdp_client;
pub(crate) mod cdp_rpa;
pub(crate) mod cdp_sync;
pub(crate) mod cookie_cleanup;
#[cfg(unix)]
pub(crate) mod cookie_cleanup_unix;
pub(crate) mod custom_kernel;
pub(crate) mod delete_profiles;
pub(crate) mod download;
pub(crate) mod extension;
pub(crate) mod external_list;
pub(crate) mod fingerprint_launch;
pub(crate) mod humanize;
#[cfg(windows)]
pub(crate) mod inactive_cache;
#[cfg(unix)]
pub(crate) mod inactive_cache_unix;
pub(crate) mod kernel;
pub(crate) mod launch_journal;
#[cfg(target_os = "linux")]
pub(crate) mod linux_window;
pub(crate) mod local_api;
pub(crate) mod local_cookies;
#[cfg(target_os = "macos")]
pub(crate) mod macos_window;
pub(crate) mod mcp_installer;
pub(crate) mod mcp_server;
pub(crate) mod memory_governor;
pub(crate) mod native_windows;
pub(crate) mod page_translator;
pub mod pre_proxy;
pub mod verify;
#[cfg(unix)]
pub(crate) mod process_identity_unix;
#[path = "../../backend/src/profile_cleanup.rs"]
pub(crate) mod profile_cleanup;
#[cfg(unix)]
pub(crate) mod profile_paths_unix;
#[path = "../../backend/src/profile_snapshot.rs"]
pub(crate) mod profile_snapshot;
#[cfg(windows)]
pub(crate) mod profile_sync;
#[cfg(unix)]
pub(crate) mod profile_sync_unix;
#[cfg(unix)]
pub(crate) mod profile_unix;
#[path = "../../backend/src/proxy/mod.rs"]
pub(crate) mod proxy;
pub(crate) mod proxy_check;
pub(crate) mod proxy_relay;
pub(crate) mod remove_kernel;
pub(crate) mod snapshot_upload;
pub(crate) mod tab_control;
pub(crate) mod tab_transport;
#[cfg(unix)]
pub(crate) mod unix_kernel;
pub(crate) mod workbench_page;

mod engine;

pub use engine::{run_cli_main, EmbeddedHost};
pub(crate) use engine::{Host, Request, ServiceResponseError};
