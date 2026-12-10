use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    io::Read,
    path::Path,
};

const MAX_RECORD_BYTES: usize = 4096;
const MAX_SCAN_ENTRIES: usize = 4096;

pub(super) fn write<T: Serialize>(
    root: &Path,
    namespace: &str,
    profile: &str,
    launch_id: &str,
    record: &T,
) -> io::Result<()> {
    let (profile, filename) = record_names(namespace, profile, launch_id)?;
    let bytes = serde_json::to_vec(record)?;
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "启动记录过大"));
    }
    let dir = platform::open(root, namespace, &profile, true)?
        .ok_or_else(|| io::Error::other("无法创建本机启动记录目录"))?;
    dir.write(&filename, &bytes)
}

pub(super) fn read<T: DeserializeOwned>(
    root: &Path,
    namespace: &str,
    profile: &str,
    launch_id: &str,
) -> io::Result<Option<T>> {
    let (profile, filename) = record_names(namespace, profile, launch_id)?;
    let Some(dir) = platform::open(root, namespace, &profile, false)? else {
        return Ok(None);
    };
    let Some(file) = dir.read(&filename)? else {
        return Ok(None);
    };
    Ok(Some(read_record(file)?))
}

pub(super) fn remove(
    root: &Path,
    namespace: &str,
    profile: &str,
    launch_id: &str,
) -> io::Result<()> {
    let (profile, filename) = record_names(namespace, profile, launch_id)?;
    if let Some(dir) = platform::open(root, namespace, &profile, false)? {
        dir.remove(&filename)?;
    }
    Ok(())
}

pub(super) fn list_ids(root: &Path, namespace: &str, key: &str) -> io::Result<Vec<String>> {
    let key = profile_key(namespace, key)?;
    match platform::open(root, namespace, &key, false)? {
        Some(dir) => dir.list_ids(),
        None => Ok(Vec::new()),
    }
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

fn valid_launch_id(launch_id: &str) -> bool {
    launch_id.len() == 36
        && launch_id != "00000000-0000-0000-0000-000000000000"
        && launch_id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                lower_hex(byte)
            }
        })
}

fn profile_key(namespace: &str, profile: &str) -> io::Result<String> {
    if namespace.len() != 64
        || !namespace.bytes().all(lower_hex)
        || profile.len() > 128
        || !fingerbox_host::profile_selection::valid_id(profile)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "启动记录标识无效",
        ));
    }
    // Hash the exact ID so Windows case folding cannot alias two profiles.
    Ok(format!("{:x}", Sha256::digest(profile.as_bytes())))
}

fn record_names(namespace: &str, profile: &str, launch_id: &str) -> io::Result<(String, String)> {
    if !valid_launch_id(launch_id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "启动记录标识无效",
        ));
    }
    Ok((
        profile_key(namespace, profile)?,
        format!("{launch_id}.json"),
    ))
}

