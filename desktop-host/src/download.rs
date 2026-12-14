use crate::kernel::{compatible_executable, Entry};
use reqwest::blocking::Client;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(unix)]
mod unix;

pub(crate) struct Archive<'a> {
    url: &'a str,
    digest: &'a str,
    pub(crate) bytes: u64,
    exact_size: bool,
}

pub(crate) fn archive_for_platform(entry: &Entry) -> Option<Archive<'_>> {
    let (platform, url, bytes, exact_size) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") | ("windows", "aarch64") => (
            "win32",
            entry.url.as_str(),
            u64::from(entry.size_mb) * 1048576,
            false,
        ),
        ("linux", "x86_64") => {
            let archive = entry.unix_archives.get("linux-x86_64")?;
            ("linux", archive.url.as_str(), archive.bytes, true)
        }
        ("linux", "aarch64") => {
            let archive = entry.unix_archives.get("linux-aarch64")?;
            ("linux-aarch64", archive.url.as_str(), archive.bytes, true)
        }
        ("macos", "aarch64") => {
            let archive = entry.unix_archives.get("macos-aarch64")?;
            ("darwin", archive.url.as_str(), archive.bytes, true)
        }
        _ => return None,
    };
    let digest = entry.sha256.get(platform)?.as_str();
    (url.starts_with("https://")
        && bytes > 0
        && digest.len() == 64
        && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
    .then_some(Archive {
        url,
        digest,
        bytes,
        exact_size,
    })
}

pub(crate) fn unpack(file: impl Read + Seek, stage: &Path, max_unpacked: u64) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(file)?;
    let mut remaining = max_unpacked;
    for i in 0..archive.len() {
        let item = archive.by_index(i)?;
        remaining = remaining
            .checked_sub(item.size())
            .ok_or_else(|| io::Error::other("压缩包解压后超过大小限制"))?;
        let relative = item
            .enclosed_name()
            .ok_or_else(|| io::Error::other("内核压缩包包含非法路径"))?;
        if relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || relative.to_string_lossy().contains(':')
            || item.is_symlink()
        {
            return Err(io::Error::other("内核压缩包包含非法条目"));
        }
        let target = stage.join(relative);
        if item.is_dir() {
            fs::create_dir_all(target)?;
            continue;
        }
        fs::create_dir_all(
            target
                .parent()
                .ok_or_else(|| io::Error::other("缺少父目录"))?,
        )?;
        let mut out = fs::File::create_new(target)?;
        let size = item.size();
        if io::copy(&mut item.take(size.saturating_add(1)), &mut out)? != size {
            return Err(io::Error::other("解压数据不完整"));
        }
    }
    Ok(())
}

pub fn install(entry: &Entry, root: &Path, mut report: impl FnMut(u8)) -> io::Result<PathBuf> {
    let dest = root.join(&entry.major);
    if let Some(path) = compatible_executable(&dest, 4) {
        return Ok(path);
    }
    let archive = archive_for_platform(entry)
        .ok_or_else(|| io::Error::other("此平台暂未提供该版本的已校验内核包"))?;
    let expected = archive.digest;
    fs::create_dir_all(root)?;
    // A crashed host releases the OS lock. A second desktop process may use
    // the same cache, so do not remove its staging directory or archive.
    let _lock = crate::kernel::lock_version(root, &entry.major)?;
    if let Some(path) = compatible_executable(&dest, 4) {
        return Ok(path);
    }
    let stage = new_install_stage(root, &entry.major)?;
    // Scope resumable bytes to the exact trusted release. A different version
    // or an unfinished extraction can never appear in the installed inventory.
    let partial = root.join(format!(".{}-{}.part", entry.major, expected));
    if fs::symlink_metadata(&partial).is_ok_and(|m| !m.file_type().is_file()) {
        return Err(io::Error::other("内核下载缓存路径无效"));
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&partial)?;
    let client = Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(io::Error::other)?;
    if archive.exact_size && file.metadata()?.len() > archive.bytes {
        file.set_len(0)?;
    }
    if file.metadata()?.len() == 0 || !matches_digest(&mut file, expected)? {
        file.seek(io::SeekFrom::End(0))?;
        fetch_archive(
            &client,
            archive.url,
            &mut file,
            archive.bytes,
            archive.exact_size,
            &mut report,
        )?;
        if !matches_digest(&mut file, expected)? {
            drop(file);
            fs::remove_file(&partial)?;
            return Err(io::Error::other("内核 SHA-256 校验失败，请重新下载"));
        }
    }
    if archive.exact_size && file.metadata()?.len() != archive.bytes {
        return Err(io::Error::other("内核安装包大小与发行记录不符"));
    }
    report(90);
    let extracted = stage.path().join("kernel");
    let path = extract_verified(file, stage.path(), &extracted, expected)?;
    if let Some(existing) = compatible_executable(&dest, 4) {
        return Ok(existing);
    }
    let installed = publish_verified(&dest, &entry.major, &extracted, &path)?;
    let _ = fs::remove_file(partial);
    Ok(installed)
}

