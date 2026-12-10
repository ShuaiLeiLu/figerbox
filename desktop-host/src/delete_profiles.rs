#[cfg(windows)]
use crate::{
    cache_paths::{cache_root, open_deletion_file, set_delete_on_close, DirectoryGuards},
    inactive_cache::{open_existing_profile, remove_contents},
};
use crate::{Host, Request, ServiceResponseError};
use fingerbox_host::profile_selection::{receipt, valid_id};
use serde_json::{json, Value};
use std::{collections::HashSet, io};

pub fn run(host: &Host, request: &Request) -> io::Result<Value> {
    run_with_service(host, request, |path, payload| {
        host.service_request(&request.session, path, Some(payload))
    })
}

pub(super) fn run_with_service(
    host: &Host,
    request: &Request,
    service: impl Fn(&str, Value) -> io::Result<Value>,
) -> io::Result<Value> {
    let all = request.method == "emptyRecycleBin";
    let recycle = all || request.method == "deleteRecycledProfiles";
    let mut ids: Vec<String> = serde_json::from_value(request.params["ids"].clone())?;
    if !ids.iter().all(|id| valid_id(id)) {
        return Err(io::Error::other("请选择有效的窗口"));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    if ids.is_empty() && !all {
        return Ok(json!({"ids":[]}));
    }
    let _windows = host.windows.lock().unwrap();
    let plan = service(
        if recycle {
            "/recycle/delete/plan"
        } else {
            "/browser/delete/plan"
        },
        json!({"ids":ids,"all":all}),
    )?;
    let selected = receipt(&plan, (!all).then_some(ids.as_slice()))?;
    if selected.is_empty() {
        return Ok(json!({"ids":[]}));
    }
    if recycle
        && !plan["versions"].as_object().is_some_and(|versions| {
            versions.len() == selected.len()
                && selected
                    .iter()
                    .all(|id| versions.get(id).is_some_and(Value::is_string))
        })
    {
        return Err(io::Error::other(
            "无法确认回收站记录版本，请升级服务端后重试",
        ));
    }
    let configured = plan
        .get("cacheDir")
        .ok_or_else(|| io::Error::other("请升级服务端以确认缓存目录"))?;
    #[cfg(windows)]
    let cleanup = prepare_windows(host, request, configured, &selected)?;
    #[cfg(unix)]
    let cleanup =
        crate::inactive_cache_unix::prepare_delete(&host.data_dir, configured, &selected)?;
    // Keep the exact local directory and snapshot handles until the service
    // confirms which records it actually removed.
    let result = service(
        if recycle {
            "/recycle/delete/commit"
        } else {
            "/browser/delete/commit"
        },
        if recycle {
            json!({"versions":plan["versions"],"all":all})
        } else {
            json!({"ids":selected})
        },
    )
    .map_err(|error| {
        let message = format!("未取得删除回执，请刷新窗口列表确认结果。本机缓存已保留：{error}");
        if let Some(response) = error
            .get_ref()
            .and_then(|source| source.downcast_ref::<ServiceResponseError>())
        {
            return io::Error::other(ServiceResponseError {
                status: response.status,
                message,
            });
        }
        io::Error::other(message)
    })?;
    let deleted = receipt(&result, Some(&selected))?;
    let mut failures = Vec::new();
    for id in &deleted {
        if let Err(e) = cleanup(id) {
            failures.push(e);
        }
    }
    let mut reply = json!({"ids":deleted});
    if let Some(first) = failures.first() {
        reply["cacheWarning"] = json!(format!(
            "{} 个窗口的本机缓存清理未完成：{first}",
            failures.len()
        ));
    }
    Ok(reply)
}

#[cfg(windows)]
fn prepare_windows(
    host: &Host,
    request: &Request,
    configured: &Value,
    selected: &[String],
) -> io::Result<impl Fn(&str) -> io::Result<()>> {
    use std::collections::HashMap;
    let root = cache_root(
        &host.data_dir,
        configured,
        request.params["chosenCacheDir"].as_str(),
    )?;
    let custom = root != host.data_dir.join("BrowserCache");
    let snapshots = host.data_dir.join("LocalCookies");
    let mut guards = DirectoryGuards::default();
    let have_root = guards.hold(&root)?;
    let have_snapshots = guards.hold(&snapshots)?;
    let mut targets = HashMap::new();
    for id in selected {
        let path = root.join(id);
        let directory = if have_root {
            open_existing_profile(&path, custom)?
        } else {
            None
        };
        let snapshot = if have_snapshots {
            open_deletion_file(&snapshots.join(format!("{id}.json")))?
        } else {
            None
        };
        targets.insert(id.clone(), (directory, snapshot));
    }

    Ok(move |id: &str| {
        let _pinned = &guards;
        let (directory, snapshot) = &targets[id];
        if let Some(dir) = directory {
            remove_contents(&root.join(id), dir)?;
        }
        if let Some(file) = snapshot {
            set_delete_on_close(file, true)?;
        }
        Ok(())
    })
}
