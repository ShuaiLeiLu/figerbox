use super::{confirmed_status, ProfileProcess};
#[cfg(unix)]
use crate::process_identity_unix::ProcessIdentity;
use crate::{launch_journal, Host};
#[cfg(windows)]
use fingerbox_host::profile_windows::ProcessIdentity;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, io, path::PathBuf};

#[derive(Deserialize, Serialize)]
struct Receipt {
    seq: i64,
    process: ProcessIdentity,
}

pub(super) fn root() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base =
        env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"));
    #[cfg(target_os = "linux")]
    let base = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")));
    let base = base
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("找不到当前系统用户的本机状态目录"))?;
    Ok(base.join("FingerBox").join("launch-receipts"))
}

fn namespace(host: &Host, scope: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(host.backend.as_bytes());
    hash.update([0]);
    hash.update(scope.as_bytes());
    format!("{:x}", hash.finalize())
}

pub(super) fn save(
    host: &Host,
    scope: &str,
    id: &str,
    launch_id: &str,
    seq: i64,
    process: &ProfileProcess,
) -> io::Result<String> {
    let namespace = namespace(host, scope);
    let receipt = Receipt {
        seq,
        process: process.identity()?,
    };
    launch_journal::write(&root()?, &namespace, id, launch_id, &receipt)?;
    Ok(namespace)
}

pub(super) fn remove(namespace: &str, id: &str, launch_id: &str) -> io::Result<()> {
    launch_journal::remove(&root()?, namespace, id, launch_id)
}

pub(super) fn confirm_old_exit(
    host: &Host,
    session: &str,
    id: &str,
    status: &Value,
) -> io::Result<bool> {
    if status["id"].as_str() != Some(id) {
        return Err(io::Error::other("服务端返回了不同的窗口 ID"));
    }
    let (Some(scope), Some(launch_id)) = (
        status["receiptScope"].as_str(),
        status["activeLaunchId"].as_str(),
    ) else {
        return Ok(false);
    };
    let namespace = namespace(host, scope);
    let Some(receipt) = launch_journal::read::<Receipt>(&root()?, &namespace, id, launch_id)?
    else {
        return Ok(false);
    };
    if !receipt.process.original_exited()? {
        return Err(io::Error::other(
            "上次打开的浏览器仍在本机运行，请先关闭该浏览器窗口",
        ));
    }
    let response = host.service_request(session, "/browser/event/closed", Some(json!({
        "id":id,"seq":receipt.seq,"pid":receipt.process.pid(),"launchId":launch_id,"confirmClosed":true
    })))?;
    let closed = confirmed_status(id, &response)?;
    if !closed {
        return Ok(false);
    }
    if let Err(error) = remove(&namespace, id, launch_id) {
        eprintln!("无法移除已处理的本机窗口关闭回执：{error}");
    }
    Ok(true)
}
