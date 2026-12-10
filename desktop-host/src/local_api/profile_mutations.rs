use super::metadata::launch_urls;
use super::windows::{fetch_from_backend, unavailable, Error};
use crate::Host;
use fingerbox_host::profile_selection::valid_id;
use hyper::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileUpdate {
    #[serde(default, deserialize_with = "read_optional_id")]
    id: Option<String>,
    name: Option<String>,
    remark: Option<String>,
    tags: Option<String>,
    platform: Option<String>,
    group_id: Option<String>,
    url: Option<String>,
    start_urls: Option<Vec<String>>,
}

fn read_optional_id<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(decoder).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveProfiles {
    ids: Vec<String>,
    group_id: String,
}

#[derive(Deserialize)]
struct UpdateRemarks {
    ids: Vec<String>,
    remark: String,
}

#[derive(Deserialize)]
struct BatchRemarks {
    ids: Vec<String>,
    remark: String,
    #[serde(default)]
    append: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateFavorite {
    ids: Vec<String>,
    is_favorite: bool,
}

#[derive(Deserialize)]
struct CloneProfiles {
    id: String,
    count: u64,
}

fn bad_request(message: &str) -> Error {
    (StatusCode::BAD_REQUEST, message.into())
}

fn parse<T: serde::de::DeserializeOwned>(body: Value) -> Result<T, Error> {
    serde_json::from_value(body).map_err(|_| bad_request("窗口资料参数无效"))
}

fn valid_reference(id: &str) -> bool {
    id.len() <= 128 && valid_id(id)
}

fn validate_selection(ids: &[String]) -> Result<(), Error> {
    if ids.is_empty() || ids.len() > 1000 || ids.iter().any(|id| !valid_reference(id)) {
        return Err(bad_request("请提供 1 至 1000 个有效的窗口 ID"));
    }
    Ok(())
}

fn save(host: &Host, auth: &HeaderMap, body: Value) -> Result<Value, Error> {
    let ProfileUpdate {
        id,
        name,
        remark,
        tags,
        platform,
        group_id,
        url,
        start_urls,
    } = parse(body)?;
    let id = id.filter(|id| !id.is_empty());
    if id.as_deref().is_some_and(|id| !valid_reference(id))
        || group_id
            .as_deref()
            .is_some_and(|id| !id.is_empty() && !valid_reference(id))
    {
        return Err(bad_request("窗口 ID 或分组 ID 无效"));
    }
    if url.is_some() && start_urls.is_some() {
        return Err(bad_request("请只提供一种启动网址参数"));
    }
    let urls = start_urls.or_else(|| {
        url.map(|url| {
            url.split([',', '\r', '\n'])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect()
        })
    });
    let mut request = Map::new();
    for (key, value) in [
        ("id", id.as_ref()),
        ("name", name.as_ref()),
        ("remark", remark.as_ref()),
        ("tags", tags.as_ref()),
        ("platform", platform.as_ref()),
        ("groupId", group_id.as_ref()),
    ] {
        if let Some(value) = value {
            request.insert(key.into(), json!(value));
        }
    }
    if let Some(urls) = urls {
        request.insert("startUrls".into(), json!(urls));
    }
    let response = fetch_from_backend(
        host,
        "/browser/local-profile/save",
        auth,
        Some(&Value::Object(request)),
        "未能保存窗口资料，请核对窗口、分组和操作权限",
    )?;
    let saved_id = response["id"].as_str().filter(|id| valid_reference(id));
    if saved_id.is_none() || id.as_deref().is_some_and(|id| saved_id != Some(id)) {
        return Err(unavailable());
    }
    let mut receipt = super::metadata::profile_fields(&response);
    if let Some(urls) = response["startUrls"].as_array() {
        let urls = urls
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        receipt.insert("url".into(), json!(launch_urls(&urls)));
    }
    Ok(Value::Object(receipt))
}

pub(super) fn write(
    host: &Host,
    auth: &HeaderMap,
    path: &str,
    body: Value,
) -> Result<Value, Error> {
    let (upstream, request) = match path {
        "/browser/add" | "/browser/update" => return save(host, auth, body),
        "/browser/clone" => {
            let CloneProfiles { id, count } = parse(body)?;
            if !valid_reference(&id) || !(1..=100).contains(&count) {
                return Err(bad_request("请选择有效窗口并指定 1 至 100 个副本"));
            }
            ("/browser/clone/ordinary", json!({"id":id, "count":count}))
        }
        "/browser/group/update" => {
            let MoveProfiles { ids, group_id } = parse(body)?;
            validate_selection(&ids)?;
            if !group_id.is_empty() && !valid_reference(&group_id) {
                return Err(bad_request("分组 ID 无效"));
            }
            (
                "/browser/group/update/scoped",
                json!({"ids":ids, "groupId":group_id}),
            )
        }
        "/browser/remark/update" => {
            let UpdateRemarks { ids, remark } = parse(body)?;
            validate_selection(&ids)?;
            (
                "/browser/remark/update/scoped",
                json!({"ids":ids, "remark":remark}),
            )
        }
        "/browser/remark/batch" => {
            let BatchRemarks {
                ids,
                remark,
                append,
            } = parse(body)?;
            validate_selection(&ids)?;
            (
                "/browser/remark/batch/scoped",
                json!({"ids":ids, "remark":remark,"append":append}),
            )
        }
        "/browser/favorite" => {
            let UpdateFavorite { ids, is_favorite } = parse(body)?;
            validate_selection(&ids)?;
            (
                "/browser/favorite/scoped",
                json!({"ids":ids, "isFavorite":is_favorite}),
            )
        }
        _ => return Err((StatusCode::NOT_FOUND, "未支持此窗口资料操作".into())),
    };
    let receipt = fetch_from_backend(host, upstream, auth, Some(&request), "无权更新所选窗口")?;
    if path == "/browser/clone" {
        let rows = receipt["list"].as_array().ok_or_else(unavailable)?;
        let count = rows.len() as u64;
        if receipt["count"] != request["count"] || receipt["count"].as_u64() != Some(count) {
            return Err(unavailable());
        }
        let mut ids = std::collections::HashSet::new();
        let list = rows
            .iter()
            .map(|row| {
                let id = row["id"]
                    .as_str()
                    .filter(|id| valid_reference(id))
                    .ok_or_else(unavailable)?;
                if request["id"].as_str() == Some(id) || !ids.insert(id) {
                    return Err(unavailable());
                }
                Ok(Value::Object(super::metadata::profile_fields(row)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(json!({"count":count, "list":list}));
    }
    if matches!(path, "/browser/remark/batch" | "/browser/favorite") {
        let count = receipt["updated"].as_u64().ok_or_else(unavailable)?;
        return Ok(json!({"updated":count}));
    }
    Ok(Value::Null)
}
