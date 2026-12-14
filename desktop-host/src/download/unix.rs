#[cfg(target_os = "linux")]
use std::io::Read;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) fn unpack(
    file: fs::File,
    stage: &Path,
    target: &Path,
    digest: &str,
) -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    unpack_tar(file, target)?;
    #[cfg(target_os = "macos")]
    unpack_dmg(file, stage, target, digest)?;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "此平台暂未提供内核安装器",
    ));

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let _ = (stage, digest);
        checked_executable(target)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn checked_executable(target: &Path) -> io::Result<PathBuf> {
    let exe = crate::kernel::compatible_executable(target, 4)
        .ok_or_else(|| io::Error::other("内核压缩包缺少与本机兼容的浏览器程序"))?;
    let canonical = exe.canonicalize()?;
    if !canonical.starts_with(target.canonicalize()?) {
        return Err(io::Error::other("内核程序指向安装目录之外"));
    }
    #[cfg(target_os = "linux")]
    check_architecture(fs::File::open(canonical)?)?;
    Ok(exe)
}

#[cfg(target_os = "linux")]
fn unpack_tar(file: fs::File, target: &Path) -> io::Result<()> {
    // Feed the already verified file descriptor to tar to avoid reopening the
    // download cache entry. Linux packages declare the system xz dependency.
    let status = Command::new("/usr/bin/tar")
        .args([
            "--extract",
            "--file=-",
            "--use-compress-program=/usr/bin/xz",
            "--no-same-owner",
            "--no-same-permissions",
            "--directory",
        ])
        .arg(target)
        .env_remove("TAR_OPTIONS")
        .env_remove("XZ_OPT")
        .env_remove("XZ_DEFAULTS")
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(io::Error::other(
            "无法解压 Linux 内核，请检查 xz-utils 与可用磁盘空间",
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn check_architecture(mut file: fs::File) -> io::Result<()> {
    let mut header = [0; 20];
    file.read_exact(&mut header)?;
    // ELF64, little endian, EM_X86_64 (62) or EM_AARCH64 (183).
    let (expected_machine, label) = match std::env::consts::ARCH {
        "x86_64" => ([62, 0], "Linux x64"),
        "aarch64" => ([183, 0], "Linux ARM64"),
        arch => {
            return Err(io::Error::other(format!(
                "当前 Linux 架构 {arch} 不支持内核检查"
            )))
        }
    };
    if &header[..6] != b"\x7fELF\x02\x01" || header[18..20] != expected_machine {
        return Err(io::Error::other(format!("内核程序架构与 {label} 不匹配")));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn unpack_dmg(mut file: fs::File, stage: &Path, target: &Path, digest: &str) -> io::Result<()> {
    use std::io::Write;
    // hdiutil needs a named image. Verify its private staging copy after
    // writing it so the bytes attached are covered by the pinned digest.
    let image = stage.join("kernel.dmg");
    let mut snapshot = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&image)?;
    io::copy(&mut file, &mut snapshot)?;
    snapshot.flush()?;
    if !super::matches_digest(&mut snapshot, digest)? {
        return Err(io::Error::other("内核镜像 SHA-256 校验失败"));
    }
    drop(snapshot);
    let mount = tempfile::Builder::new()
        .prefix("fingerbox-kernel-mount-")
        .tempdir()?;
    let status = Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(mount.path())
        .arg(&image)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    let mut mounted = MountedImage {
        directory: mount,
        attached: true,
    };
    if !status.success() {
        return Err(io::Error::other("无法打开 macOS 内核磁盘镜像"));
    }
    let mut apps = Vec::new();
    for item in fs::read_dir(mounted.directory.path())? {
        let item = item?;
        if item.file_type()?.is_dir() && item.path().extension().is_some_and(|ext| ext == "app") {
            apps.push(item.path());
        }
    }
    let [app] = apps.as_slice() else {
        return Err(io::Error::other("内核磁盘镜像缺少唯一的应用包"));
    };
    let name = app
        .file_name()
        .ok_or_else(|| io::Error::other("内核应用包名称无效"))?;
    let status = Command::new("/usr/bin/ditto")
        .arg(app)
        .arg(target.join(name))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(io::Error::other("无法复制 macOS 内核应用包"));
    }
    mounted.unmount()
}

#[cfg(target_os = "macos")]
struct MountedImage {
    directory: tempfile::TempDir,
    attached: bool,
}

#[cfg(target_os = "macos")]
impl MountedImage {
    fn unmount(&mut self) -> io::Result<()> {
        if !self.attached {
            return Ok(());
        }
        let status = Command::new("/usr/bin/hdiutil")
            .arg("detach")
            .arg(self.directory.path())
            .arg("-force")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other("未能卸载内核磁盘镜像"));
        }
        self.attached = false;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl Drop for MountedImage {
    fn drop(&mut self) {
        let _ = self.unmount();
    }
}
