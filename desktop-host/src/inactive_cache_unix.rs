use crate::{
    profile_paths_unix::{
        cache_root, child, directory, ensure_idle, existing_profile_root, resolve_profile_root,
    },
    Host, Request,
};
use fingerbox_host::profile_selection::{receipt, valid_id};
use rustix::fs::{self as at, AtFlags, Dir, FileType, Mode, OFlags};
use serde_json::{json, Value};
use std::{
    collections::{hash_map::Entry, HashMap, HashSet},
    ffi::{CStr, OsStr, OsString},
    fs::File,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

fn optional<T>(value: io::Result<T>) -> io::Result<Option<T>> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn names(dir: &File) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name: &CStr = entry.file_name();
        if !matches!(name.to_bytes(), b"." | b"..") {
            names.push(OsStr::from_bytes(name.to_bytes()).to_owned());
        }
    }
    Ok(names)
}

fn same_entry(parent: &File, name: &OsStr, opened: &File) -> io::Result<()> {
    let stat = at::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let meta = opened.metadata()?;
    if stat.st_dev as u64 != meta.dev() || stat.st_ino as u64 != meta.ino() {
        return Err(io::Error::other("目录内容已变化，请重新清理"));
    }
    #[cfg(target_os = "linux")]
    if meta.is_dir() && mount_id(parent)? != mount_id(opened)? {
        return Err(io::Error::other("缓存中含有独立挂载目录，已停止清理"));
    }
    Ok(())
}

// A Linux bind mount can have the same device number as its parent.
#[cfg(target_os = "linux")]
fn mount_id(file: &File) -> io::Result<u64> {
    use std::os::fd::AsRawFd;
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()))?;
    info.lines()
        .find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
        .ok_or_else(|| io::Error::other("无法确认缓存目录的挂载位置"))
}

fn remove_entry(parent: &File, name: &OsStr, device: u64) -> io::Result<()> {
    let stat = at::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if stat.st_dev as u64 != device {
        return Err(io::Error::other("缓存中含有其他挂载卷"));
    }
    if FileType::from_raw_mode(stat.st_mode) == FileType::Directory {
        let dir = child(parent, name, libc::O_DIRECTORY)?;
        same_entry(parent, name, &dir)?;
        if dir.metadata()?.dev() != device {
            return Err(io::Error::other("缓存卷已变化"));
        }
        for entry in names(&dir)? {
            remove_entry(&dir, &entry, device)?;
        }
        same_entry(parent, name, &dir)?;
        at::unlinkat(parent, name, AtFlags::REMOVEDIR)?;
    } else {
        // unlinkat removes a link itself without traversing its target.
        at::unlinkat(parent, name, AtFlags::empty())?;
    }
    Ok(())
}

