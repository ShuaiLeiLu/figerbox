#[cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{self, Read},
};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(super) use unix::register;
#[cfg(windows)]
pub(super) use windows::register;

const HOST: &str = "com.fingerbox.manual_tabs";
const FILE_NAME: &str = "com.fingerbox.manual_tabs.json";
const ORIGIN: &str = "chrome-extension://inlbophljggohmpdjjaljbbppohlmfkl/";
const MAX_MANIFEST_BYTES: u64 = 32 * 1024;

#[cfg(unix)]
fn manifest() -> io::Result<Vec<u8>> {
    let exe = std::env::current_exe()?;
    if !exe.is_absolute() {
        return Err(io::Error::other("无法定位手动标签管理宿主"));
    }
    let data = serde_json::to_vec(&json!({
        "name": HOST,
        "description": "FingerBox manual tab controls",
        "path": exe.to_str().ok_or_else(|| io::Error::other("宿主路径须可表示为 UTF-8"))?,
        "type": "stdio",
        "allowed_origins": [ORIGIN],
    }))?;
    if data.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(io::Error::other("手动标签管理宿主路径过长"));
    }
    Ok(data)
}

fn read_manifest(file: &File) -> io::Result<Vec<u8>> {
    let mut saved = Vec::new();
    file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut saved)?;
    if saved.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(manifest_conflict());
    }
    Ok(saved)
}

#[cfg(unix)]
fn unchanged(file: File, expected: &[u8]) -> io::Result<bool> {
    let saved = read_manifest(&file)?;
    if saved == expected {
        return Ok(true);
    }
    let prior: Value = serde_json::from_slice(&saved).map_err(|_| manifest_conflict())?;
    if prior.get("name").and_then(Value::as_str) != Some(HOST)
        || prior.get("type").and_then(Value::as_str) != Some("stdio")
        || prior.get("allowed_origins") != Some(&json!([ORIGIN]))
    {
        return Err(manifest_conflict());
    }
    Ok(false)
}

fn manifest_conflict() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "手动标签管理的宿主清单路径已被占用",
    )
}
