use reqwest::{
    blocking::{Client, RequestBuilder},
    redirect::Policy,
    Url,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{self, Read},
    net::IpAddr,
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    provider: String,
    base_url: String,
    #[serde(default)]
    api_key: String,
    max_count: Option<usize>,
    method: Option<String>,
}

fn list_url(raw: &str) -> io::Result<Url> {
    let mut url =
        Url::parse(raw.trim()).map_err(|_| io::Error::other("请输入有效的本地 API 地址"))?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(io::Error::other("本地 API 地址格式无效"));
    }
    let host = url.host_str().unwrap_or_default();
    if host == "localhost" {
        if url.scheme() == "http" {
            url.set_host(Some("127.0.0.1")).map_err(io::Error::other)?;
        }
    } else if !host
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
    {
        return Err(io::Error::other("请填写本机回环地址上的窗口列表接口"));
    }
    Ok(url)
}

fn text(row: &Value, keys: &[&str]) -> String {
    for key in keys {
        match &row[*key] {
            Value::String(s) if !s.trim().is_empty() => return s.trim().into(),
            Value::Number(n) => return n.to_string(),
            _ => (),
        }
    }
    String::new()
}
fn preview(source: &str, row: &Value) -> Option<Value> {
    if !row.is_object() {
        return None;
    }
    let id = text(
        row,
        &[
            "id",
            "shopId",
            "envId",
            "user_id",
            "browserId",
            "serial",
            "serial_number",
        ],
    );
    let mut name = text(
        row,
        &[
            "name",
            "envName",
            "shopName",
            "accountName",
            "profileName",
            "seq",
            "serial",
            "serial_number",
        ],
    );
    if name.is_empty() {
        if id.is_empty() {
            return None;
        }
        name = format!("{source} #{id}");
    }
    let tags = if let Some(tags) = row["tags"].as_array() {
        tags.iter()
            .filter_map(|v| v.as_str().or_else(|| v["name"].as_str()))
            .collect::<Vec<_>>()
            .join(",")
    } else {
        text(row, &["tags"])
    };
    // The preview schema is shared with file imports. Populate only ordinary
    // metadata from the list; never forward an entire provider record.
    let raw = text(row, &["url", "startUrl", "domain_name", "mainWebsite"]);
    let url = raw
        .split([',', '\n', '\r'])
        .filter_map(fingerbox_host::window_options::user_page_url)
        .map(|mut url| {
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        })
        .collect::<Vec<_>>()
        .join(",");
    Some(
        json!({"source":source,"sourceId":id,"name":name,"groupName":text(row,&["groupName","group_name"]),
        "platform":text(row,&["platform","platformName"]),"url":url,"remark":text(row,&["remark","remarks","notes"]),"tags":tags,
        "username":"","password":"","faSecretKey":"","cookie":"","proxyType":"noproxy","host":"","port":0,
        "proxyUserName":"","proxyPassword":"","fingerprint":{}}),
    )
}

fn page(request: RequestBuilder) -> io::Result<Value> {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    let response = request
        .send()
        .map_err(|e| io::Error::other(e.without_url()))?;
    if !response.status().is_success() {
        return Err(io::Error::other(format!(
            "本机窗口列表接口返回 HTTP {}",
            response.status()
        )));
    }
    let mut bytes = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("窗口列表单页过大，请缩小查询范围"));
    }
    serde_json::from_slice(&bytes).map_err(|_| io::Error::other("本机窗口列表接口返回了无效 JSON"))
}

fn page_number(response: &Value, paths: &[&str]) -> Option<u64> {
    paths.iter().find_map(|path| {
        let value = response.pointer(path)?;
        value.as_u64().or_else(|| value.as_str()?.parse().ok())
    })
}

fn page_has_more(response: &Value) -> Option<bool> {
    ["/data/hasMore", "/data/has_more", "/meta/has_more", "/hasMore", "/has_more"]
        .iter()
        .find_map(|path| {
            let value = response.pointer(path)?;
            match value {
                Value::Bool(flag) => Some(*flag),
                Value::Number(number) if number.as_u64() == Some(1) => Some(true),
                Value::Number(number) if number.as_u64() == Some(0) => Some(false),
                Value::String(flag) if matches!(flag.as_str(), "true" | "1") => Some(true),
                Value::String(flag) if matches!(flag.as_str(), "false" | "0") => Some(false),
                _ => None,
            }
        })
}