fn reset_state(dir: &File) -> io::Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let (tmp, fd) = loop {
        let tmp = format!(
            ".fingerbox-state-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        );
        match at::openat(
            dir,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(fd) => break (tmp, fd),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(err) => return Err(err.into()),
        }
    };
    let mut file = File::from(fd);
    let result = (|| -> io::Result<()> {
        file.write_all(b"{}")?;
        file.sync_all()?;
        at::renameat(dir, tmp.as_str(), dir, "Local State")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = at::unlinkat(dir, tmp.as_str(), AtFlags::empty());
    }
    result
}

struct Target {
    id: String,
    profile: File,
    default: Option<File>,
    snapshot: Option<File>,
}

impl Target {
    fn clear(
        &self,
        root: &File,
        snapshots: Option<&File>,
        keep: bool,
        custom: bool,
    ) -> io::Result<()> {
        same_entry(root, OsStr::new(&self.id), &self.profile)?;
        ensure_idle(&self.profile)?;
        let device = self.profile.metadata()?.dev();
        if let Some(default) = &self.default {
            same_entry(&self.profile, OsStr::new("Default"), default)?;
            if default.metadata()?.dev() != device {
                return Err(io::Error::other("Default 位于其他挂载卷"));
            }
        }
        let mut entries = names(&self.profile)?;
        // Leave the profile identity markers in place while clearing other
        // entries so a failed cleanup can recognize the directory on retry.
        entries.sort_by_key(|name| match name.to_str() {
            Some("Local State") => 2,
            Some("Default") => 1,
            _ => 0,
        });
        for name in entries {
            if keep && (name == "Default" || custom && name == "Local State") {
                continue;
            }
            remove_entry(&self.profile, &name, device)?;
        }
        if keep {
            if let Some(default) = &self.default {
                for name in names(default)? {
                    if !matches!(
                        name.to_str(),
                        Some(
                            "Extensions"
                                | "Preferences"
                                | "Secure Preferences"
                                | "Local Extension Settings"
                                | "Sync Extension Settings"
                                | "Managed Extension Settings"
                        )
                    ) {
                        remove_entry(default, &name, device)?;
                    }
                }
            }
            if custom {
                reset_state(&self.profile)?;
            }
        } else {
            if let (Some(dir), Some(file)) = (snapshots, &self.snapshot) {
                let name = format!("{}.json", self.id);
                same_entry(dir, OsStr::new(&name), file)?;
                at::unlinkat(dir, name.as_str(), AtFlags::empty())?;
            }
            same_entry(root, OsStr::new(&self.id), &self.profile)?;
            at::unlinkat(root, self.id.as_str(), AtFlags::REMOVEDIR)?;
        }
        Ok(())
    }
}

fn prepare_profile(root: &File, profile: &File, custom: bool) -> io::Result<Option<File>> {
    profile
        .try_lock()
        .map_err(|_| io::Error::other("窗口资料正在使用或无法锁定"))?;
    ensure_idle(&profile)?;
    if profile.metadata()?.dev() != root.metadata()?.dev() {
        return Err(io::Error::other("窗口目录位于其他挂载卷"));
    }
    let default = optional(child(&profile, OsStr::new("Default"), libc::O_DIRECTORY))?;
    if custom
        && (default.is_none()
            || !child(&profile, OsStr::new("Local State"), libc::O_NONBLOCK)?
                .metadata()?
                .is_file())
    {
        return Err(io::Error::other("无法确认自定义缓存中的窗口资料"));
    }
    Ok(default)
}
fn prepare_snapshot(snapshots: Option<&File>, id: &str) -> io::Result<Option<File>> {
    let snapshot = match snapshots {
        Some(dir) => optional(child(
            dir,
            OsStr::new(&format!("{id}.json")),
            libc::O_NONBLOCK,
        ))?,
        None => None,
    };
    if let Some(file) = &snapshot {
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("本地快照文件类型异常"));
        }
    }
    Ok(snapshot)
}

struct LocatedTarget {
    path: PathBuf,
    root: Arc<File>,
    target: Target,
}

impl LocatedTarget {
    fn clear(
        &self,
        data: &Path,
        configured: &Path,
        snapshots: Option<&File>,
        keep: bool,
    ) -> io::Result<()> {
        if existing_profile_root(data, configured, &self.target.id)? != self.path {
            return Err(io::Error::other("窗口资料位置已变化，请重新清理"));
        }
        let actual = directory(&self.path, false)?.metadata()?;
        let pinned = self.root.metadata()?;
        if actual.dev() != pinned.dev() || actual.ino() != pinned.ino() {
            return Err(io::Error::other("缓存目录已变化，请重新清理"));
        }
        let requires_markers =
            self.path.as_path() != configured || self.path != data.join("BrowserCache");
        self.target
            .clear(&self.root, snapshots, keep, requires_markers)
    }
}

