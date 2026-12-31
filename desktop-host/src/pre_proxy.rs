//! Pre-Proxy chaining (e.g. local Clash/Mihomo -> overseas residential proxy without TUN)
//! + Smart Proxy Parser (vendor `curl`, Clash/Mihomo YAML `listeners:`/`proxies:`, port ranges,
//! standard/extended URIs, and key-value blocks).

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

static PRE_PROXY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> &'static Mutex<()> {
    PRE_PROXY_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreProxyConfig {
    #[serde(default)]
    pub enabled: bool,
    /// `"socks5"` | `"http"`
    #[serde(default = "default_scheme")]
    pub proxy_type: String,
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// Skip chaining when a window's own proxy is already on localhost/LAN (prevents local Clash loops).
    #[serde(default = "default_true")]
    pub skip_local_targets: bool,
}

fn default_scheme() -> String {
    "socks5".into()
}
fn default_host() -> String {
    "127.0.0.1".into()
}
fn default_port() -> u16 {
    7890
}
fn default_true() -> bool {
    true
}

impl Default for PreProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            proxy_type: default_scheme(),
            host: default_host(),
            port: default_port(),
            username: String::new(),
            password: String::new(),
            skip_local_targets: true,
        }
    }
}

impl PreProxyConfig {
    pub fn is_active_for_target(&self, target_host: &str) -> bool {
        if !self.enabled || self.host.trim().is_empty() || self.port == 0 {
            return false;
        }
        if self.skip_local_targets && is_local_or_lan_host(target_host) {
            return false;
        }
        // Prevent self-loop when target equals pre-proxy itself
        if target_host.eq_ignore_ascii_case(self.host.trim()) {
            return false;
        }
        true
    }
}

pub fn is_local_or_lan_host(raw: &str) -> bool {
    let h = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h == "127.0.0.1" || h == "::1" || h.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = h.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            IpAddr::V6(v6) => v6.is_loopback(),
        };
    }
    false
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("network").join("pre_proxy.json")
}

pub fn load_config(data_dir: &Path) -> PreProxyConfig {
    let _g = lock().lock().unwrap();
    fs::read(config_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<PreProxyConfig>(&b).ok())
        .unwrap_or_default()
}

pub fn save_config(data_dir: &Path, patch: &Value) -> io::Result<PreProxyConfig> {
    let mut cfg = load_config(data_dir);
    if let Some(v) = patch["enabled"].as_bool() {
        cfg.enabled = v;
    }
    if let Some(pt) = patch["proxyType"].as_str() {
        let low = pt.trim().to_ascii_lowercase();
        if matches!(low.as_str(), "socks5" | "http") {
            cfg.proxy_type = low;
        }
    }
    if let Some(h) = patch["host"].as_str() {
        cfg.host = h.trim().to_owned();
    }
    if let Some(p) = patch["port"].as_u64() {
        if let Ok(u) = u16::try_from(p) {
            cfg.port = u;
        }
    }
    if let Some(u) = patch["username"].as_str() {
        cfg.username = u.trim().to_owned();
    }
    if let Some(pw) = patch["password"].as_str() {
        cfg.password = pw.to_owned();
    }
    if let Some(skip) = patch["skipLocalTargets"].as_bool() {
        cfg.skip_local_targets = skip;
    }

    let path = config_path(data_dir);
    let _g = lock().lock().unwrap();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(&cfg).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path)?;
    Ok(cfg)
}

pub fn test_pre_proxy(cfg: &PreProxyConfig) -> io::Result<Value> {
    if cfg.host.trim().is_empty() || cfg.port == 0 {
        return Err(io::Error::other("请先填写前置代理主机与端口"));
    }
    let started = std::time::Instant::now();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let mut stream = tokio::time::timeout(
            Duration::from_secs(6),
            dial_via_pre_proxy(cfg, "api.ipify.org", 80),
        )
        .await
        .map_err(|_| io::Error::other("前置代理连接超时（请确认本地 Clash/Mihomo 端口已开启）"))??;
        let req = b"GET / HTTP/1.1\r\nHost: api.ipify.org\r\nConnection: close\r\n\r\n";
        stream.write_all(req).await?;
        let mut buf = vec![0u8; 1024];
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
            .await
            .map_err(|_| io::Error::other("读取前置代理测试响应超时"))??;
        let resp = String::from_utf8_lossy(&buf[..n]);
        let exit_ip = resp
            .split("\r\n\r\n")
            .nth(1)
            .unwrap_or("")
            .trim()
            .to_owned();
        Ok(json!({
            "ok": true,
            "latencyMs": started.elapsed().as_millis() as u64,
            "exitIp": exit_ip,
            "proxy": format!("{}://{}:{}", cfg.proxy_type, cfg.host, cfg.port),
        }))
    })
}

