use crate::{
    proxy::{check_proxy_and_geo, ProxyConfig},
    Host, Request,
};
use fingerbox_host::native_launch::{NativeProxy, ProxyCredentials, Scheme};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io,
    num::NonZeroU16,
    path::Path,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const GEO_CACHE_TTL: Duration = Duration::from_secs(300);

fn geo_cache() -> &'static Mutex<HashMap<String, (Instant, crate::proxy::geo::IpGeoResult)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, crate::proxy::geo::IpGeoResult)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn shared_runtime() -> io::Result<&'static tokio::runtime::Runtime> {
    static RT: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    match RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(rt) => Ok(rt),
        Err(msg) => Err(io::Error::other(msg.clone())),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    #[serde(default = "direct")]
    proxy_type: String,
    #[serde(default)]
    host: String,
    #[serde(default, deserialize_with = "port_number")]
    port: u16,
    #[serde(default, alias = "username")]
    proxy_user_name: String,
    #[serde(default, alias = "password")]
    proxy_password: String,
}

fn direct() -> String {
    "noproxy".into()
}

fn port_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    let value = Value::deserialize(deserializer)?;
    match &value {
        Value::Number(n) => n.as_u64().and_then(|p| u16::try_from(p).ok()),
        Value::String(s) if s.trim().is_empty() => Some(0),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        Value::Null => Some(0),
        _ => None,
    }
    .ok_or_else(|| serde::de::Error::custom("代理端口无效"))
}

pub(super) fn check(data_dir: &Path, input: Value) -> io::Result<Value> {
    Ok(json!(lookup_with_data_dir(data_dir, input, &|| false)?))
}

pub(super) fn lookup_with_data_dir(
    data_dir: &Path,
    input: Value,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<crate::proxy::geo::IpGeoResult> {
    lookup_with_data_dir_cached(data_dir, input, cancelled, false)
}

pub(super) fn lookup_with_data_dir_cached(
    data_dir: &Path,
    input: Value,
    cancelled: &dyn Fn() -> bool,
    allow_cache: bool,
) -> io::Result<crate::proxy::geo::IpGeoResult> {
    let input: Input = serde_json::from_value(input)?;
    let kind = input.proxy_type.to_ascii_lowercase();
    if !matches!(
        kind.as_str(),
        "noproxy" | "http" | "https" | "socks5" | "ssh"
    ) {
        return Err(io::Error::other("不支持此代理类型"));
    }
    let host = input.host.trim();
    if kind != "noproxy"
        && (input.port == 0
            || host.is_empty()
            || host.starts_with('-')
            || host
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || "/@?#\\".contains(c)))
    {
        return Err(io::Error::other("代理地址或端口无效"));
    }

    // If a global Pre-Proxy chain (e.g. local Clash) is enabled and applies to this target proxy,
    // spin up a short-lived local Relay so IP/Geo verification traverses the exact same chain.
    let pre_cfg = crate::pre_proxy::load_config(data_dir);
    let pre_active = matches!(kind.as_str(), "http" | "https" | "socks5")
        && pre_cfg.is_active_for_target(host);
    let cache_key = format!(
        "{}|{}|{}|{}|{}|{}:{}",
        kind,
        host,
        input.port,
        input.proxy_user_name,
        pre_active,
        if pre_active { pre_cfg.host.as_str() } else { "" },
        if pre_active { pre_cfg.port } else { 0 }
    );
    if allow_cache {
        if let Ok(mut cache) = geo_cache().lock() {
            if let Some((ts, cached)) = cache.get(&cache_key) {
                if ts.elapsed() < GEO_CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
            cache.retain(|_, (ts, _)| ts.elapsed() < GEO_CACHE_TTL);
        }
    }

    let _temp_relay = if pre_active {
        let scheme = match kind.as_str() {
            "https" => Scheme::Https,
            "socks5" => Scheme::Socks5,
            _ => Scheme::Http,
        };
        let port_nz = NonZeroU16::new(input.port)
            .ok_or_else(|| io::Error::other("代理端口无效"))?;
        let native = NativeProxy {
            scheme,
            host: fingerbox_host::native_launch::Host::try_from(host.to_owned())
                .map_err(io::Error::other)?,
            port: port_nz,
        };
        let creds = if !input.proxy_user_name.is_empty() || !input.proxy_password.is_empty() {
            Some(ProxyCredentials {
                username: input.proxy_user_name.clone(),
                password: input.proxy_password.clone(),
            })
        } else {
            None
        };
        Some(crate::proxy_relay::Relay::start_with_pre_proxy(
            &native,
            creds,
            Some(pre_cfg),
        )?)
    } else {
        None
    };

    let config = if let Some(relay) = &_temp_relay {
        ProxyConfig {
            proxy_type: "http".into(),
            host: "127.0.0.1".into(),
            port: relay.port(),
            username: String::new(),
            password: String::new(),
        }
    } else {
        ProxyConfig {
            proxy_type: kind,
            host: host.into(),
            port: input.port,
            username: input.proxy_user_name,
            password: input.proxy_password,
        }
    };
    let result = lookup_with_timeout(check_proxy_and_geo(&config), cancelled)?;
    if let Ok(mut cache) = geo_cache().lock() {
        cache.insert(cache_key, (Instant::now(), result.clone()));
    }
    Ok(result)
}

pub(super) fn lookup_ssh(
    port: u16,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<crate::proxy::geo::IpGeoResult> {
    lookup_with_timeout(
        crate::proxy::check_ssh_tunnel(port, std::time::Instant::now()),
        cancelled,
    )
}

fn lookup_with_timeout(
    check: impl std::future::Future<Output = anyhow::Result<crate::proxy::geo::IpGeoResult>>,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<crate::proxy::geo::IpGeoResult> {
    let rt = shared_runtime()?;
    rt.block_on(async {
        let mut pending = Box::pin(tokio::time::timeout(Duration::from_secs(12), check));
        loop {
            if cancelled() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消代理检测"));
            }
            if let Ok(result) =
                tokio::time::timeout(Duration::from_millis(50), pending.as_mut()).await
            {
                return result
                    .map_err(|_| io::Error::other("代理检测超时"))?
                    .map_err(io::Error::other);
            }
        }
    })
}

pub(super) fn run(host: &Host, req: &Request) -> io::Result<Value> {
    if req.session.is_empty() {
        return Err(io::Error::other("请先登录桌面客户端"));
    }
    if req.method == "checkAgent" {
        return check(&host.data_dir, req.params.clone());
    }
    let id = req.params["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| io::Error::other("缺少代理 ID"))?;
    let input = host.service_request(&req.session, "/proxy/check-plan", Some(json!({"id":id})))?;
    if input["id"].as_str() != Some(id) {
        return Err(io::Error::other("服务端返回了其他代理"));
    }
    let result = check(&host.data_dir, input);
    let saved = host.service_request(
        &req.session,
        "/proxy/check-result",
        Some(json!({"id":id,"ok":result.is_ok(),"geo":result.as_ref().ok()})),
    );
    result?;
    let proxy = saved?;
    if proxy["id"].as_str() != Some(id) {
        return Err(io::Error::other("服务端未确认代理检测结果"));
    }
    Ok(proxy)
}
