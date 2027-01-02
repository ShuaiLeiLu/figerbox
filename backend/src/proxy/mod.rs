pub mod geo;
use anyhow::{anyhow, Result};
use geo::{country_code_to_lang, IpGeoResult};
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub proxy_type: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl ProxyConfig {
    pub fn is_direct(&self) -> bool {
        self.proxy_type.is_empty()
            || self.proxy_type.eq_ignore_ascii_case("noproxy")
            || self.host.trim().is_empty()
            || self.port == 0
    }
}

pub async fn spawn_ssh_socks5_tunnel(cfg: &ProxyConfig) -> Result<(u16, Child)> {
    // Pick a free ephemeral port
    let probe = TcpListener::bind("127.0.0.1:0").await?;
    let port = probe.local_addr()?.port();
    drop(probe);

    let host = cfg.host.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    if host.is_empty()
        || cfg.port == 0
        || host.starts_with('-')
        || cfg.username.starts_with('-')
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".:_-".contains(&c))
        || !cfg
            .username
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(anyhow!("SSH 代理地址无效"));
    }
    let mut cmd = Command::new("ssh");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.kill_on_drop(true);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.args([
        "-N",
        "-T",
        "-S",
        "none",
        "-D",
        &format!("127.0.0.1:{}", port),
        "-p",
        &cfg.port.to_string(),
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ForwardX11=no",
        "-o",
        "PermitLocalCommand=no",
        "-o",
        "IgnoreUnknown=ForkAfterAuthentication",
        "-o",
        "ForkAfterAuthentication=no",
        "-o",
        "ServerAliveInterval=30",
        "-o",
        "ExitOnForwardFailure=yes",
    ]);
    if !cfg.username.is_empty() {
        cmd.args(["-l", &cfg.username]);
    }
    cmd.args(["--", host]);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| anyhow!("无法启动系统 OpenSSH：{e}"))?;

    // Wait briefly until port accepts connections
    for _ in 0..60 {
        if child.try_wait()?.is_some() {
            return Err(anyhow!("SSH 代理连接失败，请确认主机密钥及认证配置"));
        }
        if let Ok(mut socket) = TcpStream::connect(("127.0.0.1", port)).await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            // A loopback port can be claimed between reservation and spawn.
            // Require a SOCKS5 greeting and verify SSH is still running.
            let hello = tokio::time::timeout(Duration::from_millis(300), async {
                let mut reply = [0; 2];
                socket.write_all(&[5, 1, 0]).await?;
                socket.read_exact(&mut reply).await?;
                Ok::<_, std::io::Error>(reply == [5, 0])
            })
            .await;
            if matches!(hello, Ok(Ok(true))) {
                tokio::time::sleep(Duration::from_millis(150)).await;
                if child.try_wait()?.is_none() {
                    return Ok((port, child));
                }
                return Err(anyhow!("SSH 未能建立本机转发，请重试"));
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Err(anyhow!("SSH 代理连接超时"))
}

/// Check proxy connectivity & fetch exit IP geolocation (mirrors BitBrowser `zm()` / `Rm`).
pub async fn check_proxy_and_geo(cfg: &ProxyConfig) -> Result<IpGeoResult> {
    let start = Instant::now();

    if cfg.is_direct() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(5))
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
                    .connect_timeout(Duration::from_secs(3))
                    .timeout(Duration::from_secs(5))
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
        let res = check_ssh_tunnel(port, start).await;
        let _ = child.kill().await;
        return res;
    }

    // HTTP / HTTPS proxy
    let proxy = build_reqwest_proxy(
        if proxy_type == "https" {
            "https"
        } else {
            "http"
        },
        cfg,
    )?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(5))
        .build()?;
    fetch_geo_with_client(&client, start)
        .await
        .map_err(|e| anyhow!("代理连接失败: {}", e))
}

pub async fn check_ssh_tunnel(port: u16, start: Instant) -> Result<IpGeoResult> {
    let proxy = reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}"))?;
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(5))
        .build()?;
    fetch_geo_with_client(&client, start).await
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
    let mut url = reqwest::Url::parse(&format!("{scheme}://localhost"))?;
    let ipv6;
    let address = if effective_host.parse::<std::net::Ipv6Addr>().is_ok() {
        ipv6 = format!("[{effective_host}]");
        &ipv6
    } else {
        effective_host
    };
    url.set_host(Some(address))?;
    url.set_port(Some(cfg.port))
        .map_err(|_| anyhow!("代理端口无效"))?;
    let mut proxy = reqwest::Proxy::all(url)?;
    if !cfg.username.is_empty() || !cfg.password.is_empty() {
        proxy = proxy.basic_auth(&cfg.username, &cfg.password);
    }
    Ok(proxy)
}

