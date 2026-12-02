use crate::fingerprint::country_code_to_lang;
use crate::models::IpGeoResult;
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use md5::{Digest, Md5};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, Mutex};
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub proxy_type: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl ProxyConfig {
    pub fn credential_hash(&self) -> String {
        let raw = format!(
            "{}:{}:{}:{}:{}",
            self.proxy_type, self.host, self.port, self.username, self.password
        );
        let mut hasher = Md5::new();
        hasher.update(raw.as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn is_direct(&self) -> bool {
        self.proxy_type.is_empty()
            || self.proxy_type.eq_ignore_ascii_case("noproxy")
            || self.host.trim().is_empty()
            || self.port == 0
    }

    pub fn needs_local_bridge(&self) -> bool {
        if self.is_direct() {
            return false;
        }
        if self.proxy_type.eq_ignore_ascii_case("ssh") {
            return true;
        }
        // Authenticated HTTP/HTTPS/SOCKS5 proxies need local loopback bridge so Chromium
        // never pops up an auth dialog and needs zero extension hack
        !self.username.is_empty() || !self.password.is_empty()
    }

    pub fn direct_chrome_proxy_arg(&self) -> String {
        let scheme = match self.proxy_type.to_lowercase().as_str() {
            "socks5" => "socks5",
            "https" => "https",
            _ => "http",
        };
        format!("{}://{}:{}", scheme, self.host.trim(), self.port)
    }
}

struct BridgeEntry {
    local_port: u16,
    local_scheme: String, // "http" or "socks5"
    browser_ids: HashSet<String>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    ssh_child: Option<Child>,
}

/// In-process Rust proxy bridge pool mirroring BitBrowser's `is` (deduplicated by MD5 hash + refcounted).
#[derive(Clone, Default)]
pub struct ProxyBridgePool {
    entries: Arc<Mutex<HashMap<String, BridgeEntry>>>,
}

impl ProxyBridgePool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Acquire a local proxy URL (`http://127.0.0.1:<port>` or `socks5://127.0.0.1:<port>`)
    /// for a browser profile. Reuses existing bridge if credentials match!
    pub async fn acquire(&self, browser_id: &str, cfg: &ProxyConfig) -> Result<(String, String)> {
        let key = cfg.credential_hash();
        {
            let mut map = self.entries.lock().await;
            if let Some(entry) = map.get_mut(&key) {
                entry.browser_ids.insert(browser_id.to_string());
                let url = format!("{}://127.0.0.1:{}", entry.local_scheme, entry.local_port);
                info!("Reusing proxy bridge {} for browser {}", url, browser_id);
                return Ok((key, url));
            }
        }

        if cfg.proxy_type.eq_ignore_ascii_case("ssh") {
            let (local_port, child) = spawn_ssh_socks5_tunnel(cfg).await?;
            let url = format!("socks5://127.0.0.1:{}", local_port);
            let mut map = self.entries.lock().await;
            let mut set = HashSet::new();
            set.insert(browser_id.to_string());
            map.insert(
                key.clone(),
                BridgeEntry {
                    local_port,
                    local_scheme: "socks5".into(),
                    browser_ids: set,
                    shutdown_tx: None,
                    ssh_child: Some(child),
                },
            );
            info!("Started SSH SOCKS5 tunnel {} for browser {}", url, browser_id);
            return Ok((key, url));
        }

        // Start in-process async HTTP/CONNECT bridge forwarding to upstream HTTP or SOCKS5 with auth
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let local_port = listener.local_addr()?.port();
        let (tx, mut rx) = oneshot::channel::<()>();
        let upstream = cfg.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => {
                        break;
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((client, _)) => {
                                let up = upstream.clone();
                                tokio::spawn(async move {
                                    if let Err(e) = handle_local_http_proxy_client(client, up).await {
                                        let msg = e.to_string();
                                        if !msg.contains("early eof") && !msg.contains("connection reset") {
                                            warn!("proxy bridge conn closed: {}", msg);
                                        }
                                    }
                                });
                            }
                            Err(e) => {
                                error!("proxy bridge accept error: {}", e);
                                break;
                            }
                        }
                    }
                }
            }
        });

        let url = format!("http://127.0.0.1:{}", local_port);
        let mut map = self.entries.lock().await;
        let mut set = HashSet::new();
        set.insert(browser_id.to_string());
        map.insert(
            key.clone(),
            BridgeEntry {
                local_port,
                local_scheme: "http".into(),
                browser_ids: set,
                shutdown_tx: Some(tx),
                ssh_child: None,
            },
        );
        info!("Started local auth proxy bridge {} -> {}:{}", url, cfg.host, cfg.port);
        Ok((key, url))
    }

    pub async fn release(&self, browser_id: &str, key: &str) {
        let mut map = self.entries.lock().await;
        if let Some(entry) = map.get_mut(key) {
            entry.browser_ids.remove(browser_id);
            if entry.browser_ids.is_empty() {
                if let Some(mut entry) = map.remove(key) {
                    if let Some(tx) = entry.shutdown_tx.take() {
                        let _ = tx.send(());
                    }
                    if let Some(mut child) = entry.ssh_child.take() {
                        let _ = child.kill().await;
                    }
                    info!("Destroyed unused proxy bridge on port {}", entry.local_port);
                }
            }
        }
    }

    pub async fn shutdown_all(&self) {
        let mut map = self.entries.lock().await;
        for (_, mut entry) in map.drain() {
            if let Some(tx) = entry.shutdown_tx.take() {
                let _ = tx.send(());
            }
            if let Some(mut child) = entry.ssh_child.take() {
                let _ = child.kill().await;
            }
        }
    }
}