fn locate_profile(
    data: &Path,
    configured: &Path,
    id: &str,
    opened_roots: &mut HashMap<PathBuf, Option<Arc<File>>>,
) -> io::Result<Option<(PathBuf, Arc<File>, File)>> {
    let (path, legacy) = resolve_profile_root(data, configured, id)?;
    let root = match opened_roots.entry(path.clone()) {
        Entry::Occupied(entry) => entry.get().clone(),
        Entry::Vacant(entry) => {
            let root = optional(directory(entry.key(), false))?.map(Arc::new);
            entry.insert(root.clone());
            root
        }
    };
    let Some(root) = root else {
        if legacy.is_some() {
            return Err(io::Error::other("历史窗口资料已移动，请重新清理"));
        }
        return Ok(None);
    };
    let profile = if let Some(legacy) = legacy {
        legacy.open_existing(&root, id)?
    } else if let Some(profile) = optional(child(&root, OsStr::new(id), libc::O_DIRECTORY))? {
        profile
    } else {
        return Ok(None);
    };
    same_entry(&root, OsStr::new(id), &profile)?;
    Ok(Some((path, root, profile)))
}

// Preflight pins the directories and files seen before the database commit.
// Newly created paths and unacknowledged records must survive cleanup.
pub(super) fn prepare_delete(
    data: &Path,
    configured: &Value,
    ids: &[String],
) -> io::Result<impl Fn(&str) -> io::Result<()>> {
    let configured = cache_root(data, configured)?;
    let snapshots = optional(directory(&data.join("LocalCookies"), false))?;
    let mut roots = HashMap::new();
    let mut profiles = HashMap::new();
    let mut snapshot_only = HashMap::new();
    for id in ids {
        let snapshot = prepare_snapshot(snapshots.as_ref(), id)?;
        if let Some((path, root, profile)) = locate_profile(data, &configured, id, &mut roots)? {
            let default = prepare_profile(&root, &profile, path != data.join("BrowserCache"))?;
            profiles.insert(
                id.clone(),
                LocatedTarget {
                    path,
                    root,
                    target: Target {
                        id: id.clone(),
                        profile,
                        default,
                        snapshot,
                    },
                },
            );
        } else if let Some(snapshot) = snapshot {
            snapshot_only.insert(id.clone(), snapshot);
        }
    }
    let data = data.to_owned();
    Ok(move |id: &str| {
        if let Some(target) = profiles.get(id) {
            return target.clear(&data, &configured, snapshots.as_ref(), false);
        }
        if let (Some(parent), Some(file)) = (snapshots.as_ref(), snapshot_only.get(id)) {
            let name = format!("{id}.json");
            same_entry(parent, OsStr::new(&name), file)?;
            at::unlinkat(parent, name.as_str(), AtFlags::empty())?;
        }
        Ok(())
    })
}

