use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Grant {
    path: PathBuf,
    version: [u32; 4],
    identity: (u64, u64, u64, i64, i64),
}

fn identity(path: &Path) -> io::Result<(u64, u64, u64, i64, i64)> {
    if !crate::kernel::is_executable(path) {
        return Err(io::Error::other("所选文件不可执行"));
    }
    let m = fs::metadata(path)?;
    Ok((m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec()))
}

// Called only for a file selected in the native picker. Status and launch
// read the stored result and check file identity without executing a probe.
pub(super) fn inspect(path: &Path) -> io::Result<Grant> {
    let stamp = identity(path)?;
    let valid_name = matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some(
            "chrome"
                | "chromium"
                | "chromium-browser"
                | "google-chrome"
                | "google-chrome-stable"
                | "Google Chrome"
                | "Chromium"
        )
    );
    if !valid_name {
        return Err(io::Error::other(
            "请选择 Chromium 或 Google Chrome 的可执行文件",
        ));
    }
    let mut child = Command::new(path)
        .arg("--version")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let until = Instant::now() + Duration::from_secs(4);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("读取所选内核版本超时"));
        }
        thread::sleep(Duration::from_millis(40));
    };
    if !status.success() {
        return Err(io::Error::other("无法读取所选内核的版本"));
    }
    let mut text = String::new();
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("缺少内核版本输出"))?;
    // A wrapper may leave a descendant holding the write end after it exits.
    rustix::fs::fcntl_setfl(&output, rustix::fs::OFlags::NONBLOCK)?;
    output.take(4096).read_to_string(&mut text)?;
    let mut words = text.split_whitespace();
    let version = words
        .find_map(|word| {
            let parts = word
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            <[u32; 4]>::try_from(parts).ok().filter(|v| v[0] > 0)
        })
        .ok_or_else(|| io::Error::other("所选文件未报告有效的 Chromium 版本"))?;
    if stamp != identity(path)? {
        return Err(io::Error::other("所选内核在读取版本时发生变化，请重试"));
    }
    Ok(Grant {
        path: path.to_owned(),
        version,
        identity: stamp,
    })
}

pub(super) fn selected(path: &Path, grant_file: &Path) -> io::Result<(PathBuf, [u32; 4])> {
    let bytes = fs::read(grant_file).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            io::Error::other("请在本机内核设置中选择 Chromium 文件")
        } else {
            err
        }
    })?;
    let grant: Grant = serde_json::from_slice(&bytes)?;
    if grant.path != path || grant.identity != identity(path)? {
        return Err(io::Error::other("内核路径或文件已变更，请在本机重新选择"));
    }
    Ok((grant.path, grant.version))
}

#[cfg(target_os = "macos")]
pub(super) fn bundle_executable(path: &Path) -> io::Result<Option<PathBuf>> {
    if path.extension().is_none_or(|e| e != "app") {
        return Ok(None);
    }
    for name in ["Chromium", "Google Chrome"] {
        let exe = path.join("Contents/MacOS").join(name);
        if crate::kernel::is_executable(&exe) {
            return Ok(Some(exe));
        }
    }
    Err(io::Error::other("应用包中未找到 Chromium 可执行文件"))
}
