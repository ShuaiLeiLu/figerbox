use super::windows::{fetch_from_backend, Error};
use crate::Host;
use hyper::{HeaderMap, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupFields {
    group_name: String,
    #[serde(default)]
    sort_num: i64,
    #[serde(default)]
    remark: String,
}

#[derive(Deserialize, Serialize)]
struct GroupEdit {
    id: String,
    #[serde(flatten)]
    fields: GroupFields,
}

#[derive(Deserialize, Serialize)]
struct GroupId {
    id: String,
}

#[derive(Deserialize, Serialize)]
struct GroupIds {
    ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupRecord {
    id: String,
    #[serde(flatten)]
    fields: GroupFields,
    #[serde(default)]
    profile_count: u64,
    created_time: String,
    updated_time: String,
}

pub(super) fn run(host: &Host, auth: &HeaderMap, path: &str, body: &Value) -> Result<Value, Error> {
    let (endpoint, payload) = match path {
        "/group/add" => {
            let mut request: GroupFields = parse_request(body)?;
            normalize_name(&mut request)?;
            ("/group/add/scoped", json!(request))
        }
        "/group/edit" => {
            let mut request: GroupEdit = parse_request(body)?;
            validate_id(&request.id)?;
            normalize_name(&mut request.fields)?;
            ("/group/edit/scoped", json!(request))
        }
        "/group/delete" => {
            let request: GroupId = parse_request(body)?;
            validate_id(&request.id)?;
            ("/group/delete/scoped", json!(request))
        }
        "/group/delete/ids" => {
            let mut request: GroupIds = parse_request(body)?;
            for id in &request.ids {
                validate_id(id)?;
            }
            let mut seen = HashSet::new();
            request.ids.retain(|id| seen.insert(id.clone()));
            ("/group/delete/ids/scoped", json!(request))
        }
        _ => return Err((StatusCode::NOT_FOUND, "未支持此分组接口".into())),
    };
    // The newer service paths enforce group visibility at the actual mutation.
    // The caller's credential must not be replaced with the desktop session.
    let response = fetch_from_backend(
        host,
        endpoint,
        auth,
        Some(&payload),
        "无权执行所请求的分组操作",
    )?;
    match path {
        "/group/add" | "/group/edit" => {
            let group: GroupRecord =
                serde_json::from_value(response).map_err(|_| invalid_receipt())?;
            if validate_id(&group.id).is_err()
                || payload["id"].as_str().is_some_and(|id| id != group.id)
            {
                return Err(invalid_receipt());
            }
            Ok(json!(group))
        }
        "/group/delete/ids" => {
            let limit = payload["ids"].as_array().map_or(0, Vec::len) as u64;
            let deleted = response["deleted"]
                .as_u64()
                .filter(|count| *count <= limit)
                .ok_or_else(invalid_receipt)?;
            Ok(json!({"deleted":deleted}))
        }
        "/group/delete" if response.is_null() => Ok(Value::Null),
        _ => Err(invalid_receipt()),
    }
}

fn parse_request<T: DeserializeOwned>(body: &Value) -> Result<T, Error> {
    T::deserialize(body).map_err(|_| (StatusCode::BAD_REQUEST, "分组请求参数无效".into()))
}

fn normalize_name(fields: &mut GroupFields) -> Result<(), Error> {
    let name = fields.group_name.trim();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "分组名称不能为空".into()));
    }
    if name.chars().count() > 50 {
        return Err((StatusCode::BAD_REQUEST, "分组名称不能超过 50 个字符".into()));
    }
    fields.group_name = name.to_owned();
    Ok(())
}

fn validate_id(id: &str) -> Result<(), Error> {
    if id.trim().is_empty() || id.contains('\0') {
        return Err((StatusCode::BAD_REQUEST, "分组 ID 无效".into()));
    }
    Ok(())
}

fn invalid_receipt() -> Error {
    (StatusCode::BAD_GATEWAY, "无法确认服务端分组回执".into())
}
