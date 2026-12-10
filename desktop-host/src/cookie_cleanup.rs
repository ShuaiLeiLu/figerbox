#[cfg(windows)]
use super::cache_paths::{cache_root, open_deletion_file, set_delete_on_close, DirectoryGuards};
#[cfg(unix)]
use super::cookie_cleanup_unix::Plan;
use super::{Host, Request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io};
#[cfg(windows)]
use std::{
    fs::File,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

#[derive(Deserialize)]
struct Receipt {
    ids: Vec<String>,
    count: usize,
}

fn confirmed(value: Value, requested: &[String]) -> io::Result<Vec<String>> {
    let receipt: Receipt = serde_json::from_value(value).map_err(io::Error::other)?;
    let mut remaining: HashSet<_> = requested.iter().map(String::as_str).collect();
    if receipt.count != receipt.ids.len()
        || receipt.ids.iter().any(|id| !remaining.remove(id.as_str()))
    {
        return Err(io::Error::other("服务端返回的窗口清单异常"));
    }
    Ok(receipt.ids)
}

// Keep directory handles open without delete sharing while referring to their
// children by name. Open each component itself, never its reparse target.
#[cfg(windows)]
#[derive(Default)]
struct Plan {
    directories: DirectoryGuards,
    targets: Vec<(String, File)>,
}

#[cfg(windows)]
impl Plan {
    fn target(&mut self, id: &str, dir: &Path, name: &str) -> io::Result<()> {
        if !self.directories.hold(dir)? {
            return Ok(());
        }
        let Some(file) = open_deletion_file(&dir.join(name))? else {
            return Ok(());
        };
        self.targets.push((id.to_owned(), file));
        Ok(())
    }

    fn collect(data: &Path, root: &Path, ids: &[String]) -> io::Result<Self> {
        let mut plan = Self::default();
        for parent in [data, root] {
            if !parent.is_absolute()
                || !matches!(parent.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::UNC(_, _)))
                || parent
                    .components()
                    .any(|c| matches!(c, Component::ParentDir))
            {
                return Err(io::Error::other("请重新选择有效的绝对缓存路径"));
            }
        }
        for id in ids {
            let dir = root.join(id);
            if plan.directories.hold(&dir)? {
                let default = dir.join("Default");
                if root != data.join("BrowserCache") {
                    let marker = std::fs::symlink_metadata(dir.join("Local State"))?;
                    if !marker.is_file()
                        || marker.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                        || !plan.directories.hold(&default)?
                    {
                        return Err(io::Error::other("无法确认自定义缓存目录中的窗口资料"));
                    }
                }
                for folder in [&default, &default.join("Network")] {
                    for name in ["Cookies", "Cookies-journal", "Cookies-wal", "Cookies-shm"] {
                        plan.target(id, folder, name)?;
                    }
                }
                plan.target(id, &dir, ".fingerbox_cookie_hash")?;
            }
            plan.target(id, &data.join("LocalCookies"), &format!("{id}.json"))?;
        }
        Ok(plan)
    }

    fn remove(self, ids: &[String]) -> io::Result<()> {
        let allowed: HashSet<_> = ids.iter().collect();
        let mut marked: Vec<&File> = Vec::new();
        for (id, file) in &self.targets {
            if allowed.contains(id) {
                if let Err(error) = set_delete_on_close(file, true) {
                    let mut rollback_failed = false;
                    for previous in marked.into_iter().rev() {
                        rollback_failed |= set_delete_on_close(previous, false).is_err();
                    }
                    if rollback_failed {
                        return Err(io::Error::other(format!(
                            "部分文件的删除标记未能撤销：{error}"
                        )));
                    }
                    return Err(error);
                }
                marked.push(file);
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn before_launch(
    data: &Path,
    root: &Path,
    id: &str,
    fresh: bool,
    cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
) -> io::Result<()> {
    if !cleanup.enabled() {
        return Ok(());
    }
    let ids = [id.to_owned()];
    let dir = root.join(id);
    let custom = root != data.join("BrowserCache");
    if custom && !fresh {
        let marker = std::fs::symlink_metadata(dir.join("Local State"))?;
        if !marker.is_file() || marker.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("无法确认自定义缓存目录中的窗口资料"));
        }
    }
    let mut plan = if cleanup.cookies && !fresh {
        Plan::collect(data, root, &ids)?
    } else {
        Plan::default()
    };
    if cleanup.cookies && fresh {
        plan.target(id, &data.join("LocalCookies"), &format!("{id}.json"))?;
    }
    if cleanup.history && !fresh {
        for name in ["History", "History-journal", "History-wal", "History-shm"] {
            plan.target(id, &dir.join("Default"), name)?;
        }
    }
    plan.remove(&ids)?;
    if cleanup.cache && !fresh {
        crate::inactive_cache::keep_extension_data(&dir, true, custom)?;
    }
    Ok(())
}

pub(super) fn run(host: &Host, request: &Request) -> io::Result<Value> {
    let ids: Vec<String> =
        serde_json::from_value(request.params["ids"].clone()).map_err(io::Error::other)?;
    if ids.is_empty()
        || ids.iter().any(|id| {
            id.is_empty()
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
    {
        return Err(io::Error::other("请选择有效的窗口"));
    }
    let plan = host.service_request(
        &request.session,
        "/browser/cookies/clear-plan",
        Some(json!({"ids":ids})),
    )?;
    let configured = plan.get("cacheDir").cloned();
    let selected = confirmed(plan, &ids)?;
    if selected.is_empty() {
        return Ok(json!({"ids":[],"count":0}));
    }
    let configured = match configured {
        Some(value) => value,
        None => {
            let settings = host.settings(&request.session, None)?;
            let path = settings["cacheDir"]
                .as_str()
                .ok_or_else(|| io::Error::other("请升级服务端以确认缓存目录"))?;
            if path.is_empty() {
                Value::Null
            } else {
                Value::String(path.to_owned())
            }
        }
    };
    #[cfg(windows)]
    let root = cache_root(
        &host.data_dir,
        &configured,
        request.params["chosenCacheDir"].as_str(),
    )?;
    #[cfg(unix)]
    let root = crate::profile_paths_unix::cache_root(&host.data_dir, &configured)?;
    let files = Plan::collect(&host.data_dir, &root, &selected)?;
    let applied = host.service_request(
        &request.session,
        "/browser/cookies/clear-batch",
        Some(json!({"ids":selected})),
    )?;
    let ids = confirmed(applied, &selected)?;
    files.remove(&ids).map_err(|e| {
        io::Error::other(format!(
            "服务端已处理，本机清理未完成，可关闭窗口后重试：{e}"
        ))
    })?;
    Ok(json!({"ids":ids,"count":ids.len()}))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_an_explicit_default_uses_the_user_cache() -> io::Result<()> {
        let data = tempfile::tempdir()?;
        assert_eq!(
            cache_root(data.path(), &Value::Null, None)?,
            data.path().join("BrowserCache")
        );
        for path in [
            "/home/user/windows",
            "relative",
            r"C:\cache\..\elsewhere",
            r"\\?\GLOBALROOT\Device",
        ] {
            assert!(cache_root(data.path(), &json!(path), None).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_network_root_must_match_the_native_picker_without_probing_the_share() {
        let data = Path::new(r"C:\example");
        let unc = r"\\host.invalid\share\profiles";
        assert!(cache_root(data, &json!(unc), None).is_err());
        assert!(cache_root(data, &json!(unc), Some(r"C:\different")).is_err());
        assert!(cache_root(data, &json!("//host.invalid/share/profiles"), None).is_err());
        assert_eq!(
            cache_root(data, &json!(unc), Some(unc)).unwrap(),
            Path::new(unc)
        );
    }

    #[test]
    fn a_failed_delete_mark_is_rolled_back_before_handles_close() -> io::Result<()> {
        let data = tempfile::tempdir()?;
        let first = data.path().join("first");
        let second = data.path().join("second");
        fs::write(&first, b"first")?;
        fs::write(&second, b"second")?;
        let mut plan = Plan::default();
        plan.target("one", data.path(), "first")?;
        // This handle deliberately lacks DELETE access, so the second Win32 call fails.
        plan.targets.push(("one".into(), File::open(&second)?));
        assert!(plan.remove(&["one".into()]).is_err());
        assert_eq!(fs::read(&first)?, b"first");
        assert_eq!(fs::read(&second)?, b"second");
        Ok(())
    }

    #[test]
    fn locked_file_aborts_preparation_and_retry_removes_only_confirmed_files() -> io::Result<()> {
        let data = tempfile::tempdir()?;
        let root = data.path().join("BrowserCache");
        let snapshots = data.path().join("LocalCookies");
        fs::create_dir(&snapshots)?;
        let ids = vec!["one".to_string(), "two".to_string()];
        for id in &ids {
            let dir = root.join(id).join("Default");
            fs::create_dir_all(dir.join("Network"))?;
            fs::write(dir.join("Network/Cookies"), b"fixture")?;
            fs::write(dir.join("Network/Cookies-wal"), b"fixture")?;
            fs::write(dir.join("Bookmarks"), b"keep")?;
            fs::write(snapshots.join(format!("{id}.json")), b"fixture")?;
            fs::write(snapshots.join(format!("{id}.backup.json")), b"keep")?;
        }
        let held = File::open(root.join("two/Default/Network/Cookies"))?;
        assert!(Plan::collect(data.path(), &root, &ids).is_err());
        assert!(root.join("one/Default/Network/Cookies").is_file());
        drop(held);
        Plan::collect(data.path(), &root, &ids)?.remove(&ids[..1])?;
        assert!(!root.join("one/Default/Network/Cookies").exists());
        assert!(!root.join("one/Default/Network/Cookies-wal").exists());
        assert!(!snapshots.join("one.json").exists());
        assert!(root.join("two/Default/Network/Cookies").is_file());
        assert!(snapshots.join("two.json").is_file());
        assert!(snapshots.join("one.backup.json").is_file());
        assert!(root.join("one/Default/Bookmarks").is_file());
        Plan::collect(data.path(), &root, &ids[..1])?.remove(&ids[..1])?;
        Ok(())
    }
}