pub(super) fn clear_selected(host: &Host, req: &Request) -> io::Result<Value> {
    let mut ids: Vec<String> = serde_json::from_value(req.params["ids"].clone())?;
    let keep: bool = serde_json::from_value(req.params["exceptExtensions"].clone())?;
    if ids.iter().any(|id| !valid_id(id)) {
        return Err(io::Error::other("窗口 ID 无效"));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    if ids.is_empty() {
        return Ok(json!({"ids":[]}));
    }
    Ok(json!({"ids":clear(host,req,&ids,keep,None,None)?}))
}

fn clear(
    host: &Host,
    req: &Request,
    ids: &[String],
    keep: bool,
    inventory_root: Option<&std::path::Path>,
    cutoff: Option<std::time::SystemTime>,
) -> io::Result<Vec<String>> {
    let plan = |ids: &[String]| {
        host.service_request(&req.session, "/cache/clear/plan", Some(json!({"ids":ids})))
    };
    let first = plan(ids)?;
    let selected = receipt(&first, Some(ids))?;
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let configured = first
        .get("cacheDir")
        .ok_or_else(|| io::Error::other("未确认窗口缓存目录"))?;
    let path = cache_root(&host.data_dir, configured)?;
    if inventory_root.is_some_and(|root| root != path) {
        return Err(io::Error::other("缓存目录已变更，请重试"));
    }
    let snapshots = if keep || inventory_root.is_some() {
        None
    } else {
        optional(directory(&host.data_dir.join("LocalCookies"), false))?
    };
    let mut roots = HashMap::new();
    let mut targets = Vec::new();
    for id in &selected {
        let Some((root_path, root, profile)) =
            locate_profile(&host.data_dir, &path, id, &mut roots)?
        else {
            continue;
        };
        if let Some(before) = cutoff {
            if profile.metadata()?.modified()? >= before {
                continue;
            }
        }
        let default = prepare_profile(
            &root,
            &profile,
            root_path != host.data_dir.join("BrowserCache"),
        )?;
        let snapshot = prepare_snapshot(snapshots.as_ref(), id)?;
        targets.push(LocatedTarget {
            path: root_path,
            root,
            target: Target {
                id: id.clone(),
                profile,
                default,
                snapshot,
            },
        });
    }
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let last = plan(&selected)?;
    if last.get("cacheDir") != Some(configured) {
        return Err(io::Error::other("缓存目录已变更，请重试"));
    }
    let allowed: HashSet<_> = receipt(&last, Some(&selected))?.into_iter().collect();
    let mut cleared = Vec::new();
    for t in targets {
        if let Some(before) = cutoff {
            if t.target.profile.metadata()?.modified()? >= before {
                continue;
            }
        }
        if allowed.contains(&t.target.id) {
            t.clear(&host.data_dir, &path, snapshots.as_ref(), keep)
                .map_err(|err| {
                    io::Error::other(format!(
                        "已清理 {} 个窗口，当前窗口可能仅部分清理：{err}",
                        cleared.len()
                    ))
                })?;
            cleared.push(t.target.id);
        }
    }
    Ok(cleared)
}

pub(super) fn clear_inactive(host: &Host, req: &Request) -> io::Result<Value> {
    use std::time::{Duration, SystemTime};
    let cutoff = if req.method == "autoCleanOldCache" {
        let Some(before) = req.params["days"]
            .as_u64()
            .filter(|d| *d > 0)
            .and_then(|d| d.checked_mul(86400))
            .and_then(|secs| SystemTime::now().checked_sub(Duration::from_secs(secs)))
        else {
            return Ok(json!({"cleared":0}));
        };
        Some(before)
    } else {
        None
    };
    let (root, allowed) =
        crate::cache_inventory::inventory(host, req, |cfg| cache_root(&host.data_dir, cfg))?;
    if allowed.is_empty() {
        return Ok(json!({"cleared":0}));
    }
    let legacy = host.data_dir.join("BrowserCache");
    let mut ids = HashSet::new();
    for candidate in std::iter::once(&root).chain((legacy != root).then_some(&legacy)) {
        let Some(dir) = optional(directory(candidate, false))? else {
            continue;
        };
        for entry in Dir::read_from(&dir)? {
            let entry = entry?;
            let Ok(id) = entry.file_name().to_str() else {
                continue;
            };
            if valid_id(id)
                && allowed.contains(id)
                && FileType::from_raw_mode(at::statat(&dir, id, AtFlags::SYMLINK_NOFOLLOW)?.st_mode)
                    == FileType::Directory
            {
                ids.insert(id.to_owned());
            }
        }
    }
    let mut cleared = 0;
    let ids: Vec<_> = ids.into_iter().collect();
    for batch in ids.chunks(64) {
        cleared += clear(host, req, batch, false, Some(&root), cutoff)
            .map_err(|e| io::Error::other(format!("此前批次已清理 {cleared} 个窗口。{e}")))?
            .len();
    }
    Ok(json!({"cleared":cleared}))
}

pub(super) fn keep_for_launch(
    parent: &File,
    profile: &File,
    default: &File,
    id: &str,
    custom: bool,
) -> io::Result<()> {
    let target = Target {
        id: id.to_owned(),
        profile: profile.try_clone()?,
        default: Some(default.try_clone()?),
        snapshot: None,
    };
    target.clear(parent, None, true, custom)
}