fn new_install_stage(root: &Path, major: &str) -> io::Result<tempfile::TempDir> {
    let prefix = format!(".install-{major}-");
    for item in fs::read_dir(root)? {
        let item = item?;
        if item.file_name().to_string_lossy().starts_with(&prefix) && item.file_type()?.is_dir() {
            fs::remove_dir_all(item.path())?;
        }
    }
    tempfile::Builder::new().prefix(&prefix).tempdir_in(root)
}

fn publish_verified(
    dest: &Path,
    major: &str,
    extracted: &Path,
    path: &Path,
) -> io::Result<PathBuf> {
    let relative = path.strip_prefix(extracted).map_err(io::Error::other)?;
    // Leave an incomplete pre-existing tree in place until the replacement
    // archive has passed every check. Keep a backup if publication fails.
    let backup = dest.with_file_name(format!(".previous-{major}"));
    let moved_previous = dest.is_dir();
    if moved_previous {
        if backup.exists() {
            return Err(io::Error::other(
                "检测到先前的内核备份，请检查内核目录后重试",
            ));
        }
        #[cfg(target_os = "macos")]
        let previous_had_executable = crate::kernel::executable(dest, 4).is_some();
        #[cfg(target_os = "macos")]
        if previous_had_executable {
            crate::remove_kernel::check_macos_files(dest)?;
        }
        fs::rename(dest, &backup)?;
        #[cfg(target_os = "macos")]
        if previous_had_executable {
            if let Err(error) = crate::remove_kernel::check_macos_files(&backup) {
                fs::rename(&backup, dest)?;
                return Err(error);
            }
        }
    }
    if let Err(error) = fs::rename(extracted, dest) {
        if moved_previous && !dest.exists() {
            fs::rename(&backup, dest)?;
        }
        return Err(error);
    }
    if moved_previous {
        let _ = fs::remove_dir_all(backup);
    }
    Ok(dest.join(relative))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn install_bundled(
    entry: &Entry,
    input: &Path,
    root: &Path,
    mut report: impl FnMut(u8),
) -> io::Result<PathBuf> {
    use crate::profile_paths_unix::{child, directory};
    use std::os::unix::fs::MetadataExt;

    let dest = root.join(&entry.major);
    let ready = || {
        if fs::symlink_metadata(&dest).is_ok_and(|meta| meta.is_dir()) {
            unix::checked_executable(&dest).ok()
        } else {
            None
        }
    };
    if let Some(path) = ready() {
        return Ok(path);
    }
    let archive = archive_for_platform(entry)
        .filter(|archive| archive.exact_size)
        .ok_or_else(|| io::Error::other("此平台暂未提供该版本的已校验内核包"))?;
    fs::create_dir_all(root)?;
    let _lock = crate::kernel::lock_version(root, &entry.major)?;
    if let Some(path) = ready() {
        return Ok(path);
    }

    let invalid = || io::Error::other("随包内核安装包与发行记录不符");
    let parent = directory(input.parent().ok_or_else(invalid)?, false)?;
    let input_file = child(
        &parent,
        input.file_name().ok_or_else(invalid)?,
        libc::O_NONBLOCK,
    )?;
    let metadata = input_file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() != archive.bytes {
        return Err(invalid());
    }
    // The cleanup and publication steps only operate on the user cache.
    if input.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(io::Error::other("随包内核安装包须位于内核缓存目录之外"));
    }

    report(10);
    let stage = new_install_stage(root, &entry.major)?;
    #[cfg(target_os = "linux")]
    let mut file = {
        // tar reads the private file we verify, even if the app is updated
        // while its original resources are being read.
        let mut snapshot = tempfile::tempfile_in(stage.path())?;
        if io::copy(
            &mut input_file.take(archive.bytes.saturating_add(1)),
            &mut snapshot,
        )? != archive.bytes
        {
            return Err(invalid());
        }
        snapshot
    };
    // The macOS extractor already verifies the private named image it mounts.
    #[cfg(target_os = "macos")]
    let mut file = input_file;
    if !matches_digest(&mut file, archive.digest)? {
        return Err(invalid());
    }
    report(90);
    let extracted = stage.path().join("kernel");
    let path = extract_verified(file, stage.path(), &extracted, archive.digest)?;
    if let Some(existing) = ready() {
        return Ok(existing);
    }
    publish_verified(&dest, &entry.major, &extracted, &path)
}

