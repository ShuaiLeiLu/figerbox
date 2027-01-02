//! Native process ownership for interactive Chromium profiles on Windows.
//! The caller supplies a trusted kernel and an already authorized cache root.
use crate::cache_paths::{valid_id, DirectoryGuards};
mod documents;
#[path = "tab_registration/mod.rs"]
mod tab_registration;
pub use crate::process_identity_windows::ProcessIdentity;
pub use crate::window_options::WindowOptions;
use std::{
    ffi::c_void,
    fs::OpenOptions,
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::{Child, Stdio},
    ptr,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

const FINGERBOX_ICO_BYTES: &[u8] = include_bytes!("../../build/icon.ico");
static FINGERBOX_ICONS: OnceLock<Option<(isize, isize)>> = OnceLock::new();

fn load_fingerbox_icons(data_dir: &Path) -> Option<(isize, isize)> {
    *FINGERBOX_ICONS.get_or_init(|| {
        const IMAGE_ICON: u32 = 1;
        const LR_LOADFROMFILE: u32 = 0x0010;
        const SM_CXICON: i32 = 11;
        const SM_CYICON: i32 = 12;
        const SM_CXSMICON: i32 = 49;
        const SM_CYSMICON: i32 = 50;

        #[link(name = "user32")]
        extern "system" {
            fn GetSystemMetrics(index: i32) -> i32;
            fn LoadImageW(
                hinst: *mut c_void,
                name: *const u16,
                img_type: u32,
                cx: i32,
                cy: i32,
                flags: u32,
            ) -> *mut c_void;
        }

        let ico_path = data_dir.join("fingerbox-window.ico");
        let need_write = std::fs::metadata(&ico_path)
            .map(|m| m.len() as usize != FINGERBOX_ICO_BYTES.len())
            .unwrap_or(true);
        if need_write {
            if let Some(parent) = ico_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&ico_path, FINGERBOX_ICO_BYTES).is_err() {
                return None;
            }
        }
        let wide: Vec<u16> = ico_path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
            let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);
            let lg_w = GetSystemMetrics(SM_CXICON).max(32);
            let lg_h = GetSystemMetrics(SM_CYICON).max(32);
            let small = LoadImageW(
                ptr::null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                sm_w,
                sm_h,
                LR_LOADFROMFILE,
            ) as isize;
            let big = LoadImageW(
                ptr::null_mut(),
                wide.as_ptr(),
                IMAGE_ICON,
                lg_w,
                lg_h,
                LR_LOADFROMFILE,
            ) as isize;
            if small == 0 && big == 0 {
                None
            } else {
                Some((if small != 0 { small } else { big }, if big != 0 { big } else { small }))
            }
        }
    })
}

fn stored_major(directory: &Path) -> io::Result<u32> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT};
    crate::profile_version::minimum_major(|name| {
        match OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(directory.join(name)) {
            Ok(file) => {
                let meta = file.metadata()?;
                if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(io::Error::other(format!("窗口 {name} 文件类型异常")));
                }
                Ok(Some(file))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    })
}

pub fn minimum_kernel_major(directory: &Path) -> io::Result<u32> {
    let mut guards = DirectoryGuards::default();
    if guards.hold(directory)? {
        stored_major(directory).map_err(|error| {
            io::Error::new(error.kind(), format!("读取窗口资料的内核版本失败：{error}"))
        })
    } else {
        Ok(0)
    }
}
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::DataExchange::COPYDATASTRUCT,
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, PostMessageW, SendMessageTimeoutW, SetForegroundWindow,
        ShowWindowAsync, HWND_MESSAGE, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT,
        SW_RESTORE, WM_CLOSE, WM_COPYDATA,
    },
};

pub struct ProfileProcess {
    child: Child,
    profile: PathBuf,
    _directories: DirectoryGuards,
}

// Chromium names its message-only singleton window for the profile path.
// Querying that window does not transfer ownership of the process.
pub fn profile_in_use(dir: &Path) -> bool {
    !profile_window(dir).is_null()
}

