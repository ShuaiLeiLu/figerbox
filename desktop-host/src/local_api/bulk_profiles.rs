use super::metadata::profile_fields;
use super::windows::{fetch_from_backend, Error};
use crate::Host;
use fingerbox_host::{profile_selection::valid_id, window_options::user_page_url};
use hyper::{HeaderMap, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_ROWS: usize = 1000;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchAdd {
    count: usize,
    #[serde(default)]
    name_prefix: String,
    #[serde(default)]
    group_id: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    remark: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    proxy_mode: ProxyMode,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ProxyMode {
    #[default]
    Direct,
    RandomPool,
    RandomUnbound,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportRows {
    rows: Vec<Value>,
    #[serde(default)]
    update_mode: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: Option<String>,
    group_id: Option<String>,
    platform: Option<String>,
    url: Option<String>,
    tags: Option<String>,
    remark: Option<String>,
    proxy_method: Option<Value>,
    proxy_id: Option<String>,
    proxy_type: Option<String>,
    host: Option<String>,
    port: Option<Value>,
    proxy_user_name: Option<String>,
    proxy_password: Option<String>,
    enable_socks5_udp: Option<Value>,
}

pub(super) fn run(host: &Host, auth: &HeaderMap, path: &str, body: &Value) -> Result<Value, Error> {
    match path {
        "/browser/batch-add" => batch_add(host, auth, parse(body)?),
        "/browser/import" => import(host, auth, parse(body)?),
        _ => Err((StatusCode::NOT_FOUND, "未支持此批量窗口操作".into())),
    }
}

fn batch_add(host: &Host, auth: &HeaderMap, request: BatchAdd) -> Result<Value, Error> {
    if !(1..=MAX_ROWS).contains(&request.count) {
        return Err(bad_request("请指定 1 至 1000 个窗口"));
    }
    if !optional_reference(&request.group_id) {
        return Err(bad_request("分组 ID 无效"));
    }
    if !ordinary_urls(&request.url) || !ordinary_platform(&request.platform) {
        return Err(bad_request("请使用普通网页作为启动网址"));
    }
    let response = fetch_from_backend(
        host,
        "/browser/batch-add/ordinary",
        auth,
        Some(&json!(request)),
        "未能批量创建窗口，请核对窗口额度、分组和操作权限",
    )?;
    let rows = response["list"].as_array().ok_or_else(invalid_receipt)?;
    if response["count"].as_u64() != Some(rows.len() as u64) || rows.len() != request.count {
        return Err(invalid_receipt());
    }
    validate_ids(rows.iter().map(|row| row["id"].as_str()))?;
    let list: Vec<_> = rows.iter().map(profile_fields).collect();
    Ok(json!({"count":list.len(),"list":list}))
}

fn import(host: &Host, auth: &HeaderMap, request: ImportRows) -> Result<Value, Error> {
    if request.rows.len() > MAX_ROWS {
        return Err(bad_request("一次最多可导入 1000 个窗口"));
    }
    let update_mode = request.update_mode;
    let input_count = request.rows.len();
    let rows: Vec<_> = request
        .rows
        .into_iter()
        .filter_map(|value| {
            let mut row: ImportRow = serde_json::from_value(value).ok()?;
            if update_mode {
                if !row
                    .id
                    .as_deref()
                    .is_some_and(|id| valid_reference(id.trim()))
                {
                    return None;
                }
            } else {
                row.id = None;
            }
            (row.group_id.as_deref().is_none_or(optional_reference)
                && row.proxy_id.as_deref().is_none_or(optional_reference)
                && row
                    .proxy_method
                    .as_ref()
                    .is_none_or(|value| value.is_i64() || value.is_string())
                && row
                    .port
                    .as_ref()
                    .is_none_or(|value| value.is_i64() || value.is_string())
                && row
                    .enable_socks5_udp
                    .as_ref()
                    .is_none_or(|value| value.is_boolean() || value.is_i64() || value.is_string())
                && row.url.as_deref().is_none_or(ordinary_urls)
                && row.platform.as_deref().is_none_or(ordinary_platform))
            .then_some(row)
        })
        .collect();
    let submitted = rows.len() as u64;
    let rejected = input_count as u64 - submitted;
    let response = fetch_from_backend(
        host,
        "/browser/import/ordinary",
        auth,
        Some(&json!({"rows":rows,"updateMode":update_mode})),
        "未能导入窗口，请核对窗口额度和操作权限",
    )?;
    let success = response["success"].as_u64().ok_or_else(invalid_receipt)?;
    let failed = response["failed"].as_u64().ok_or_else(invalid_receipt)?;
    let created = response["createdIds"]
        .as_array()
        .ok_or_else(invalid_receipt)?;
    if success.checked_add(failed) != Some(submitted)
        || created.len() as u64 != if update_mode { 0 } else { success }
    {
        return Err(invalid_receipt());
    }
    validate_ids(created.iter().map(Value::as_str))?;
    Ok(json!({"success":success,"failed":failed + rejected,"createdIds":created}))
}

fn valid_reference(id: &str) -> bool {
    id.len() <= 128 && valid_id(id)
}

fn optional_reference(id: &str) -> bool {
    let id = id.trim();
    id.is_empty() || valid_reference(id)
}

fn ordinary_urls(urls: &str) -> bool {
    urls.split([',', '\n', '\r'])
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .all(|url| {
            url == "about:blank" || url.eq_ignore_ascii_case("skip") || user_page_url(url).is_some()
        })
}

fn ordinary_platform(platform: &str) -> bool {
    !platform.contains("://") || ordinary_urls(platform)
}

fn validate_ids<'a>(ids: impl Iterator<Item = Option<&'a str>>) -> Result<(), Error> {
    let mut seen = HashSet::new();
    for id in ids {
        let id = id
            .filter(|id| valid_reference(id))
            .ok_or_else(invalid_receipt)?;
        if !seen.insert(id) {
            return Err(invalid_receipt());
        }
    }
    Ok(())
}

fn parse<T: DeserializeOwned>(body: &Value) -> Result<T, Error> {
    T::deserialize(body).map_err(|_| bad_request("批量窗口参数无效"))
}

fn bad_request(message: &str) -> Error {
    (StatusCode::BAD_REQUEST, message.into())
}

fn invalid_receipt() -> Error {
    (StatusCode::BAD_GATEWAY, "未能确认服务端批量窗口回执".into())
}