fn observed_ip(value: &Value) -> Option<std::net::IpAddr> {
    value.as_str()?.trim().parse().ok()
}

fn observed_country(value: &Value) -> String {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| s.len() == 2 && s.bytes().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or_default()
        .to_ascii_uppercase()
}

async fn fetch_geo_ip_api(client: reqwest::Client, start: Instant) -> Option<IpGeoResult> {
    let resp = client
        .get("http://ip-api.com/json/?fields=status,country,countryCode,city,lat,lon,timezone,query&lang=zh-CN")
        .send()
        .await
        .ok()?;
    let v = resp.json::<Value>().await.ok()?;
    let (Some("success"), Some(ip)) = (v["status"].as_str(), observed_ip(&v["query"])) else {
        return None;
    };
    let cc = observed_country(&v["countryCode"]);
    let (lang, _) = country_code_to_lang(&cc);
    Some(IpGeoResult {
        ip: ip.to_string(),
        country_name: v["country"].as_str().unwrap_or("").to_string(),
        country_code: cc,
        city: v["city"].as_str().unwrap_or("").to_string(),
        time_zone: v["timezone"].as_str().unwrap_or("America/New_York").to_string(),
        latitude: v["lat"].as_f64().unwrap_or(0.0),
        longitude: v["lon"].as_f64().unwrap_or(0.0),
        languages: lang.to_string(),
        latency_ms: start.elapsed().as_millis() as i64,
    })
}

async fn fetch_geo_ipwho(client: reqwest::Client, start: Instant) -> Option<IpGeoResult> {
    let resp = client.get("https://ipwho.is/").send().await.ok()?;
    let v = resp.json::<Value>().await.ok()?;
    let (Some(true), Some(ip)) = (v["success"].as_bool(), observed_ip(&v["ip"])) else {
        return None;
    };
    let cc = observed_country(&v["country_code"]);
    let (lang, _) = country_code_to_lang(&cc);
    Some(IpGeoResult {
        ip: ip.to_string(),
        country_name: v["country"].as_str().unwrap_or("").to_string(),
        country_code: cc,
        city: v["city"].as_str().unwrap_or("").to_string(),
        time_zone: v["timezone"]["id"]
            .as_str()
            .unwrap_or("America/New_York")
            .to_string(),
        latitude: v["latitude"].as_f64().unwrap_or(0.0),
        longitude: v["longitude"].as_f64().unwrap_or(0.0),
        languages: lang.to_string(),
        latency_ms: start.elapsed().as_millis() as i64,
    })
}

async fn fetch_geo_ipinfo(client: reqwest::Client, start: Instant) -> Option<IpGeoResult> {
    let resp = client.get("https://ipinfo.io/json").send().await.ok()?;
    let v = resp.json::<Value>().await.ok()?;
    let ip = observed_ip(&v["ip"])?;
    let cc = observed_country(&v["country"]);
    let (lang, _) = country_code_to_lang(&cc);
    let (lat, lon) = v["loc"]
        .as_str()
        .and_then(|s| s.split_once(','))
        .map(|(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0)))
        .unwrap_or((0.0, 0.0));
    Some(IpGeoResult {
        ip: ip.to_string(),
        country_name: cc.clone(),
        country_code: cc,
        city: v["city"].as_str().unwrap_or("").to_string(),
        time_zone: v["timezone"]
            .as_str()
            .unwrap_or("America/New_York")
            .to_string(),
        latitude: lat,
        longitude: lon,
        languages: lang.to_string(),
        latency_ms: start.elapsed().as_millis() as i64,
    })
}

async fn fetch_geo_with_client(client: &reqwest::Client, start: Instant) -> Result<IpGeoResult> {
    // Race all three GeoIP providers concurrently and take the fastest valid response.
    let mut set = tokio::task::JoinSet::new();
    set.spawn(fetch_geo_ip_api(client.clone(), start));
    set.spawn(fetch_geo_ipwho(client.clone(), start));
    set.spawn(fetch_geo_ipinfo(client.clone(), start));

    while let Some(joined) = set.join_next().await {
        if let Ok(Some(result)) = joined {
            set.abort_all();
            return Ok(result);
        }
    }

    Err(anyhow!("所有 IP 检测节点均无法连接"))
}
