//! FingerBox — 100% Pure-Rust GPUI Native Desktop Application.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod api;
mod app;
mod assets;
mod models;
mod pages;
mod scheduler;
mod shell;
mod theme;
mod updater;

use api::BackendClient;
use app::FingerBoxApp;
use assets::FingerBoxAssets;
use fingerbox_host::EmbeddedHost;
use gpui::{px, size, AppContext, Bounds, WindowBounds, WindowOptions};
use gpui_component::Root;
use scheduler::RpaSchedulerHandle;
use shell::{
    default_backend_url, resolve_data_dir, resolve_resources_dir, LocalAuthStore,
    SingleInstanceGuard, WindowBehavior, APP_VERSION,
};
use std::{env, sync::Arc};
use updater::AppUpdater;

fn main() {
    // Handle `--version` and detached `--apply-staged-update` self-helper mode
    if updater::run_cli_if_requested() {
        return;
    }

    let data_dir = resolve_data_dir();
    let resources_dir = resolve_resources_dir();
    let _single_instance = match SingleInstanceGuard::acquire(&data_dir) {
        Some(g) => g,
        None => {
            eprintln!("FingerBox 已在运行中。");
            return;
        }
    };

    let auth_store = LocalAuthStore::load(&data_dir);
    let window_behavior = WindowBehavior::load(&data_dir);
    let backend_url = if !auth_store.server_url.is_empty() {
        auth_store.server_url.clone()
    } else {
        default_backend_url(&resources_dir)
    };
    let local_port = env::var("FINGERBOX_LOCAL_API_PORT").ok();

    let host = EmbeddedHost::start(
        data_dir.clone(),
        resources_dir.clone(),
        backend_url.clone(),
        local_port,
    )
    .expect("无法启动本机 Rust 宿主引擎");

    let api = Arc::new(BackendClient::new(
        backend_url,
        auth_store.active_token.clone(),
    ));
    let updater = AppUpdater::new(APP_VERSION, &resources_dir, &data_dir);
    let _scheduler = RpaSchedulerHandle::start(Arc::clone(&api), host.clone());

    let host_for_quit = host.clone();
    gpui_platform::application()
        .with_assets(FingerBoxAssets)
        .run(move |cx| {
            gpui_component::init(cx);

            let bounds = Bounds::centered(None, size(px(1340.), px(840.)), cx);
            let options = WindowOptions {
                window_bounds: Some(if window_behavior.software_launch == "maximized" {
                    WindowBounds::Maximized(bounds)
                } else {
                    WindowBounds::Windowed(bounds)
                }),
                window_min_size: Some(size(px(960.), px(620.))),
                app_id: Some("fingerbox".into()),
                icon: assets::window_icon(),
                ..Default::default()
            };

            let api_c = Arc::clone(&api);
            let host_c = host.clone();
            let updater_c = Arc::clone(&updater);
            let data_c = data_dir.clone();
            let auth_c = auth_store.clone();
            let beh_c = window_behavior.clone();

            cx.open_window(options, move |window, cx| {
                window.set_window_title("FingerBox");
                let view = cx.new(|cx| {
                    FingerBoxApp::new(api_c, host_c, updater_c, data_c, auth_c, beh_c, window, cx)
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach();

            cx.on_app_quit(move |_| {
                host_for_quit.shutdown();
                async {}
            })
            .detach();
            cx.activate(true);
        });
}
