#[cfg(target_os = "linux")]
use crate::linux_window as desktop_window;
#[cfg(target_os = "macos")]
use crate::macos_window as desktop_window;
use crate::profile_paths_unix::{
    child, directory, ensure_idle, remove_stale_singleton_files, LegacyProfile,
};
#[path = "tab_registration/mod.rs"]
mod tab_registration;
use fingerbox_host::{
    profile_bookmarks,
    profile_selection::valid_id,
    window_options::{validate_startup_urls, WindowOptions},
};
use rustix::fs::{self as at, AtFlags, FileType, Mode, OFlags};
use std::{
    collections::HashSet,
    ffi::{CStr, OsStr},
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    net::Shutdown,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::MetadataExt, net::UnixStream, process::ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, ChildStderr, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
fn sandbox_fallback_kernels() -> &'static Mutex<HashSet<PathBuf>> {
    static KERNELS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    KERNELS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(super) fn profile_in_use(path: &Path) -> bool {
    match directory(path, false) {
        Ok(dir) => ensure_idle(&dir).is_err(),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

fn regular(parent: &File, name: &str) -> io::Result<Option<File>> {
    match child(parent, OsStr::new(name), libc::O_NONBLOCK) {
        Ok(file) if file.metadata()?.is_file() && file.metadata()?.nlink() == 1 => Ok(Some(file)),
        Ok(_) => Err(io::Error::other(format!("{name} 文件类型异常"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) fn minimum_kernel_major(path: &Path) -> io::Result<u32> {
    match directory(path, false) {
        Ok(profile) => fingerbox_host::profile_version::minimum_major(|name| regular(&profile, name)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

fn update_document(default: &File, target: &str, read_existing: bool,
    update: impl FnOnce(Option<&[u8]>) -> io::Result<Option<serde_json::Value>>) -> io::Result<()> {
    let mut bytes = Vec::new();
    let old = match regular(default, target)? {
        Some(mut file) if read_existing => {
            file.read_to_end(&mut bytes)?;
            Some(bytes.as_slice())
        }
        _ => None,
    };
    let Some(doc) = update(old)?
    else {
        return Ok(());
    };
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let (name, fd) = loop {
        let name = format!(
            ".fingerbox-{target}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        match at::openat(
            default,
            name.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => break (name, fd),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let mut file = File::from(fd);
    let result = (|| -> io::Result<()> {
        serde_json::to_writer(&mut file, &doc)?;
        file.flush()?;
        file.sync_all()?;
        at::renameat(default, name.as_str(), default, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = at::unlinkat(default, name.as_str(), AtFlags::empty());
    }
    result
}

const STARTUP_STDERR_LIMIT: usize = 16 * 1024;

fn drain_stderr_in_background(stderr: ChildStderr) {
    static DRAINER: OnceLock<mpsc::Sender<ChildStderr>> = OnceLock::new();
    let tx = DRAINER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<ChildStderr>();
        let _ = thread::Builder::new()
            .name("fingerbox-stderr-drain".into())
            .spawn(move || {
                let mut pipes: Vec<ChildStderr> = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    if pipes.is_empty() {
                        match rx.recv() {
                            Ok(pipe) => {
                                let _ = at::fcntl_setfl(&pipe, OFlags::NONBLOCK);
                                pipes.push(pipe);
                            }
                            Err(_) => break,
                        }
                    }
                    while let Ok(pipe) = rx.try_recv() {
                        let _ = at::fcntl_setfl(&pipe, OFlags::NONBLOCK);
                        pipes.push(pipe);
                    }
                    let mut pollfds: Vec<libc::pollfd> = pipes
                        .iter()
                        .map(|pipe| libc::pollfd {
                            fd: pipe.as_raw_fd(),
                            events: libc::POLLIN,
                            revents: 0,
                        })
                        .collect();
                    // SAFETY: pollfds points to a valid slice for the duration of poll.
                    let ready = unsafe {
                        libc::poll(
                            pollfds.as_mut_ptr(),
                            pollfds.len() as libc::nfds_t,
                            250,
                        )
                    };
                    if ready <= 0 {
                        continue;
                    }
                    for index in (0..pipes.len()).rev() {
                        let revents = pollfds[index].revents;
                        if revents == 0 {
                            continue;
                        }
                        if revents & libc::POLLNVAL != 0 {
                            pipes.swap_remove(index);
                            continue;
                        }
                        let mut eof = false;
                        loop {
                            match pipes[index].read(&mut buf) {
                                Ok(0) => {
                                    eof = true;
                                    break;
                                }
                                Ok(_) => continue,
                                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                                Err(_) => {
                                    eof = true;
                                    break;
                                }
                            }
                        }
                        if eof {
                            pipes.swap_remove(index);
                        }
                    }
                }
            });
        tx
    });
    let _ = tx.send(stderr);
}

fn spawn_with_stderr(command: &mut Command) -> io::Result<(Child, Option<ChildStderr>)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = child.stderr.take().and_then(|pipe| {
        if at::fcntl_setfl(&pipe, OFlags::NONBLOCK).is_ok() {
            Some(pipe)
        } else {
            drain_stderr_in_background(pipe);
            None
        }
    });
    Ok((child, stderr))
}

fn read_stderr_nonblocking(stderr: &mut Option<ChildStderr>, captured: &mut Vec<u8>) {
    let Some(pipe) = stderr.as_mut() else {
        return;
    };
    let mut buf = [0u8; 4096];
    let mut closed = false;
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => {
                closed = true;
                break;
            }
            Ok(count) => {
                let remaining = STARTUP_STDERR_LIMIT.saturating_sub(captured.len());
                if remaining > 0 {
                    captured.extend_from_slice(&buf[..count.min(remaining)]);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(_) => {
                closed = true;
                break;
            }
        }
    }
    if closed {
        *stderr = None;
    }
}

#[cfg(target_os = "linux")]
fn is_sandbox_failure(stderr: &str) -> bool {
    stderr.contains("No usable sandbox!")
        || stderr.contains("Running as root without --no-sandbox")
        || stderr.contains(
            "The SUID sandbox helper binary was found, but is not configured correctly",
        )
        || (stderr.contains("zygote_host_impl_linux") && stderr.contains("--no-sandbox"))
}

fn summarize_stderr(stderr: &str) -> Option<String> {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    let chosen = lines
        .iter()
        .copied()
        .find(|line| {
            line.contains("FATAL:")
                || line.contains("error while loading shared libraries")
                || line.contains("Missing X server")
                || line.contains("cannot open display")
        })
        .or_else(|| {
            lines
                .iter()
                .rev()
                .copied()
                .find(|line| line.contains("ERROR:") || line.contains("error:"))
        })
        .unwrap_or_else(|| *lines.last().unwrap());
    let mut summary: String = chosen.chars().take(220).collect();
    if chosen.chars().count() > 220 {
        summary.push_str("...");
    }
    Some(summary)
}

fn format_exit_error(status: ExitStatus, stderr: &str) -> String {
    let detail = if let Some(code) = status.code() {
        format!("退出码 {code}")
    } else if let Some(signal) = status.signal() {
        format!("信号 {signal}")
    } else {
        String::new()
    };
    let summary = summarize_stderr(stderr);
    match (detail.is_empty(), summary) {
        (false, Some(summary)) => format!("内核在取得资料目录前退出（{detail}）：{summary}"),
        (false, None) => format!("内核在取得资料目录前退出（{detail}）"),
        (true, Some(summary)) => format!("内核在取得资料目录前退出：{summary}"),
        (true, None) => "内核在取得资料目录前退出".to_owned(),
    }
}

pub(super) struct ProfileProcess {
    child: Child,
    profile: File,
    stderr: Option<ChildStderr>,
    #[cfg(target_os = "linux")]
    kernel_path: PathBuf,
    #[cfg(target_os = "linux")]
    fallback_command: Option<Command>,
}

impl Drop for ProfileProcess {
    fn drop(&mut self) {
        if let Some(stderr) = self.stderr.take() {
            drain_stderr_in_background(stderr);
        }
    }
}

fn lock_profile(profile: &File) -> io::Result<()> {
    profile
        .try_lock()
        .map_err(|_| io::Error::other("该资料目录正在使用或无法锁定"))
}

fn open_or_create_profile(parent: &File, id: &str) -> io::Result<(File, bool)> {
    let open = |name: &str| child(parent, OsStr::new(name), libc::O_DIRECTORY);
    let open_existing = || -> io::Result<(File, bool)> {
        let profile = open(id)?;
        lock_profile(&profile)?;
        Ok((profile, false))
    };
    match open_existing() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        result => return result,
    }

    // Create the complete initial tree before publishing the environment ID.
    // An interruption can leave only a hidden, empty staging tree.
    static STAGE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let stage_name = loop {
        let sequence = STAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = format!(".new-profile-{}-{sequence}", std::process::id());
        match at::mkdirat(parent, name.as_str(), Mode::RWXU) {
            Ok(()) => break name,
            Err(rustix::io::Errno::EXIST) => continue,
            Err(error) => return Err(error.into()),
        }
    };
    let stage = open(&stage_name)?;
    let publish = (|| -> io::Result<bool> {
        lock_profile(&stage)?;
        at::mkdirat(&stage, "Default", Mode::RWXU)?;
        let current = at::statat(parent, stage_name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        let held = stage.metadata()?;
        if (current.st_dev as u64, current.st_ino as u64) != (held.dev(), held.ino()) {
            return Err(io::Error::other("新窗口资料暂存目录已移动"));
        }
        match at::renameat_with(
            parent,
            stage_name.as_str(),
            parent,
            id,
            at::RenameFlags::NOREPLACE,
        ) {
            Ok(()) => Ok(true),
            Err(rustix::io::Errno::EXIST) | Err(rustix::io::Errno::NOTEMPTY) => Ok(false),
            Err(error) => Err(error.into()),
        }
    })();

    if matches!(&publish, Ok(true)) {
        return Ok((stage, true));
    }
    if let (Ok(current), Ok(held)) = (
        at::statat(parent, stage_name.as_str(), AtFlags::SYMLINK_NOFOLLOW),
        stage.metadata(),
    ) {
        if (current.st_dev as u64, current.st_ino as u64) == (held.dev(), held.ino()) {
            let _ = at::unlinkat(&stage, "Default", AtFlags::REMOVEDIR);
            let _ = at::unlinkat(parent, stage_name.as_str(), AtFlags::REMOVEDIR);
        }
    }
    publish?;
    open_existing()
}

fn singleton_timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "等待本机浏览器确认打开网址超时")
}

fn wait_socket(socket: &UnixStream, events: libc::c_short, until: Instant) -> io::Result<()> {
    loop {
        let remaining = until
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(singleton_timeout)?;
        let millis = remaining.as_nanos().div_ceil(1_000_000) as libc::c_int;
        let mut poll = libc::pollfd {
            fd: socket.as_raw_fd(),
            events,
            revents: 0,
        };
        // The stream owns the descriptor for the duration of poll.
        match unsafe { libc::poll(&mut poll, 1, millis) } {
            0 => return Err(singleton_timeout()),
            -1 => {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
            _ if poll.revents & libc::POLLNVAL != 0 => {
                return Err(io::Error::other("浏览器连接已失效"));
            }
            _ => return Ok(()),
        }
    }
}

fn connect_singleton(path: &[u8], until: Instant) -> io::Result<UnixStream> {
    #[cfg(target_os = "linux")]
    let mut address = libc::sockaddr_un {
        sun_family: libc::AF_UNIX as libc::sa_family_t,
        sun_path: [0; 108],
    };
    #[cfg(target_os = "macos")]
    let mut address = {
        // Chromium uses macOS's length-delimited sockaddr form for paths up
        // to 253 bytes. The SDK's sockaddr_un limits this to 104 bytes.
        #[repr(C)]
        struct MacAddress {
            sun_len: u8,
            sun_family: libc::sa_family_t,
            sun_path: [libc::c_char; 253],
        }
        MacAddress {
            sun_len: 0,
            sun_family: libc::AF_UNIX as libc::sa_family_t,
            sun_path: [0; 253],
        }
    };
    #[cfg(target_os = "linux")]
    let capacity = address.sun_path.len() - 1;
    #[cfg(target_os = "macos")]
    let capacity = address.sun_path.len();
    if path.len() > capacity {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "浏览器通信地址过长",
        ));
    }
    for (dst, &src) in address.sun_path.iter_mut().zip(path) {
        *dst = src as libc::c_char;
    }
    #[cfg(target_os = "linux")]
    let (socket_type, length) = (
        libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
        size_of::<libc::sockaddr_un>() as libc::socklen_t,
    );
    #[cfg(target_os = "macos")]
    let (socket_type, length) = {
        address.sun_len = (2 + path.len()) as u8;
        (libc::SOCK_STREAM, libc::socklen_t::from(address.sun_len))
    };
    // SAFETY: socket returns an owned descriptor. connect reads the populated
    // sockaddr above, which lives until the call returns.
    let fd = unsafe { libc::socket(libc::AF_UNIX, socket_type, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let socket = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
    #[cfg(target_os = "macos")]
    {
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        socket.set_nonblocking(true)?;
    }
    if Instant::now() >= until {
        return Err(singleton_timeout());
    }
    let connected = unsafe { libc::connect(fd, (&raw const address).cast(), length) };
    if connected < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(err);
        }
        wait_socket(&socket, libc::POLLOUT, until)?;
        if let Some(error) = socket.take_error()? {
            return Err(error);
        }
    }
    Ok(socket)
}

fn peer_identity(socket: &UnixStream) -> io::Result<(libc::pid_t, libc::uid_t)> {
    let fd = socket.as_raw_fd();
    #[cfg(target_os = "linux")]
    {
        let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut length = size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: these values provide writable storage of the requested size.
        if unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut peer).cast(),
                &mut length,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        if length as usize != size_of::<libc::ucred>() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "浏览器通信身份无效",
            ));
        }
        Ok((peer.pid, peer.uid))
    }
    #[cfg(target_os = "macos")]
    {
        let mut uid = 0;
        let mut gid = 0;
        let mut pid: libc::pid_t = 0;
        let mut length = size_of::<libc::pid_t>() as libc::socklen_t;
        // SAFETY: the OS writes caller-allocated credential fields.
        if unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } < 0
            || unsafe {
                libc::getsockopt(
                    fd,
                    libc::SOL_LOCAL,
                    libc::LOCAL_PEERPID,
                    (&raw mut pid).cast(),
                    &mut length,
                )
            } < 0
        {
            return Err(io::Error::last_os_error());
        }
        if length as usize != size_of::<libc::pid_t>() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "浏览器通信身份无效",
            ));
        }
        Ok((pid, uid))
    }
}