fn extract_verified(
    mut file: fs::File,
    stage: &Path,
    target: &Path,
    digest: &str,
) -> io::Result<PathBuf> {
    file.rewind()?;
    fs::create_dir(target)?;
    #[cfg(unix)]
    return unix::unpack(file, stage, target, digest);
    #[cfg(not(unix))]
    {
        let _ = (stage, digest);
        #[cfg(windows)]
        unpack(file, target, 4 * 1024 * 1024 * 1024)?;
        crate::kernel::executable(target, 4)
            .ok_or_else(|| io::Error::other("内核压缩包缺少浏览器程序"))
    }
}

#[cfg(unix)]
pub(crate) fn stage_offline(entry: &Entry, input: &Path, root: &Path) -> io::Result<()> {
    let archive = archive_for_platform(entry)
        .ok_or_else(|| io::Error::other("此平台暂未提供该版本的已校验内核包"))?;
    let mut file = fs::File::open(input)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.len() != archive.bytes
        || !matches_digest(&mut file, archive.digest)?
    {
        return Err(io::Error::other("离线内核安装包与发行记录不符"));
    }
    fs::create_dir_all(root)?;
    let dest = root.join(&entry.major);
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(io::Error::other("离线内核暂存目录已存在"));
    }
    let stage = tempfile::Builder::new()
        .prefix(".offline-kernel-")
        .tempdir_in(root)?;
    let extracted = stage.path().join("kernel");
    extract_verified(file, stage.path(), &extracted, archive.digest)?;
    fs::rename(extracted, dest)?;
    Ok(())
}

fn matches_digest(file: &mut fs::File, expected: &str) -> io::Result<bool> {
    file.rewind()?;
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected))
}

