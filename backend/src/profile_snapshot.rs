use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{collections::BTreeMap, io};

pub const NAMES: [&str; 2] = ["Bookmarks", "Preferences"];
pub const MAX_REQUEST: usize = 32 * 1024 * 1024;

pub fn decode(data: &str) -> io::Result<BTreeMap<String, Vec<u8>>> {
    if data.len() > MAX_REQUEST {
        return Err(io::Error::other("云端同步数据超过容量限制"));
    }
    let bundle: Value = serde_json::from_slice(&STANDARD.decode(data).map_err(io::Error::other)?)?;
    let entries = bundle["files"]
        .as_object()
        .ok_or_else(|| io::Error::other("同步包缺少文件清单"))?;
    let mut files = BTreeMap::new();
    for (name, value) in entries {
        if !NAMES.contains(&name.as_str()) {
            return Err(io::Error::other("同步包包含未支持的文件"));
        }
        let bytes = STANDARD
            .decode(
                value
                    .as_str()
                    .ok_or_else(|| io::Error::other("同步文件缺少内容"))?,
            )
            .map_err(io::Error::other)?;
        if !serde_json::from_slice::<Value>(&bytes)?.is_object() {
            return Err(io::Error::other("同步文件内容无效"));
        }
        files.insert(name.clone(), bytes);
    }
    Ok(files)
}