// ==================== Async Pre-Proxy TCP Dialer (SOCKS5 + HTTP CONNECT) ====================

pub async fn dial_via_pre_proxy(
    pre: &PreProxyConfig,
    dest_host: &str,
    dest_port: u16,
) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect((pre.host.trim(), pre.port)).await.map_err(|e| {
        io::Error::other(format!(
            "无法连接前置代理 {}:{} ({e})",
            pre.host.trim(),
            pre.port
        ))
    })?;
    if pre.proxy_type.eq_ignore_ascii_case("http") {
        dial_http_connect(&mut stream, pre, dest_host, dest_port).await?;
    } else {
        dial_socks5(&mut stream, pre, dest_host, dest_port).await?;
    }
    Ok(stream)
}

async fn dial_http_connect(
    stream: &mut TcpStream,
    pre: &PreProxyConfig,
    dest_host: &str,
    dest_port: u16,
) -> io::Result<()> {
    let authority = if dest_host.contains(':') && !dest_host.starts_with('[') {
        format!("[{dest_host}]:{dest_port}")
    } else {
        format!("{dest_host}:{dest_port}")
    };
    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if !pre.username.is_empty() || !pre.password.is_empty() {
        let cred = BASE64.encode(format!("{}:{}", pre.username, pre.password));
        req.push_str(&format!("Proxy-Authorization: Basic {cred}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;

    let mut header_buf = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while !header_buf.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut b).await?;
        header_buf.push(b[0]);
        if header_buf.len() > 8192 {
            return Err(io::Error::other("前置 HTTP 代理响应头过大"));
        }
    }
    let first_line = String::from_utf8_lossy(&header_buf)
        .lines()
        .next()
        .unwrap_or("")
        .to_owned();
    let ok = first_line
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code.starts_with('2'));
    if !ok {
        return Err(io::Error::other(format!(
            "前置 HTTP 代理隧道建立失败: {first_line}"
        )));
    }
    Ok(())
}

async fn dial_socks5(
    stream: &mut TcpStream,
    pre: &PreProxyConfig,
    dest_host: &str,
    dest_port: u16,
) -> io::Result<()> {
    let has_auth = !pre.username.is_empty() || !pre.password.is_empty();
    let methods: &[u8] = if has_auth {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream.write_all(methods).await?;
    let mut greet = [0u8; 2];
    stream.read_exact(&mut greet).await?;
    if greet[0] != 0x05 {
        return Err(io::Error::other("前置代理不是有效的 SOCKS5 服务"));
    }
    match greet[1] {
        0x00 => {}
        0x02 => {
            let u = pre.username.as_bytes();
            let p = pre.password.as_bytes();
            if u.len() > 255 || p.len() > 255 {
                return Err(io::Error::other("前置代理认证信息过长"));
            }
            let mut auth_buf = Vec::with_capacity(3 + u.len() + p.len());
            auth_buf.push(0x01);
            auth_buf.push(u.len() as u8);
            auth_buf.extend_from_slice(u);
            auth_buf.push(p.len() as u8);
            auth_buf.extend_from_slice(p);
            stream.write_all(&auth_buf).await?;
            let mut auth_rep = [0u8; 2];
            stream.read_exact(&mut auth_rep).await?;
            if auth_rep[1] != 0x00 {
                return Err(io::Error::other("前置 SOCKS5 代理账号密码认证失败"));
            }
        }
        _ => return Err(io::Error::other("前置 SOCKS5 代理不支持当前认证方式")),
    }

    let clean_host = dest_host.trim_start_matches('[').trim_end_matches(']');
    let mut req = Vec::with_capacity(8 + clean_host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else {
        let hb = clean_host.as_bytes();
        if hb.len() > 255 {
            return Err(io::Error::other("目标代理主机名过长"));
        }
        req.push(0x03);
        req.push(hb.len() as u8);
        req.extend_from_slice(hb);
    }
    req.extend_from_slice(&dest_port.to_be_bytes());
    stream.write_all(&req).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(io::Error::other(format!(
            "前置 SOCKS5 代理连接目标失败 (code=0x{:02x})",
            head[1]
        )));
    }
    let skip_len = match head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut l = [0u8; 1];
            stream.read_exact(&mut l).await?;
            l[0] as usize + 2
        }
        _ => return Err(io::Error::other("前置 SOCKS5 返回未知地址类型")),
    };
    let mut discard = vec![0u8; skip_len];
    stream.read_exact(&mut discard).await?;
    Ok(())
}

