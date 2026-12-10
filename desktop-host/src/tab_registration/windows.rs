use super::{manifest_conflict, read_manifest, FILE_NAME, HOST, ORIGIN};
use crate::cache_paths::DirectoryGuards;
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    ptr,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        },
        System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_32KEY, REG_OPTION_NON_VOLATILE, REG_SZ,
            RRF_RT_REG_SZ,
        },
    },
};

const HOST_EXE: &str = "fingerbox-host.exe";

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PackagedManifest {
    name: String,
    description: String,
    path: String,
    #[serde(rename = "type")]
    transport: String,
    allowed_origins: [String; 1],
}

pub(in crate::profile_windows) fn register() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    if !exe.is_absolute() || exe.file_name() != Some(OsStr::new(HOST_EXE)) {
        return Err(io::Error::other("无法定位安装包内的手动标签管理宿主"));
    }
    let directory = exe
        .parent()
        .ok_or_else(|| io::Error::other("无法定位宿主目录"))?;
    let mut guards = DirectoryGuards::default();
    if !guards.hold(directory)? {
        return Err(io::Error::other("无法打开手动标签管理宿主目录"));
    }
    let _host = open_asset(&exe)?;
    let path = directory.join(FILE_NAME);
    let file = open_asset(&path)?;
    let registration: PackagedManifest = serde_json::from_slice(&read_manifest(&file)?)?;
    // Chromium resolves a Windows relative host path beside the manifest.
    if registration.name != HOST
        || registration.description.trim().is_empty()
        || registration.path != HOST_EXE
        || registration.transport != "stdio"
        || registration.allowed_origins[0] != ORIGIN
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "安装包内的手动标签管理宿主清单无效",
        ));
    }
    register_location(&path)
}

fn open_asset(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle, and info provides writable storage.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.nNumberOfLinks != 1
    {
        return Err(manifest_conflict());
    }
    Ok(file)
}

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns a valid opened key.
        unsafe { RegCloseKey(self.0) };
    }
}

fn register_location(path: &Path) -> io::Result<()> {
    let mut key = ptr::null_mut();
    // SAFETY: this opens or creates only our per-user Chromium host key.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Chromium\\NativeMessagingHosts\\com.fingerbox.manual_tabs"),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_32KEY,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let key = RegistryKey(key);
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let bytes = size_of_val(path.as_slice()) as u32;
    let mut registered = vec![0_u16; path.len()];
    let mut size = bytes;
    // SAFETY: registered has size bytes of writable capacity. Null value name
    // addresses only the default value of the already opened application key.
    match unsafe {
        RegGetValueW(
            key.0,
            ptr::null(),
            ptr::null(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            registered.as_mut_ptr().cast(),
            &mut size,
        )
    } {
        ERROR_SUCCESS if size == bytes && registered == path => return Ok(()),
        ERROR_FILE_NOT_FOUND => (),
        _ => return Err(manifest_conflict()),
    }
    // SAFETY: path is UTF-16, includes its terminating nul, and stays live.
    let status =
        unsafe { RegSetValueExW(key.0, ptr::null(), 0, REG_SZ, path.as_ptr().cast(), bytes) };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(())
}