async fn spawn_ssh_socks5_tunnel(cfg: &ProxyConfig) -> Result<(u16, Child)> {
    // Pick a free ephemeral port
    let probe = TcpListener::bind("127.0.0.1:0").await?;
    let port = probe.local_addr()?.port();
    drop(probe);

    let target = if cfg.username.is_empty() {
        cfg.host.clone()
    } else {
        format!("{}@{}", cfg.username, cfg.host)
    };
    let mut cmd = Command::new("ssh");
    cmd.args([
        "-N",
        "-D",
        &format!("127.0.0.1:{}", port),
        "-p",
        &cfg.port.to_string(),
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "BatchMode=yes",
        "-o",
        "ServerAliveInterval=30",
        &target,
    ]);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let child = cmd.spawn().map_err(|e| anyhow!("Failed to spawn ssh tunnel: {}", e))?;

    // Wait briefly until port accepts connections
    for _ in 0..20 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return Ok((port, child));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Ok((port, child))
}

/// Handle one local HTTP proxy connection from Chromium and tunnel it to either:
/// - Upstream HTTP/HTTPS proxy with `Proxy-Authorization: Basic ...`
/// - Upstream SOCKS5 proxy with RFC 1929 username/password auth (remote DNS via ATYP=0x03!)
async fn handle_local_http_proxy_client(mut client: TcpStream, up: ProxyConfig) -> Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = client.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > 65536 {
            return Err(anyhow!("HTTP proxy header too large"));
        }
    };

    let head_str = String::from_utf8_lossy(&buf[..header_end]);
    let first_line = head_str.lines().next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 3 {
        return Err(anyhow!("Malformed HTTP proxy request"));
    }
    let method = parts[0];
    let target = parts[1];
    let is_connect = method.eq_ignore_ascii_case("CONNECT");

    let (dst_host, dst_port) = if is_connect {
        parse_host_port(target, 443)?
    } else if let Ok(u) = url::Url::parse(target) {
        let h = u.host_str().ok_or_else(|| anyhow!("No host in URL"))?.to_string();
        let p = u.port_or_known_default().unwrap_or(80);
        (h, p)
    } else {
        // Fallback to Host header
        let host_hdr = head_str
            .lines()
            .skip(1)
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("host") {
                    Some(v.trim())
                } else {
                    None
                }
            })
            .ok_or_else(|| anyhow!("Missing Host header"))?;
        parse_host_port(host_hdr, 80)?
    };

    if up.proxy_type.eq_ignore_ascii_case("socks5") {
        // Connect to upstream SOCKS5 and perform RFC 1928 + RFC 1929 auth + CONNECT (remote DNS!)
        let mut up_stream = TcpStream::connect((up.host.as_str(), up.port)).await?;
        socks5_handshake(&mut up_stream, &up.username, &up.password, &dst_host, dst_port).await?;

        if is_connect {
            client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
            let leftover = &buf[header_end + 4..];
            if !leftover.is_empty() {
                up_stream.write_all(leftover).await?;
            }
        } else {
            // Rewrite absolute-form URL to origin-form for direct HTTP through SOCKS5
            let rewritten = rewrite_proxy_request_to_origin(&buf, header_end)?;
            up_stream.write_all(&rewritten).await?;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut up_stream).await;
    } else {
        // Upstream HTTP/HTTPS proxy with Proxy-Authorization injection
        let mut up_stream = TcpStream::connect((up.host.as_str(), up.port)).await?;
        let auth_val = BASE64.encode(format!("{}:{}", up.username, up.password));
        let mut out = Vec::with_capacity(buf.len() + 128);
        out.extend_from_slice(&buf[..header_end]);
        out.extend_from_slice(format!("\r\nProxy-Authorization: Basic {}\r\n\r\n", auth_val).as_bytes());
        out.extend_from_slice(&buf[header_end + 4..]);
        up_stream.write_all(&out).await?;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut up_stream).await;
    }

    Ok(())
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_host_port(s: &str, default_port: u16) -> Result<(String, u16)> {
    if let Some(stripped) = s.strip_prefix('[') {
        if let Some((host, rest)) = stripped.split_once(']') {
            let port = rest
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(default_port);
            return Ok((host.to_string(), port));
        }
    }
    if let Some((h, p)) = s.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Ok((h.to_string(), port));
        }
    }
    Ok((s.to_string(), default_port))
}

