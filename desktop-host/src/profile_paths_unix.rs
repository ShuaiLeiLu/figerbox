use rustix::fs::{readlinkat, statat, unlinkat, AtFlags, FileType};
use serde_json::Value;
use std::{
    ffi::{CStr, CString, OsStr},
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
};

pub(super) fn cache_root(data: &Path, configured: &Value) -> io::Result<PathBuf> {
    match configured {
        Value::Null => Ok(data.join("BrowserCache")),
        Value::String(raw)
            if Path::new(raw).is_absolute()
                && !Path::new(raw)
                    .components()
                    .any(|c| c == Component::ParentDir) =>
        {
            Ok(PathBuf::from(raw))
        }
        _ => Err(io::Error::other("请在本机设置中确认缓存目录")),
    }
}

pub(super) struct LegacyProfile {
    configured_profile: PathBuf,
    profile: File,
}

impl LegacyProfile {
    pub(super) fn open_existing(&self, parent: &File, id: &str) -> io::Result<File> {
        let profile = child(parent, OsStr::new(id), libc::O_DIRECTORY)?;
        let held = self.profile.metadata()?;
        let current = profile.metadata()?;
        if (held.dev(), held.ino()) != (current.dev(), current.ino()) {
            return Err(io::Error::other("历史窗口资料已移动，请重新打开"));
        }
        verify_legacy_profile(parent, &profile)?;
        match directory(&self.configured_profile, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(profile),
            Err(e) => Err(e),
            Ok(_) => Err(io::Error::other("配置目录已有此窗口，请重新打开")),
        }
    }
}

pub(super) fn existing_profile_root(
    data: &Path,
    configured_root: &Path,
    id: &str,
) -> io::Result<PathBuf> {
    resolve_profile_root(data, configured_root, id).map(|(root, _)| root)
}