fn profile_window(dir: &Path) -> HWND {
    let title: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        FindWindowExW(
            HWND_MESSAGE,
            ptr::null_mut(),
            windows_sys::core::w!("Chrome_MessageWindow"),
            title.as_ptr(),
        )
    }
}

impl ProfileProcess {
    /// Start Chromium in the authorized profile directory. The caller registers this
    /// handle before waiting for the first window, so a timeout is retryable.
    pub fn start(
        root: &Path,
        id: &str,
        kernel: &Path,
        major: u32,
        urls: &[reqwest::Url],
        options: &WindowOptions,
        before_launch: impl FnOnce(bool) -> io::Result<()>,
    ) -> io::Result<Self> {
        if !valid_id(id) || !root.is_absolute() || !kernel.is_absolute() {
            return Err(io::Error::other("无效的窗口 ID、缓存目录或内核路径"));
        }
        let dir = root.join(id);
        let mut directories = DirectoryGuards::default();
        crate::window_options::validate_startup_urls(urls)?;
        ensure_cache_root(root, &mut directories)?;
        let mut fresh = false;
        if !directories.hold(&dir)? {
            // Publish a complete initial directory in one rename. A failed
            // first launch leaves a recognizable profile which can be retried.
            let stage = tempfile::Builder::new()
                .prefix(".new-profile-")
                .tempdir_in(root)?;
            std::fs::create_dir(stage.path().join("Default"))?;
            if let Err(error) = std::fs::rename(stage.path(), &dir) {
                if !directories.hold(&dir)? {
                    return Err(error);
                }
            } else {
                fresh = true;
            }
        }
        if !directories.hold(&dir.join("Default"))? {
            return Err(io::Error::other(
                "已有窗口资料缺少 Default 目录，请检查原资料后重试",
            ));
        }
        crate::profile_version::require_compatible(stored_major(&dir)?, major)?;
        if profile_in_use(&dir) {
            return Err(io::Error::other("该资料目录已由其他浏览器占用"));
        }
        before_launch(fresh).map_err(|error| {
            io::Error::new(error.kind(), format!("准备窗口资料失败：{error}"))
        })?;
        let default = dir.join("Default");
        let mut show_bookmark_bar = None;
        let read_existing_bookmarks = !options.replace_bookmarks || options.bookmarks.is_empty();
        documents::apply(&default, "Bookmarks", read_existing_bookmarks, |old| {
            let outcome = crate::profile_bookmarks::sync(
                old,
                &options.bookmarks,
                options.replace_bookmarks,
            )?;
            show_bookmark_bar = outcome.show_bookmark_bar;
            Ok(outcome.document)
        })
        .map_err(|error| io::Error::new(error.kind(), format!("更新窗口书签失败：{error}")))?;
        if options.has_preference_updates_with_bookmark_bar(show_bookmark_bar) {
            documents::apply(&default, "Preferences", true, |old| {
                options.update_preferences_with_bookmark_bar(old, show_bookmark_bar)
            })
            .map_err(|error| io::Error::new(error.kind(), format!("更新窗口偏好设置失败：{error}")))?;
        }
        let mut command = options.command(kernel, &dir, urls);
        if options.manual_tab_env.is_some() && tab_registration::register().is_err() {
            command.env_remove(crate::window_options::MANUAL_TAB_ENV);
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| io::Error::new(error.kind(), format!("启动 Chromium 失败：{error}")))?;
        Ok(Self {
            child,
            profile: dir,
            _directories: directories,
        })
    }

    pub fn wait_ready(&mut self) -> io::Result<u32> {
        self.wait_ready_until(&|| false)
    }

    pub fn wait_ready_until(&mut self, cancelled: &dyn Fn() -> bool) -> io::Result<u32> {
        wait_for_window(&mut self.child, cancelled)
    }

