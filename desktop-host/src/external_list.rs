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
fn normalize_proxy_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "http" => "http",
        "https" => "https",
        "socks5" | "socks" => "socks5",
        "ssh" => "ssh",
        _ => "noproxy",
    }
}

fn infer_os_name(ua: &str, raw_os: &str) -> &'static str {
    let combined = format!("{raw_os} {ua}").to_ascii_lowercase();
    if combined.contains("mac") || combined.contains("darwin") {
        "macOS"
    } else if combined.contains("linux") && !combined.contains("android") {
        "Linux"
    } else {
        "Windows"
    }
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
    let raw = text(row, &["url", "startUrl", "domain_name", "mainWebsite"]);
    let url = raw
        .split([',', '\n', '\r'])
        .filter_map(fingerbox_host::window_options::user_page_url)
        .map(|url| url.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let username = text(row, &["userName", "username", "account", "loginName"]);
    let password = text(row, &["password", "pwd", "loginPassword"]);
    let fa_secret = text(row, &["faSecretKey", "fa_secret_key", "twoFactor", "totpSecret"]);
    let cookie = match row.get("cookie").or_else(|| row.get("cookies")) {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Array(arr)) if !arr.is_empty() => serde_json::to_string(arr).unwrap_or_default(),
        _ => String::new(),
    };

    // Extract proxy from nested object or flat fields
    let px_obj = row
        .get("user_proxy_config")
        .or_else(|| row.get("proxy"))
        .filter(|v| v.is_object())
        .unwrap_or(row);
    let raw_px_type = text(px_obj, &["proxyType", "proxy_type", "proxy_soft", "type"]);
    let host = text(px_obj, &["host", "proxy_host", "proxyHost", "ip"]);
    let port: u16 = text(px_obj, &["port", "proxy_port", "proxyPort"])
        .parse()
        .unwrap_or(0);
    let proxy_user = text(px_obj, &["proxyUserName", "proxy_user", "proxyUser", "login"]);
    let proxy_pass = text(px_obj, &["proxyPassword", "proxy_password", "proxyPass", "password"]);
    let proxy_type = if !host.is_empty() && port > 0 {
        let norm = normalize_proxy_type(&raw_px_type);
        if norm == "noproxy" { "http" } else { norm }
    } else {
        "noproxy"
    };

    // Extract fingerprint object when provided by source API
    let fp_src = row
        .get("browserFingerPrint")
        .or_else(|| row.get("fingerprint_config"))
        .or_else(|| row.get("fingerprint"))
        .filter(|v| v.is_object())
        .unwrap_or(row);
    let mut fp = serde_json::Map::new();
    let ua = text(fp_src, &["userAgent", "ua", "user_agent"]);
    let raw_os = text(fp_src, &["osName", "os", "os_type"]);
    if !ua.is_empty() || !raw_os.is_empty() {
        fp.insert("osName".into(), json!(infer_os_name(&ua, &raw_os)));
    }
    if !ua.is_empty() {
        fp.insert("userAgent".into(), json!(ua));
    }
    let res = text(fp_src, &["resolution", "screen_resolution"]);
    if !res.is_empty() {
        fp.insert("resolution".into(), json!(res.replace('_', "x")));
    }
    let cores = text(fp_src, &["hardwareConcurrency", "hardware_concurrency", "cpu"]);
    if !cores.is_empty() {
        fp.insert("hardwareConcurrency".into(), json!(cores));
    }
    let mem = text(fp_src, &["deviceMemory", "device_memory", "memory"]);
    if !mem.is_empty() {
        fp.insert("deviceMemory".into(), json!(mem));
    }
    let tz = text(fp_src, &["timeZone", "timezone", "time_zone"]);
    if !tz.is_empty() {
        fp.insert("timeZone".into(), json!(tz));
        fp.insert("isIpCreateTimeZone".into(), json!(false));
    }
    let lang = text(fp_src, &["languages", "language"]);
    if !lang.is_empty() {
        fp.insert("languages".into(), json!(lang));
        fp.insert("isIpCreateLanguage".into(), json!(false));
    }
    let webgl_vendor = text(fp_src, &["webglVendor", "webgl_vendor"]);
    let webgl_renderer = text(fp_src, &["webglRenderer", "webgl_renderer"]);
    if !webgl_vendor.is_empty() {
        fp.insert("webglVendor".into(), json!(webgl_vendor));
        fp.insert("webglMetaMode".into(), json!("1"));
    }
    if !webgl_renderer.is_empty() {
        fp.insert("webglRenderer".into(), json!(webgl_renderer));
        fp.insert("webglMetaMode".into(), json!("1"));
    }

    Some(json!({
        "source": source,
        "sourceId": id,
        "name": name,
        "groupName": text(row, &["groupName", "group_name"]),
        "platform": text(row, &["platform", "platformName"]),
        "url": url,
        "remark": text(row, &["remark", "remarks", "notes"]),
        "tags": tags,
        "username": username,
        "password": password,
        "faSecretKey": fa_secret,
        "cookie": cookie,
        "proxyType": proxy_type,
        "host": if proxy_type == "noproxy" { "" } else { host.as_str() },
        "port": if proxy_type == "noproxy" { 0 } else { port },
        "proxyUserName": if proxy_type == "noproxy" { "" } else { proxy_user.as_str() },
        "proxyPassword": if proxy_type == "noproxy" { "" } else { proxy_pass.as_str() },
        "fingerprint": Value::Object(fp),
    }))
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

