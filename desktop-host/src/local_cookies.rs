use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn safe_profile_id(id: &str) -> Option<String> {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn cookie_dir(data_dir: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join("LocalCookies");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn cookie_file(data_dir: &Path, id: &str) -> io::Result<PathBuf> {
    let safe = safe_profile_id(id).ok_or_else(|| io::Error::other("无效的窗口 ID"))?;
    Ok(cookie_dir(data_dir)?.join(format!("{safe}.json")))
}

fn backup_file(data_dir: &Path, id: &str) -> io::Result<PathBuf> {
    let safe = safe_profile_id(id).ok_or_else(|| io::Error::other("无效的窗口 ID"))?;
    Ok(cookie_dir(data_dir)?.join(format!("{safe}.backup.json")))
}

pub fn get_local_cookie(data_dir: &Path, id: &str) -> String {
    let Ok(path) = cookie_file(data_dir, id) else {
        return String::new();
    };
    fs::read_to_string(path).unwrap_or_default()
}

pub fn save_local_cookie(data_dir: &Path, id: &str, cookie: &str) -> io::Result<bool> {
    let path = cookie_file(data_dir, id)?;
    let trimmed = cookie.trim();
    if trimmed.is_empty() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        return Ok(true);
    }
    fs::write(path, trimmed)?;
    Ok(true)
}

pub fn backup_local_cookie(data_dir: &Path, id: &str, cookie: &str) -> io::Result<Value> {
    let effective = if cookie.trim().is_empty() {
        get_local_cookie(data_dir, id)
    } else {
        cookie.trim().to_owned()
    };
    let created_time = format_utc_timestamp();
    let payload = json!({
        "id": id,
        "cookiesJson": effective,
        "createdTime": created_time,
    });
    fs::write(backup_file(data_dir, id)?, serde_json::to_string(&payload)?)?;
    Ok(json!({ "id": id, "createdTime": created_time }))
}

pub fn restore_local_cookie(
    data_dir: &Path,
    profile_dir: Option<&Path>,
    id: &str,
) -> io::Result<Value> {
    let path = backup_file(data_dir, id)?;
    if !path.exists() {
        return Err(io::Error::other("本地暂无该窗口的 Cookie 备份"));
    }
    let raw = fs::read_to_string(path)?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|_| io::Error::other("本地 Cookie 备份格式异常"))?;
    let cookies_json = parsed["cookiesJson"].as_str().unwrap_or("").to_owned();
    let created_time = parsed["createdTime"].as_str().unwrap_or("").to_owned();
    if !cookies_json.trim().is_empty() {
        save_local_cookie(data_dir, id, &cookies_json)?;
        if let Some(dir) = profile_dir {
            let marker = dir.join(".fingerbox_cookie_hash");
            let _ = fs::remove_file(marker);
        }
    }
    Ok(json!({
        "cookiesJson": cookies_json,
        "createdTime": created_time,
    }))
}

pub fn cookie_hash(raw: &str) -> String {
    let digest = Sha256::digest(raw.trim().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Civil date from Unix days (Howard Hinnant algorithm)
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}")
}

fn default_domain_from_url(raw_url: &str) -> String {
    let first = raw_url
        .split(['\r', '\n', ','])
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("");
    if first.is_empty() {
        return String::new();
    }
    let with_scheme = if first.contains("://") {
        first.to_owned()
    } else {
        format!("https://{first}")
    };
    reqwest::Url::parse(&with_scheme)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

fn normalize_same_site(val: Option<&str>) -> Option<&'static str> {
    match val?.trim().to_ascii_lowercase().as_str() {
        "strict" => Some("Strict"),
        "lax" => Some("Lax"),
        "none" | "no_restriction" => Some("None"),
        _ => None,
    }
}

fn normalize_priority(val: Option<&str>) -> Option<&'static str> {
    match val?.trim().to_ascii_lowercase().as_str() {
        "low" => Some("Low"),
        "medium" => Some("Medium"),
        "high" => Some("High"),
        _ => None,
    }
}

fn normalize_source_scheme(val: Option<&str>) -> Option<&'static str> {
    match val?.trim().to_ascii_lowercase().as_str() {
        "unset" => Some("Unset"),
        "nonsecure" | "non_secure" => Some("NonSecure"),
        "secure" => Some("Secure"),
        _ => None,
    }
}