// ==================== Smart Proxy Parser (Clash YAML / curl / Port Ranges / URIs / KV) ====================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedProxyItem {
    pub proxy_type: String,
    pub host: String,
    pub port: u16,
    pub proxy_user_name: String,
    pub proxy_password: String,
    pub remark: String,
}

fn clean_quotes(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .replace(['“', '”'], "\"")
        .replace(['‘', '’'], "'")
}

fn normalize_proto(raw: &str, default_proto: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "socks5" | "socks5h" | "socks" | "socks5-tls" | "socks5+tls" => "socks5".into(),
        "http" | "mixed" => "http".into(),
        "https" => "https".into(),
        "ssh" | "ssh-tunnel" => "ssh".into(),
        _ => default_proto.to_owned(),
    }
}

fn shell_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escape = false;
    for ch in line.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escape = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_port_range(port_str: &str) -> Option<(u16, u16)> {
    if let Some((a, b)) = port_str.split_once('-') {
        let start: u16 = a.trim().parse().ok()?;
        let end: u16 = b.trim().parse().ok()?;
        if start > 0 && end >= start && (end - start) <= 200 {
            return Some((start, end));
        }
    }
    let single: u16 = port_str.trim().parse().ok()?;
    if single > 0 {
        Some((single, single))
    } else {
        None
    }
}

fn parse_endpoint_items(
    raw_token: &str,
    default_proto: &str,
    fallback_remark: &str,
) -> Vec<ParsedProxyItem> {
    let token = raw_token.trim().trim_matches('"').trim_matches('\'');
    if token.is_empty() {
        return Vec::new();
    }
    let (proto, rest) = if let Some((scheme, after)) = token.split_once("://") {
        (normalize_proto(scheme, default_proto), after.trim_end_matches('/'))
    } else {
        (default_proto.to_owned(), token)
    };

    let (body, frag_label) = match rest.rsplit_once('#') {
        Some((b, f)) if !b.is_empty() => (b, f.trim()),
        _ => (rest, ""),
    };
    let remark = if !frag_label.is_empty() {
        frag_label.to_owned()
    } else {
        fallback_remark.to_owned()
    };

    let (host, port_range, user, pass) = if let Some((left, right)) = body.rsplit_once('@') {
        // Either user:pass@host:port[-end] or host:port[-end]@user:pass
        if let Some((h, p)) = right.rsplit_once(':') {
            if let Some(pr) = split_port_range(p) {
                let (u, pw) = left.split_once(':').unwrap_or((left, ""));
                (h.trim_matches(['[', ']']), pr, u.to_owned(), pw.to_owned())
            } else if let Some((h2, p2)) = left.rsplit_once(':') {
                let Some(pr2) = split_port_range(p2) else {
                    return Vec::new();
                };
                let (u, pw) = right.split_once(':').unwrap_or((right, ""));
                (h2.trim_matches(['[', ']']), pr2, u.to_owned(), pw.to_owned())
            } else {
                return Vec::new();
            }
        } else if proto == "ssh" {
            let (u, pw) = left.split_once(':').unwrap_or((left, ""));
            (right.trim_matches(['[', ']']), (22, 22), u.to_owned(), pw.to_owned())
        } else {
            return Vec::new();
        }
    } else {
        let parts: Vec<&str> = body.split(':').collect();
        match parts.len() {
            2 => {
                let Some(pr) = split_port_range(parts[1]) else {
                    return Vec::new();
                };
                (parts[0].trim_matches(['[', ']']), pr, String::new(), String::new())
            }
            4.. => {
                let Some(pr) = split_port_range(parts[1]) else {
                    return Vec::new();
                };
                (
                    parts[0].trim_matches(['[', ']']),
                    pr,
                    parts[2].to_owned(),
                    parts[3..].join(":"),
                )
            }
            _ => return Vec::new(),
        }
    };

    if host.is_empty() || host.contains(' ') {
        return Vec::new();
    }

    let mut items = Vec::new();
    for port in port_range.0..=port_range.1 {
        let item_remark = if port_range.0 != port_range.1 && !remark.is_empty() {
            format!("{remark}-{port}")
        } else {
            remark.clone()
        };
        items.push(ParsedProxyItem {
            proxy_type: proto.clone(),
            host: host.to_owned(),
            port,
            proxy_user_name: user.clone(),
            proxy_password: pass.clone(),
            remark: item_remark,
        });
    }
    items
}