const RUNTIME_FP_PROBE: &str = r#"(() => {
  let webglVendor = '', webglRenderer = '';
  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl') || c.getContext('experimental-webgl');
    if (gl) {
      const ext = gl.getExtension('WEBGL_debug_renderer_info');
      webglVendor = ext ? String(gl.getParameter(ext.UNMASKED_VENDOR_WEBGL) || '') : String(gl.getParameter(gl.VENDOR) || '');
      webglRenderer = ext ? String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) || '') : String(gl.getParameter(gl.RENDERER) || '');
    }
  } catch {}
  let tz = '';
  try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || ''; } catch {}
  return {
    userAgent: navigator.userAgent || '',
    os: navigator.platform || '',
    resolution: (screen.width && screen.height) ? (screen.width + 'x' + screen.height) : '',
    devicePixelRatio: Number(window.devicePixelRatio) || 1,
    colorDepth: String(screen.colorDepth || 24),
    hardwareConcurrency: navigator.hardwareConcurrency ? String(navigator.hardwareConcurrency) : '',
    deviceMemory: navigator.deviceMemory ? String(navigator.deviceMemory) : '',
    timeZone: tz,
    languages: Array.isArray(navigator.languages) ? navigator.languages.join(',') : (navigator.language || ''),
    webglVendor,
    webglRenderer,
    doNotTrack: navigator.doNotTrack === '1' ? '1' : '0',
  };
})()"#;

