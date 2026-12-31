use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, Ipv6Addr},
    num::NonZeroU16,
};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkGuard {
    // An empty saved value means this is the first observation for the rule.
    pub previous_ip: Option<String>,
    pub previous_country: Option<String>,
}

impl NetworkGuard {
    pub fn enabled(&self) -> bool {
        self.previous_ip.is_some() || self.previous_country.is_some()
    }

    pub fn verify(&self, ip: &str, country: &str) -> Result<(), String> {
        if let Some(old) = self.previous_ip.as_deref().filter(|s| !s.is_empty()) {
            let unchanged = match (old.parse::<IpAddr>(), ip.parse::<IpAddr>()) {
                (Ok(previous), Ok(current)) => previous == current,
                _ => old == ip,
            };
            if !ip.is_empty() && !unchanged {
                return Err(format!("IP 已发生变化 ({old} -> {ip})，已按配置禁止打开"));
            }
        }
        if let Some(old) = self.previous_country.as_deref().filter(|s| !s.is_empty()) {
            if !country.is_empty() && !old.eq_ignore_ascii_case(country) {
                return Err(format!(
                    "国家/地区已发生变化 ({old} -> {country})，已按配置禁止打开"
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct WindowFlag(String);

impl TryFrom<String> for WindowFlag {
    type Error = &'static str;

    fn try_from(flag: String) -> Result<Self, Self::Error> {
        let trimmed = flag.trim();
        if !trimmed.starts_with("--")
            || trimmed.len() <= 2
            || trimmed.len() > 512
            || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("启动参数格式无效");
        }
        let lower = trimmed.to_ascii_lowercase();
        let key = lower.split('=').next().unwrap_or(&lower);
        const BLOCKED_PREFIXES: &[&str] = &[
            "--user-data-dir",
            "--proxy-server",
            "--proxy-pac-url",
            "--load-extension",
            "--disable-extensions-except",
            "--remote-debugging-port",
            "--remote-debugging-pipe",
            "--gpu-launcher",
            "--utility-cmd-prefix",
            "--renderer-cmd-prefix",
            "--browser-subprocess-path",
            "--ppapi-plugin-launcher",
        ];
        if BLOCKED_PREFIXES.contains(&key) {
            return Err("出于安全考虑不支持覆盖此系统启动参数");
        }
        Ok(Self(trimmed.to_owned()))
    }
}

impl AsRef<std::ffi::OsStr> for WindowFlag {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_ref()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Http,
    Https,
    Socks5,
    Ssh,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Host(String);

impl Host {
    #[allow(dead_code)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Host {
    type Error = &'static str;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        if let Ok(ip) = raw.parse::<IpAddr>() {
            return Ok(Self(match ip {
                IpAddr::V4(ip) => ip.to_string(),
                IpAddr::V6(ip) => format!("[{ip}]"),
            }));
        }
        if let Some(ip) = raw
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .and_then(|s| s.parse::<Ipv6Addr>().ok())
        {
            return Ok(Self(format!("[{ip}]")));
        }
        let name = raw.strip_suffix('.').unwrap_or(&raw);
        if name.len() > 253
            || !name.split('.').all(|part| {
                !part.is_empty()
                    && part.len() <= 63
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err("代理主机名称无效");
        }
        Ok(Self(raw.to_ascii_lowercase()))
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeProxy {
    pub scheme: Scheme,
    pub host: Host,
    pub port: NonZeroU16,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProxyCredentials {
    pub username: String,
    pub password: String,
}

impl ProxyCredentials {
    pub fn validate(&self, scheme: &Scheme) -> Result<(), &'static str> {
        match scheme {
            Scheme::Socks5
                if !(1..=255).contains(&self.username.len())
                    || !(1..=255).contains(&self.password.len()) =>
            {
                Err("SOCKS5 代理用户名和密码均须为 1–255 字节")
            }
            Scheme::Http | Scheme::Https
                if self.username.contains(':')
                    || self
                        .username
                        .chars()
                        .chain(self.password.chars())
                        .any(char::is_control) =>
            {
                Err("HTTP 代理凭证含有不支持的字符")
            }
            Scheme::Ssh
                if self.username.starts_with('-')
                    || !self
                        .username
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)) =>
            {
                Err("SSH 代理用户名格式无效")
            }
            _ => Ok(()),
        }
    }
}

impl std::fmt::Display for NativeProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scheme = match self.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Socks5 => "socks5",
            Scheme::Ssh => "ssh",
        };
        write!(f, "{scheme}://{}:{}", self.host.0, self.port)
    }
}
