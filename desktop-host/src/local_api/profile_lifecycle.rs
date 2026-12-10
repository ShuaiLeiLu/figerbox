use super::windows::{fetch_from_backend, unavailable, Error};
use crate::Host;
use fingerbox_host::profile_selection::{receipt, valid_id};
use hyper::{HeaderMap, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) const ROUTES: &[&str] = &[
    "/browser/recycle",
    "/recycle/list",
    "/recycle/recover",
    "/recycle/recover/all",
];

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecycleFilters {
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_size: Option<i64>,
    #[serde(default)]
    group_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    seq: String,
    #[serde(default)]
    remark: String,
    #[serde(default)]
    date_start: String,
    #[serde(default)]
    date_end: String,
    #[serde(default)]
    only_self: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecyclePage {
    page: i64,
    page_size: i64,
    total_num: u64,
    list: Vec<RecycledProfile>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecycledProfile {
    id: String,
    seq: i64,
    name: String,
    group_id: String,
    group_name: String,
    remark: String,
    owner_id: String,
    owner_name: String,
    deleted_by: String,
    deleted_by_name: String,
    deleted_time: String,
    created_time: String,
}

#[derive(Deserialize)]
struct Selection {
    ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Destination {
    group_id: String,
}

fn parse<T: DeserializeOwned>(body: &Value) -> Result<T, Error> {
    T::deserialize(body).map_err(|_| (StatusCode::BAD_REQUEST, "回收站请求参数无效".into()))
}

fn valid_reference(id: &str) -> bool {
    id.len() <= 128 && valid_id(id)
}

fn selection(body: &Value) -> Result<Vec<String>, Error> {
    let Selection { mut ids } = parse(body)?;
    if ids.is_empty() || ids.len() > 1000 || ids.iter().any(|id| !valid_reference(id)) {
        return Err((
            StatusCode::BAD_REQUEST,
            "请提供 1 至 1000 个有效的窗口 ID".into(),
        ));
    }
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    Ok(ids)
}

fn destination(body: &Value) -> Result<String, Error> {
    let Destination { group_id } = parse(body)?;
    let group_id = group_id.trim();
    if !valid_reference(group_id) {
        return Err((StatusCode::BAD_REQUEST, "请选择有效的目标分组".into()));
    }
    Ok(group_id.to_owned())
}

fn list(host: &Host, auth: &HeaderMap, body: &Value) -> Result<Value, Error> {
    let filters: RecycleFilters = parse(body)?;
    let page = filters.page.unwrap_or_default().max(0);
    let page_size = filters.page_size.unwrap_or(20).max(1);
    if page.checked_mul(page_size).is_none() {
        return Err((StatusCode::BAD_REQUEST, "回收站分页范围无效".into()));
    }
    let body = serde_json::to_value(filters).map_err(|_| unavailable())?;
    let data = fetch_from_backend(host, "/recycle/list", auth, Some(&body), "无权读取回收站")?;
    let page: RecyclePage = serde_json::from_value(data).map_err(|_| unavailable())?;
    if page.list.iter().any(|row| !valid_reference(&row.id)) {
        return Err(unavailable());
    }
    serde_json::to_value(page).map_err(|_| unavailable())
}

pub(super) fn run(host: &Host, auth: &HeaderMap, path: &str, body: &Value) -> Result<Value, Error> {
    let (endpoint, payload, selected) = match path {
        "/recycle/list" => return list(host, auth, body),
        "/browser/recycle" => {
            let ids = selection(body)?;
            ("/browser/recycle/scoped", json!({"ids":ids}), Some(ids))
        }
        "/recycle/recover" => {
            let ids = selection(body)?;
            let group_id = destination(body)?;
            (
                "/recycle/recover/scoped",
                json!({"ids":ids, "groupId":group_id}),
                Some(ids),
            )
        }
        "/recycle/recover/all" => {
            let group_id = destination(body)?;
            (
                "/recycle/recover/all/scoped",
                json!({"groupId":group_id}),
                None,
            )
        }
        _ => return Err((StatusCode::NOT_FOUND, "未支持此回收站接口".into())),
    };
    // The scoped write routes are checked at the actual state change. Older
    // upstream routes may check permissions or window state in separate steps.
    let data = fetch_from_backend(host, endpoint, auth, Some(&payload), "无权执行回收站操作")?;
    let ids = receipt(&data, selected.as_deref()).map_err(|_| unavailable())?;
    if data["count"].as_u64() != Some(ids.len() as u64) || ids.iter().any(|id| !valid_reference(id))
    {
        return Err(unavailable());
    }
    Ok(json!({"ids":ids,"count":ids.len()}))
}