/// Parse JSON array, Netscape cookies.txt, or raw HTTP Cookie header string into CDP `CookieParam` objects.
pub fn parse_cookies_for_cdp(raw_cookie: &str, fallback_url: &str) -> Vec<Value> {
    let trimmed = raw_cookie.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let default_domain = default_domain_from_url(fallback_url);

    // 1. JSON array or object containing `cookies` array
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
            let list = if let Some(arr) = parsed.as_array() {
                arr.clone()
            } else if let Some(arr) = parsed.get("cookies").and_then(Value::as_array) {
                arr.clone()
            } else {
                Vec::new()
            };
            let mut out = Vec::new();
            for c in list {
                let Some(obj) = c.as_object() else { continue };
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("").trim();
                let value = obj.get("value").and_then(Value::as_str).unwrap_or("");
                if name.is_empty() {
                    continue;
                }
                let domain = obj
                    .get("domain")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|d| !d.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| default_domain.clone());
                if domain.is_empty() {
                    continue;
                }
                let mut item = Map::new();
                item.insert("name".into(), json!(name));
                item.insert("value".into(), json!(value));
                item.insert("domain".into(), json!(domain));
                item.insert(
                    "path".into(),
                    json!(obj.get("path").and_then(Value::as_str).filter(|p| !p.is_empty()).unwrap_or("/")),
                );
                let secure = obj.get("secure").and_then(Value::as_bool).unwrap_or(false);
                item.insert("secure".into(), json!(secure));
                item.insert(
                    "httpOnly".into(),
                    json!(obj.get("httpOnly").and_then(Value::as_bool).unwrap_or(false)),
                );
                if let Some(ss) = normalize_same_site(obj.get("sameSite").and_then(Value::as_str)) {
                    item.insert("sameSite".into(), json!(ss));
                    if ss == "None" {
                        item.insert("secure".into(), json!(true));
                    }
                }
                let exp = obj
                    .get("expirationDate")
                    .or_else(|| obj.get("expires"))
                    .or_else(|| obj.get("expiry"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if exp > 0.0 && exp.is_finite() {
                    item.insert("expires".into(), json!(exp));
                }
                if let Some(prio) = normalize_priority(obj.get("priority").and_then(Value::as_str)) {
                    item.insert("priority".into(), json!(prio));
                }
                if let Some(scheme) =
                    normalize_source_scheme(obj.get("sourceScheme").and_then(Value::as_str))
                {
                    item.insert("sourceScheme".into(), json!(scheme));
                }
                if let Some(port) = obj.get("sourcePort").and_then(Value::as_u64) {
                    if (1..=65535).contains(&port) {
                        item.insert("sourcePort".into(), json!(port));
                    }
                }
                if let Some(same_party) = obj.get("sameParty").and_then(Value::as_bool) {
                    item.insert("sameParty".into(), json!(same_party));
                }
                if let Some(pk) = obj.get("partitionKey") {
                    if pk.is_string() || pk.is_object() {
                        item.insert("partitionKey".into(), pk.clone());
                    }
                }
                out.push(Value::Object(item));
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    // 2. Netscape cookies.txt format (tab-separated 7 columns)
    if trimmed.contains('\t') {
        let mut out = Vec::new();
        for line in trimmed.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = t.split('\t').collect();
            if parts.len() >= 7 {
                let mut item = Map::new();
                item.insert("domain".into(), json!(parts[0]));
                item.insert("path".into(), json!(if parts[2].is_empty() { "/" } else { parts[2] }));
                item.insert("secure".into(), json!(parts[3].eq_ignore_ascii_case("true")));
                item.insert("name".into(), json!(parts[5]));
                item.insert("value".into(), json!(parts[6]));
                if let Ok(exp) = parts[4].parse::<f64>() {
                    if exp > 0.0 && exp.is_finite() {
                        item.insert("expires".into(), json!(exp));
                    }
                }
                out.push(Value::Object(item));
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // 3. Raw HTTP Cookie header string: k1=v1; k2=v2
    if !default_domain.is_empty() {
        let mut out = Vec::new();
        for pair in trimmed.split(';') {
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };
            let name = name.trim();
            if !name.is_empty() {
                out.push(json!({
                    "name": name,
                    "value": value.trim(),
                    "domain": default_domain,
                    "path": "/",
                }));
            }
        }
        return out;
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_netscape_and_header_cookies() {
        let json_cookies = parse_cookies_for_cdp(
            r#"[{"name":"SID","value":"abc","domain":".google.com","sameSite":"no_restriction"}]"#,
            "",
        );
        assert_eq!(json_cookies.len(), 1);
        assert_eq!(json_cookies[0]["sameSite"], "None");
        assert_eq!(json_cookies[0]["secure"], true);

        let netscape = parse_cookies_for_cdp(".example.com\tTRUE\t/\tTRUE\t1999999999\ttoken\txyz", "");
        assert_eq!(netscape.len(), 1);
        assert_eq!(netscape[0]["name"], "token");

        let header = parse_cookies_for_cdp("a=1; b=2", "https://app.example.test/home");
        assert_eq!(header.len(), 2);
        assert_eq!(header[0]["domain"], "app.example.test");
    }
}