    pub fn running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }

    pub fn identity(&self) -> io::Result<ProcessIdentity> {
        ProcessIdentity::capture(&self.child)
    }

    pub fn bounds(&mut self) -> Option<[i32; 4]> {
        if !self.running().ok()? {
            return None;
        }
        let mut bounds = None;
        visit_windows(self.child.id(), Action::Measure(&mut bounds)).ok()?;
        bounds
    }

    pub fn close(&mut self) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut requested = false;
        while self.child.try_wait()?.is_none() {
            if !requested {
                requested = visit_windows(self.child.id(), Action::Close)?;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other("窗口尚未退出，请检查浏览器提示后重试"));
            }
            thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    pub fn bring_to_front(&mut self) -> io::Result<bool> {
        Ok(self.running()? && visit_windows(self.child.id(), Action::Activate)?)
    }

    pub fn open_urls(&mut self, urls: &[reqwest::Url], timeout: Duration) -> io::Result<()> {
        let window = profile_window(&self.profile);
        let mut pid = 0;
        if window.is_null()
            || unsafe { GetWindowThreadProcessId(window, &mut pid) } == 0
            || pid != self.child.id()
            || !self.running()?
        {
            return Err(io::Error::other("当前浏览器进程已退出或窗口已变化"));
        }

        // Chromium's singleton accepts a UTF-16 startup notification. The
        // executable token is fixed and each argument is a validated URL.
        let mut payload: Vec<u16> = "START\0".encode_utf16().collect();
        payload.extend(self.profile.as_os_str().encode_wide());
        payload.extend("\0chrome --".encode_utf16());
        for url in urls {
            if url.as_str().contains(['"', '\\', '\0']) {
                return Err(io::Error::other("网址包含无效字符"));
            }
            payload.extend(" \"".encode_utf16());
            payload.extend(url.as_str().encode_utf16());
            payload.push(u16::from(b'"'));
        }
        payload.push(0);
        let message = COPYDATASTRUCT {
            dwData: 0,
            cbData: (payload.len() * size_of::<u16>()) as u32,
            lpData: payload.as_mut_ptr().cast(),
        };
        let mut acknowledged = 0;
        // WM_COPYDATA copies the payload before the receiver handles it.
        let delivered = unsafe {
            SendMessageTimeoutW(
                window,
                WM_COPYDATA,
                0,
                &message as *const COPYDATASTRUCT as LPARAM,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                timeout.as_millis().clamp(1, u128::from(u32::MAX)) as u32,
                &mut acknowledged,
            )
        };
        if delivered == 0 || acknowledged == 0 {
            return Err(io::Error::other("浏览器未确认收到网址"));
        }
        Ok(())
    }

    pub fn place(&mut self, bounds: [i32; 4]) -> io::Result<bool> {
        Ok(self.running()? && visit_windows(self.child.id(), Action::Place(bounds))?)
    }

    /// Apply FingerBox's multi-resolution `.ico` to every visible Chromium top-level
    /// window (`Chrome_WidgetWin_1`) owned by this profile so the titlebar, Alt+Tab,
    /// and Windows taskbar always show the FingerBox logo instead of a blank icon.
    pub fn apply_window_icon(&mut self, data_dir: &Path) -> bool {
        if !self.running().unwrap_or(false) {
            return false;
        }
        let Some((small, big)) = load_fingerbox_icons(data_dir) else {
            return false;
        };
        visit_windows(self.child.id(), Action::SetIcon { small, big }).unwrap_or(false)
    }
}

pub fn ensure_cache_root(path: &Path, guards: &mut DirectoryGuards) -> io::Result<()> {
    if guards.hold(path)? {
        return Ok(());
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("缓存卷不可用"))?;
    ensure_cache_root(parent, guards)?;
    match std::fs::create_dir(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => (),
    }
    if !guards.hold(path)? {
        return Err(io::Error::other("缓存目录已移动，请重试"));
    }
    Ok(())
}