impl ProfileProcess {
    pub(super) fn start(
        root: &Path,
        id: &str,
        kernel: &Path,
        major: u32,
        urls: &[reqwest::Url],
        options: &WindowOptions,
        legacy: Option<&LegacyProfile>,
        before_launch: impl FnOnce(bool, &File, &File, &File) -> io::Result<()>,
    ) -> io::Result<Self> {
        validate_startup_urls(urls)?;
        if !valid_id(id) || !kernel.is_absolute() {
            return Err(io::Error::other("窗口启动配置无效"));
        }
        let parent = directory(root, legacy.is_none())?;
        let (profile, created) = match legacy {
            Some(legacy) => {
                let profile = legacy.open_existing(&parent, id)?;
                lock_profile(&profile)?;
                (profile, false)
            }
            None => open_or_create_profile(&parent, id)?,
        };
        ensure_idle(&profile)?;
        remove_stale_singleton_files(&profile, None);
        let default = child(&profile, OsStr::new("Default"), libc::O_DIRECTORY)?;
        let minimum = fingerbox_host::profile_version::minimum_major(|name| regular(&profile, name))?;
        fingerbox_host::profile_version::require_compatible(minimum, major)?;
        let path = root.join(id);
        let actual = directory(&path, false)?.metadata()?;
        let held = profile.metadata()?;
        if (actual.dev(), actual.ino()) != (held.dev(), held.ino()) {
            return Err(io::Error::other("资料目录已移动，请重试"));
        }
        before_launch(created, &parent, &profile, &default)?;
        let mut show_bookmark_bar = None;
        let read_existing_bookmarks = !options.replace_bookmarks || options.bookmarks.is_empty();
        update_document(&default, "Bookmarks", read_existing_bookmarks, |old| {
            let outcome =
                profile_bookmarks::sync(old, &options.bookmarks, options.replace_bookmarks)?;
            show_bookmark_bar = outcome.show_bookmark_bar;
            Ok(outcome.document)
        })?;
        if options.has_preference_updates_with_bookmark_bar(show_bookmark_bar) {
            update_document(&default, "Preferences", true, |old| {
                options.update_preferences_with_bookmark_bar(old, show_bookmark_bar)
            })?;
        }
        let mut command = options.command(kernel, &path, urls);
        if options.manual_tab_env.is_some() && tab_registration::register(&profile).is_err() {
            command.env_remove(fingerbox_host::window_options::MANUAL_TAB_ENV);
        }
        #[cfg(target_os = "linux")]
        let cached_no_sandbox = sandbox_fallback_kernels()
            .lock()
            .ok()
            .is_some_and(|set| set.contains(kernel));
        #[cfg(target_os = "linux")]
        if cached_no_sandbox && !command.get_args().any(|arg| arg == "--no-sandbox") {
            command.arg("--no-sandbox");
        }
        let (child, stderr) = spawn_with_stderr(&mut command)?;
        #[cfg(target_os = "linux")]
        let fallback_command =
            (!command.get_args().any(|arg| arg == "--no-sandbox")).then_some(command);
        Ok(Self {
            child,
            profile,
            stderr,
            #[cfg(target_os = "linux")]
            kernel_path: kernel.to_path_buf(),
            #[cfg(target_os = "linux")]
            fallback_command,
        })
    }

