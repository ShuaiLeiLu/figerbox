use std::{io, path::Path};

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn major_version(version: &str) -> io::Result<&str> {
    let major = version.split('.').next().unwrap_or_default();
    if !(2..=3).contains(&major.len())
        || !major.bytes().all(|b| b.is_ascii_digit())
        || !version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(io::Error::other("无效的内核版本号"));
    }
    Ok(major)
}

#[cfg(windows)]
pub fn remove(root: &Path, version: &str, discovered: Option<&Path>) -> io::Result<()> {
    use std::{
        fs,
        os::windows::fs::{MetadataExt, OpenOptionsExt},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE,
    };
    let major = major_version(version)?;
    if !fs::symlink_metadata(root)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    {
        return Err(io::Error::other("只能删除用户目录中的已下载内核"));
    }
    let _lock = crate::kernel::lock_version(root, major)?;
    let installed = discovered
        .map(Path::to_owned)
        .unwrap_or_else(|| root.join(major));
    if installed.parent() != Some(root) {
        return Err(io::Error::other("无效的已下载内核目录"));
    }
    let retired = root.join(format!(".retiring-{major}"));
    let deleted = root.join(format!(".removed-{major}"));
    if deleted.is_dir() {
        fs::remove_dir_all(&deleted)?;
        if !installed.exists() && !retired.exists() {
            return Ok(());
        }
    }
    if retired.is_dir() && !installed.exists() {
        fs::rename(&retired, &installed)?;
    }
    let meta = fs::symlink_metadata(&installed)
        .map_err(|_| io::Error::other("只能删除用户目录中的已下载内核"))?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("无效的已下载内核目录"));
    }
    crate::kernel::executable(&installed, 4)
        .ok_or_else(|| io::Error::other("目录中没有可识别的内核"))?;
    let images = windows_images(&installed)?;
    check_processes(&images)?;
    // Windows may reject a directory rename even when our own open child
    // handle shares DELETE. Detach first, then check the exact moved image
    // again before committing removal; no new launch can use the old path.
    let moved_images = images
        .iter()
        .map(|p| {
            p.strip_prefix(&installed)
                .map(|relative| retired.join(relative))
                .map_err(io::Error::other)
        })
        .collect::<io::Result<Vec<_>>>()?;
    fs::rename(&installed, &retired)
        .map_err(|e| io::Error::other(format!("未能停用内核，请关闭使用它的窗口后重试：{e}")))?;
    let check = check_processes(&moved_images).and_then(|()| {
        moved_images.iter().try_for_each(|image| {
            fs::OpenOptions::new()
                .access_mode(DELETE)
                .share_mode(FILE_SHARE_DELETE)
                .open(image)
                .map(drop)
        })
    });
    if let Err(error) = check {
        fs::rename(&retired, &installed)?;
        return Err(io::Error::other(format!(
            "内核仍被占用或无删除权限：{error}"
        )));
    }
    fs::rename(&retired, &deleted)?;
    fs::remove_dir_all(deleted)
}

#[cfg(windows)]
fn windows_images(root: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    use std::{fs, os::windows::fs::MetadataExt};
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let mut directories = vec![root.to_owned()];
    let mut images = Vec::new();
    while let Some(dir) = directories.pop() {
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::Error::other("内核目录包含链接，无法确认占用状态"));
            }
            if meta.is_dir() {
                directories.push(path);
            } else if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("dll")
                })
            {
                images.push(path);
            }
        }
    }
    Ok(images)
}

