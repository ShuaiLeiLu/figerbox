use super::{manifest, manifest_conflict, unchanged, FILE_NAME};
use rustix::fs::{self as at, AtFlags, Mode, OFlags};
use std::{
    fs::{File, Metadata},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    sync::atomic::{AtomicU64, Ordering},
};

const REGISTER_DIR: &str = "NativeMessagingHosts";

pub(in crate::profile_unix) fn register(profile: &File) -> io::Result<()> {
    let uid = unsafe { libc::geteuid() };
    verify_owner(&profile.metadata()?, uid)?;
    match at::mkdirat(profile, REGISTER_DIR, Mode::RWXU) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => (),
        Err(error) => return Err(error.into()),
    }
    let dir = File::from(at::openat(
        profile,
        REGISTER_DIR,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    verify_owner(&dir.metadata()?, uid)?;
    let expected = manifest()?;
    match at::openat(
        &dir,
        FILE_NAME,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let file = File::from(fd);
            let metadata = file.metadata()?;
            verify_owner(&metadata, uid)?;
            if !metadata.is_file() || metadata.nlink() != 1 {
                return Err(manifest_conflict());
            }
            if unchanged(file, &expected)? {
                return Ok(());
            }
        }
        Err(rustix::io::Errno::NOENT) => (),
        Err(error) => return Err(error.into()),
    }
    publish(&dir, &expected)
}

fn verify_owner(metadata: &Metadata, uid: libc::uid_t) -> io::Result<()> {
    if metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "手动标签管理的宿主清单目录或文件权限有误",
        ));
    }
    Ok(())
}

fn publish(dir: &File, data: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..64 {
        let name = format!(
            ".manual-tabs-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        );
        let fd = match at::openat(
            dir,
            name.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::EXIST) => continue,
            Err(error) => return Err(error.into()),
        };
        let mut file = File::from(fd);
        let result = (|| -> io::Result<()> {
            file.write_all(data)?;
            file.sync_all()?;
            at::renameat(dir, name.as_str(), dir, FILE_NAME)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = at::unlinkat(dir, name.as_str(), AtFlags::empty());
        }
        return result;
    }
    Err(manifest_conflict())
}
