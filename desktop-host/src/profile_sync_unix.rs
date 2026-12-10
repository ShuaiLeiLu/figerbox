use crate::profile_paths_unix::{
    cache_root, child, directory, ensure_idle, existing_profile_root, resolve_profile_root,
};
use crate::{profile_snapshot::MAX_REQUEST, Host, Request};
use serde_json::{json, Value};
use std::{
    ffi::{CString, OsStr},
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
};

pub(super) fn run(host: &Host, req: &Request) -> io::Result<Value> {
    let id = req.params["id"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
        .ok_or_else(|| io::Error::other("窗口 ID 无效"))?;
    let lookup =
        || host.service_request(&req.session, "/sync/profile/plan", Some(json!({"id":id})));
    let plan = lookup()?;
    if plan["id"].as_str() != Some(id) {
        return Err(io::Error::other("未确认同步窗口"));
    }
    let configured_root = cache_root(
        &host.data_dir,
        plan.get("cacheDir")
            .ok_or_else(|| io::Error::other("无法确认窗口缓存目录"))?,
    )?;
    let (root, legacy) = resolve_profile_root(&host.data_dir, &configured_root, id)?;
    let profile_path = root.join(id);
    let existing = if let Some(legacy) = &legacy {
        Some(legacy.open_existing(&directory(&root, false)?, id)?)
    } else {
        match directory(&profile_path, false) {
            Ok(profile) => Some(profile),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        }
    };
    if req.method == "cloudSyncPull" {
        if plan["active"].as_bool() != Some(false) {
            return Err(io::Error::other("请先关闭该窗口再恢复快照"));
        }
        let result = host.service_request(
            &req.session,
            "/sync/profile/pull",
            Some(json!({"profileId":id})),
        )?;
        if result.is_null() {
            return Ok(json!({"restored":0}));
        }
        if result["profileId"].as_str() != Some(id) {
            return Err(io::Error::other("云端资料与窗口不匹配"));
        }
        let data = result["dataBase64"]
            .as_str()
            .ok_or_else(|| io::Error::other("同步数据格式异常"))?;
        if data.is_empty() {
            return Ok(json!({"restored":0}));
        }
        let files = crate::profile_snapshot::decode(data)?;
        if files.is_empty() {
            return Ok(json!({"restored":0}));
        }
        if lookup()? != plan {
            return Err(io::Error::other("窗口或缓存配置已变化，请重试"));
        }
        if existing_profile_root(&host.data_dir, &configured_root, id)? != root {
            return Err(io::Error::other("窗口资料位置已变化，请重试"));
        }
        let profile = if let Some(opened) = &existing {
            let current = if let Some(legacy) = &legacy {
                legacy.open_existing(&directory(&root, false)?, id)?
            } else {
                directory(&profile_path, false)?
            };
            let saved = opened.metadata()?;
            let actual = current.metadata()?;
            if (saved.dev(), saved.ino()) != (actual.dev(), actual.ino()) {
                return Err(io::Error::other("窗口资料目录已更换，请重试"));
            }
            current
        } else {
            let parent = directory(&root, true)?;
            rustix::fs::mkdirat(
                &parent,
                id,
                rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR | rustix::fs::Mode::XUSR,
            )
            .map_err(|error| {
                if error == rustix::io::Errno::EXIST {
                    io::Error::other("同步期间已创建同一窗口目录，请重试")
                } else {
                    error.into()
                }
            })?;
            child(&parent, OsStr::new(id), libc::O_DIRECTORY)?
        };
        let restored = restore(&profile, files)?;
        return Ok(json!({"restored":restored,"updatedTime":result["updatedTime"]}));
    }
    let profile = existing.ok_or_else(|| io::Error::other("尚未找到本机窗口资料，请先打开窗口"))?;
    let dir = child(&profile, OsStr::new("Default"), libc::O_DIRECTORY)?;
    crate::snapshot_upload::send(host, &req.session, id, |name| {
        let file = match child(&dir, OsStr::new(name), libc::O_NONBLOCK) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(io::Error::other("同步文件含有链接或类型异常"));
        }
        let mut bytes = Vec::new();
        file.take(MAX_REQUEST as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_REQUEST {
            return Err(io::Error::other("同步文件超过服务端容量限制"));
        }
        Ok(Some(bytes))
    })
}

fn rename(from: &File, name: &CString, to: &File, dest: &CString) -> io::Result<()> {
    if unsafe {
        libc::renameat(
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            dest.as_ptr(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn restore(
    profile: &File,
    files: std::collections::BTreeMap<String, Vec<u8>>,
) -> io::Result<usize> {
    if profile.try_lock().is_err() {
        return Err(io::Error::other("资料目录正在同步或无法锁定"));
    }
    ensure_idle(profile)?;
    if unsafe { libc::mkdirat(profile.as_raw_fd(), c"Default".as_ptr(), 0o700) } != 0 {
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::AlreadyExists {
            return Err(err);
        }
    }
    let dir = child(profile, OsStr::new("Default"), libc::O_DIRECTORY)?;
    // Stage both files on the same filesystem. Leave backups available for
    // recovery only if rollback itself fails.
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let staging_name = loop {
        let seq = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = CString::new(format!(".fingerbox-restore-{}-{seq}", std::process::id()))?;
        if unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) } == 0 {
            break name;
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::AlreadyExists {
            return Err(err);
        }
    };
    let staging = child(
        &dir,
        OsStr::from_bytes(staging_name.as_bytes()),
        libc::O_DIRECTORY,
    )?;
    let mut entries = Vec::new();
    let mut preserve = false;
    let result = (|| {
        for (name, bytes) in files {
            let dest = CString::new(name.as_str())?;
            let backup = CString::new(format!("{name}.backup"))?;
            let fd = unsafe {
                libc::openat(
                    staging.as_raw_fd(),
                    dest.as_ptr(),
                    libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY | libc::O_CLOEXEC,
                    0o600 as libc::c_uint,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let mut file = unsafe { File::from_raw_fd(fd) };
            file.write_all(&bytes)?;
            file.sync_all()?;
            let exists = match child(&dir, OsStr::new(&name), libc::O_NONBLOCK) {
                Ok(old) => {
                    let meta = old.metadata()?;
                    if !meta.is_file() || meta.nlink() != 1 {
                        return Err(io::Error::other("同步目标不是独立的普通文件"));
                    }
                    if unsafe {
                        libc::linkat(
                            dir.as_raw_fd(),
                            dest.as_ptr(),
                            staging.as_raw_fd(),
                            backup.as_ptr(),
                            0,
                        )
                    } != 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                    true
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            };
            entries.push((dest, backup, exists));
        }
        ensure_idle(profile)?;
        for (i, (name, _, _)) in entries.iter().enumerate() {
            if let Err(err) = rename(&staging, name, &dir, name) {
                for (target, backup, existed) in entries[..i].iter().rev() {
                    let reverted = if *existed {
                        rename(&staging, backup, &dir, target).is_ok()
                    } else {
                        (unsafe { libc::unlinkat(dir.as_raw_fd(), target.as_ptr(), 0) }) == 0
                    };
                    if !reverted {
                        preserve = true;
                    }
                }
                if preserve {
                    return Err(io::Error::other(format!(
                        "部分文件恢复失败，原文件副本保存在 Default/{}",
                        staging_name.to_string_lossy()
                    )));
                }
                return Err(err);
            }
        }
        Ok(entries.len())
    })();
    if !preserve {
        for name in crate::profile_snapshot::NAMES {
            for part in [name.to_owned(), format!("{name}.backup")] {
                let part = CString::new(part)?;
                unsafe { libc::unlinkat(staging.as_raw_fd(), part.as_ptr(), 0) };
            }
        }
        if unsafe { libc::unlinkat(dir.as_raw_fd(), staging_name.as_ptr(), libc::AT_REMOVEDIR) }
            != 0
            && result.is_ok()
        {
            return Err(io::Error::other("快照已恢复，暂存目录未能清理"));
        }
    }
    result
}
