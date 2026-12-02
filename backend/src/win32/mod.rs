#[derive(Debug, Clone, Copy)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[cfg(windows)]
mod imp {
    use super::WorkArea;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, STILL_ACTIVE};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
        SetWindowPos, ShowWindow, SystemParametersInfoW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
        SPI_GETWORKAREA, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE,
        SW_SHOW,
    };

    pub fn get_memory_usage_percent() -> u32 {
        unsafe {
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut status) != 0 {
                return status.dwMemoryLoad;
            }
        }
        0
    }

    pub fn get_disk_free_gb(path: &str) -> Option<f64> {
        let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        unsafe {
            if GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            ) != 0
            {
                return Some(free_avail as f64 / (1024.0 * 1024.0 * 1024.0));
            }
        }
        None
    }

    pub fn get_primary_work_area() -> WorkArea {
        unsafe {
            let mut rect: RECT = std::mem::zeroed();
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut _ as *mut _, 0) != 0 {
                return WorkArea {
                    x: rect.left,
                    y: rect.top,
                    width: rect.right - rect.left,
                    height: rect.bottom - rect.top,
                };
            }
        }
        WorkArea {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        }
    }

    pub fn is_process_alive(pid: u32) -> bool {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return false;
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code) != 0;
            CloseHandle(handle);
            ok && exit_code == STILL_ACTIVE as u32
        }
    }

    struct EnumData {
        target_pid: u32,
        hwnds: Vec<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let data = &mut *(lparam as *mut EnumData);
        if IsWindowVisible(hwnd) != 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == data.target_pid {
                data.hwnds.push(hwnd);
            }
        }
        1
    }

    fn find_windows_for_pid(pid: u32) -> Vec<HWND> {
        let mut data = EnumData {
            target_pid: pid,
            hwnds: Vec::new(),
        };
        unsafe {
            EnumWindows(Some(enum_cb), &mut data as *mut _ as LPARAM);
        }
        data.hwnds
    }

    pub fn bring_to_front_by_pid(pid: u32) -> bool {
        let hwnds = find_windows_for_pid(pid);
        if hwnds.is_empty() {
            return false;
        }
        for hwnd in hwnds {
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                // Momentary topmost pulse reliably raises window on Windows
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                SetForegroundWindow(hwnd);
            }
        }
        true
    }

    pub fn bring_to_front_batch(pids: &[u32]) {
        for &pid in pids {
            let hwnds = find_windows_for_pid(pid);
            for hwnd in hwnds {
                unsafe {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    }
                    SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                }
            }
        }
    }

    pub fn set_window_bounds_by_pid(pid: u32, x: i32, y: i32, width: i32, height: i32) -> bool {
        let hwnds = find_windows_for_pid(pid);
        if hwnds.is_empty() {
            return false;
        }
        for hwnd in hwnds {
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOZORDER | SWP_SHOWWINDOW,
                );
            }
        }
        true
    }
}

#[cfg(not(windows))]
mod imp {
    use super::WorkArea;
    pub fn get_memory_usage_percent() -> u32 { 0 }
    pub fn get_disk_free_gb(_path: &str) -> Option<f64> { None }
    pub fn get_primary_work_area() -> WorkArea {
        WorkArea { x: 0, y: 0, width: 1920, height: 1040 }
    }
    pub fn is_process_alive(_pid: u32) -> bool { false }
    pub fn bring_to_front_by_pid(_pid: u32) -> bool { false }
    pub fn bring_to_front_batch(_pids: &[u32]) {}
    pub fn set_window_bounds_by_pid(_pid: u32, _x: i32, _y: i32, _w: i32, _h: i32) -> bool { false }
}

pub use imp::*;
