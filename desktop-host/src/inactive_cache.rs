use crate::cache_inventory::inventory;
use crate::{
    cache_paths::{
        cache_root, open_deletion_file, receipt, set_delete_on_close, valid_id, DirectoryGuards,
    },
    Host, Request,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

fn is_plain(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && if directory { m.is_dir() } else { m.is_file() }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn open_profile_directory(
    path: &Path,
    custom: bool,
    cutoff: Option<SystemTime>,
) -> io::Result<Option<fs::File>> {
    // Pin this exact directory and deny rename until the final delete mark.
    let dir = match OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(dir) => dir,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let meta = dir.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Ok(None);
    }
    if let Some(cutoff) = cutoff {
        if meta.modified()? >= cutoff {
            return Ok(None);
        }
    }
    if custom
        && !(is_plain(&path.join("Default"), true)? && is_plain(&path.join("Local State"), false)?)
    {
        return Ok(None);
    }
    Ok(Some(dir))
}

pub(super) fn remove_contents(path: &Path, dir: &fs::File) -> io::Result<()> {
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    // Keep the Chromium identity markers until the other children are gone.
    entries.sort_by_key(|e| match e.file_name().to_str() {
        Some("Local State") => 2,
        Some("Default") => 1,
        _ => 0,
    });
    for entry in entries {
        remove_entry(&entry.path())?;
    }
    set_delete_on_close(dir, true)
}

fn remove_entry(child: &Path) -> io::Result<()> {
    if fs::symlink_metadata(child)?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        // remove_dir_all removes a directory link without traversing its target.
        fs::remove_dir_all(child)
    } else {
        fs::remove_file(child)
    }
}

pub(super) fn open_existing_profile(path: &Path, custom: bool) -> io::Result<Option<fs::File>> {
    match fs::symlink_metadata(path) {
        Ok(_) => open_profile_directory(path, custom, None)?
            .map(Some)
            .ok_or_else(|| io::Error::other("无法确认窗口缓存目录，已停止删除")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) fn keep_extension_data(path: &Path, has_default: bool, custom: bool) -> io::Result<()> {
    const KEEP: [&str; 6] = [
        "Extensions",
        "Preferences",
        "Secure Preferences",
        "Local Extension Settings",
        "Sync Extension Settings",
        "Managed Extension Settings",
    ];
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.eq_ignore_ascii_case("Default")
            || (custom && name.eq_ignore_ascii_case("Local State"))
        {
            continue;
        }
        remove_entry(&entry.path())?;
    }
    if has_default {
        for entry in fs::read_dir(path.join("Default"))? {
            let entry = entry?;
            let name = entry.file_name();
            if !KEEP
                .iter()
                .any(|keep| name.to_string_lossy().eq_ignore_ascii_case(keep))
            {
                remove_entry(&entry.path())?;
            }
        }
    }
    if custom {
        // Discard the old state while retaining the empty Chromium marker
        // required to recognize this custom profile on a later cleanup.
        let mut state = tempfile::NamedTempFile::new_in(path)?;
        state.write_all(b"{}")?;
        state.persist(path.join("Local State"))?;
    }
    Ok(())
}

pub fn clear_selected(host: &Host, request: &Request) -> io::Result<Value> {
    let mut ids: Vec<String> = serde_json::from_value(request.params["ids"].clone())?;
    let keep: bool = serde_json::from_value(request.params["exceptExtensions"].clone())?;
    if !ids.iter().all(|id| valid_id(id)) {
        return Err(io::Error::other("请选择有效的窗口"));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    if ids.is_empty() {
        return Ok(json!({"ids":[]}));
    }
    let plan = |ids: &[String]| {
        host.service_request(
            &request.session,
            "/cache/clear/plan",
            Some(json!({"ids":ids})),
        )
    };
    let first = plan(&ids)?;
    let selected = receipt(&first, Some(&ids))?;
    if selected.is_empty() {
        return Ok(json!({"ids":[]}));
    }
    let configured = first
        .get("cacheDir")
        .ok_or_else(|| io::Error::other("请升级服务端以确认缓存目录"))?;
    let root = cache_root(
        &host.data_dir,
        configured,
        request.params["chosenCacheDir"].as_str(),
    )?;
    let custom = root != host.data_dir.join("BrowserCache");
    let mut guards = DirectoryGuards::default();
    if !guards.hold(&root)? {
        return Ok(json!({"ids":[]}));
    }
    let snapshots = host.data_dir.join("LocalCookies");
    let mut targets = Vec::new();
    for id in &selected {
        let path = root.join(id);
        let Some(dir) = open_existing_profile(&path, custom)? else {
            continue;
        };
        let default = if keep {
            open_existing_profile(&path.join("Default"), false)?
        } else {
            None
        };
        let snapshot = if !keep && guards.hold(&snapshots)? {
            open_deletion_file(&snapshots.join(format!("{id}.json")))?
        } else {
            None
        };
        targets.push((id, path, dir, default, snapshot));
    }
    if targets.is_empty() {
        return Ok(json!({"ids":[]}));
    }
    let final_plan = plan(&selected)?;
    if final_plan.get("cacheDir") != Some(configured) {
        return Err(io::Error::other("缓存目录已变更，请重试"));
    }
    let closed: HashSet<_> = receipt(&final_plan, Some(&selected))?.into_iter().collect();
    let mut cleared = Vec::new();
    for (id, path, dir, default, snapshot) in targets {
        if !closed.contains(id) {
            continue;
        }
        let result = if keep {
            keep_extension_data(&path, default.is_some(), custom)
        } else {
            remove_contents(&path, &dir).and_then(|()| match snapshot {
                Some(file) => set_delete_on_close(&file, true),
                None => Ok(()),
            })
        };
        result.map_err(|e| {
            io::Error::other(format!(
                "已清理 {} 个窗口，当前目录可能仅部分清理，请关闭窗口后重试：{e}",
                cleared.len()
            ))
        })?;
        cleared.push(id);
    }
    Ok(json!({"ids":cleared}))
}

pub fn run(host: &Host, request: &Request) -> io::Result<Value> {
    let cutoff = if request.method == "autoCleanOldCache" {
        let Some(age) = request.params["days"]
            .as_u64()
            .filter(|days| *days > 0)
            .and_then(|days| days.checked_mul(86_400))
            .and_then(|secs| SystemTime::now().checked_sub(Duration::from_secs(secs)))
        else {
            return Ok(json!({"cleared": 0}));
        };
        Some(age)
    } else {
        None
    };
    let (root, closed) = inventory(host, request, |configured| {
        cache_root(
            &host.data_dir,
            configured,
            request.params["chosenCacheDir"].as_str(),
        )
    })?;
    let mut guards = DirectoryGuards::default();
    let mut cleared = 0;
    if !closed.is_empty() && guards.hold(&root)? {
        let custom = root != host.data_dir.join("BrowserCache");
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.to_str().is_some_and(|id| closed.contains(id)) && entry.file_type()?.is_dir() {
                let path = entry.path();
                let result =
                    open_profile_directory(&path, custom, cutoff).and_then(|handle| match handle {
                        Some(dir) => remove_contents(&path, &dir).map(|()| true),
                        None => Ok(false),
                    });
                match result {
                    Ok(true) => cleared += 1,
                    Ok(false) => (),
                    Err(e) => {
                        return Err(io::Error::other(format!(
                        "已清理 {cleared} 个目录，当前目录可能仅部分清理，请关闭窗口后重试：{e}"
                    )))
                    }
                }
            }
        }
    }
    Ok(json!({"cleared":cleared}))
}
