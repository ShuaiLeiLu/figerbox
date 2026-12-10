pub use crate::profile_selection::{receipt, valid_id};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetDriveTypeW, SetFileInformationByHandle, DELETE,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};
#[derive(Default)]
pub struct DirectoryGuards(HashMap<PathBuf, File>);
impl DirectoryGuards {
    pub fn hold(&mut self, path: &Path) -> io::Result<bool> {
        if self.0.contains_key(path) {
            return Ok(true);
        }
        if let Some(parent) = path.parent() {
            if !self.hold(parent)? {
                return Ok(false);
            }
        }
        let file = match OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("窗口缓存目录无效或含有目录链接"));
        }
        self.0.insert(path.to_owned(), file);
        Ok(true)
    }
}

pub fn set_delete_on_close(file: &File, delete: bool) -> io::Result<()> {
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: delete };
    // The validated handle and disposition buffer stay live for the Win32 call.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn cache_root(data: &Path, configured: &Value, chosen: Option<&str>) -> io::Result<PathBuf> {
    if configured.is_null() {
        return Ok(data.join("BrowserCache"));
    }
    let raw = configured
        .as_str()
        .ok_or_else(|| io::Error::other("无效的缓存目录配置"))?;
    let path = Path::new(raw);
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(io::Error::other(
            "缓存目录不适用于 Windows，请在本机重新选择并保存目录",
        ));
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(io::Error::other("无法确认 Windows 缓存路径"));
    };
    let needs_choice = match prefix.kind() {
        Prefix::Disk(drive) => {
            let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
            // Query the drive root, never the server-supplied directory.
            !matches!(
                unsafe { GetDriveTypeW(root.as_ptr()) },
                DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK
            )
        }
        Prefix::UNC(_, _) => true,
        _ => return Err(io::Error::other("缓存目录不支持设备路径")),
    };
    if needs_choice && chosen.map(Path::new) != Some(path) {
        return Err(io::Error::other(
            "请在本机系统设置中点击选择目录，确认网络缓存位置后重试",
        ));
    }
    Ok(path.to_owned())
}

pub fn open_deletion_file(path: &Path) -> io::Result<Option<File>> {
    let file = match OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(io::Error::other(format!(
                "文件正在使用或无法清理，请关闭窗口后重试：{e}"
            )))
        }
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.permissions().readonly()
    {
        return Err(io::Error::other("清理目标必须是可删除的普通文件"));
    }
    Ok(Some(file))
}