fn parse_curl_line(line: &str, default_proto: &str, pending_remark: &str) -> Vec<ParsedProxyItem> {
    let tokens = shell_split(line);
    if tokens.is_empty() || !tokens[0].eq_ignore_ascii_case("curl") {
        return Vec::new();
    }
    let mut proxy_arg = String::new();
    let mut user_arg = String::new();
    let mut forced_proto = default_proto.to_owned();

    let mut i = 1;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        match tok {
            "-x" | "--proxy" => {
                if i + 1 < tokens.len() {
                    proxy_arg = tokens[i + 1].clone();
                    i += 2;
                    continue;
                }
            }
            "--socks5" | "--socks5-hostname" => {
                if i + 1 < tokens.len() {
                    forced_proto = "socks5".into();
                    proxy_arg = tokens[i + 1].clone();
                    i += 2;
                    continue;
                }
            }
            "-U" | "--proxy-user" => {
                if i + 1 < tokens.len() {
                    user_arg = tokens[i + 1].clone();
                    i += 2;
                    continue;
                }
            }
            _ => {
                if let Some(v) = tok.strip_prefix("--proxy=") {
                    proxy_arg = v.to_owned();
                } else if let Some(v) = tok.strip_prefix("--proxy-user=") {
                    user_arg = v.to_owned();
                } else if let Some(v) = tok.strip_prefix("-x") {
                    if !v.is_empty() {
                        proxy_arg = v.to_owned();
                    }
                } else if let Some(v) = tok.strip_prefix("-U") {
                    if !v.is_empty() {
                        user_arg = v.to_owned();
                    }
                }
            }
        }
        i += 1;
    }

    if proxy_arg.is_empty() {
        return Vec::new();
    }
    let mut items = parse_endpoint_items(&proxy_arg, &forced_proto, pending_remark);
    if !user_arg.is_empty() {
        let (u, p) = user_arg.split_once(':').unwrap_or((&user_arg, ""));
        for item in &mut items {
            if item.proxy_user_name.is_empty() {
                item.proxy_user_name = u.to_owned();
                item.proxy_password = p.to_owned();
            }
        }
    }
    items
}