fn rewrite_proxy_request_to_origin(buf: &[u8], header_end: usize) -> Result<Vec<u8>> {
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_url = parts.next().unwrap_or("/");
    let version = parts.next().unwrap_or("HTTP/1.1");

    let path = if let Ok(u) = url::Url::parse(raw_url) {
        let mut p = u.path().to_string();
        if let Some(q) = u.query() {
            p.push('?');
            p.push_str(q);
        }
        p
    } else {
        raw_url.to_string()
    };

    let mut out = format!("{} {} {}\r\n", method, path, version);
    for line in lines {
        if !line.to_ascii_lowercase().starts_with("proxy-connection:")
            && !line.to_ascii_lowercase().starts_with("proxy-authorization:")
        {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&buf[header_end + 4..]);
    Ok(bytes)
}

async fn socks5_handshake(
    stream: &mut TcpStream,
    username: &str,
    password: &str,
    dst_host: &str,
    dst_port: u16,
) -> Result<()> {
    let use_auth = !username.is_empty() || !password.is_empty();
    if use_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut resp = [0u8; 2];
    stream.read_exact(&mut resp).await?;
    if resp[0] != 0x05 {
        return Err(anyhow!("Invalid SOCKS5 version: {}", resp[0]));
    }
    match resp[1] {
        0x00 => {}
        0x02 => {
            let ub = username.as_bytes();
            let pb = password.as_bytes();
            let mut auth = Vec::with_capacity(3 + ub.len() + pb.len());
            auth.push(0x01);
            auth.push(ub.len() as u8);
            auth.extend_from_slice(ub);
            auth.push(pb.len() as u8);
            auth.extend_from_slice(pb);
            stream.write_all(&auth).await?;
            let mut aresp = [0u8; 2];
            stream.read_exact(&mut aresp).await?;
            if aresp[1] != 0x00 {
                return Err(anyhow!("SOCKS5 username/password authentication failed"));
            }
        }
        other => return Err(anyhow!("Unsupported SOCKS5 auth method: {}", other)),
    }

    // Send CONNECT with domain name (ATYP=0x03) so DNS resolves at proxy side (zero DNS leak)
    let hb = dst_host.as_bytes();
    if hb.len() > 255 {
        return Err(anyhow!("Destination host too long"));
    }
    let mut req = Vec::with_capacity(7 + hb.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, hb.len() as u8]);
    req.extend_from_slice(hb);
    req.extend_from_slice(&dst_port.to_be_bytes());
    stream.write_all(&req).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(anyhow!("SOCKS5 connect rejected: code={}", head[1]));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut skip = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut skip).await?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await?;
        }
        _ => return Err(anyhow!("Unknown SOCKS5 address type")),
    }
    Ok(())
}

/// Check proxy connectivity & fetch exit IP geolocation (mirrors BitBrowser `zm()` / `Rm`).
pub async fn check_proxy_and_geo(cfg: &ProxyConfig) -> Result<IpGeoResult> {
    let start = Instant::now();

    if cfg.is_direct() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(12))
            .build()?;
        return fetch_geo_with_client(&client, start).await;
    }

    let proxy_type = cfg.proxy_type.to_lowercase();
    if proxy_type == "socks5" {
        // Like BitBrowser `Rm.socks5`: try socks5h (remote DNS) first, fallback to socks5
        for scheme in ["socks5h", "socks5"] {
            if let Ok(proxy) = build_reqwest_proxy(scheme, cfg) {
                if let Ok(client) = reqwest::Client::builder()
                    .proxy(proxy)
                    .timeout(Duration::from_secs(12))
                    .build()
                {
                    if let Ok(geo) = fetch_geo_with_client(&client, start).await {
                        return Ok(geo);
                    }
                }
            }
        }
        return Err(anyhow!("SOCKS5 代理连接失败"));
    }

    if proxy_type == "ssh" {
        let (port, mut child) = spawn_ssh_socks5_tunnel(cfg).await?;
        let local_cfg = ProxyConfig {
            proxy_type: "socks5".into(),
            host: "127.0.0.1".into(),
            port,
            username: String::new(),
            password: String::new(),
        };
        let res = match build_reqwest_proxy("socks5h", &local_cfg) {
            Ok(proxy) => {
                let client = reqwest::Client::builder()
                    .proxy(proxy)
                    .timeout(Duration::from_secs(12))
                    .build()?;
                fetch_geo_with_client(&client, start).await
            }
            Err(e) => Err(e),
        };
        let _ = child.kill().await;
        return res;
    }

    // HTTP / HTTPS proxy
    let proxy = build_reqwest_proxy("http", cfg)?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(12))
        .build()?;
    fetch_geo_with_client(&client, start)
        .await
        .map_err(|e| anyhow!("代理连接失败: {}", e))
}

