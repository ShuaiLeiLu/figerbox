use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{io, process::Child};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct ProcessIdentity {
    pid: u32,
    boot: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine_tag: Option<String>,
    #[cfg(target_os = "linux")]
    namespace: u64,
    started: u64,
}

impl ProcessIdentity {
    pub(super) fn capture(child: &Child) -> io::Result<Self> {
        // Until the caller reaps the owned child, its PID cannot be reused.
        Self::capture_pid(child.id())
    }

    pub(super) fn capture_current() -> io::Result<Self> {
        Self::capture_pid(std::process::id())
    }

    fn capture_pid(pid: u32) -> io::Result<Self> {
        let boot = boot_id()?;
        #[cfg(target_os = "linux")]
        let namespace = pid_namespace()?;
        let started = process_start(pid)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "进程已退出"))?;
        Ok(Self {
            pid,
            boot,
            machine_tag: machine_tag(),
            #[cfg(target_os = "linux")]
            namespace,
            started,
        })
    }

    pub(super) fn pid(&self) -> u32 {
        self.pid
    }

    pub(super) fn original_exited(&self) -> io::Result<bool> {
        if self.boot != boot_id()? {
            // Only a new boot on the same identified machine proves that this
            // prior process exited. A copied or older receipt stays uncertain.
            if let Some(previous_tag) = self.machine_tag.as_deref() {
                parse_boot_id(&self.boot)?;
                if machine_tag().as_deref() == Some(previous_tag) {
                    return Ok(true);
                }
            }
            return Err(io::Error::other("无法在当前系统会话确认原浏览器进程状态"));
        }
        #[cfg(target_os = "linux")]
        if self.namespace != pid_namespace()? {
            return Err(io::Error::other(
                "无法在当前 PID 命名空间确认原浏览器进程状态",
            ));
        }
        Ok(process_start(self.pid)? != Some(self.started))
    }
}

fn machine_tag() -> Option<String> {
    let id = machine_id()?;
    if id == [0; 16] {
        return None;
    }
    // The raw OS identifier remains local to this calculation. Receipts only
    // carry the application-specific tag, scoped to this platform and purpose.
    let mut mac =
        Hmac::<Sha256>::new_from_slice(b"com.fingerbox.process-identity.machine.v1").ok()?;
    mac.update(std::env::consts::OS.as_bytes());
    mac.update(b"\0");
    mac.update(&id);
    Some(format!("{:x}", mac.finalize().into_bytes()))
}

#[cfg(target_os = "linux")]
fn machine_id() -> Option<[u8; 16]> {
    use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt};

    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/etc/machine-id")
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut raw = Vec::new();
    file.take(34).read_to_end(&mut raw).ok()?;
    let raw = std::str::from_utf8(&raw).ok()?;
    let hex = raw.strip_suffix('\n').unwrap_or(raw);
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut id = [0; 16];
    for (index, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(id)
}

#[cfg(target_os = "macos")]
fn machine_id() -> Option<[u8; 16]> {
    let mut id = [0; 16];
    // A zero timespec is unbounded for gethostuuid; this lookup is optional.
    let wait = libc::timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    // SAFETY: id is writable storage for a UUID and wait remains live.
    (unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } == 0).then_some(id)
}

fn parse_boot_id(raw: &str) -> io::Result<String> {
    let id = raw.trim();
    if id.len() != 36
        || !id.bytes().enumerate().all(|(offset, byte)| {
            if matches!(offset, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "系统会话标识无效",
        ));
    }
    Ok(id.to_ascii_lowercase())
}

fn native_pid(pid: u32) -> io::Result<libc::pid_t> {
    libc::pid_t::try_from(pid)
        .ok()
        .filter(|&pid| pid > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "浏览器进程号无效"))
}

#[cfg(target_os = "linux")]
fn boot_id() -> io::Result<String> {
    parse_boot_id(&std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?)
}