fn parse_clash_yaml_entries(text: &str, default_proto: &str) -> Vec<ParsedProxyItem> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut cur_name = String::new();
    let mut cur_type = String::new();
    let mut cur_host = String::new();
    let mut cur_port: u16 = 0;
    let mut cur_user = String::new();
    let mut cur_pass = String::new();

    let flush = |out: &mut Vec<ParsedProxyItem>,
                 name: &mut String,
                 ptype: &mut String,
                 host: &mut String,
                 port: &mut u16,
                 user: &mut String,
                 pass: &mut String| {
        if !host.is_empty() && *port > 0 {
            let eff_type = if ptype.is_empty() {
                default_proto.to_owned()
            } else {
                normalize_proto(ptype, default_proto)
            };
            out.push(ParsedProxyItem {
                proxy_type: eff_type,
                host: host.clone(),
                port: *port,
                proxy_user_name: user.clone(),
                proxy_password: pass.clone(),
                remark: name.clone(),
            });
        }
        name.clear();
        ptype.clear();
        host.clear();
        *port = 0;
        user.clear();
        pass.clear();
    };

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "listeners:" || trimmed == "proxies:" {
            in_block = true;
            continue;
        }
        // Inline flow mapping `- { name: us-1, type: socks5, server: 1.2.3.4, port: 1080, username: u, password: p }`
        if trimmed.starts_with("- {") && trimmed.ends_with('}') {
            let inner = trimmed
                .trim_start_matches("- {")
                .trim_end_matches('}')
                .trim();
            flush(&mut out, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
            for part in inner.split(',') {
                if let Some((k, v)) = part.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().trim_matches('"').trim_matches('\'');
                    apply_yaml_kv(&key, val, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
                }
            }
            flush(&mut out, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
            continue;
        }

        if trimmed.starts_with("- ") {
            in_block = true;
            flush(&mut out, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
            let after = trimmed.trim_start_matches("- ").trim();
            if let Some((k, v)) = after.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                apply_yaml_kv(&key, val, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
            }
            continue;
        }

        if in_block {
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                apply_yaml_kv(&key, val, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
            }
        }
    }
    flush(&mut out, &mut cur_name, &mut cur_type, &mut cur_host, &mut cur_port, &mut cur_user, &mut cur_pass);
    out
}

#[allow(clippy::too_many_arguments)]
fn apply_yaml_kv(
    key: &str,
    val: &str,
    name: &mut String,
    ptype: &mut String,
    host: &mut String,
    port: &mut u16,
    user: &mut String,
    pass: &mut String,
) {
    match key {
        "name" | "proxy" | "备注" => {
            if name.is_empty() && !val.is_empty() {
                *name = val.to_owned();
            }
        }
        "type" | "protocol" | "协议" => *ptype = val.to_owned(),
        "server" | "host" | "ip" | "主机" | "地址" => *host = val.to_owned(),
        "port" | "端口" => {
            if let Ok(p) = val.parse::<u16>() {
                *port = p;
            }
        }
        "listen" => {
            if let Some((h, p)) = val.rsplit_once(':') {
                if !h.is_empty() {
                    *host = if h == "0.0.0.0" { "127.0.0.1".into() } else { h.to_owned() };
                }
                if let Ok(pn) = p.parse::<u16>() {
                    *port = pn;
                }
            }
        }
        "username" | "user" | "账号" | "用户名" => *user = val.to_owned(),
        "password" | "pass" | "密码" => *pass = val.to_owned(),
        _ => {}
    }
}

/// Smart multi-format proxy parser supporting:
/// - Vendor `curl -U ... -x ...` commands (with optional preceding region/remark lines)
/// - Clash/Mihomo `listeners:` & `proxies:` YAML blocks (and flow mappings)
/// - Port ranges (`127.0.0.1:42001-42020`, `socks5://u:p@host:10001-10005`)
/// - Standard & extended URIs (`http://`, `https://`, `socks5://`, `socks5h://`, `ssh://`, `#remark`)
/// - `host:port:user:pass`, `user:pass@host:port`, `host:port@user:pass`, and key-value blocks.
pub fn parse_proxy_text(raw: &str, default_proto: &str) -> Value {
    let cleaned = clean_quotes(raw);
    let def_proto = normalize_proto(default_proto, "socks5");

    // 1. Check if text looks like Clash/Mihomo YAML (`listeners:` / `proxies:` / `- name:` / `- {`)
    let looks_yaml = cleaned.contains("listeners:")
        || cleaned.contains("proxies:")
        || cleaned.lines().any(|l| {
            let t = l.trim();
            t.starts_with("- name:") || t.starts_with("- {") || t.starts_with("server:")
        });
    if looks_yaml {
        let yaml_items = parse_clash_yaml_entries(&cleaned, &def_proto);
        if !yaml_items.is_empty() {
            return format_parse_output(yaml_items, "clash_yaml");
        }
    }

    // 2. Join line-continued `curl ... \` snippets, then parse line by line.
    let joined = cleaned.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut items = Vec::new();
    let mut pending_remark = String::new();
    let mut kv_host = String::new();
    let mut kv_port: u16 = 0;
    let mut kv_user = String::new();
    let mut kv_pass = String::new();
    let mut kv_type = String::new();
    let mut kv_name = String::new();

    for raw_line in joined.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.to_ascii_lowercase().starts_with("curl ") {
            let found = parse_curl_line(line, &def_proto, &pending_remark);
            if !found.is_empty() {
                items.extend(found);
                pending_remark.clear();
                continue;
            }
        }
        // Key-value block line (e.g. `主机: 1.2.3.4`, `Port: 1080`)
        if let Some((k, v)) = line.split_once('：').or_else(|| {
            if !line.contains("://") {
                line.split_once(':')
            } else {
                None
            }
        }) {
            let key_low = k.trim().to_ascii_lowercase();
            if matches!(
                key_low.as_str(),
                "host" | "server" | "ip" | "主机" | "地址" | "port" | "端口" | "username" | "user" | "账号" | "用户名" | "password" | "pass" | "密码" | "protocol" | "type" | "协议" | "remark" | "备注" | "name"
            ) {
                apply_yaml_kv(
                    &key_low,
                    v.trim().trim_matches('"').trim_matches('\''),
                    &mut kv_name,
                    &mut kv_type,
                    &mut kv_host,
                    &mut kv_port,
                    &mut kv_user,
                    &mut kv_pass,
                );
                continue;
            }
        }

        // Standard URI / host:port / port range
        let parsed = parse_endpoint_items(line, &def_proto, &pending_remark);
        if !parsed.is_empty() {
            items.extend(parsed);
            pending_remark.clear();
        } else if line.len() <= 48 && !line.contains("://") {
            // Treat short non-proxy line right above a `curl` or endpoint as its region/remark label.
            pending_remark = line.to_owned();
        }
    }

    if !kv_host.is_empty() && kv_port > 0 {
        items.push(ParsedProxyItem {
            proxy_type: if kv_type.is_empty() {
                def_proto
            } else {
                normalize_proto(&kv_type, &def_proto)
            },
            host: kv_host,
            port: kv_port,
            proxy_user_name: kv_user,
            proxy_password: kv_pass,
            remark: if kv_name.is_empty() { pending_remark } else { kv_name },
        });
    }

    format_parse_output(items, "smart_text")
}