pub(super) fn fetch(params: &Value) -> io::Result<Value> {
    const MAX_PAGES: usize = 500;
    let opts: Options = serde_json::from_value(params.clone())?;
    let provider = opts.provider.as_str();
    let base = list_url(&opts.base_url)?;
    let limit = opts.max_count.unwrap_or(200).clamp(1, 500);
    let custom_post = provider == "custom"
        && opts
            .method
            .as_deref()
            .is_some_and(|method| method.eq_ignore_ascii_case("POST"));
    let custom_browser_list =
        custom_post && base.path().trim_end_matches('/').ends_with("/browser/list");
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12));
    if base.host_str() == Some("localhost") {
        builder = builder.resolve(
            "localhost",
            ([127, 0, 0, 1], base.port_or_known_default().unwrap_or(443)).into(),
        );
    }
    let client = builder.build().map_err(io::Error::other)?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let size = if custom_post && !custom_browser_list {
        limit
    } else {
        limit.min(100)
    };
    let suffix = match provider {
        "bitbrowser" => "browser/list",
        "adspower" => "api/v1/user/list",
        "morelogin" => "api/env/page",
        "dolphin" => "v1.0/browser_profiles",
        "yunlogin" => "api/v2/userapi/user/shopseriallist",
        "custom" => "",
        _ => return Err(io::Error::other("不支持此窗口列表类型")),
    };
    let mut endpoint = base;
    if !suffix.is_empty() {
        let path = format!("{}/{}", endpoint.path().trim_end_matches('/'), suffix);
        endpoint.set_path(&path);
        endpoint.set_query(None);
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut previous_page = Vec::new();
    let mut adspower_next_request = Instant::now();
    for index in 0..MAX_PAGES {
        let mut request = match provider {
            "bitbrowser" => client
                .post(endpoint.clone())
                .json(&json!({"page":index,"pageSize":size})),
            "morelogin" => client
                .post(endpoint.clone())
                .json(&json!({"pageNo":index+1,"pageSize":size})),
            "yunlogin" => client
                .post(endpoint.clone())
                .json(&json!({"groupId":"","accountName":""})),
            "adspower" => client
                .get(endpoint.clone())
                .query(&[("page", index + 1), ("page_size", size)]),
            "dolphin" => client
                .get(endpoint.clone())
                .query(&[("page", index + 1), ("limit", size)]),
            _ if custom_post => client
                .post(endpoint.clone())
                .json(&json!({"page":index,"pageSize":size})),
            _ => client.get(endpoint.clone()),
        };
        let key = opts.api_key.trim();
        if !key.is_empty() {
            match provider {
                "bitbrowser" => {}
                "morelogin" => request = request.header(reqwest::header::AUTHORIZATION, key),
                _ => request = request.bearer_auth(key.strip_prefix("Bearer ").unwrap_or(key)),
            }
            if matches!(provider, "bitbrowser" | "morelogin" | "custom") {
                request = request.header("x-api-key", key);
            }
        }
        if provider == "adspower" {
            if adspower_next_request >= deadline {
                return Err(io::Error::other("读取窗口列表超时，请重试"));
            }
            thread::sleep(adspower_next_request.saturating_duration_since(Instant::now()));
            adspower_next_request = Instant::now() + Duration::from_millis(550);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::other("读取窗口列表超时，请重试"));
        }
        let result = page(request.timeout(remaining.min(Duration::from_secs(12))))?;
        let code = &result["code"];
        if result["success"] == false
            || (!code.is_null() && !(code == 0 || code == "0" || code == 200 || code == "200"))
        {
            return Err(io::Error::other(
                "供应商拒绝读取窗口列表，请核对 API 凭证和服务状态",
            ));
        }
        let list = [
            "/data/list",
            "/data/dataList",
            "/data/records",
            "/list",
            "/data",
            "",
        ]
        .iter()
        .find_map(|path| result.pointer(path)?.as_array())
        .ok_or_else(|| io::Error::other("接口应返回窗口列表数组"))?;
        if list.is_empty() {
            break;
        }
        let preview_page = list
            .iter()
            .filter_map(|row| preview(provider, row))
            .collect::<Vec<_>>();
        if !preview_page.is_empty() && preview_page == previous_page {
            return Err(io::Error::other("来源接口重复返回同一页窗口，请核对分页设置"));
        }
        for item in &preview_page {
            let id = item["sourceId"].as_str().unwrap_or_default();
            if !id.is_empty() && !seen.insert(id.to_owned()) {
                continue;
            }
            items.push(item.clone());
            if items.len() == limit {
                break;
            }
        }
        if items.len() == limit || provider == "yunlogin" || (provider == "custom" && !custom_post) {
            break;
        }
        let pages = page_number(
            &result,
            &["/data/pages", "/data/totalPages", "/meta/last_page", "/last_page"],
        );
        let total = page_number(
            &result,
            &["/data/total", "/data/totalNum", "/total", "/meta/total"],
        );
        let effective_size = page_number(
            &result,
            &["/data/page_size", "/data/pageSize", "/meta/per_page", "/per_page"],
        )
        .filter(|&count| count > 0)
        .unwrap_or(size as u64);
        let has_more = page_has_more(&result)
            .or_else(|| pages.map(|pages| ((index + 1) as u64) < pages))
            .or_else(|| total.map(|total| (items.len() as u64) < total))
            .unwrap_or(
                (provider != "custom" || custom_browser_list)
                    && list.len() as u64 >= effective_size,
            );
        if !has_more {
            break;
        }
        if index + 1 == MAX_PAGES {
            return Err(io::Error::other("窗口列表超过分页上限，请缩小查询范围"));
        }
        previous_page = preview_page;
    }
    Ok(json!({"items":items}))
}
