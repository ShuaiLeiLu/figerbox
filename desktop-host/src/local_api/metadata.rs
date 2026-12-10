use super::windows::{fetch_from_backend, unavailable, Error};
use crate::{native_windows, Host, Request};
use hyper::{HeaderMap, StatusCode};
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::Arc};

const PROFILE_FIELDS: &[&str] = &[
    "id",
    "seq",
    "name",
    "groupId",
    "groupName",
    "tags",
    "remark",
    "createdTime",
    "lastOpenTime",
    "isFavorite",
    "sortNum",
];
const GROUP_FIELDS: &[&str] = &[
    "id",
    "groupName",
    "sortNum",
    "remark",
    "profileCount",
    "createdTime",
    "updatedTime",
];

fn fields(input: &Value, names: &[&str]) -> Map<String, Value> {
    names
        .iter()
        .filter_map(|name| {
            let value = input.get(*name)?;
            if value.is_string() || value.is_boolean() || value.is_number() {
                return Some(((*name).into(), value.clone()));
            }
            None
        })
        .collect()
}

pub(super) fn launch_urls(raw: &str) -> String {
    if raw.trim_start().get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:")) {
        return String::new();
    }
    raw.split([',', '\r', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            if part == "about:blank" {
                return Some(part.to_owned());
            }
            let mut url = fingerbox_host::window_options::user_page_url(part)?;
            url.set_query(None);
            url.set_fragment(None);
            Some(url.to_string())
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn profile_fields(row: &Value) -> Map<String, Value> {
    let mut info = fields(row, PROFILE_FIELDS);
    if let Some(url) = row["url"].as_str() {
        info.insert("url".into(), json!(launch_urls(url)));
    }
    if let Some(platform) = row["platform"].as_str() {
        let platform = if platform.contains("://") || platform.contains(['/', '?', '#', '@']) {
            launch_urls(platform)
        } else {
            platform.to_owned()
        };
        info.insert("platform".into(), json!(platform));
    }
    info
}

fn profile(row: &Value, opened: &HashMap<String, u64>) -> Result<Value, Error> {
    let id = row["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(unavailable)?;
    let mut info = profile_fields(row);
    if let Some(pid) = opened.get(id) {
        info.insert("status".into(), json!(1));
        info.insert("pid".into(), json!(pid));
    } else {
        info.insert("status".into(), json!(0));
    }
    Ok(Value::Object(info))
}

fn list(data: Value, project: impl Fn(&Value) -> Result<Value, Error>) -> Result<Value, Error> {
    let mut metadata = fields(&data, &["page", "pageSize", "totalNum"]);
    let rows = data["list"].as_array().ok_or_else(unavailable)?;
    let rows = rows.iter().map(project).collect::<Result<Vec<_>, _>>()?;
    metadata.insert("list".into(), Value::Array(rows));
    Ok(Value::Object(metadata))
}

fn kernel_status(host: &Host, session: &str) -> Value {
    let data = host.current_status(session);
    let mut info = fields(
        &data,
        &[
            "ready",
            "version",
            "downloading",
            "downloadingMajor",
            "downloadPercent",
            "installedCount",
        ],
    );
    let versions: Vec<_> = data["installedVersions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    info.insert("installedVersions".into(), json!(versions));
    let kernels: Vec<_> = data["kernels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|kernel| {
            fields(
                kernel,
                &[
                    "major",
                    "version",
                    "sizeMb",
                    "downloadable",
                    "installed",
                    "source",
                    "downloading",
                    "downloadFailed",
                    "downloadPercent",
                ],
            )
        })
        .collect();
    info.insert("kernels".into(), json!(kernels));
    Value::Object(info)
}

pub(super) fn read(
    host: &Arc<Host>,
    session: &str,
    auth: &HeaderMap,
    path: &str,
    body: &Value,
) -> Result<Value, Error> {
    if path == "/kernel/status" {
        return Ok(kernel_status(host, session));
    }
    if path == "/browser/list" && body["forCacheCleanup"] == true {
        return Err((StatusCode::BAD_REQUEST, "此接口只提供普通窗口资料".into()));
    }
    let data = fetch_from_backend(host, path, auth, Some(body), "无权读取所请求的资料")?;
    if path == "/group/list" {
        return list(data, |row| Ok(Value::Object(fields(row, GROUP_FIELDS))));
    }
    let request = Request {
        id: String::new(),
        method: "nativeListOpened".into(),
        params: Value::Null,
        session: session.to_owned(),
        logged_in: true,
        cache_grant: String::new(),
    };
    let local = native_windows::invoke(host, &request).map_err(|_| unavailable())?;
    // Project status only onto rows the service has already authorized. The
    // browser detail response must match the exact ID that was requested.
    let opened: HashMap<_, _> = local["windows"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.to_owned(), row["pid"].as_u64()?)))
        .collect();
    if path == "/browser/detail" {
        if !body["id"].is_string() || data["id"] != body["id"] {
            return Err(unavailable());
        }
        return profile(&data, &opened);
    }
    let mut result = list(data, |row| profile(row, &opened))?;
    if body["opened"] == true || body["scopeTab"] == "opened" {
        let rows = result["list"].as_array_mut().ok_or_else(unavailable)?;
        rows.retain(|row| row["status"] == 1);
        result["totalNum"] = json!(rows.len());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_metadata_omits_private_fields_and_debug_endpoints() {
        let input = json!({
            "id": "profile-id",
            "name": "Test profile",
            "remark": {"password": "secret"},
            "url": "https://example.org/path?token=secret#fragment",
            "username": "user",
            "password": "secret",
            "faSecretKey": "secret",
            "cookie": "secret",
            "proxyUserName": "secret",
            "proxyPassword": "secret",
            "browserFingerPrint": {"seed": 123},
            "ws": "ws://127.0.0.1/devtools",
            "http": "http://127.0.0.1/devtools",
        });
        let opened = HashMap::from([("profile-id".to_owned(), 123)]);
        assert_eq!(
            profile(&input, &opened).unwrap(),
            json!({
                "id": "profile-id", "name": "Test profile", "url": "https://example.org/path",
                "status": 1, "pid": 123
            })
        );
    }
}