fn format_parse_output(items: Vec<ParsedProxyItem>, detected_format: &str) -> Value {
    // Format ready-to-import lines compatible with FingerBox backend `/proxy/batch-add`
    let normalized_lines: Vec<String> = items
        .iter()
        .map(|p| {
            let auth = if !p.proxy_user_name.is_empty() || !p.proxy_password.is_empty() {
                format!("{}:{}@", p.proxy_user_name, p.proxy_password)
            } else {
                String::new()
            };
            format!("{}://{}{}:{}", p.proxy_type, auth, p.host, p.port)
        })
        .collect();
    json!({
        "format": detected_format,
        "count": items.len(),
        "items": items,
        "normalizedLines": normalized_lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_parser_handles_curl_clash_yaml_and_port_ranges() {
        let curl_sample = "美国静态住宅\ncurl -U \"user-region-us:Pass_2026\" -x \"isp.decodo.com:10001\" \"https://ip.decodo.com/json\"";
        let r1 = parse_proxy_text(curl_sample, "http");
        assert_eq!(r1["count"], 1);
        assert_eq!(r1["items"][0]["host"], "isp.decodo.com");
        assert_eq!(r1["items"][0]["port"], 10001);
        assert_eq!(r1["items"][0]["proxyUserName"], "user-region-us");
        assert_eq!(r1["items"][0]["remark"], "美国静态住宅");

        let clash_yaml = "listeners:\n  - name: jp-node-1\n    type: mixed\n    listen: 127.0.0.1:42001\n  - name: us-node-2\n    type: socks5\n    listen: 127.0.0.1:42002\n";
        let r2 = parse_proxy_text(clash_yaml, "http");
        assert_eq!(r2["format"], "clash_yaml");
        assert_eq!(r2["count"], 2);
        assert_eq!(r2["items"][0]["port"], 42001);
        assert_eq!(r2["items"][1]["proxyType"], "socks5");
        assert_eq!(r2["items"][1]["remark"], "us-node-2");

        let range_sample = "socks5://alice:bob@127.0.0.1:42001-42003#batch";
        let r3 = parse_proxy_text(range_sample, "http");
        assert_eq!(r3["count"], 3);
        assert_eq!(r3["items"][0]["port"], 42001);
        assert_eq!(r3["items"][2]["port"], 42003);
        assert_eq!(r3["items"][2]["proxyUserName"], "alice");
    }

    #[test]
    fn pre_proxy_config_skips_local_targets_by_default() {
        let cfg = PreProxyConfig {
            enabled: true,
            proxy_type: "socks5".into(),
            host: "127.0.0.1".into(),
            port: 7890,
            username: String::new(),
            password: String::new(),
            skip_local_targets: true,
        };
        assert!(!cfg.is_active_for_target("127.0.0.1"));
        assert!(!cfg.is_active_for_target("192.168.1.10"));
        assert!(cfg.is_active_for_target("isp.decodo.com"));
        assert!(cfg.is_active_for_target("45.77.12.34"));
    }
}