fn build_reqwest_proxy(scheme: &str, cfg: &ProxyConfig) -> Result<reqwest::Proxy> {
    let raw_host = cfg.host.trim();
    let effective_host = if raw_host == "127.0.0.1" || raw_host.eq_ignore_ascii_case("localhost") {
        // Inside Docker container, 127.0.0.1 points to the container itself; route to host gateway
        if std::path::Path::new("/.dockerenv").exists() {
            "host.docker.internal"
        } else {
            raw_host
        }
    } else {
        raw_host
    };
    let url = format!("{}://{}:{}", scheme, effective_host, cfg.port);
    let mut proxy = reqwest::Proxy::all(&url)?;
    if !cfg.username.is_empty() || !cfg.password.is_empty() {
        proxy = proxy.basic_auth(&cfg.username, &cfg.password);
    }
    Ok(proxy)
}

async fn fetch_geo_with_client(client: &reqwest::Client, start: Instant) -> Result<IpGeoResult> {
    // Provider 1: ip-api.com (fast, returns timezone, lat/lon, country, city)
    if let Ok(resp) = client
        .get("http://ip-api.com/json/?fields=status,country,countryCode,city,lat,lon,timezone,query&lang=zh-CN")
        .send()
        .await
    {
        if let Ok(v) = resp.json::<Value>().await {
            if v.get("status").and_then(|s| s.as_str()) == Some("success") {
                let ip = v["query"].as_str().unwrap_or("").to_string();
                let cc = v["countryCode"].as_str().unwrap_or("US").to_string();
                let (lang, _) = country_code_to_lang(&cc);
                return Ok(IpGeoResult {
                    ip,
                    country_name: v["country"].as_str().unwrap_or("").to_string(),
                    country_code: cc,
                    city: v["city"].as_str().unwrap_or("").to_string(),
                    time_zone: v["timezone"].as_str().unwrap_or("America/New_York").to_string(),
                    latitude: v["lat"].as_f64().unwrap_or(0.0),
                    longitude: v["lon"].as_f64().unwrap_or(0.0),
                    languages: lang.to_string(),
                    latency_ms: start.elapsed().as_millis() as i64,
                });
            }
        }
    }

    // Provider 2: ipwho.is (HTTPS fallback)
    if let Ok(resp) = client.get("https://ipwho.is/").send().await {
        if let Ok(v) = resp.json::<Value>().await {
            if v.get("success").and_then(|s| s.as_bool()) == Some(true) {
                let ip = v["ip"].as_str().unwrap_or("").to_string();
                let cc = v["country_code"].as_str().unwrap_or("US").to_string();
                let (lang, _) = country_code_to_lang(&cc);
                return Ok(IpGeoResult {
                    ip,
                    country_name: v["country"].as_str().unwrap_or("").to_string(),
                    country_code: cc,
                    city: v["city"].as_str().unwrap_or("").to_string(),
                    time_zone: v["timezone"]["id"].as_str().unwrap_or("America/New_York").to_string(),
                    latitude: v["latitude"].as_f64().unwrap_or(0.0),
                    longitude: v["longitude"].as_f64().unwrap_or(0.0),
                    languages: lang.to_string(),
                    latency_ms: start.elapsed().as_millis() as i64,
                });
            }
        }
    }

    // Provider 3: ipinfo.io
    if let Ok(resp) = client.get("https://ipinfo.io/json").send().await {
        if let Ok(v) = resp.json::<Value>().await {
            if let Some(ip) = v.get("ip").and_then(|s| s.as_str()) {
                let cc = v["country"].as_str().unwrap_or("US").to_string();
                let (lang, _) = country_code_to_lang(&cc);
                let (lat, lon) = v["loc"]
                    .as_str()
                    .and_then(|s| s.split_once(','))
                    .map(|(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0)))
                    .unwrap_or((0.0, 0.0));
                return Ok(IpGeoResult {
                    ip: ip.to_string(),
                    country_name: cc.clone(),
                    country_code: cc,
                    city: v["city"].as_str().unwrap_or("").to_string(),
                    time_zone: v["timezone"].as_str().unwrap_or("America/New_York").to_string(),
                    latitude: lat,
                    longitude: lon,
                    languages: lang.to_string(),
                    latency_ms: start.elapsed().as_millis() as i64,
                });
            }
        }
    }

    Err(anyhow!("所有 IP 检测节点均无法连接"))
}