    pub(super) fn running(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_none())
    }

    pub(super) fn identity(&self) -> io::Result<crate::process_identity_unix::ProcessIdentity> {
        crate::process_identity_unix::ProcessIdentity::capture(&self.child)
    }

    pub(super) fn open_urls(&mut self, urls: &[reqwest::Url], timeout: Duration) -> io::Result<()> {
        if urls.is_empty() {
            return Ok(());
        }
        validate_startup_urls(urls)?;
        // Chromium's ProcessSingleton accepts at most 32 KiB. argv[0] is a
        // literal and the switch delimiter limits this message to URL operands.
        const MAX_MESSAGE: usize = 32 * 1024;
        let mut payload = b"START\0/\0chromium\0--".to_vec();
        for url in urls {
            let value = url.as_str().as_bytes();
            if value.len() >= MAX_MESSAGE - payload.len() - 1 || value.contains(&0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "本次打开的网址参数过长或无效",
                ));
            }
            payload.push(0);
            payload.extend_from_slice(value);
        }
        let until = Instant::now() + timeout.min(Duration::from_secs(20));
        let pid = self.child.id();
        if !self.running()? {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "浏览器进程已退出",
            ));
        }
        let link = at::readlinkat(&self.profile, "SingletonSocket", Vec::new())?;
        let path = Path::new(OsStr::from_bytes(link.to_bytes()));
        if !path.is_absolute() || path.file_name() != Some(OsStr::new("SingletonSocket")) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "浏览器通信地址无效",
            ));
        }
        let before = at::statat(&self.profile, "SingletonSocket", AtFlags::empty())?;
        let uid = unsafe { libc::geteuid() };
        if FileType::from_raw_mode(before.st_mode) != FileType::Socket || before.st_uid != uid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "浏览器通信地址不属于当前用户",
            ));
        }
        let mut socket = connect_singleton(link.to_bytes(), until)?;
        let (peer_pid, peer_uid) = peer_identity(&socket)?;
        let after = at::statat(&self.profile, "SingletonSocket", AtFlags::empty())?;
        let current_link = at::readlinkat(&self.profile, "SingletonSocket", Vec::new())?;
        // Recheck the link after connecting because POSIX has no connectat.
        // The kernel peer identity associates this connection with our child.
        if peer_uid != uid
            || u32::try_from(peer_pid).ok() != Some(pid)
            || (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino)
            || current_link != link
            || !self.running()?
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "无法确认当前浏览器窗口的通信身份",
            ));
        }
        let mut remaining = payload.as_slice();
        while !remaining.is_empty() {
            wait_socket(&socket, libc::POLLOUT, until)?;
            // SAFETY: remaining is readable for the supplied size.
            let sent = unsafe {
                libc::send(
                    socket.as_raw_fd(),
                    remaining.as_ptr().cast(),
                    remaining.len(),
                    libc::MSG_NOSIGNAL,
                )
            };
            if sent < 0 {
                let err = io::Error::last_os_error();
                if matches!(err.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) {
                    continue;
                }
                return Err(err);
            }
            if sent == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "无法向浏览器发送网址",
                ));
            }
            remaining = &remaining[sent as usize..];
        }
        socket.shutdown(Shutdown::Write)?;
        let mut response = [0; b"SHUTDOWN".len() + 1];
        let mut read = 0;
        loop {
            wait_socket(&socket, libc::POLLIN, until)?;
            match socket.read(&mut response[read..]) {
                Ok(0) => break,
                Ok(count) => {
                    read += count;
                    if read == response.len() {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "浏览器回执格式异常",
                        ));
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        match &response[..read] {
            b"ACK" => Ok(()),
            b"SHUTDOWN" => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "浏览器窗口正在关闭",
            )),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "浏览器未确认打开网址",
            )),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn bring_to_front(&mut self) -> io::Result<bool> {
        if !self.running()? {
            return Ok(false);
        }
        // Use the owned browser PID, since different profiles use the same app bundle.
        const ACTIVATE: &str = r#"function run(argv) {
            ObjC.import('AppKit');
            const pid = Number(argv[0]);
            const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid);
            if (!app || app.isTerminated) return 'inactive';
            if (app.isHidden) app.unhide;
            app.activateWithOptions($.NSApplicationActivateAllWindows | $.NSApplicationActivateIgnoringOtherApps);
            for (let attempt = 0; attempt < 20; attempt++) {
                if ($.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier === pid) return 'active';
                delay(0.05);
            }
            return 'inactive';
        }"#;
        Ok(
            crate::macos_window::appkit(ACTIVATE, &[self.child.id().to_string()])? == "active"
                && self.running()?,
        )
    }
    #[cfg(target_os = "linux")]
    pub(super) fn bring_to_front(&mut self) -> io::Result<bool> {
        if !self.running()? {
            return Ok(false);
        }
        crate::linux_window::activate(self.child.id())
    }
    pub(super) fn bounds(&mut self) -> Option<[i32; 4]> {
        if !self.running().ok()? {
            return None;
        }
        desktop_window::bounds(self.child.id()).ok()
    }
    pub(super) fn place(&mut self, bounds: [i32; 4]) -> io::Result<bool> {
        if !self.running()? {
            return Ok(false);
        }
        desktop_window::place(self.child.id(), bounds)
    }

    pub(super) fn wait_ready_until(&mut self, cancelled: &dyn Fn() -> bool) -> io::Result<u32> {
        let mut until = Instant::now() + Duration::from_secs(20);
        let mut pid = self.child.id();
        let mut hostname = [0u8; 256];
        if unsafe { libc::gethostname(hostname.as_mut_ptr().cast(), hostname.len()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut expected = CStr::from_bytes_until_nul(&hostname)
            .map_err(io::Error::other)?
            .to_bytes()
            .to_vec();
        let hostname_len = expected.len();
        expected.extend_from_slice(format!("-{pid}").as_bytes());
        let mut captured_stderr = Vec::new();
        loop {
            read_stderr_nonblocking(&mut self.stderr, &mut captured_stderr);
            if cancelled() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
            }
            if let Some(status) = self.child.try_wait()? {
                read_stderr_nonblocking(&mut self.stderr, &mut captured_stderr);
                let stderr_text = String::from_utf8_lossy(&captured_stderr);
                #[cfg(target_os = "linux")]
                if is_sandbox_failure(&stderr_text) {
                    if let Some(mut fallback) = self.fallback_command.take() {
                        if let Ok(mut set) = sandbox_fallback_kernels().lock() {
                            set.insert(self.kernel_path.clone());
                        }
                        remove_stale_singleton_files(&self.profile, Some(pid));
                        self.stderr = None;
                        if cancelled() {
                            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
                        }
                        fallback.arg("--no-sandbox");
                        let (child, stderr) = spawn_with_stderr(&mut fallback)?;
                        self.child = child;
                        self.stderr = stderr;
                        pid = self.child.id();
                        expected.truncate(hostname_len);
                        expected.extend_from_slice(format!("-{pid}").as_bytes());
                        captured_stderr.clear();
                        until = Instant::now() + Duration::from_secs(20);
                        continue;
                    }
                }
                #[cfg(target_os = "linux")]
                {
                    self.fallback_command = None;
                }
                self.stderr = None;
                return Err(io::Error::other(format_exit_error(status, &stderr_text)));
            }
            // Chromium's lock points to hostname-PID. A forwarded launch must
            // never register an already-running browser owned by another client.
            if let Ok(lock) = at::readlinkat(&self.profile, "SingletonLock", Vec::new()) {
                if lock.to_bytes() == expected.as_slice()
                    && at::statat(&self.profile, "SingletonSocket", AtFlags::empty())
                        .is_ok_and(|s| FileType::from_raw_mode(s.st_mode) == FileType::Socket)
                {
                    #[cfg(target_os = "linux")]
                    {
                        self.fallback_command = None;
                    }
                    if let Some(stderr) = self.stderr.take() {
                        drain_stderr_in_background(stderr);
                    }
                    return Ok(pid);
                }
            }
            if Instant::now() >= until {
                return Err(io::Error::other("等待本机内核取得资料目录超时"));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn request_exit(&mut self, force_term: bool) -> io::Result<()> {
        if !self.running()? {
            return Ok(());
        }
        let pid = self.child.id();
        let sig = if force_term { libc::SIGTERM } else { libc::SIGINT };
        // The unreaped child handle pins the PID until try_wait confirms exit.
        if unsafe { libc::kill(pid as libc::pid_t, sig) } != 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::ESRCH) {
                return Err(err);
            }
        }
        Ok(())
    }

    pub(super) fn close(&mut self) -> io::Result<()> {
        let pid = self.child.id();
        if !self.running()? {
            remove_stale_singleton_files(&self.profile, Some(pid));
            return Ok(());
        }
        let send_signal = |sig: libc::c_int| -> io::Result<()> {
            // The unreaped child handle pins the PID until try_wait confirms exit.
            if unsafe { libc::kill(pid as libc::pid_t, sig) } != 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::ESRCH) {
                    return Err(err);
                }
            }
            Ok(())
        };
        // Chromium flushes cookies/preferences and cleans SingletonLock on graceful SIGINT;
        // fall back to SIGTERM if the process ignores SIGINT or needs a second nudge.
        send_signal(libc::SIGINT)?;
        let fallback_at = Instant::now() + Duration::from_secs(5);
        let until = Instant::now() + Duration::from_secs(12);
        let mut sent_term = false;
        while self.running()? {
            let now = Instant::now();
            if now >= until {
                return Err(io::Error::other("窗口尚未退出，请检查浏览器提示后重试"));
            }
            if !sent_term && now >= fallback_at {
                sent_term = true;
                send_signal(libc::SIGTERM)?;
            }
            thread::sleep(Duration::from_millis(50));
        }
        remove_stale_singleton_files(&self.profile, Some(pid));
        Ok(())
    }
}