#[cfg(windows)]
fn check_processes(images: &[std::path::PathBuf]) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
        System::RestartManager::{
            RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
        },
    };
    let names: Vec<Vec<u16>> = images
        .iter()
        .map(|image| image.as_os_str().encode_wide().chain(Some(0)).collect())
        .collect();
    let pointers: Vec<_> = names.iter().map(|name| name.as_ptr()).collect();
    let count_files = pointers.len().try_into().map_err(io::Error::other)?;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let mut session = 0;
    // All buffers outlive the Win32 calls. Only query process usage; the host
    // never asks Restart Manager to stop or restart a user's application.
    unsafe {
        let start = RmStartSession(&mut session, 0, key.as_mut_ptr());
        if start != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(start as i32));
        }
        let mut needed = 0;
        let mut count = 0;
        let mut reasons = 0;
        let mut code = RmRegisterResources(
            session,
            count_files,
            pointers.as_ptr(),
            0,
            ptr::null(),
            0,
            ptr::null(),
        );
        if code == ERROR_SUCCESS {
            code = RmGetList(
                session,
                &mut needed,
                &mut count,
                ptr::null_mut(),
                &mut reasons,
            );
        }
        RmEndSession(session);
        if code == ERROR_MORE_DATA || needed != 0 {
            return Err(io::Error::other("内核正在使用，请关闭使用它的窗口后再删除"));
        }
        if code != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn remove(root: &Path, version: &str, discovered: Option<&Path>) -> io::Result<()> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let major = major_version(version)?;
    if !fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return Err(io::Error::other("只能删除用户目录中的已下载内核"));
    }
    let _lock = crate::kernel::lock_version(root, major)?;
    let removed = root.join(format!(".removed-{major}"));
    let resumed = match fs::symlink_metadata(&removed) {
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(&removed)?;
            true
        }
        Ok(_) => return Err(io::Error::other("内核清理目录无效")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    let Some(installed) = discovered else {
        return if resumed {
            Ok(())
        } else {
            Err(io::Error::other("只能删除用户目录中的已下载内核"))
        };
    };
    if installed.parent() != Some(root) || !fs::symlink_metadata(installed)?.is_dir() {
        return Err(io::Error::other("无效的已下载内核目录"));
    }
    let exe = crate::kernel::executable(installed, 4)
        .ok_or_else(|| io::Error::other("目录中没有可识别的内核"))?;
    if !exe.canonicalize()?.starts_with(installed.canonicalize()?) {
        return Err(io::Error::other("内核程序指向安装目录之外"));
    }

    // Linux rejects a write-open on a running ELF image (ETXTBSY) and
    // prevents exec while this handle lives. Cover helper images as well.
    let mut handles = Vec::new();
    let mut dirs = vec![installed.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() && entry.metadata()?.permissions().mode() & 0o111 != 0 {
                let handle = fs::OpenOptions::new()
                    .write(true)
                    .open(entry.path())
                    .map_err(|e| {
                        io::Error::other(format!(
                            "内核正在使用或没有写入权限，请关闭窗口后重试：{e}"
                        ))
                    })?;
                handles.push(handle);
            }
        }
    }
    fs::rename(installed, &removed)?;
    fs::remove_dir_all(removed)
}

#[cfg(target_os = "macos")]
pub fn remove(root: &Path, version: &str, discovered: Option<&Path>) -> io::Result<()> {
    use std::fs;
    let major = major_version(version)?;
    if !fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return Err(io::Error::other("只能删除用户目录中的已下载内核"));
    }
    let _lock = crate::kernel::lock_version(root, major)?;
    let removed = root.join(format!(".removed-{major}"));
    let resumed = match fs::symlink_metadata(&removed) {
        Ok(meta) if meta.is_dir() => {
            check_macos_files(&removed)?;
            fs::remove_dir_all(&removed)?;
            true
        }
        Ok(_) => return Err(io::Error::other("内核清理目录无效")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => return Err(err),
    };
    let Some(installed) = discovered else {
        return if resumed {
            Ok(())
        } else {
            Err(io::Error::other("只能删除用户目录中的已下载内核"))
        };
    };
    if installed.parent() != Some(root) || !fs::symlink_metadata(installed)?.is_dir() {
        return Err(io::Error::other("无效的已下载内核目录"));
    }
    let exe = crate::kernel::executable(installed, 4)
        .ok_or_else(|| io::Error::other("目录中没有可识别的内核"))?;
    if !exe.canonicalize()?.starts_with(installed.canonicalize()?) {
        return Err(io::Error::other("内核程序指向安装目录之外"));
    }
    check_macos_files(installed)?;
    fs::rename(installed, &removed)?;
    // Detaching the published path prevents new launches by that path.
    // Recheck in case another process opened the app in the rename interval.
    if let Err(error) = check_macos_files(&removed) {
        fs::rename(&removed, installed)?;
        return Err(error);
    }
    fs::remove_dir_all(removed)
}

#[cfg(target_os = "macos")]
pub(super) fn check_macos_files(directory: &Path) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let result = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-Fp", "+D"])
        .arg(directory)
        .stdin(Stdio::null())
        .output()?;
    if !result.stdout.is_empty() {
        return Err(io::Error::other("内核正在使用，请关闭使用它的窗口后再删除"));
    }
    // lsof returns 1 for no matches. An inspection error can use the same
    // status and emits diagnostics, so preserve the installed files then.
    if result.status.code() != Some(1) || !result.stderr.is_empty() {
        return Err(io::Error::other("无法确认 macOS 内核文件是否正在使用"));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn remove(_: &Path, _: &str, _: Option<&Path>) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "此平台尚未支持删除本机内核",
    ))
}