fn fetch_archive(
    client: &Client,
    url: &str,
    file: &mut fs::File,
    estimate: u64,
    exact_size: bool,
    report: &mut impl FnMut(u8),
) -> io::Result<()> {
    let mut buf = vec![0; 128 * 1024];
    let mut last_percent = 0;
    for attempt in 0..5 {
        let mut offset = file.stream_position()?;
        let mut req = client
            .get(url)
            .header("User-Agent", "FingerBox")
            .header("Accept-Encoding", "identity");
        if offset > 0 {
            req = req.header("Range", format!("bytes={offset}-"));
        }
        let mut response = match req.send().and_then(|r| r.error_for_status()) {
            Ok(r) => r,
            Err(error)
                if offset > 0
                    && error.status() == Some(reqwest::StatusCode::RANGE_NOT_SATISFIABLE) =>
            {
                file.rewind()?;
                file.set_len(0)?;
                continue;
            }
            Err(error) if attempt < 4 && !error.status().is_some_and(|s| s.is_client_error()) => {
                std::thread::sleep(Duration::from_millis(250 << attempt));
                continue;
            }
            Err(error) => {
                return Err(io::Error::other(format!(
                    "无法取得内核安装包，请检查网络后重试：{}",
                    error.without_url()
                )))
            }
        };
        let expected_end = if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            let range = response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes "))
                .and_then(|v| v.split_once('/'));
            let (span, total) =
                range.ok_or_else(|| io::Error::other("内核断点响应缺少字节范围"))?;
            let (start, end) = span
                .split_once('-')
                .ok_or_else(|| io::Error::other("内核断点范围无效"))?;
            let total = total.parse::<u64>().map_err(io::Error::other)?;
            if start.parse::<u64>().ok() != Some(offset)
                || total.checked_sub(1) != end.parse::<u64>().ok()
                || total <= offset
            {
                return Err(io::Error::other("内核断点响应位置不匹配"));
            }
            Some(total)
        } else if response.status() == reqwest::StatusCode::OK {
            file.rewind()?;
            file.set_len(0)?;
            offset = 0;
            response.content_length()
        } else {
            return Err(io::Error::other(format!(
                "内核下载 HTTP {}",
                response.status()
            )));
        };
        if exact_size && expected_end.is_some_and(|end| end != estimate) {
            return Err(io::Error::other("内核服务器返回的文件大小与发行记录不符"));
        }
        let total = expected_end.unwrap_or(estimate).max(1);
        loop {
            match response.read(&mut buf) {
                Ok(0)
                    if expected_end
                        .map_or(!exact_size || offset == estimate, |end| offset == end) =>
                {
                    return Ok(())
                }
                Ok(0) => break,
                Ok(n) => {
                    if exact_size && offset.saturating_add(n as u64) > estimate {
                        return Err(io::Error::other("收到的内核安装包超过发行记录大小"));
                    }
                    file.write_all(&buf[..n])?;
                    offset += n as u64;
                    let percent = (offset.saturating_mul(85) / total).min(85) as u8;
                    if last_percent != percent {
                        report(percent);
                        last_percent = percent;
                    }
                }
                Err(error) if attempt == 4 => {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("内核传输多次中断，请检查网络后重试：{error}"),
                    ))
                }
                Err(_) => break,
            }
        }
        std::thread::sleep(Duration::from_millis(250 << attempt));
    }
    Err(io::Error::other("内核下载中断，请检查网络并重试"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn verified_partial_survives_restart_and_is_published_without_network() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        writer.start_file(
            "nested/chrome.exe",
            zip::write::SimpleFileOptions::default(),
        )?;
        writer.write_all(b"test fixture")?;
        let archive = writer.finish()?.into_inner();
        let digest = format!("{:x}", Sha256::digest(&archive));
        let partial = root.path().join(format!(".148-{digest}.part"));
        fs::write(&partial, archive)?;
        let abandoned = root.path().join(".install-148-interrupted");
        fs::create_dir(&abandoned)?;
        fs::write(abandoned.join("chrome.exe"), b"unfinished")?;
        let entry = Entry {
            major: "148".into(),
            version: "148.0.7778.215".into(),
            size_mb: 1,
            url: "https://127.0.0.1:1/unreachable".into(),
            sha256: [("win32".into(), digest)].into(),
            unix_archives: Default::default(),
        };
        let installed = install(&entry, root.path(), |_| {})?;
        assert_eq!(fs::read(installed)?, b"test fixture");
        assert!(!partial.exists());
        assert!(!abandoned.exists());
        Ok(())
    }

    #[test]
    fn interrupted_download_resumes_or_restarts_if_range_is_ignored() -> io::Result<()> {
        for honors_range in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let url = format!("http://{}", listener.local_addr()?);
            let server = std::thread::spawn(move || -> io::Result<()> {
                for attempt in 0..2 {
                    let (mut socket, _) = listener.accept()?;
                    let mut lines = Vec::new();
                    for line in BufReader::new(&socket).lines() {
                        let line = line?;
                        if line.is_empty() {
                            break;
                        }
                        lines.push(line);
                    }
                    if attempt == 1 {
                        assert!(lines
                            .iter()
                            .any(|s| s.eq_ignore_ascii_case("range: bytes=3-")));
                    }
                    let response = match (attempt,honors_range) {
                        (0,_) => "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc",
                        (_,true) => "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\nConnection: close\r\n\r\ndef",
                        (_,false) => "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef",
                    };
                    socket.write_all(response.as_bytes())?;
                }
                Ok(())
            });
            let mut file = tempfile::tempfile()?;
            let client = Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .map_err(io::Error::other)?;
            fetch_archive(&client, &url, &mut file, 6, true, &mut |_| {})?;
            server.join().unwrap()?;
            file.rewind()?;
            let mut content = String::new();
            file.read_to_string(&mut content)?;
            assert_eq!(content, "abcdef");
        }
        Ok(())
    }
}