pub(super) fn memory_percent() -> io::Result<u128> {
    let invalid = || io::Error::other("无法取得系统内存使用率");
    #[cfg(target_os = "linux")]
    let (total, available) = {
        let info = std::fs::read_to_string("/proc/meminfo")?;
        let field = |key: &str| {
            info.lines()
                .find_map(|line| {
                    line.strip_prefix(key)?
                        .split_whitespace()
                        .next()?
                        .parse::<u128>()
                        .ok()
                })
                .ok_or_else(invalid)
        };
        (field("MemTotal:")?, field("MemAvailable:")?)
    };
    #[cfg(target_os = "macos")]
    let (total, available) = {
        let stat = std::process::Command::new("/usr/bin/vm_stat")
            .env("LC_ALL", "C")
            .output()?;
        let sysctl = std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .output()?;
        if !stat.status.success() || !sysctl.status.success() {
            return Err(invalid());
        }
        let text = std::str::from_utf8(&stat.stdout).map_err(|_| invalid())?;
        let total = std::str::from_utf8(&sysctl.stdout)
            .ok()
            .and_then(|s| s.trim().parse::<u128>().ok())
            .ok_or_else(invalid)?;
        let page = text
            .lines()
            .next()
            .and_then(|s| s.split_once("page size of "))
            .and_then(|(_, s)| s.split_whitespace().next())
            .and_then(|s| s.parse::<u128>().ok())
            .ok_or_else(invalid)?;
        let pages = |key: &str| {
            text.lines()
                .find_map(|line| {
                    line.strip_prefix(key)?
                        .trim()
                        .trim_end_matches('.')
                        .parse::<u128>()
                        .ok()
                })
                .ok_or_else(invalid)
        };
        (
            total,
            (pages("Pages free:")? + pages("Pages inactive:")?) * page,
        )
    };
    if total == 0 || available > total {
        return Err(invalid());
    }
    Ok(((total - available) * 100 + total / 2) / total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn summarizes_fatal_and_error_stderr_lines() {
        let fatal = "warning: noisy\n[1:1:FATAL:zygote_host_impl_linux.cc:128] No usable sandbox!\n";
        assert_eq!(
            summarize_stderr(fatal).as_deref(),
            Some("[1:1:FATAL:zygote_host_impl_linux.cc:128] No usable sandbox!")
        );

        let shared_lib = "/opt/chrome: error while loading shared libraries: libgbm.so.1: cannot open shared object file\n";
        assert_eq!(
            summarize_stderr(shared_lib).as_deref(),
            Some("/opt/chrome: error while loading shared libraries: libgbm.so.1: cannot open shared object file")
        );

        assert_eq!(summarize_stderr("   \n\t\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn detects_chromium_linux_sandbox_failures() {
        assert!(is_sandbox_failure(
            "[234:234:FATAL:content/browser/zygote_host/zygote_host_impl_linux.cc:128] No usable sandbox!"
        ));
        assert!(is_sandbox_failure(
            "Running as root without --no-sandbox is not supported."
        ));
        assert!(!is_sandbox_failure(
            "error while loading shared libraries: libnss3.so"
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn retries_with_no_sandbox_when_linux_sandbox_fails() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("profiles");
        let kernel = temp.path().join("fake-chrome");
        let attempts_file = temp.path().join("attempts.log");
        let script = format!(
            r#"#!/usr/bin/env python3
import os, socket, sys, time
user_data = None
has_no_sandbox = False
for arg in sys.argv[1:]:
    if arg.startswith("--user-data-dir="):
        user_data = arg.split("=", 1)[1]
    elif arg == "--no-sandbox":
        has_no_sandbox = True
with open({attempts:?}, "a", encoding="utf-8") as f:
    f.write("no-sandbox\n" if has_no_sandbox else "sandbox\n")
if not has_no_sandbox:
    sys.stderr.write("[1:1:FATAL:content/browser/zygote_host/zygote_host_impl_linux.cc:128] No usable sandbox!\n")
    sys.stderr.flush()
    sys.exit(133)
sock_path = os.path.join(user_data, "real.sock")
srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
srv.bind(sock_path)
srv.listen(1)
os.symlink(f"{{socket.gethostname()}}-{{os.getpid()}}", os.path.join(user_data, "SingletonLock"))
os.symlink(sock_path, os.path.join(user_data, "SingletonSocket"))
time.sleep(10)
"#,
            attempts = attempts_file.to_string_lossy().as_ref()
        );
        std::fs::write(&kernel, script).unwrap();
        std::fs::set_permissions(&kernel, std::fs::Permissions::from_mode(0o755)).unwrap();

        let options = WindowOptions::default();
        let mut process = ProfileProcess::start(
            &root,
            "profile1",
            &kernel,
            148,
            &[],
            &options,
            None,
            |_, _, _, _| Ok(()),
        )
        .unwrap();

        let pid = process.wait_ready_until(&|| false).unwrap();
        assert_eq!(pid, process.child.id());
        process.close().unwrap();

        let attempts = std::fs::read_to_string(&attempts_file).unwrap();
        assert_eq!(attempts, "sandbox\nno-sandbox\n");
    }

    #[test]
    fn surfaces_stderr_detail_when_kernel_exits_unexpectedly() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("profiles");
        let kernel = temp.path().join("broken-chrome");
        let script = "#!/bin/sh\necho 'error while loading shared libraries: libmissing.so' >&2\nexit 127\n";
        std::fs::write(&kernel, script).unwrap();
        std::fs::set_permissions(&kernel, std::fs::Permissions::from_mode(0o755)).unwrap();

        let options = WindowOptions::default();
        let mut process = ProfileProcess::start(
            &root,
            "profile2",
            &kernel,
            148,
            &[],
            &options,
            None,
            |_, _, _, _| Ok(()),
        )
        .unwrap();

        let err = process.wait_ready_until(&|| false).unwrap_err().to_string();
        assert!(err.contains("内核在取得资料目录前退出"), "err={err}");
        assert!(err.contains("退出码 127"), "err={err}");
        assert!(err.contains("libmissing.so"), "err={err}");
    }
}