pub(super) fn deep_capture(params: &Value) -> io::Result<Value> {
    let provider = params["provider"]
        .as_str()
        .unwrap_or("yunlogin")
        .to_ascii_lowercase();
    let base_raw = params["baseUrl"].as_str().unwrap_or("").trim();
    let api_key = params["apiKey"].as_str().unwrap_or("").trim();
    let items = params["items"].as_array().cloned().unwrap_or_default();
    if base_raw.is_empty() || items.is_empty() {
        return Ok(json!({ "items": items }));
    }
    let base = list_url(base_raw)?;
    let base_str = base.as_str().trim_end_matches('/').to_owned();
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(io::Error::other)?;

    let mut updated = Vec::with_capacity(items.len());
    for (idx, mut item) in items.into_iter().enumerate() {
        let sid = item["sourceId"].as_str().unwrap_or("").trim().to_owned();
        if sid.is_empty() {
            updated.push(item);
            continue;
        }
        let mut browser_ws = String::new();
        let mut http_ep = String::new();
        let mut opened_temporarily = false;
        let mut used_headless = false;

        let encoded_sid = percent_encoding::utf8_percent_encode(&sid, percent_encoding::NON_ALPHANUMERIC).to_string();

        if provider == "yunlogin" {
            if idx > 0 {
                thread::sleep(Duration::from_millis(1100));
            }
            let mut st_req = client.get(format!("{base_str}/api/v2/browser/status?account_id={encoded_sid}"));
            if !api_key.is_empty() {
                st_req = st_req.bearer_auth(api_key.strip_prefix("Bearer ").unwrap_or(api_key));
            }
            if let Ok(st) = page(st_req) {
                if st["code"] == 0 && st["data"]["status"] == "Active" {
                    browser_ws = st["data"]["ws"]["puppeteer"].as_str().unwrap_or("").to_owned();
                }
            }
            if browser_ws.is_empty() {
                thread::sleep(Duration::from_millis(1050));
                let mut start_req = client.get(format!("{base_str}/api/v2/browser/start?account_id={encoded_sid}&headless=1"));
                if !api_key.is_empty() {
                    start_req = start_req.bearer_auth(api_key.strip_prefix("Bearer ").unwrap_or(api_key));
                }
                if let Ok(res) = page(start_req) {
                    if res["code"] == 0 {
                        browser_ws = res["data"]["ws"]["puppeteer"].as_str().unwrap_or("").to_owned();
                        if let Some(port) = res["data"]["debuggingPort"].as_u64() {
                            if port > 0 && port <= 65535 {
                                http_ep = format!("http://127.0.0.1:{port}");
                            }
                        }
                        opened_temporarily = true;
                        used_headless = true;
                        thread::sleep(Duration::from_millis(1600));
                    }
                }
            }
        } else if provider == "bitbrowser" {
            let mut req = client.post(format!("{base_str}/browser/open")).json(&json!({ "id": sid }));
            if !api_key.is_empty() {
                req = req.header("x-api-key", api_key);
            }
            if let Ok(res) = page(req) {
                if res["success"] == true {
                    browser_ws = res["data"]["ws"].as_str().unwrap_or("").to_owned();
                    if let Some(h) = res["data"]["http"].as_str().filter(|s| !s.is_empty()) {
                        http_ep = if h.starts_with("http://") { h.to_owned() } else { format!("http://{h}") };
                    }
                    opened_temporarily = true;
                    thread::sleep(Duration::from_millis(1500));
                }
            }
        } else if provider == "adspower" {
            let mut url = format!("{base_str}/api/v1/browser/start?user_id={encoded_sid}");
            if !api_key.is_empty() {
                let encoded_key = percent_encoding::utf8_percent_encode(api_key, percent_encoding::NON_ALPHANUMERIC);
                url.push_str(&format!("&api_key={encoded_key}"));
            }
            let mut req = client.get(&url);
            if !api_key.is_empty() {
                req = req.bearer_auth(api_key.strip_prefix("Bearer ").unwrap_or(api_key));
            }
            if let Ok(res) = page(req) {
                if res["code"] == 0 {
                    browser_ws = res["data"]["ws"]["puppeteer"].as_str().unwrap_or("").to_owned();
                    opened_temporarily = true;
                    thread::sleep(Duration::from_millis(1500));
                }
            }
        }

        if http_ep.is_empty() && browser_ws.starts_with("ws://") {
            if let Some(authority) = browser_ws.strip_prefix("ws://").and_then(|s| s.split('/').next()) {
                http_ep = format!("http://{authority}");
            }
        }

        if !browser_ws.is_empty() || !http_ep.is_empty() {
            if let Ok(cookies) = crate::cdp_client::export_live_cookies(&browser_ws, &http_ep) {
                if !cookies.is_empty() {
                    if let Ok(serialized) = serde_json::to_string(&cookies) {
                        item["cookie"] = Value::String(serialized);
                    }
                }
            }
            if !http_ep.is_empty() {
                if let Ok(eval_res) = crate::cdp_client::eval_on_page(&http_ep, RUNTIME_FP_PROBE) {
                    if let Some(rfp) = eval_res.pointer("/result/value").and_then(Value::as_object) {
                        let fp_obj = item
                            .as_object_mut()
                            .unwrap()
                            .entry("fingerprint")
                            .or_insert_with(|| json!({}))
                            .as_object_mut();
                        if let Some(fp) = fp_obj {
                            let raw_ua = rfp.get("userAgent").and_then(Value::as_str).unwrap_or("");
                            let clean_ua = raw_ua.replace("HeadlessChrome/", "Chrome/");
                            let raw_os = rfp.get("os").and_then(Value::as_str).unwrap_or("");
                            if !clean_ua.is_empty() {
                                fp.insert("userAgent".into(), json!(clean_ua));
                                fp.insert("osName".into(), json!(infer_os_name(&clean_ua, raw_os)));
                            }
                            if !raw_os.is_empty() {
                                fp.insert("os".into(), json!(raw_os));
                            }
                            let raw_res = rfp.get("resolution").and_then(Value::as_str).unwrap_or("");
                            if !raw_res.is_empty() && !(used_headless && raw_res == "800x600") {
                                fp.insert("resolution".into(), json!(raw_res));
                                fp.insert("resolutionType".into(), json!("1"));
                            }
                            for key in [
                                "devicePixelRatio",
                                "colorDepth",
                                "hardwareConcurrency",
                                "deviceMemory",
                                "timeZone",
                                "languages",
                                "webglVendor",
                                "webglRenderer",
                                "doNotTrack",
                            ] {
                                if let Some(val) = rfp.get(key) {
                                    let non_empty = match val {
                                        Value::String(s) => !s.is_empty(),
                                        Value::Number(_) => true,
                                        _ => false,
                                    };
                                    if non_empty {
                                        fp.insert(key.into(), val.clone());
                                    }
                                }
                            }
                            if rfp.get("timeZone").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                                fp.insert("isIpCreateTimeZone".into(), json!(false));
                            }
                            if rfp.get("languages").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                                fp.insert("isIpCreateLanguage".into(), json!(false));
                            }
                            if rfp.get("webglVendor").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
                                || rfp.get("webglRenderer").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
                            {
                                fp.insert("webglMetaMode".into(), json!("1"));
                            }
                        }
                    }
                }
            }
        }

        if opened_temporarily {
            if provider == "yunlogin" {
                thread::sleep(Duration::from_millis(1050));
                let _ = client.get(format!("{base_str}/api/v2/browser/stop?account_id={encoded_sid}")).send();
            } else if provider == "bitbrowser" {
                let mut req = client.post(format!("{base_str}/browser/close")).json(&json!({ "id": sid }));
                if !api_key.is_empty() {
                    req = req.header("x-api-key", api_key);
                }
                let _ = req.send();
            } else if provider == "adspower" {
                let _ = client.get(format!("{base_str}/api/v1/browser/stop?user_id={encoded_sid}")).send();
            }
        }

        updated.push(item);
    }
    Ok(json!({ "items": updated }))
}