fn collect_ids(
    entries: impl Iterator<Item = io::Result<OsString>>,
    mut is_file: impl FnMut(&OsStr) -> io::Result<bool>,
) -> io::Result<Vec<String>> {
    let mut ids = Vec::new();
    for (count, entry) in entries.enumerate() {
        if count >= MAX_SCAN_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "启动记录目录超过枚举上限",
            ));
        }
        let name = entry?;
        if let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".json"))
            .filter(|id| valid_launch_id(id))
        {
            if is_file(&name)? {
                ids.push(id.to_owned());
            }
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

fn read_record<T: DeserializeOwned>(file: File) -> io::Result<T> {
    let mut bytes = Vec::new();
    file.take((MAX_RECORD_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "启动记录过大"));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn if_found<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(unix)]
mod platform {
    use super::{collect_ids, if_found};
    use crate::profile_paths_unix::{child, directory};
    use rustix::fs::{self as at, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags};
    use std::{
        ffi::OsStr,
        fs::File,
        io::{self, Write},
        os::{
            fd::AsRawFd,
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
        path::{Component, Path},
        sync::atomic::{AtomicU64, Ordering},
    };

    static TEMP_ID: AtomicU64 = AtomicU64::new(0);

    pub(super) struct Directory(File);

    pub(super) fn open(
        root: &Path,
        namespace: &str,
        profile: &str,
        create: bool,
    ) -> io::Result<Option<Directory>> {
        if !root.is_absolute() || root.components().any(|c| c == Component::ParentDir) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "本机启动记录目录无效",
            ));
        }
        let parent = root
            .parent()
            .ok_or_else(|| io::Error::other("缺少启动记录父目录"))?;
        let name = root
            .file_name()
            .ok_or_else(|| io::Error::other("缺少启动记录目录名"))?;
        let Some(parent) = if_found(open_parent(parent, create))? else {
            return Ok(None);
        };
        require_local(&parent)?;
        let Some(root) = if_found(directory_at(&parent, name, create))? else {
            return Ok(None);
        };
        private_directory(&root)?;
        require_local(&root)?;
        let Some(namespace) = if_found(directory_at(&root, namespace.as_ref(), create))? else {
            return Ok(None);
        };
        private_directory(&namespace)?;
        let Some(profile) = if_found(directory_at(&namespace, profile.as_ref(), create))? else {
            return Ok(None);
        };
        private_directory(&profile)?;
        if namespace.metadata()?.dev() != root.metadata()?.dev()
            || profile.metadata()?.dev() != root.metadata()?.dev()
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "启动记录目录跨越文件系统",
            ));
        }
        Ok(Some(Directory(profile)))
    }

    fn open_parent(path: &Path, create: bool) -> io::Result<File> {
        match directory(path, false) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                let parent = path.parent().ok_or(error)?;
                let name = path
                    .file_name()
                    .ok_or_else(|| io::Error::other("缺少启动记录父目录名"))?;
                let parent = open_parent(parent, create)?;
                require_local(&parent)?;
                directory_at(&parent, name, true)
            }
            result => result,
        }
    }

    fn directory_at(parent: &File, name: &OsStr, create: bool) -> io::Result<File> {
        match child(parent, name, libc::O_DIRECTORY) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                match at::mkdirat(parent, name, Mode::RWXU) {
                    Ok(()) => sync_directory(parent)?,
                    Err(rustix::io::Errno::EXIST) => (),
                    Err(error) => return Err(error.into()),
                }
                child(parent, name, libc::O_DIRECTORY)
            }
            result => result,
        }
    }

    fn private_directory(dir: &File) -> io::Result<()> {
        let meta = dir.metadata()?;
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "启动记录目录必须仅对当前用户开放",
            ));
        }
        Ok(())
    }

    fn require_local(dir: &File) -> io::Result<()> {
        let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
        if unsafe { libc::fstatfs(dir.as_raw_fd(), info.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let info = unsafe { info.assume_init() };
        #[cfg(target_os = "linux")]
        let local = matches!(
            info.f_type as u32,
            0x0000_EF53
                | 0x9123_683E
                | 0x5846_5342
                | 0x0102_1994
                | 0x794C_7630
                | 0xF2F5_2010
                | 0x2FC1_2FC1
                | 0x3153_464A
                | 0xCA45_1A4E
                | 0x5265_4973
        );
        #[cfg(target_os = "macos")]
        let local = info.f_flags & (libc::MNT_LOCAL as u32) != 0;
        if !local {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "启动记录需要受支持的本机文件系统",
            ));
        }
        Ok(())
    }

    fn sync_directory(dir: &File) -> io::Result<()> {
        match dir.sync_all() {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
                ) =>
            {
                Ok(())
            }
            result => result,
        }
    }

    impl Directory {
        pub(super) fn list_ids(&self) -> io::Result<Vec<String>> {
            let entries = Dir::read_from(&self.0)?.map(|entry| {
                entry
                    .map(|entry| OsStr::from_bytes(entry.file_name().to_bytes()).to_owned())
                    .map_err(io::Error::from)
            });
            collect_ids(entries, |name| {
                let metadata = if_found(
                    at::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from),
                )?;
                Ok(metadata.is_some_and(|meta| {
                    FileType::from_raw_mode(meta.st_mode) == FileType::RegularFile
                }))
            })
        }

        pub(super) fn read(&self, name: &str) -> io::Result<Option<File>> {
            let Some(file) = if_found(child(&self.0, name.as_ref(), libc::O_NONBLOCK))? else {
                return Ok(None);
            };
            let meta = file.metadata()?;
            if !meta.is_file()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.mode() & 0o077 != 0
                || meta.nlink() != 1
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "启动记录必须是当前用户的普通文件",
                ));
            }
            Ok(Some(file))
        }

        pub(super) fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            for _ in 0..64 {
                let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
                let temporary = format!(".launch-{}-{id}.tmp", std::process::id());
                let mut file =
                    match at::openat(&self.0, temporary.as_str(), flags, Mode::RUSR | Mode::WUSR) {
                        Ok(fd) => File::from(fd),
                        Err(rustix::io::Errno::EXIST) => continue,
                        Err(error) => return Err(error.into()),
                    };
                let result = (|| -> io::Result<()> {
                    file.write_all(bytes)?;
                    file.sync_all()?;
                    at::renameat_with(
                        &self.0,
                        temporary.as_str(),
                        &self.0,
                        name,
                        RenameFlags::NOREPLACE,
                    )?;
                    sync_directory(&self.0)
                })();
                if result.is_err() {
                    let _ = at::unlinkat(&self.0, temporary.as_str(), AtFlags::empty());
                }
                return result;
            }
            Err(io::Error::other("无法分配启动记录暂存文件"))
        }

        pub(super) fn remove(&self, name: &str) -> io::Result<()> {
            let Some(file) = self.read(name)? else {
                return Ok(());
            };
            let Some(current) = if_found(
                at::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from),
            )?
            else {
                return Ok(());
            };
            let held = file.metadata()?;
            if (current.st_dev as u64, current.st_ino as u64) != (held.dev(), held.ino()) {
                return Err(io::Error::other("启动记录已变化，请重试"));
            }
            if_found(at::unlinkat(&self.0, name, AtFlags::empty()).map_err(io::Error::from))?;
            sync_directory(&self.0)
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{collect_ids, if_found};
    use fingerbox_host::cache_paths::{set_delete_on_close, valid_id, DirectoryGuards};
    use std::{
        ffi::{c_void, OsStr, OsString},
        fs::{self, File, OpenOptions},
        io::{self, Write},
        os::windows::{
            ffi::{OsStrExt, OsStringExt},
            fs::{MetadataExt, OpenOptionsExt},
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        path::{Component, Path, PathBuf, Prefix},
        ptr,
    };
    use windows_sys::{
        core::GUID,
        Win32::{
            Foundation::LocalFree,
            Security::{
                Authorization::{
                    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                    GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
                },
                EqualSid, GetAce, GetSecurityDescriptorControl, GetTokenInformation,
                IsWellKnownSid, TokenUser, WinBuiltinAdministratorsSid, WinLocalSystemSid,
                ACCESS_ALLOWED_ACE, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSID,
                SECURITY_ATTRIBUTES, SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER,
            },
            Storage::FileSystem::{
                CreateDirectoryW, GetDriveTypeW, GetFileInformationByHandle, MoveFileExW,
                BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
                FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_WRITE_THROUGH, READ_CONTROL,
            },
            System::{
                Threading::{GetCurrentProcess, OpenProcessToken},
                WindowsProgramming::DRIVE_FIXED,
            },
        },
    };

    pub(super) struct Directory {
        path: PathBuf,
        user: UserSid,
        _guards: DirectoryGuards,
    }

    pub(super) fn open(
        root: &Path,
        namespace: &str,
        profile: &str,
        create: bool,
    ) -> io::Result<Option<Directory>> {
        let anchor = local_app_data()?;
        let tail = root.strip_prefix(&anchor).map_err(|_| {
            io::Error::other("启动记录目录必须位于当前 Windows 用户的本地应用数据目录")
        })?;
        let safe = |part| match part {
            Component::Normal(name) => name
                .to_str()
                .is_some_and(|name| name.len() <= 128 && valid_id(name)),
            _ => false,
        };
        if tail.as_os_str().is_empty() || !tail.components().all(safe) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "本机启动记录目录无效",
            ));
        }
        let Some(Component::Prefix(prefix)) = anchor.components().next() else {
            return Err(io::Error::other("无法确认 Windows 应用数据所在卷"));
        };
        let Prefix::Disk(drive) = prefix.kind() else {
            return Err(io::Error::other("启动记录需要本机固定磁盘"));
        };
        let drive_root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
        if !anchor.is_absolute() || unsafe { GetDriveTypeW(drive_root.as_ptr()) } != DRIVE_FIXED {
            return Err(io::Error::other("启动记录需要本机固定磁盘"));
        }
        let mut guards = DirectoryGuards::default();
        if !guards.hold(&anchor)? {
            return Err(io::Error::other("无法打开 Windows 本地应用数据目录"));
        }
        let root_name = tail
            .file_name()
            .ok_or_else(|| io::Error::other("缺少启动记录目录名"))?;
        let user = UserSid::current()?;
        let mut path = anchor;
        let parents = tail.parent().into_iter().flat_map(Path::components);
        let journal = [root_name, OsStr::new(namespace), OsStr::new(profile)];
        for (private, part) in parents
            .map(|part| (false, part.as_os_str()))
            .chain(journal.into_iter().map(|part| (true, part)))
        {
            path.push(part);
            if !guards.hold(&path)? {
                if !create {
                    return Ok(None);
                }
                let result = if private {
                    user.create_directory(&path)
                } else {
                    fs::create_dir(&path)
                };
                match result {
                    Ok(()) => (),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(error) => return Err(error),
                }
                if !guards.hold(&path)? {
                    return Err(io::Error::other("本机启动记录目录已移动"));
                }
            }
            if private {
                let directory = OpenOptions::new()
                    .access_mode(READ_CONTROL)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(&path)?;
                user.validate_access(&directory, true)?;
            }
        }
        Ok(Some(Directory {
            path,
            user,
            _guards: guards,
        }))
    }

    struct LocalMemory(*mut c_void);

    impl Drop for LocalMemory {
        fn drop(&mut self) {
            unsafe { LocalFree(self.0) };
        }
    }

    // GetTokenInformation stores a SID pointer into this aligned buffer. Box
    // keeps that address stable when the captured identity is moved.
    struct UserSid(Box<[usize; 32]>);

    impl UserSid {
        fn current() -> io::Result<Self> {
            let mut token = ptr::null_mut();
            if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let token = unsafe { OwnedHandle::from_raw_handle(token) };
            let mut buffer = Box::new([0usize; 32]);
            let mut size = 0;
            if unsafe {
                GetTokenInformation(
                    token.as_raw_handle(),
                    TokenUser,
                    buffer.as_mut_ptr().cast(),
                    std::mem::size_of_val(&*buffer) as u32,
                    &mut size,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(buffer))
        }

        fn raw(&self) -> PSID {
            unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
        }

        fn create_directory(&self, path: &Path) -> io::Result<()> {
            let mut sid = ptr::null_mut();
            if unsafe { ConvertSidToStringSidW(self.raw(), &mut sid) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let sid_memory = LocalMemory(sid.cast());
            let sid = String::from_utf16_lossy(unsafe { nul_terminated(sid) });
            drop(sid_memory);
            let sddl: Vec<u16> =
                format!("O:{sid}D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{sid})")
                    .encode_utf16()
                    .chain([0])
                    .collect();
            let mut descriptor = ptr::null_mut();
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl.as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            let descriptor = LocalMemory(descriptor);
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: 0,
            };
            if unsafe { CreateDirectoryW(wide(path).as_ptr(), &attributes) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        fn validate_access(&self, file: &File, directory: bool) -> io::Result<()> {
            let invalid = || {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "启动记录必须位于当前用户的专用目录",
                )
            };
            let (mut owner, mut acl, mut descriptor) =
                (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            let status = unsafe {
                GetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                    &mut owner,
                    ptr::null_mut(),
                    &mut acl,
                    ptr::null_mut(),
                    &mut descriptor,
                )
            };
            let descriptor = LocalMemory(descriptor);
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            if owner.is_null()
                || acl.is_null()
                || !self.trusted_sid(owner)
                || (directory && unsafe { EqualSid(owner, self.raw()) } == 0)
            {
                return Err(invalid());
            }
            if directory {
                let (mut control, mut revision) = (0, 0);
                if unsafe {
                    GetSecurityDescriptorControl(descriptor.0, &mut control, &mut revision)
                } == 0
                    || control & SE_DACL_PROTECTED == 0
                {
                    return Err(invalid());
                }
            }
            // GetSecurityInfo lends this checked ACL for the descriptor's lifetime.
            for index in 0..u32::from(unsafe { (*acl).AceCount }) {
                let mut ace = ptr::null_mut();
                if unsafe { GetAce(acl, index, &mut ace) } == 0 || ace.is_null() {
                    return Err(invalid());
                }
                let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
                // The private DACL uses only ACCESS_ALLOWED_ACE_TYPE (0).
                if unsafe { (*ace).Header.AceType } != 0
                    || !self.trusted_sid(unsafe { ptr::addr_of_mut!((*ace).SidStart).cast() })
                {
                    return Err(invalid());
                }
            }
            Ok(())
        }

        fn trusted_sid(&self, sid: PSID) -> bool {
            unsafe {
                EqualSid(sid, self.raw()) != 0
                    || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                    || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            }
        }
    }

    unsafe fn nul_terminated<'a>(path: *const u16) -> &'a [u16] {
        let mut len = 0;
        while unsafe { *path.add(len) } != 0 {
            len += 1;
        }
        unsafe { std::slice::from_raw_parts(path, len) }
    }

    fn local_app_data() -> io::Result<PathBuf> {
        const LOCAL_APP_DATA: GUID = GUID::from_u128(0xf1b32785_6fba_4fcf_9d55_7b8e7f157091);
        #[link(name = "shell32")]
        extern "system" {
            fn SHGetKnownFolderPath(
                id: *const GUID,
                flags: u32,
                token: *mut c_void,
                path: *mut *mut u16,
            ) -> i32;
        }
        #[link(name = "ole32")]
        extern "system" {
            fn CoTaskMemFree(ptr: *mut c_void);
        }
        let mut path = ptr::null_mut();
        // The known-folder API returns a COM-allocated nul-terminated path for the current user.
        let status =
            unsafe { SHGetKnownFolderPath(&LOCAL_APP_DATA, 0, ptr::null_mut(), &mut path) };
        let result = if status >= 0 && !path.is_null() {
            Ok(PathBuf::from(OsString::from_wide(unsafe {
                nul_terminated(path)
            })))
        } else {
            Err(io::Error::other(
                "无法确认当前 Windows 用户的本地应用数据目录",
            ))
        };
        unsafe { CoTaskMemFree(path.cast()) };
        result
    }

    fn validate_file(file: &File) -> io::Result<()> {
        let meta = file.metadata()?;
        let mut identity = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut identity) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || identity.nNumberOfLinks != 1
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "启动记录必须是普通文件",
            ));
        }
        Ok(())
    }

    fn wide(path: &Path) -> Vec<u16> {
        let prefix = if matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        {
            OsStr::new(r"\\?\")
        } else {
            OsStr::new("")
        };
        prefix
            .encode_wide()
            .chain(path.as_os_str().encode_wide())
            .chain([0])
            .collect()
    }

    impl Directory {
        pub(super) fn list_ids(&self) -> io::Result<Vec<String>> {
            let entries =
                fs::read_dir(&self.path)?.map(|entry| entry.map(|entry| entry.file_name()));
            collect_ids(entries, |name| {
                let metadata = if_found(fs::symlink_metadata(self.path.join(name)))?;
                Ok(metadata.is_some_and(|meta| {
                    meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                }))
            })
        }

        pub(super) fn read(&self, name: &str) -> io::Result<Option<File>> {
            let file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.path.join(name));
            let Some(file) = if_found(file)? else {
                return Ok(None);
            };
            validate_file(&file)?;
            self.user.validate_access(&file, false)?;
            Ok(Some(file))
        }

        pub(super) fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
            let mut file = tempfile::Builder::new()
                .prefix(".launch-")
                .tempfile_in(&self.path)?;
            file.write_all(bytes)?;
            file.as_file().sync_all()?;
            self.user.validate_access(file.as_file(), false)?;
            let temporary = file.into_temp_path();
            let source = wide(&temporary);
            let target = wide(&self.path.join(name));
            // Same-directory rename with write-through and without replacing a live record.
            if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(super) fn remove(&self, name: &str) -> io::Result<()> {
            let file = OpenOptions::new()
                .access_mode(DELETE | FILE_READ_ATTRIBUTES | READ_CONTROL)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.path.join(name));
            if let Some(file) = if_found(file)? {
                validate_file(&file)?;
                self.user.validate_access(&file, false)?;
                set_delete_on_close(&file, true)?;
            }
            Ok(())
        }
    }
}
