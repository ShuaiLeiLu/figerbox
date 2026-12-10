use crate::{
    cache_paths::{cache_root, valid_id, DirectoryGuards},
    Host, Request,
};
use fingerbox_host::profile_windows::{ensure_cache_root, profile_in_use};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::{self, Read, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
};

use crate::profile_snapshot::MAX_REQUEST;

fn read_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut file = match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.nNumberOfLinks != 1
    {
        return Err(io::Error::other("同步文件含有链接或类型异常"));
    }
    if meta.len() > MAX_REQUEST as u64 {
        return Err(io::Error::other("同步文件超过服务端容量限制"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn stage(dir: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn restore(directory: &Path, files: BTreeMap<String, Vec<u8>>) -> io::Result<usize> {
    let mut work = Vec::new();
    for (name, bytes) in files {
        let target = directory.join(name);
        let old = read_file(&target)?
            .map(|data| stage(directory, &data))
            .transpose()?;
        work.push((target, old, stage(directory, &bytes)?));
    }
    let count = work.len();
    let mut applied: Vec<(PathBuf, Option<NamedTempFile>)> = Vec::new();
    for (path, old, new) in work {
        if let Err(error) = new.persist(&path) {
            for (target, backup) in applied.into_iter().rev() {
                if let Some(backup) = backup {
                    if let Err(err) = backup.persist(&target) {
                        let (_, saved) = err.file.keep().map_err(|e| e.error)?;
                        return Err(io::Error::other(format!(
                            "恢复中断，原文件副本位于 {}",
                            saved.display()
                        )));
                    }
                } else {
                    std::fs::remove_file(target)?;
                }
            }
            return Err(error.error);
        }
        applied.push((path, old));
    }
    Ok(count)
}

pub(super) fn run(host: &Host, req: &Request) -> io::Result<Value> {
    let id = req.params["id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or_else(|| io::Error::other("窗口 ID 无效"))?;
    let plan = || host.service_request(&req.session, "/sync/profile/plan", Some(json!({"id":id})));
    let authorized = plan()?;
    if authorized["id"].as_str() != Some(id) {
        return Err(io::Error::other("未确认同步窗口"));
    }
    let cache = authorized
        .get("cacheDir")
        .ok_or_else(|| io::Error::other("无法确认缓存路径"))?;
    let root = cache_root(&host.data_dir, cache, req.params["chosenCacheDir"].as_str())?;
    let profile = root.join(id);
    let dir = profile.join("Default");
    let mut guards = DirectoryGuards::default();
    if req.method == "cloudSyncPush" {
        if !guards.hold(&dir)? {
            return Err(io::Error::other("本地尚未产生该窗口的缓存数据"));
        }
        return crate::snapshot_upload::send(host,&req.session,id,|name| read_file(&dir.join(name)));
    }
    if authorized["active"].as_bool() != Some(false) || profile_in_use(&profile) {
        return Err(io::Error::other("请先关闭该窗口再从云端拉取同步数据"));
    }
    let response = host.service_request(
        &req.session,
        "/sync/profile/pull",
        Some(json!({"profileId":id})),
    )?;
    if response.is_null() {
        return Ok(json!({"restored":0}));
    }
    if response["profileId"].as_str() != Some(id) {
        return Err(io::Error::other("云端资料与窗口不匹配"));
    }
    let data = response["dataBase64"]
        .as_str()
        .ok_or_else(|| io::Error::other("同步数据格式异常"))?;
    if data.is_empty() {
        return Ok(json!({"restored":0}));
    }
    let files = crate::profile_snapshot::decode(data)?;
    let confirmation = plan()?;
    if confirmation != authorized || profile_in_use(&profile) {
        return Err(io::Error::other("窗口或缓存配置已变化，请重试"));
    }
    if !files.is_empty() {
        ensure_cache_root(&dir, &mut guards)?;
    }
    let restored = restore(&dir, files)?;
    Ok(json!({"restored":restored,"updatedTime":response["updatedTime"]}))
}
