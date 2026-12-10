use super::windows::{fetch_from_backend, unavailable, Error};
use crate::Host;
use hyper::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::net::{IpAddr, Ipv6Addr};

pub(super) const ROUTES: &[&str] = &["/group/detail", "/proxy/list"];

const GROUP_FIELDS: &[&str] = &[
    "id",
    "groupName",
    "sortNum",
    "remark",
    "profileCount",
    "createdTime",
    "updatedTime",
];

const PROXY_FIELDS: &[&str] = &[
    "id",
    "name",
    "proxyType",
    "port",
    "enableSocks5Udp",
    "countryName",
    "countryCode",
    "city",
    "latencyMs",
    "status",
    "remark",
    "boundCount",
    "checkedTime",
    "createdTime",
    "isPublic",
    "allowMemberEdit",
    "tags",
];

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProxyFilters {
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keyword: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proxy_type: Option<String>,
}

fn scalar_fields(value: &Value, names: &[&str]) -> Map<String, Value> {
    names
        .iter()
        .filter_map(|&name| {
            let field = value.get(name)?;
            (field.is_string() || field.is_boolean() || field.is_number())
                .then(|| (name.to_owned(), field.clone()))
        })
        .collect()
}

fn valid_proxy_host(host: &str) -> bool {
    if !(1..=253).contains(&host.len()) {
        return false;
    }
    let address = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    address.parse::<Ipv6Addr>().is_ok()
        || host
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '.' | '-' | '_'))
}

fn proxy_row(value: &Value) -> Result<Value, Error> {
    if value["id"].as_str().is_none_or(str::is_empty) {
        return Err(unavailable());
    }
    let mut row = scalar_fields(value, PROXY_FIELDS);
    // A legacy host field can contain a whole connection string. Expose it
    // only when it contains a bare hostname or an IP address.
    if let Some(host) = value["host"]
        .as_str()
        .map(str::trim)
        .filter(|host| valid_proxy_host(host))
    {
        row.insert("host".into(), json!(host));
    }
    if let Some(ip) = value["lastIp"]
        .as_str()
        .filter(|ip| ip.is_empty() || ip.parse::<IpAddr>().is_ok())
    {
        row.insert("lastIp".into(), json!(ip));
    }
    Ok(Value::Object(row))
}

pub(super) fn read(
    host: &Host,
    auth: &HeaderMap,
    path: &str,
    body: &Value,
) -> Result<Value, Error> {
    match path {
        "/group/detail" => {
            let id = body["id"]
                .as_str()
                .filter(|id| !id.trim().is_empty() && id.len() <= 128)
                .ok_or_else(|| (StatusCode::BAD_REQUEST, "缺少有效的分组 ID".into()))?;
            let request = json!({"id": id});
            // The explicit upstream path distinguishes the scoped read from the
            // group detail endpoint on older configured servers.
            let data = fetch_from_backend(
                host,
                "/group/detail/scoped",
                auth,
                Some(&request),
                "无权读取所请求的分组",
            )?;
            if data["id"].as_str() != Some(id) {
                return Err(unavailable());
            }
            Ok(Value::Object(scalar_fields(&data, GROUP_FIELDS)))
        }
        "/proxy/list" => {
            if !body.is_object() {
                return Err((StatusCode::BAD_REQUEST, "代理列表参数无效".into()));
            }
            let filters: ProxyFilters = serde_json::from_value(body.clone())
                .map_err(|_| (StatusCode::BAD_REQUEST, "代理列表参数无效".into()))?;
            let request = serde_json::to_value(filters).map_err(|_| unavailable())?;
            let data = fetch_from_backend(host, path, auth, Some(&request), "无权读取代理列表")?;
            let mut result = Map::new();
            for key in ["page", "pageSize", "totalNum"] {
                let count = data[key].as_i64().ok_or_else(unavailable)?;
                result.insert(key.into(), json!(count));
            }
            let rows = data["list"]
                .as_array()
                .ok_or_else(unavailable)?
                .iter()
                .map(proxy_row)
                .collect::<Result<Vec<_>, _>>()?;
            result.insert("list".into(), Value::Array(rows));
            Ok(Value::Object(result))
        }
        _ => Err((StatusCode::NOT_FOUND, "接口不存在".into())),
    }
}
