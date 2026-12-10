use serde::{Deserialize, Serialize};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Child,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    System::Threading::{
        GetCurrentProcess, GetProcessTimes, OpenProcess, WaitForSingleObject,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    },
};

/// The identity of a local process, suitable for a local receipt.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct ProcessIdentity {
    pid: u32,
    created_at_filetime: u64,
}

impl ProcessIdentity {
    /// Read the creation timestamp from the handle returned by the launch.
    pub(super) fn capture(child: &Child) -> io::Result<Self> {
        Ok(Self {
            pid: child.id(),
            created_at_filetime: creation_time(child.as_raw_handle())?,
        })
    }

    pub fn capture_current() -> io::Result<Self> {
        // SAFETY: GetCurrentProcess returns a borrowed pseudo-handle with query access.
        let current = unsafe { GetCurrentProcess() };
        Ok(Self {
            pid: std::process::id(),
            created_at_filetime: creation_time(current)?,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Check a previously captured identity on the same machine.
    ///
    /// `Ok(true)` confirms the PID is absent, was reused, or refers to the
    /// original process and its handle is signaled. `Ok(false)` identifies
    /// the original process still running at the time of the check. `Err`
    /// leaves its state unknown, including when access to the PID is denied.
    pub fn original_exited(&self) -> io::Result<bool> {
        if self.pid == 0 || self.created_at_filetime == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "无效的 Windows 进程身份",
            ));
        }
        // SAFETY: The flags grant query and wait access and disable handle inheritance.
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                self.pid,
            )
        };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            // With these fixed flags and a nonzero PID, OpenProcess reports an
            // absent PID as ERROR_INVALID_PARAMETER. Preserve all other failures.
            return if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                Ok(true)
            } else {
                Err(error)
            };
        }
        // SAFETY: A non-null result from OpenProcess is an owned process handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let raw = handle.as_raw_handle();
        if creation_time(raw)? != self.created_at_filetime {
            return Ok(true);
        }

        // SAFETY: The same owned process handle stays open with wait access.
        match unsafe { WaitForSingleObject(raw, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            status => Err(io::Error::other(format!(
                "Windows 进程等待状态异常 ({status})"
            ))),
        }
    }
}

fn creation_time(handle: HANDLE) -> io::Result<u64> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: The caller holds a live handle with query access, and each
    // output points to separate FILETIME storage for the duration of the call.
    if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let filetime = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
    if filetime == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Windows 未返回有效的进程创建时间",
        ));
    }
    Ok(filetime)
}