#[cfg(target_os = "linux")]
fn pid_namespace() -> io::Result<u64> {
    let bad_namespace = || io::Error::new(io::ErrorKind::InvalidData, "无法确认本机 PID 命名空间");
    let status = std::fs::read("/proc/self/status")?;
    let nstgid = status
        .split(|&byte| byte == b'\n')
        .find_map(|line| line.strip_prefix(b"NStgid:"))
        .ok_or_else(bad_namespace)?;
    let mut ids = std::str::from_utf8(nstgid)
        .map_err(|_| bad_namespace())?
        .split_ascii_whitespace();
    // procfs may have been mounted by a parent PID namespace. Verify that
    // its numeric paths identify PIDs in our namespace before opening any.
    if ids.next().and_then(|id| id.parse::<u32>().ok()) != Some(std::process::id())
        || ids.next().is_some()
    {
        return Err(bad_namespace());
    }
    let link = std::fs::read_link("/proc/self/ns/pid")?;
    link.to_str()
        .and_then(|value| value.strip_prefix("pid:["))
        .and_then(|value| value.strip_suffix(']'))
        .and_then(|value| value.parse().ok())
        .ok_or_else(bad_namespace)
}

#[cfg(target_os = "linux")]
fn linux_start_tick(pid: libc::pid_t) -> io::Result<u64> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "浏览器进程启动时间无效");
    let stat = std::fs::read(format!("/proc/{pid}/stat"))?;
    // The comm field can contain spaces, closing parentheses and non-UTF-8
    // bytes. Fields after its final closing parenthesis are ASCII.
    let end_comm = stat
        .iter()
        .rposition(|&byte| byte == b')')
        .ok_or_else(invalid)?;
    std::str::from_utf8(&stat[end_comm + 1..])
        .map_err(|_| invalid())?
        .split_ascii_whitespace()
        .nth(19) // Offset from field 3 (state) to field 22 (starttime).
        .and_then(|field| field.parse().ok())
        .ok_or_else(invalid)
}

#[cfg(target_os = "linux")]
fn process_start(pid: u32) -> io::Result<Option<u64>> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    let pid = native_pid(pid)?;
    // SAFETY: pidfd_open takes a positive PID and zero flags. It returns a
    // newly owned descriptor and sends no signal to the process.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ESRCH) => Ok(None),
            _ => Err(err),
        };
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
    let tick = linux_start_tick(pid);
    let mut event = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // Check after reading procfs: an exited pidfd identifies the old process,
    // even if the numeric path started pointing at a new one during the read.
    // SAFETY: the initialized pollfd is writable and its descriptor stays open.
    match unsafe { libc::poll(&mut event, 1, 0) } {
        -1 => Err(io::Error::last_os_error()),
        0 => tick.map(Some),
        _ if event.revents & (libc::POLLIN | libc::POLLHUP) != 0 => Ok(None),
        _ => Err(io::Error::other("无法确认浏览器进程状态")),
    }
}

#[cfg(target_os = "macos")]
fn boot_id() -> io::Result<String> {
    let mut boot = [0_u8; 37];
    let mut len = boot.len();
    // SAFETY: boot and len are writable, with the supplied capacity. This is
    // a read-only sysctl operation.
    if unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            boot.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let raw = boot
        .get(..len)
        .and_then(|bytes| std::ffi::CStr::from_bytes_with_nul(bytes).ok())
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "系统会话标识无效"))?;
    parse_boot_id(raw)
}

#[cfg(target_os = "macos")]
fn process_start(pid: u32) -> io::Result<Option<u64>> {
    let native = native_pid(pid)?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: proc_pidinfo receives writable storage of exactly the requested
    // structure size. Read it only if libproc returns that exact byte count.
    let read = unsafe {
        libc::proc_pidinfo(
            native,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read == 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::ESRCH) => Ok(None),
            _ => Err(err),
        };
    }
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "浏览器进程启动时间无效");
    if read != size {
        return Err(invalid());
    }
    let info = unsafe { info.assume_init() };
    if info.pbi_pid != pid {
        return Err(invalid());
    }
    if info.pbi_status == libc::SZOMB {
        return Ok(None);
    }
    if info.pbi_start_tvsec == 0 || info.pbi_start_tvusec >= 1_000_000 {
        return Err(invalid());
    }
    let start = info
        .pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(info.pbi_start_tvusec))
        .ok_or_else(invalid)?;
    Ok(Some(start))
}
