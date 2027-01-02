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
                #[cfg(windows)]
                apply_windows_app_icon(data_c.clone());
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

#[cfg(windows)]
fn apply_windows_app_icon(data_dir: std::path::PathBuf) {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr, thread, time::Duration};
    const ICO_BYTES: &[u8] = include_bytes!("../../../build/icon.ico");
    const IMAGE_ICON: u32 = 1;
    const LR_LOADFROMFILE: u32 = 0x0010;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const ICON_SMALL2: usize = 2;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
        fn LoadImageW(
            hinst: *mut c_void,
            name: *const u16,
            img_type: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> *mut c_void;
        fn EnumWindows(
            cb: unsafe extern "system" fn(*mut c_void, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn SendMessageTimeoutW(
            hwnd: *mut c_void,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }

    struct Ctx {
        pid: u32,
        small: isize,
        big: isize,
    }

    unsafe extern "system" fn enum_cb(hwnd: *mut c_void, lparam: isize) -> i32 {
        let ctx = unsafe { &*(lparam as *const Ctx) };
        let mut owner = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut owner);
            if owner == ctx.pid && IsWindowVisible(hwnd) != 0 {
                let mut ignored = 0usize;
                if ctx.small != 0 {
                    let _ = SendMessageTimeoutW(hwnd, WM_SETICON, ICON_SMALL, ctx.small, 0x0002, 300, &mut ignored);
                    let _ = SendMessageTimeoutW(hwnd, WM_SETICON, ICON_SMALL2, ctx.small, 0x0002, 300, &mut ignored);
                }
                if ctx.big != 0 {
                    let _ = SendMessageTimeoutW(hwnd, WM_SETICON, ICON_BIG, ctx.big, 0x0002, 300, &mut ignored);
                }
            }
        }
        1
    }

    thread::spawn(move || {
        let ico_path = data_dir.join("fingerbox-app.ico");
        if let Some(p) = ico_path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if std::fs::metadata(&ico_path)
            .map(|m| m.len() as usize != ICO_BYTES.len())
            .unwrap_or(true)
        {
            if std::fs::write(&ico_path, ICO_BYTES).is_err() {
                return;
            }
        }
        let wide: Vec<u16> = ico_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let (small, big) = unsafe {
            let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
            let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);
            let lg_w = GetSystemMetrics(SM_CXICON).max(32);
            let lg_h = GetSystemMetrics(SM_CYICON).max(32);
            let s = LoadImageW(ptr::null_mut(), wide.as_ptr(), IMAGE_ICON, sm_w, sm_h, LR_LOADFROMFILE) as isize;
            let b = LoadImageW(ptr::null_mut(), wide.as_ptr(), IMAGE_ICON, lg_w, lg_h, LR_LOADFROMFILE) as isize;
            (if s != 0 { s } else { b }, if b != 0 { b } else { s })
        };
        if small == 0 && big == 0 {
            return;
        }
        let ctx = Ctx {
            pid: std::process::id(),
            small,
            big,
        };
        for delay_ms in [120u64, 500, 1500] {
            thread::sleep(Duration::from_millis(delay_ms));
            unsafe {
                let _ = EnumWindows(enum_cb, &ctx as *const Ctx as isize);
            }
        }
    });
}