pub(super) fn resolve_profile_root(
    data: &Path,
    configured_root: &Path,
    id: &str,
) -> io::Result<(PathBuf, Option<LegacyProfile>)> {
    if !fingerbox_host::profile_selection::valid_id(id) {
        return Err(io::Error::other("窗口 ID 无效"));
    }
    let original = data.join("BrowserCache");
    let configured = || (configured_root.to_owned(), None);
    if configured_root == original {
        return Ok(configured());
    }
    let configured_profile = configured_root.join(id);
    match directory(&configured_profile, false) {
        Ok(_) => return Ok(configured()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    // Electron ignored absolute custom cache settings on Unix. Reuse an
    // existing profile from its default cache only after proving the configured
    // location has no instance and checking the old directory by handle.
    let parent = match directory(&original, false) {
        Ok(directory) => directory,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(configured()),
        Err(e) => return Err(e),
    };
    let profile = match child(&parent, OsStr::new(id), libc::O_DIRECTORY) {
        Ok(profile) => profile,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(configured()),
        Err(e) => return Err(e),
    };
    verify_legacy_profile(&parent, &profile)?;
    Ok((
        original,
        Some(LegacyProfile {
            configured_profile,
            profile,
        }),
    ))
}

fn verify_legacy_profile(parent: &File, profile: &File) -> io::Result<()> {
    let invalid = || io::Error::other("无法确认历史 Chromium 窗口资料，请检查原缓存目录");
    let uid = unsafe { libc::geteuid() };
    if parent.metadata()?.uid() != uid || profile.metadata()?.uid() != uid {
        return Err(invalid());
    }
    let default = child(profile, OsStr::new("Default"), libc::O_DIRECTORY)
        .and_then(|dir| dir.metadata())
        .map_err(|_| invalid())?;
    let state = statat(profile, "Local State", AtFlags::SYMLINK_NOFOLLOW).map_err(|_| invalid())?;
    if default.uid() != uid
        || FileType::from_raw_mode(state.st_mode) != FileType::RegularFile
        || state.st_nlink != 1
        || state.st_uid != uid
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn child(parent: &File, name: &OsStr, flags: i32) -> io::Result<File> {
    let name = CString::new(name.as_bytes())?;
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | flags,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(super) fn directory(path: &Path, create: bool) -> io::Result<File> {
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err(io::Error::other("请在本机设置中选择绝对缓存路径"));
    }
    #[cfg(target_os = "macos")]
    let resolved = macos_system_path(path);
    #[cfg(target_os = "macos")]
    let path = resolved.as_path();
    let mut dir = File::open("/")?;
    for part in path.components() {
        match part {
            Component::RootDir | Component::CurDir => (),
            Component::Normal(name) => {
                dir = match child(&dir, name, libc::O_DIRECTORY) {
                    Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                        let component = CString::new(name.as_bytes())?;
                        if unsafe { libc::mkdirat(dir.as_raw_fd(), component.as_ptr(), 0o700) } != 0
                        {
                            let err = io::Error::last_os_error();
                            if err.kind() != io::ErrorKind::AlreadyExists {
                                return Err(err);
                            }
                        }
                        child(&dir, name, libc::O_DIRECTORY)?
                    }
                    result => result?,
                };
            }
            _ => return Err(io::Error::other("缓存目录无效")),
        }
    }
    Ok(dir)
}

#[cfg(target_os = "macos")]
fn macos_system_path(path: &Path) -> PathBuf {
    // macOS exposes these system-owned directories as aliases at the volume root.
    // Continue the descriptor-relative traversal at the known physical location.
    for name in ["var", "tmp", "etc"] {
        let alias = Path::new("/").join(name);
        if let Ok(tail) = path.strip_prefix(&alias) {
            let relative = Path::new("private").join(name);
            let physical = Path::new("/").join(&relative);
            if std::fs::read_link(alias)
                .is_ok_and(|target| target == relative || target == physical)
            {
                return physical.join(tail);
            }
        }
    }
    path.to_owned()
}

pub(super) fn local_hostname() -> io::Result<Vec<u8>> {
    let mut hostname = [0u8; 256];
    if unsafe { libc::gethostname(hostname.as_mut_ptr().cast(), hostname.len()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    hostname[255] = 0;
    Ok(CStr::from_bytes_until_nul(&hostname)
        .map_err(io::Error::other)?
        .to_bytes()
        .to_vec())
}

fn stale_local_lock_pid(profile: &File) -> io::Result<Option<u32>> {
    let st = match statat(profile, "SingletonLock", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(st) => st,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if FileType::from_raw_mode(st.st_mode) != FileType::Symlink {
        return Err(io::Error::other(
            "资料目录仍有 Chromium 单实例锁，请在原客户端关闭窗口",
        ));
    }
    let lock = readlinkat(profile, "SingletonLock", Vec::new())?;
    let host = local_hostname()?;
    let rest = lock
        .to_bytes()
        .strip_prefix(host.as_slice())
        .and_then(|s| s.strip_prefix(b"-"));
    if let Some(pid_bytes) = rest {
        if let Ok(pid_str) = std::str::from_utf8(pid_bytes) {
            if let Ok(pid) = pid_str.parse::<u32>() {
                if pid > 0 && pid <= i32::MAX as u32 {
                    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
                    if rc != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                        return Ok(Some(pid));
                    }
                }
            }
        }
    }
    Err(io::Error::other(
        "资料目录仍有 Chromium 单实例锁，请在原客户端关闭窗口",
    ))
}

pub(super) fn ensure_idle(profile: &File) -> io::Result<()> {
    let _ = stale_local_lock_pid(profile)?;
    Ok(())
}

pub(super) fn remove_stale_singleton_files(profile: &File, expected_pid: Option<u32>) {
    let Ok(Some(stale_pid)) = stale_local_lock_pid(profile) else {
        return;
    };
    if expected_pid.is_some_and(|pid| pid != stale_pid) {
        return;
    }
    for name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
        if statat(profile, name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Symlink)
        {
            let _ = unlinkat(profile, name, AtFlags::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn ensure_idle_distinguishes_live_remote_and_stale_locks() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let handle = File::open(dir.path())?;
        ensure_idle(&handle)?;

        // Live PID on this host is rejected.
        let host = String::from_utf8(local_hostname()?).unwrap();
        let lock = dir.path().join("SingletonLock");
        symlink(format!("{host}-{}", std::process::id()), &lock)?;
        assert!(ensure_idle(&handle).is_err());
        std::fs::remove_file(&lock)?;

        // Lock owned by another host is rejected.
        symlink("other-host-999999", &lock)?;
        assert!(ensure_idle(&handle).is_err());
        std::fs::remove_file(&lock)?;

        // Non-symlink SingletonLock is rejected.
        std::fs::write(&lock, b"lock")?;
        assert!(ensure_idle(&handle).is_err());
        std::fs::remove_file(&lock)?;

        // Stale lock pointing to an exited child PID on this host is accepted & cleaned.
        let mut child = std::process::Command::new("/bin/true").spawn()?;
        let dead_pid = child.id();
        let _ = child.wait()?;
        symlink(format!("{host}-{dead_pid}"), &lock)?;
        ensure_idle(&handle)?;
        remove_stale_singleton_files(&handle, Some(dead_pid));
        assert!(!lock.exists() && lock.symlink_metadata().is_err());
        Ok(())
    }
}