fn wait_for_window(child: &mut Child, cancelled: &dyn Fn() -> bool) -> io::Result<u32> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
        }
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "内核在窗口就绪前退出（{status}）"
            )));
        }
        if visit_windows(child.id(), Action::Find)? {
            return Ok(child.id());
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other("等待浏览器窗口就绪超时"));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Clone, Copy)]
enum Action {
    Find,
    Close,
    Activate,
    Place([i32; 4]),
    Measure(*mut Option<[i32; 4]>),
    SetIcon { small: isize, big: isize },
}

struct WindowVisit {
    pid: u32,
    action: Action,
    found: bool,
    error: Option<io::Error>,
}

fn visit_windows(pid: u32, action: Action) -> io::Result<bool> {
    let mut visit = WindowVisit {
        pid,
        action,
        found: false,
        error: None,
    };
    // EnumWindows calls synchronously; the stack context outlives every callback.
    if unsafe {
        EnumWindows(
            Some(inspect_window),
            &mut visit as *mut WindowVisit as LPARAM,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    visit.error.map_or(Ok(visit.found), Err)
}

unsafe extern "system" fn inspect_window(window: HWND, data: LPARAM) -> i32 {
    let visit = &mut *(data as *mut WindowVisit);
    let mut owner = 0;
    GetWindowThreadProcessId(window, &mut owner);
    if owner == visit.pid && IsWindowVisible(window) != 0 {
        let mut class = [0u16; 128];
        let count = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        if class[..count as usize]
            .iter()
            .copied()
            .eq("Chrome_WidgetWin_1".encode_utf16())
        {
            match visit.action {
                Action::Measure(out) => {
                    use windows_sys::Win32::{
                        Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect,
                    };
                    let mut rect = RECT::default();
                    if !visit.found
                        && IsIconic(window) == 0
                        && GetWindowRect(window, &mut rect) != 0
                    {
                        let width = rect.right.saturating_sub(rect.left);
                        let height = rect.bottom.saturating_sub(rect.top);
                        if width > 0 && height > 0 {
                            *out = Some([rect.left, rect.top, width, height]);
                            visit.found = true;
                        }
                    }
                }
                Action::Find => visit.found = true,
                Action::Close => {
                    visit.found = true;
                    if PostMessageW(window, WM_CLOSE, 0, 0) == 0 {
                        visit.error = Some(io::Error::last_os_error());
                    }
                }
                Action::Activate if !visit.found => {
                    if IsIconic(window) != 0 {
                        ShowWindowAsync(window, SW_RESTORE);
                    }
                    visit.found =
                        GetForegroundWindow() == window || SetForegroundWindow(window) != 0;
                }
                Action::Activate => (),
                Action::Place([x, y, width, height]) if !visit.found => {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{
                        IsZoomed, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER,
                    };
                    if IsIconic(window) != 0 || IsZoomed(window) != 0 {
                        ShowWindow(window, SW_RESTORE);
                    }
                    visit.found = SetWindowPos(
                        window,
                        ptr::null_mut(),
                        x,
                        y,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    ) != 0;
                }
                Action::Place(_) => (),
                Action::SetIcon { small, big } => {
                    const WM_SETICON: u32 = 0x0080;
                    const ICON_SMALL: usize = 0;
                    const ICON_BIG: usize = 1;
                    const ICON_SMALL2: usize = 2;
                    let mut ignored = 0usize;
                    if small != 0 {
                        let _ = SendMessageTimeoutW(
                            window,
                            WM_SETICON,
                            ICON_SMALL,
                            small,
                            SMTO_ABORTIFHUNG,
                            300,
                            &mut ignored,
                        );
                        let _ = SendMessageTimeoutW(
                            window,
                            WM_SETICON,
                            ICON_SMALL2,
                            small,
                            SMTO_ABORTIFHUNG,
                            300,
                            &mut ignored,
                        );
                    }
                    if big != 0 {
                        let _ = SendMessageTimeoutW(
                            window,
                            WM_SETICON,
                            ICON_BIG,
                            big,
                            SMTO_ABORTIFHUNG,
                            300,
                            &mut ignored,
                        );
                    }
                    visit.found = true;
                }
            }
        }
    }
    1
}
