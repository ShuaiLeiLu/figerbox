use crate::{
    profile_snapshot::{MAX_REQUEST, NAMES},
    Host,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use std::io;

pub(super) fn send(
    host: &Host,
    session: &str,
    id: &str,
    mut read: impl FnMut(&str) -> io::Result<Option<Vec<u8>>>,
) -> io::Result<Value> {
    let mut files = Map::new();
    for name in NAMES {
        if let Some(bytes) = read(name)? {
            files.insert(name.into(), Value::String(STANDARD.encode(bytes)));
        }
    }
    if files.is_empty() {
        return Err(io::Error::other("本地尚未产生可同步的书签或偏好设置"));
    }
    let data = STANDARD.encode(serde_json::to_vec(&json!({"files":files}))?);
    let body = json!({"profileId":id,"dataBase64":data});
    if serde_json::to_vec(&body)?.len() > MAX_REQUEST {
        return Err(io::Error::other("同步数据超过服务端容量限制"));
    }
    host.service_request(session, "/sync/profile/push", Some(body))
}
