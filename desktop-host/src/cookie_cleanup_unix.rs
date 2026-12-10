use crate::profile_paths_unix::{
    child, directory, ensure_idle, existing_profile_root, resolve_profile_root,
};
use std::{
    collections::HashSet,
    ffi::{CString, OsStr},
    fs::File,
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::Arc,
};

struct Target {
    parent: Arc<File>,
    name: CString,
    original: File,
}

fn optional<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn target(parent: &Arc<File>, name: &str, files: &mut Vec<Target>) -> io::Result<()> {
    if let Some(original) = optional(child(parent, OsStr::new(name), libc::O_NONBLOCK))? {
        let meta = original.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(io::Error::other("清理目标含有链接或类型异常"));
        }
        files.push(Target {
            parent: parent.clone(),
            name: CString::new(name)?,
            original,
        });
    }
    Ok(())
}

struct ProfilePlan {
    id: String,
    root: PathBuf,
    profile: Option<File>,
    files: Vec<Target>,
}

pub(super) struct Plan {
    data: PathBuf,
    configured_root: PathBuf,
    entries: Vec<ProfilePlan>,
}

impl Plan {
    pub(super) fn collect(data: &Path, configured_root: &Path, ids: &[String]) -> io::Result<Self> {
        let snapshots = optional(directory(&data.join("LocalCookies"), false))?.map(Arc::new);
        let mut entries = Vec::new();
        for id in ids {
            let (root, legacy) = resolve_profile_root(data, configured_root, id)?;
            let profile = if let Some(legacy) = legacy {
                Some(legacy.open_existing(&directory(&root, false)?, id)?)
            } else {
                optional(directory(&root.join(id), false))?
            };
            let mut files = Vec::new();
            if let Some(dir) = &profile {
                dir.try_lock()
                    .map_err(|_| io::Error::other("窗口资料正在使用或无法锁定"))?;
                ensure_idle(dir)?;
                let default =
                    optional(child(dir, OsStr::new("Default"), libc::O_DIRECTORY))?.map(Arc::new);
                if root != data.join("BrowserCache")
                    && (default.is_none()
                        || !child(dir, OsStr::new("Local State"), libc::O_NONBLOCK)?
                            .metadata()?
                            .is_file())
                {
                    return Err(io::Error::other("无法确认自定义缓存目录中的窗口资料"));
                }
                cookie_files(dir, default, &mut files)?;
            }
            if let Some(dir) = &snapshots {
                target(dir, &format!("{id}.json"), &mut files)?;
            }
            entries.push(ProfilePlan {
                id: id.clone(),
                root,
                profile,
                files,
            });
        }
        Ok(Self {
            data: data.to_owned(),
            configured_root: configured_root.to_owned(),
            entries,
        })
    }

    pub(super) fn remove(self, ids: &[String]) -> io::Result<()> {
        let confirmed: HashSet<_> = ids.iter().collect();
        for ProfilePlan {
            id,
            root,
            profile,
            files,
        } in self.entries
        {
            if !confirmed.contains(&id) {
                continue;
            }
            if existing_profile_root(&self.data, &self.configured_root, &id)? != root {
                return Err(io::Error::other("窗口资料位置已变化，请重新清理"));
            }
            if let Some(dir) = profile.as_ref() {
                let current = directory(&root.join(&id), false)?.metadata()?;
                let original = dir.metadata()?;
                if current.dev() != original.dev() || current.ino() != original.ino() {
                    return Err(io::Error::other("窗口目录已变化，请重新清理"));
                }
            }
            remove_files(profile.as_ref(), files)?;
        }
        Ok(())
    }
}

fn remove_files(profile: Option<&File>, files: Vec<Target>) -> io::Result<()> {
    if let Some(dir) = profile {
        ensure_idle(dir)?;
    }
    for target in files {
        let fd = target.parent.as_raw_fd();
        let mut current = std::mem::MaybeUninit::uninit();
        if unsafe {
            libc::fstatat(
                fd,
                target.name.as_ptr(),
                current.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::NotFound {
                continue;
            }
            return Err(err);
        }
        let current = unsafe { current.assume_init() };
        let original = target.original.metadata()?;
        if current.st_dev as u64 != original.dev() || current.st_ino as u64 != original.ino() {
            return Err(io::Error::other("窗口文件已变化，请重试清理"));
        }
        if unsafe { libc::unlinkat(fd, target.name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn cookie_files(dir: &File, default: Option<Arc<File>>, files: &mut Vec<Target>) -> io::Result<()> {
    if let Some(default) = default {
        let network =
            optional(child(&default, OsStr::new("Network"), libc::O_DIRECTORY))?.map(Arc::new);
        for folder in std::iter::once(default).chain(network) {
            for name in ["Cookies", "Cookies-journal", "Cookies-wal", "Cookies-shm"] {
                target(&folder, name, files)?;
            }
        }
    }
    target(&Arc::new(dir.try_clone()?), ".fingerbox_cookie_hash", files)?;

    Ok(())
}

pub(super) fn before_launch(
    data: &Path,
    root: &Path,
    id: &str,
    fresh: bool,
    preserve_legacy_marker: bool,
    cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
    parent: &File,
    profile: &File,
    default: &File,
) -> io::Result<()> {
    if !cleanup.enabled() {
        return Ok(());
    }
    let requires_markers = preserve_legacy_marker || root != data.join("BrowserCache");
    if requires_markers
        && !fresh
        && !child(profile, OsStr::new("Local State"), libc::O_NONBLOCK)?
            .metadata()?
            .is_file()
    {
        return Err(io::Error::other("无法确认自定义缓存中的窗口资料"));
    }
    let mut files = Vec::new();
    if cleanup.cookies {
        if !fresh {
            cookie_files(profile, Some(Arc::new(default.try_clone()?)), &mut files)?;
        }
        if let Some(dir) = optional(directory(&data.join("LocalCookies"), false))? {
            target(&Arc::new(dir), &format!("{id}.json"), &mut files)?;
        }
    }
    if cleanup.history && !fresh {
        let folder = Arc::new(default.try_clone()?);
        for name in ["History", "History-journal", "History-wal", "History-shm"] {
            target(&folder, name, &mut files)?;
        }
    }
    remove_files(Some(profile), files)?;
    if cleanup.cache && !fresh {
        crate::inactive_cache_unix::keep_for_launch(
            parent,
            profile,
            default,
            id,
            requires_markers,
        )?;
    }
    Ok(())
}
