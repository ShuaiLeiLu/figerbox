use std::{
    ffi::{c_void, CStr},
    io,
    io::Read,
    process::{Command, Stdio},
    ptr::{self, NonNull},
    thread,
    time::{Duration, Instant},
};

type Ref = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: Ref, key: Ref, out: *mut Ref) -> i32;
    fn AXUIElementSetAttributeValue(element: Ref, key: Ref, value: Ref) -> i32;
    fn AXValueCreate(kind: u32, data: *const c_void) -> Ref;
    fn AXValueGetValue(value: Ref, kind: u32, out: *mut c_void) -> u8;
    fn AXValueGetTypeID() -> usize;
    fn AXUIElementGetTypeID() -> usize;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(
        allocator: Ref,
        text: *const std::ffi::c_char,
        encoding: u32,
    ) -> Ref;
    fn CFRelease(value: Ref);
    fn CFRetain(value: Ref) -> Ref;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(array: Ref) -> isize;
    fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
    fn CFGetTypeID(value: Ref) -> usize;
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
}

// Every instance owns one retained Core Foundation reference.
struct Owned(NonNull<c_void>);
impl Owned {
    fn new(value: Ref) -> io::Result<Self> {
        NonNull::new(value.cast_mut())
            .map(Self)
            .ok_or_else(|| io::Error::other("macOS 未返回窗口对象"))
    }
    fn raw(&self) -> Ref {
        self.0.as_ptr()
    }
    fn attr(&self, key: &CStr) -> io::Result<Self> {
        let key = string(key)?;
        let mut result = ptr::null();
        status(unsafe { AXUIElementCopyAttributeValue(self.raw(), key.raw(), &mut result) })?;
        Self::new(result)
    }
    fn set(&self, key: &CStr, value: Ref) -> io::Result<()> {
        let key = string(key)?;
        status(unsafe { AXUIElementSetAttributeValue(self.raw(), key.raw(), value) })
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.raw()) };
    }
}
fn string(key: &CStr) -> io::Result<Owned> {
    Owned::new(unsafe { CFStringCreateWithCString(ptr::null(), key.as_ptr(), 0x08000100) })
}
fn status(value: i32) -> io::Result<()> {
    if value == 0 {
        Ok(())
    } else if value == -25211 {
        Err(io::Error::other(
            "请在系统设置的隐私与安全性中允许桌面客户端使用辅助功能",
        ))
    } else {
        Err(io::Error::other(format!("macOS 窗口操作失败（{value}）")))
    }
}
fn window(pid: u32) -> io::Result<Owned> {
    if unsafe { AXIsProcessTrusted() } == 0 {
        status(-25211)?;
    }
    let app = Owned::new(unsafe { AXUIElementCreateApplication(pid as i32) })?;
    status(unsafe { AXUIElementSetMessagingTimeout(app.raw(), 1.5) })?;
    let win = app
        .attr(c"AXMainWindow")
        .or_else(|_| app.attr(c"AXFocusedWindow"))
        .or_else(|_| {
            // A minimized application may have windows but no main or focused window.
            let list = app.attr(c"AXWindows")?;
            let first = unsafe {
                if CFGetTypeID(list.raw()) != CFArrayGetTypeID() || CFArrayGetCount(list.raw()) == 0
                {
                    return Err(io::Error::other("该浏览器没有可排列的窗口"));
                }
                let value = CFArrayGetValueAtIndex(list.raw(), 0);
                if value.is_null() || CFGetTypeID(value) != AXUIElementGetTypeID() {
                    return Err(io::Error::other("无法识别浏览器窗口"));
                }
                CFRetain(value)
            };
            Owned::new(first)
        })?;
    status(unsafe { AXUIElementSetMessagingTimeout(win.raw(), 1.5) })?;
    Ok(win)
}
fn read_pair(window: &Owned, key: &CStr, kind: u32) -> io::Result<[i32; 2]> {
    let value = window.attr(key)?;
    let mut pair = [0.0f64; 2];
    if unsafe {
        CFGetTypeID(value.raw()) != AXValueGetTypeID()
            || AXValueGetValue(value.raw(), kind, pair.as_mut_ptr().cast()) == 0
    } || pair
        .iter()
        .any(|v| !v.is_finite() || *v < f64::from(i32::MIN) || *v > f64::from(i32::MAX))
    {
        return Err(io::Error::other("无法读取窗口坐标"));
    }
    Ok(pair.map(|v| v.round() as i32))
}
fn geometry(window: &Owned) -> io::Result<[i32; 4]> {
    let [x, y] = read_pair(window, c"AXPosition", 1)?;
    let [w, h] = read_pair(window, c"AXSize", 2)?;
    Ok([x, y, w, h])
}
pub(super) fn bounds(pid: u32) -> io::Result<[i32; 4]> {
    let win = window(pid)?;
    if win
        .attr(c"AXMinimized")
        .is_ok_and(|v| v.raw() == unsafe { kCFBooleanTrue })
    {
        return Err(io::Error::other("窗口已最小化"));
    }
    let rect = geometry(&win)?;
    if rect[2] <= 0 || rect[3] <= 0 {
        return Err(io::Error::other("窗口尺寸无效"));
    }
    Ok(rect)
}
pub(super) fn place(pid: u32, bounds: [i32; 4]) -> io::Result<bool> {
    let win = window(pid)?;
    if win
        .attr(c"AXMinimized")
        .is_ok_and(|v| v.raw() == unsafe { kCFBooleanTrue })
    {
        win.set(c"AXMinimized", unsafe { kCFBooleanFalse })?;
    }
    let [x, y, w, h] = bounds;
    for (key, kind, pair) in [(c"AXSize", 2, [w, h]), (c"AXPosition", 1, [x, y])] {
        let pair = pair.map(f64::from);
        let value = Owned::new(unsafe { AXValueCreate(kind, pair.as_ptr().cast()) })?;
        win.set(key, value.raw())?;
    }
    let until = Instant::now() + Duration::from_millis(350);
    loop {
        if geometry(&win)? == bounds {
            return Ok(true);
        }
        if Instant::now() >= until {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn appkit(script: &str, args: &[String]) -> io::Result<String> {
    let mut helper = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = helper.try_wait()? {
            if !status.success() {
                return Err(io::Error::other("无法读取或更改 macOS 桌面状态"));
            }
            let mut result = String::new();
            helper
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("缺少桌面状态"))?
                .take(512)
                .read_to_string(&mut result)?;
            return Ok(result.trim().to_owned());
        }
        if Instant::now() >= until {
            let _ = helper.kill();
            let _ = helper.wait();
            return Err(io::Error::other("等待 macOS 桌面响应超时"));
        }
        thread::sleep(Duration::from_millis(40));
    }
}

pub(super) fn work_area() -> io::Result<[i32; 4]> {
    // NSScreen uses a bottom-left origin. AX positions start at the top left
    // of the primary display and both APIs use logical screen points.
    const AREA: &str = r#"ObjC.import('AppKit');
        const screen=$.NSScreen.screens.objectAtIndex(0);
        const f=screen.frame, v=screen.visibleFrame;
        JSON.stringify([v.origin.x, f.origin.y+f.size.height-v.origin.y-v.size.height,
                        v.size.width,v.size.height].map(Math.round));"#;
    let rect: [i32; 4] = serde_json::from_str(&appkit(AREA, &[])?)?;
    if rect[2] <= 0 || rect[3] <= 0 {
        return Err(io::Error::other("主显示器工作区无效"));
    }
    Ok(rect)
}
