#[cfg(windows)]
use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
};

#[cfg(windows)]
pub(super) fn product_version(path: &Path) -> io::Result<[u32; 4]> {
    let input: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let size = unsafe { GetFileVersionInfoSizeW(input.as_ptr(), ptr::null_mut()) };
    let invalid = || io::Error::other("所选内核缺少有效的 Windows 产品版本信息");
    if size == 0 {
        return Err(invalid());
    }
    let mut buffer = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(input.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) } == 0 {
        return Err(invalid());
    }
    let mut info: *mut c_void = ptr::null_mut();
    let mut len = 0;
    let key = [b'\\' as u16, 0];
    if unsafe { VerQueryValueW(buffer.as_ptr().cast(), key.as_ptr(), &mut info, &mut len) } == 0
        || info.is_null()
        || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
    {
        return Err(invalid());
    }
    let version = unsafe { info.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    if version.dwSignature != 0xFEEF04BD || version.dwProductVersionMS >> 16 == 0 {
        return Err(invalid());
    }
    Ok([
        version.dwProductVersionMS >> 16,
        version.dwProductVersionMS & 0xffff,
        version.dwProductVersionLS >> 16,
        version.dwProductVersionLS & 0xffff,
    ])
}

const NAME: &str = "selected-kernel.json";

pub fn prepare_selection(data_dir: &Path, path: &Path) -> io::Result<tempfile::NamedTempFile> {
    #[cfg(windows)]
    let grant = {
        product_version(path)?;
        path
    };
    #[cfg(unix)]
    let grant = crate::unix_kernel::inspect(path)?;
    fs::create_dir_all(data_dir)?;
    let mut file = tempfile::NamedTempFile::new_in(data_dir)?;
    serde_json::to_writer(&mut file, &grant)?;
    file.flush()?;
    file.as_file().sync_all()?;
    Ok(file)
}

pub fn commit_selection(data_dir: &Path, file: tempfile::NamedTempFile) -> io::Result<()> {
    file.persist(data_dir.join(NAME)).map_err(|err| {
        io::Error::other(format!(
            "服务端已保存内核路径，本机未能保存选择，请重新选择后重试：{}",
            err.error
        ))
    })?;
    Ok(())
}

pub fn selected(data_dir: &Path, configured: Option<&Path>) -> io::Result<(PathBuf, [u32; 4])> {
    let path = configured.filter(|p| p.is_absolute()).ok_or_else(|| {
        io::Error::other("请先安装该环境指定的浏览器内核，或在内核设置中选择本机文件")
    })?;
    #[cfg(unix)]
    return crate::unix_kernel::selected(path, &data_dir.join(NAME));
    #[cfg(windows)]
    {
        let grant: Option<PathBuf> = match fs::read(data_dir.join(NAME)) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if grant.as_deref() != Some(path) {
            return Err(io::Error::other("请在本机内核设置中重新选择自定义内核"));
        }
        Ok((path.to_owned(), product_version(path)?))
    }
}
