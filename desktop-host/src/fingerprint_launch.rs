use crate::proxy::geo::{country_code_to_lang, IpGeoResult};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{fs, io, path::{Path, PathBuf}};

fn default_true() -> bool {
    true
}
fn default_zero() -> String {
    "0".into()
}
fn default_one() -> String {
    "1".into()
}
fn default_three() -> String {
    "3".into()
}
fn default_os_name() -> String {
    "Windows".into()
}
fn default_brand() -> String {
    "Chrome".into()
}
fn default_dpr() -> f64 {
    1.0
}
fn default_precision() -> String {
    "100".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FingerprintConfig {
    pub core_version: String,
    pub ostype: String,
    pub os: String,
    #[serde(default = "default_os_name")]
    pub os_name: String,
    pub os_version: String,
    pub platform_version: String,
    #[serde(default = "default_brand")]
    pub brand: String,
    pub brand_version: String,
    pub user_agent: String,
    pub seed: u32,
    #[serde(default = "default_true")]
    pub is_ip_create_time_zone: bool,
    pub time_zone: String,
    #[serde(default = "default_three", alias = "webRTC")]
    pub web_rtc: String,
    pub ignore_https_errors: bool,
    #[serde(default = "default_one")]
    pub position: String,
    #[serde(default = "default_true")]
    pub is_ip_create_position: bool,
    pub lat: String,
    pub lng: String,
    #[serde(default = "default_precision")]
    pub precision_data: String,
    #[serde(default = "default_true")]
    pub is_ip_create_language: bool,
    pub languages: String,
    pub is_ip_create_display_language: bool,
    pub display_languages: String,
    pub resolution: String,
    #[serde(default = "default_dpr")]
    pub device_pixel_ratio: f64,
    #[serde(default = "default_zero")]
    pub font_type: String,
    #[serde(default = "default_zero")]
    pub canvas: String,
    #[serde(default = "default_zero")]
    pub web_gl: String,
    #[serde(default = "default_zero")]
    pub audio_context: String,
    #[serde(default = "default_true")]
    pub client_rect_noise_enabled: bool,
    pub hardware_concurrency: String,
    pub ssl_disable_features: String,
}

impl Default for FingerprintConfig {
    fn default() -> Self {
        Self {
            core_version: "148".into(),
            ostype: "PC".into(),
            os: "Win32".into(),
            os_name: "Windows".into(),
            os_version: "11".into(),
            platform_version: "15.0.0".into(),
            brand: "Chrome".into(),
            brand_version: String::new(),
            user_agent: String::new(),
            seed: 0,
            is_ip_create_time_zone: true,
            time_zone: String::new(),
            web_rtc: "3".into(),
            ignore_https_errors: false,
            position: "1".into(),
            is_ip_create_position: true,
            lat: String::new(),
            lng: String::new(),
            precision_data: "100".into(),
            is_ip_create_language: true,
            languages: "en-US,en".into(),
            is_ip_create_display_language: false,
            display_languages: "zh-CN".into(),
            resolution: "1920x1080".into(),
            device_pixel_ratio: 1.0,
            font_type: "0".into(),
            canvas: "0".into(),
            web_gl: "0".into(),
            audio_context: "0".into(),
            client_rect_noise_enabled: true,
            hardware_concurrency: "8".into(),
            ssl_disable_features: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountInfo {
    pub username: String,
    pub password: String,
    pub fa_secret_key: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoFillCredential {
    pub url: String,
    pub username: String,
    pub password: String,
    pub fa_secret_key: String,
}

/// Strip `;q=0.x` weights from Accept-Language lists so Chromium's
/// `navigator.languages` stays clean (e.g. `["en-US","en"]`).
pub fn clean_accept_lang(raw: &str) -> String {
    raw.split(',')
        .map(|part| part.split(';').next().unwrap_or("").trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

/// Build `--proxy-bypass-list` value keeping localhost OAuth callbacks direct
/// while preserving any user-configured proxy blacklist rules.
pub fn build_proxy_bypass_list(raw_blacklist: &str) -> String {
    let mut rules: Vec<String> = vec![
        "localhost".into(),
        "127.0.0.1".into(),
        "[::1]".into(),
        "*.localhost".into(),
    ];
    for rule in raw_blacklist.split(|c: char| c == ',' || c == '\n' || c == ';' || c.is_whitespace())
    {
        let trimmed = rule.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("<-loopback>")
            || trimmed.chars().any(char::is_control)
        {
            continue;
        }
        if !rules.iter().any(|existing| existing == trimmed) {
            rules.push(trimmed.to_owned());
        }
    }
    rules.join(";")
}

fn is_standard_desktop_chrome_ua(ua: &str) -> bool {
    let trimmed = ua.trim();
    let Some(rest) = trimmed.strip_prefix("Mozilla/5.0 (") else {
        return false;
    };
    let Some((platform, tail)) = rest.split_once(") AppleWebKit/537.36 (KHTML, like Gecko) Chrome/") else {
        return false;
    };
    let valid_platform = platform == "Windows NT 10.0; Win64; x64"
        || platform == "X11; Linux x86_64"
        || platform.starts_with("Macintosh; Intel Mac OS X ");
    if !valid_platform {
        return false;
    }
    let Some(version) = tail.strip_suffix(".0.0.0 Safari/537.36") else {
        return false;
    };
    (2..=3).contains(&version.len()) && version.bytes().all(|b| b.is_ascii_digit())
}

/// Build native C++ `fingerprint-chromium` CLI arguments matching `backend/src/fingerprint/mod.rs`
/// and `electron/host-browser.cjs` (zero MAIN-world JS prototype pollution).
pub fn build_fingerprint_flags(
    fp: &FingerprintConfig,
    actual_kernel_major: u32,
    actual_kernel_version: Option<&str>,
    geo: Option<&IpGeoResult>,
    has_proxy: bool,
) -> Vec<String> {
    let mut args = Vec::new();

    if fp.seed > 0 {
        args.push(format!("--fingerprint={}", fp.seed));
    }

    let fp_platform = match fp.os_name.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" => "macos",
        "linux" => "linux",
        _ => "windows",
    };
    args.push(format!("--fingerprint-platform={fp_platform}"));

    if !fp.platform_version.trim().is_empty() {
        args.push(format!(
            "--fingerprint-platform-version={}",
            fp.platform_version.trim()
        ));
    }

    let brand = if fp.brand.trim().is_empty() {
        "Chrome"
    } else {
        fp.brand.trim()
    };
    args.push(format!("--fingerprint-brand={brand}"));

    // Align --fingerprint-brand-version with the actual running Chromium binary
    // so User-Agent, Sec-CH-UA, TLS JA3/JA4, and V8 stay 100% consistent.
    let aligned_brand_version = actual_kernel_version
        .map(str::trim)
        .filter(|v| v.split('.').count() == 4)
        .map(str::to_owned)
        .or_else(|| {
            let bv = fp.brand_version.trim();
            if !bv.is_empty() {
                Some(bv.to_owned())
            } else if actual_kernel_major > 0 {
                Some(format!("{actual_kernel_major}.0.0.0"))
            } else {
                None
            }
        });
    if let Some(bv) = aligned_brand_version {
        args.push(format!("--fingerprint-brand-version={bv}"));
    }

    if let Ok(cores) = fp.hardware_concurrency.trim().parse::<u32>() {
        if cores > 0 {
            args.push(format!("--fingerprint-hardware-concurrency={cores}"));
        }
    }

    let res_parts: Vec<&str> = fp.resolution.split(['x', 'X', '×', '*']).collect();
    if res_parts.len() == 2 {
        if let (Ok(sw), Ok(sh)) = (
            res_parts[0].trim().parse::<u32>(),
            res_parts[1].trim().parse::<u32>(),
        ) {
            if sw >= 320 && sh >= 240 {
                args.push(format!("--fingerprint-screen-width={sw}"));
                args.push(format!("--fingerprint-screen-height={sh}"));
            }
        }
    }

    if fp.device_pixel_ratio > 0.0 && fp.device_pixel_ratio.is_finite() {
        args.push(format!(
            "--fingerprint-device-scale-factor={}",
            fp.device_pixel_ratio
        ));
    }

    // Selective spoofing disable list matching fingerprint-chromium
    let mut disabled_spoofs = Vec::new();
    if fp.font_type == "1" {
        disabled_spoofs.push("font");
    }
    if fp.canvas == "1" {
        disabled_spoofs.push("canvas");
    }
    if fp.web_gl == "1" {
        disabled_spoofs.push("gpu");
    }
    if fp.audio_context == "1" {
        disabled_spoofs.push("audio");
    }
    if !fp.client_rect_noise_enabled {
        disabled_spoofs.push("clientrects");
    }
    if !disabled_spoofs.is_empty() {
        args.push(format!("--disable-spoofing={}", disabled_spoofs.join(",")));
    }

    // Timezone (auto from proxy exit IP or manual)
    let tz = if fp.is_ip_create_time_zone {
        geo.map(|g| g.time_zone.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fp.time_zone.as_str())
    } else {
        fp.time_zone.as_str()
    };
    if !tz.trim().is_empty() {
        args.push(format!("--timezone={}", tz.trim()));
    }

    // Language & Accept-Language
    let (ui_lang, accept_lang) = if fp.is_ip_create_language {
        if let Some(g) = geo.filter(|g| !g.country_code.trim().is_empty()) {
            let (l, al) = country_code_to_lang(&g.country_code);
            (
                if fp.is_ip_create_display_language {
                    l.to_string()
                } else {
                    fp.display_languages.clone()
                },
                al.to_string(),
            )
        } else {
            (fp.display_languages.clone(), fp.languages.clone())
        }
    } else {
        (fp.display_languages.clone(), fp.languages.clone())
    };
    if !ui_lang.trim().is_empty() {
        args.push(format!("--lang={}", ui_lang.trim()));
    }
    let cleaned_accept = clean_accept_lang(&accept_lang);
    if !cleaned_accept.is_empty() {
        args.push(format!("--accept-lang={cleaned_accept}"));
    }

    // WebRTC leak protection
    if fp.web_rtc == "2" || fp.web_rtc == "3" || has_proxy {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into());
        args.push("--disable-non-proxied-udp".into());
    }

    if fp.ignore_https_errors {
        args.push("--ignore-certificate-errors".into());
    }

    let ssl_blacklist: Vec<&str> = fp
        .ssl_disable_features
        .split([',', ';', ' '])
        .map(str::trim)
        .filter(|s| s.starts_with("0x") && s.len() == 6 && s[2..].chars().all(|c| c.is_ascii_hexdigit()))
        .collect();
    if !ssl_blacklist.is_empty() {
        args.push(format!(
            "--cipher-suite-blacklist={}",
            ssl_blacklist.join(",")
        ));
    }

    let is_mobile = fp.ostype.eq_ignore_ascii_case("android") || fp.ostype.eq_ignore_ascii_case("ios");
    if is_mobile {
        args.push("--touch-events=enabled".into());
        args.push("--enable-viewport".into());
        args.push("--use-mobile-user-agent".into());
    }

    // Only pass --user-agent= for mobile or custom non-standard UA strings;
    // on standard desktop Chrome, native C++ --fingerprint-platform + --fingerprint-brand-version
    // synthesize coherent UA + Sec-CH-UA headers with zero override artifacts.
    let ua = fp.user_agent.trim();
    if !ua.is_empty() && (is_mobile || !is_standard_desktop_chrome_ua(ua)) {
        args.push(format!("--user-agent={ua}"));
    }

    args
}

pub fn resolve_geolocation(fp: &FingerprintConfig, geo: Option<&IpGeoResult>) -> Option<(f64, f64, f64)> {
    if fp.position != "1" {
        return None;
    }
    let coords = if fp.is_ip_create_position {
        geo.and_then(|g| {
            (g.latitude.is_finite() && g.longitude.is_finite() && (g.latitude != 0.0 || g.longitude != 0.0))
                .then_some((g.latitude, g.longitude))
        })
    } else {
        match (fp.lat.trim().parse::<f64>(), fp.lng.trim().parse::<f64>()) {
            (Ok(lat), Ok(lon)) if lat.is_finite() && lon.is_finite() => Some((lat, lon)),
            _ => None,
        }
    };
    let accuracy = fp
        .precision_data
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|a| a.is_finite() && *a > 0.0)
        .unwrap_or(100.0);
    coords.map(|(lat, lon)| (lat, lon, accuracy))
}

/// Generate the MV3 ISOLATED-world AutoFill Helper extension matching `electron/host-browser.cjs`.
pub fn prepare_autofill_extension(
    data_dir: &Path,
    profile_id: &str,
    platform: &str,
    url: &str,
    account: Option<&AccountInfo>,
    global_creds: &[AutoFillCredential],
) -> io::Result<Option<PathBuf>> {
    let mut rules: Vec<AutoFillCredential> = Vec::new();
    let mut raw_urls: Vec<String> = url
        .split(['\r', '\n', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let plat = platform.trim();
    if !plat.is_empty() && !raw_urls.iter().any(|u| u == plat) {
        raw_urls.push(plat.to_owned());
    }
    if let Some(acc) = account {
        if !acc.username.is_empty() || !acc.password.is_empty() || !acc.fa_secret_key.is_empty() {
            let targets = if raw_urls.is_empty() {
                vec!["accounts.google.com".to_owned()]
            } else {
                raw_urls
            };
            for u in targets {
                rules.push(AutoFillCredential {
                    url: u,
                    username: acc.username.clone(),
                    password: acc.password.clone(),
                    fa_secret_key: acc.fa_secret_key.clone(),
                });
            }
            let lower_user = acc.username.to_ascii_lowercase();
            let lower_plat = plat.to_ascii_lowercase();
            if lower_user.ends_with("@gmail.com")
                || lower_plat.contains("gmail")
                || lower_plat.contains("google")
            {
                rules.push(AutoFillCredential {
                    url: "https://accounts.google.com/".into(),
                    username: acc.username.clone(),
                    password: acc.password.clone(),
                    fa_secret_key: acc.fa_secret_key.clone(),
                });
            }
        }
    }
    for c in global_creds {
        if !c.url.trim().is_empty() && (!c.username.is_empty() || !c.password.is_empty()) {
            rules.push(c.clone());
        }
    }
    if rules.is_empty() {
        return Ok(None);
    }

    let safe_id: String = profile_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe_id.is_empty() {
        return Ok(None);
    }
    let ext_dir = data_dir.join("AutoFillExt").join(safe_id);
    fs::create_dir_all(&ext_dir)?;

    let manifest = json!({
        "manifest_version": 3,
        "name": "FingerBox AutoFill Helper",
        "version": "1.1.0",
        "content_scripts": [
            {
                "matches": ["http://*/*", "https://*/*"],
                "js": ["content.js"],
                "run_at": "document_idle",
                "all_frames": true
            }
        ]
    });
    fs::write(
        ext_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    let rules_json = serde_json::to_string(&rules)?;
    let content_js = format!(
        r#"(function() {{
  const protoOk = location.protocol === 'http:' || location.protocol === 'https:';
  if (!protoOk) return;
  const rules = {rules_json};
  const host = location.hostname.toLowerCase();
  const href = location.href.toLowerCase();
  const rootDomain = (h) => {{
    const parts = String(h || '').toLowerCase().split('.').filter(Boolean);
    return parts.length >= 2 ? parts.slice(-2).join('.') : parts.join('.');
  }};
  const curRoot = rootDomain(host);
  const match = rules.find((r) => {{
    const raw = String(r.url || '').trim();
    if (!raw) return false;
    try {{
      const u = new URL(/^https?:\/\//i.test(raw) ? raw : 'https://' + raw);
      const rh = u.hostname.toLowerCase();
      if (!rh.includes('.')) return false;
      return host === rh || host.endsWith('.' + rh) || rh.endsWith('.' + host) || (curRoot && curRoot === rootDomain(rh));
    }} catch {{
      return href.includes(raw.toLowerCase());
    }}
  }});
  if (!match) return;

  const extractBase32 = (input) => {{
    let raw = String(input || '').trim();
    if (!raw) return '';
    if (/^otpauth:\/\//i.test(raw)) {{
      try {{
        const s = new URL(raw).searchParams.get('secret');
        if (s) raw = s;
      }} catch {{}}
    }}
    return raw.toUpperCase().replace(/[^A-Z2-7]/g, '');
  }};
  const base32ToBytes = (input) => {{
    const alpha = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
    const cleaned = extractBase32(input);
    let bits = 0, val = 0;
    const out = [];
    for (const ch of cleaned) {{
      const idx = alpha.indexOf(ch);
      if (idx < 0) continue;
      val = (val << 5) | idx;
      bits += 5;
      if (bits >= 8) {{ out.push((val >>> (bits - 8)) & 0xff); bits -= 8; }}
    }}
    return new Uint8Array(out);
  }};
  const sha1 = (bytes) => {{
    const len = bytes.length, bitLen = len * 8;
    const padded = new Uint8Array(Math.ceil((len + 9) / 64) * 64);
    padded.set(bytes);
    padded[len] = 0x80;
    const dv = new DataView(padded.buffer);
    dv.setUint32(padded.length - 8, Math.floor(bitLen / 0x100000000), false);
    dv.setUint32(padded.length - 4, bitLen >>> 0, false);
    let h0 = 0x67452301, h1 = 0xefcdab89, h2 = 0x98badcfe, h3 = 0x10325476, h4 = 0xc3d2e1f0;
    const w = new Int32Array(80);
    const rol = (v, n) => ((v << n) | (v >>> (32 - n))) | 0;
    for (let i = 0; i < padded.length; i += 64) {{
      for (let t = 0; t < 16; t++) w[t] = dv.getInt32(i + t * 4, false);
      for (let t = 16; t < 80; t++) w[t] = rol(w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16], 1);
      let a = h0, b = h1, c = h2, d = h3, e = h4;
      for (let t = 0; t < 80; t++) {{
        let f, k;
        if (t < 20) {{ f = (b & c) | ((~b) & d); k = 0x5a827999; }}
        else if (t < 40) {{ f = b ^ c ^ d; k = 0x6ed9eba1; }}
        else if (t < 60) {{ f = (b & c) | (b & d) | (c & d); k = 0x8f1bbcdc; }}
        else {{ f = b ^ c ^ d; k = 0xca62c1d6; }}
        const tmp = (rol(a, 5) + f + e + k + w[t]) | 0;
        e = d; d = c; c = rol(b, 30); b = a; a = tmp;
      }}
      h0 = (h0 + a) | 0; h1 = (h1 + b) | 0; h2 = (h2 + c) | 0; h3 = (h3 + d) | 0; h4 = (h4 + e) | 0;
    }}
    const out = new Uint8Array(20);
    const odv = new DataView(out.buffer);
    odv.setInt32(0, h0, false); odv.setInt32(4, h1, false); odv.setInt32(8, h2, false);
    odv.setInt32(12, h3, false); odv.setInt32(16, h4, false);
    return out;
  }};
  const computeTotp = (secret) => {{
    const kb = base32ToBytes(secret);
    if (!kb.length) return '';
    const counter = Math.floor(Math.floor(Date.now() / 1000) / 30);
    const msg = new Uint8Array(8);
    const dv = new DataView(msg.buffer);
    dv.setUint32(0, Math.floor(counter / 0x100000000), false);
    dv.setUint32(4, counter >>> 0, false);
    const k = kb.length > 64 ? sha1(kb) : kb;
    const ipad = new Uint8Array(64 + 8), opad = new Uint8Array(84);
    for (let i = 0; i < 64; i++) {{ const b = i < k.length ? k[i] : 0; ipad[i] = b ^ 0x36; opad[i] = b ^ 0x5c; }}
    ipad.set(msg, 64); opad.set(sha1(ipad), 64);
    const sig = sha1(opad);
    const off = sig[19] & 0x0f;
    const code = (((sig[off] & 0x7f) << 24) | ((sig[off + 1] & 0xff) << 16) | ((sig[off + 2] & 0xff) << 8) | (sig[off + 3] & 0xff)) % 1000000;
    return String(code).padStart(6, '0');
  }};

  const isVisible = (el) => {{
    if (!el || el.disabled || el.readOnly) return false;
    if (el.getAttribute('aria-hidden') === 'true' || el.type === 'hidden') return false;
    const st = getComputedStyle(el);
    if (st.display === 'none' || st.visibility === 'hidden' || st.opacity === '0') return false;
    const r = el.getBoundingClientRect();
    return r.width > 10 && r.height > 10;
  }};

  const filledSet = new WeakSet();
  const setVal = (el, val) => {{
    if (!el || !val || filledSet.has(el) || el.value) return false;
    filledSet.add(el);
    try {{ el.focus(); }} catch {{}}
    const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
    if (proto && proto.set) proto.set.call(el, val); else el.value = val;
    el.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
    return true;
  }};

  const findVisible = (selector) => {{
    const all = document.querySelectorAll(selector);
    for (const el of all) {{
      if (isVisible(el)) return el;
    }}
    return null;
  }};

  const fill = () => {{
    if (match.password) {{
      const pwd = findVisible('input[type="password"], input[name="Passwd"], input[autocomplete="current-password"]');
      if (pwd) setVal(pwd, match.password);
    }}
    if (match.faSecretKey) {{
      const otp = findVisible('input#totpPin, input[name="totpPin"], input[autocomplete="one-time-code"], input[name*="totp" i], input[name*="2fa" i], input[aria-label*="code" i][type="tel"], input[aria-label*="验证码"]');
      if (otp) {{
        const code = computeTotp(match.faSecretKey);
        if (code) setVal(otp, code);
      }}
    }}
    if (match.username) {{
      const user = findVisible('input#identifierId, input[type="email"], input[name="identifier"], input[autocomplete="username"], input[name*="user" i], input[name*="email" i], input[name*="login" i]');
      if (user) setVal(user, match.username);
    }}
  }};

  const mount = () => {{
    const root = document.documentElement || document.body;
    if (!root) return;
    fill();
    let debounceTimer = null;
    const scheduleFill = () => {{
      if (debounceTimer) clearTimeout(debounceTimer);
      debounceTimer = setTimeout(fill, 160);
    }};
    const obs = new MutationObserver(scheduleFill);
    obs.observe(root, {{ childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class', 'aria-hidden', 'type'] }});
    window.addEventListener('hashchange', scheduleFill);
    window.addEventListener('popstate', scheduleFill);
    let ticks = 0;
    const iv = setInterval(() => {{
      fill();
      if (++ticks > 150) clearInterval(iv);
    }}, 700);
  }};

  if (document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', mount, {{ once: true }});
  }} else {{
    mount();
  }}
}})();
"#
    );
    fs::write(ext_dir.join("content.js"), content_js)?;
    Ok(Some(ext_dir))
}

fn write_if_changed(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Ok(existing) = fs::read(path) {
        if existing == content {
            return Ok(());
        }
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("无效的扩展文件路径"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut tmp, content)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Generate a lightweight MV3 extension that opens bookmark clicks in a new tab
/// instead of navigating away from the current page.
pub fn prepare_bookmark_new_tab_extension(data_dir: &Path) -> io::Result<PathBuf> {
    let ext_dir = data_dir.join("BookmarkNewTabExt");
    fs::create_dir_all(&ext_dir)?;

    let manifest = json!({
        "manifest_version": 3,
        "name": "FingerBox Bookmark New Tab",
        "version": "1.0.0",
        "permissions": ["tabs", "webNavigation", "storage"],
        "background": {
            "service_worker": "background.js"
        }
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    write_if_changed(&ext_dir.join("manifest.json"), &manifest_bytes)?;

    const BACKGROUND_JS: &str = r#"'use strict';

const STORAGE_KEY = 'fb_bookmark_tab_urls';
const BLANK_URLS = new Set([
  '',
  'about:blank',
  'chrome://newtab/',
  'chrome://new-tab-page/',
  'edge://newtab/',
]);
const BLANK_TITLES = new Set(['', 'New Tab', '新标签页', 'about:blank']);

const lastCommitted = new Map();
const pendingBeforeNav = new Map();
const restoringTabs = new Map();
const openingFromBookmark = new Set();

function isBlankUrl(url) {
  if (!url) return true;
  const trimmed = String(url).trim();
  if (BLANK_URLS.has(trimmed)) return true;
  return trimmed.startsWith('chrome://newtab') || trimmed.startsWith('chrome://new-tab-page');
}

async function persistMap() {
  try {
    const obj = {};
    for (const [id, url] of lastCommitted.entries()) {
      obj[String(id)] = url;
    }
    await chrome.storage.session.set({ [STORAGE_KEY]: obj });
  } catch {}
}

let initPromise = null;
function ensureInit() {
  if (!initPromise) {
    initPromise = (async () => {
      try {
        const stored = await chrome.storage.session.get(STORAGE_KEY);
        const saved = stored && stored[STORAGE_KEY];
        if (saved && typeof saved === 'object') {
          for (const [k, v] of Object.entries(saved)) {
            const id = Number(k);
            if (Number.isInteger(id) && typeof v === 'string' && !lastCommitted.has(id)) {
              lastCommitted.set(id, v);
            }
          }
        }
      } catch {}
      try {
        const tabs = await chrome.tabs.query({});
        for (const tab of tabs) {
          if (typeof tab.id === 'number' && typeof tab.url === 'string' && tab.url) {
            if (!lastCommitted.has(tab.id)) {
              lastCommitted.set(tab.id, tab.url);
            }
          }
        }
        await persistMap();
      } catch {}
    })();
  }
  return initPromise;
}

ensureInit();
chrome.runtime.onStartup?.addListener(() => {
  initPromise = null;
  ensureInit();
});
chrome.runtime.onInstalled?.addListener(() => {
  initPromise = null;
  ensureInit();
});

chrome.tabs.onRemoved.addListener((tabId) => {
  lastCommitted.delete(tabId);
  pendingBeforeNav.delete(tabId);
  restoringTabs.delete(tabId);
  openingFromBookmark.delete(tabId);
  void persistMap();
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  if (restoringTabs.has(tabId)) return;
  if (changeInfo.status === 'complete' && tab && typeof tab.url === 'string' && tab.url) {
    lastCommitted.set(tabId, tab.url);
    void persistMap();
  }
});

chrome.webNavigation.onHistoryStateUpdated.addListener((details) => {
  if (details.frameId !== 0 || restoringTabs.has(details.tabId)) return;
  if (details.url) {
    lastCommitted.set(details.tabId, details.url);
    void persistMap();
  }
});

chrome.webNavigation.onErrorOccurred.addListener((details) => {
  if (details.frameId === 0) {
    pendingBeforeNav.delete(details.tabId);
  }
});

chrome.webNavigation.onBeforeNavigate.addListener((details) => {
  if (details.frameId !== 0) return;
  if (restoringTabs.has(details.tabId) || openingFromBookmark.has(details.tabId)) return;
  if (pendingBeforeNav.has(details.tabId)) return;

  const prevSync = lastCommitted.get(details.tabId) || '';
  const promise = (async () => {
    await ensureInit();
    let url = prevSync || lastCommitted.get(details.tabId) || '';
    let title = '';
    try {
      const tab = await chrome.tabs.get(details.tabId);
      if (tab) {
        title = tab.title || '';
        if (tab.url && tab.url !== details.url) {
          url = tab.url;
        }
      }
    } catch {}
    return { url, title };
  })();
  pendingBeforeNav.set(details.tabId, promise);
});

chrome.webNavigation.onCommitted.addListener((details) => {
  if (details.frameId !== 0) return;
  const pendingPromise = pendingBeforeNav.get(details.tabId);
  pendingBeforeNav.delete(details.tabId);

  void (async () => {
    await ensureInit();

    const restoringUntil = restoringTabs.get(details.tabId);
    if (restoringUntil && Date.now() < restoringUntil) {
      restoringTabs.delete(details.tabId);
      if (details.url) {
        lastCommitted.set(details.tabId, details.url);
        void persistMap();
      }
      return;
    }
    restoringTabs.delete(details.tabId);

    const pending = pendingPromise ? await pendingPromise : null;
    const prevUrl = (pending && pending.url) || lastCommitted.get(details.tabId) || '';
    const prevTitle = (pending && pending.title) || '';
    const qualifiers = Array.isArray(details.transitionQualifiers) ? details.transitionQualifiers : [];
    const isHistoryNav = qualifiers.includes('forward_back');
    const isBookmarkClick = details.transitionType === 'auto_bookmark' && !isHistoryNav;
    const hadRealPage =
      !isBlankUrl(prevUrl) || (!prevUrl && prevTitle && !BLANK_TITLES.has(prevTitle.trim()));

    if (isBookmarkClick && hadRealPage && !openingFromBookmark.has(details.tabId) && details.url) {
      try {
        const tab = await chrome.tabs.get(details.tabId);
        if (tab && !tab.incognito) {
          const created = await chrome.tabs.create({
            url: details.url,
            windowId: tab.windowId,
            index: tab.index + 1,
            active: true,
          });
          if (created && typeof created.id === 'number') {
            openingFromBookmark.add(created.id);
            setTimeout(() => openingFromBookmark.delete(created.id), 4000);
          }

          if (prevUrl !== details.url) {
            restoringTabs.set(details.tabId, Date.now() + 4000);
            try {
              await chrome.tabs.goBack(details.tabId);
            } catch {
              if (prevUrl) {
                try {
                  await chrome.tabs.update(details.tabId, { url: prevUrl });
                } catch {}
              }
            }
            if (prevUrl) {
              lastCommitted.set(details.tabId, prevUrl);
              void persistMap();
            }
            return;
          }
        }
      } catch {}
    }

    if (details.url) {
      lastCommitted.set(details.tabId, details.url);
      void persistMap();
    }
  })();
});
"#;
    write_if_changed(&ext_dir.join("background.js"), BACKGROUND_JS.as_bytes())?;
    Ok(ext_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_full_cpp_fingerprint_flags_and_strips_q_weights() {
        let mut fp = FingerprintConfig::default();
        fp.seed = 424242424;
        fp.os_name = "macOS".into();
        fp.platform_version = "15.2.0".into();
        fp.resolution = "1440x900".into();
        fp.device_pixel_ratio = 2.0;
        fp.hardware_concurrency = "12".into();
        fp.canvas = "0".into();
        fp.web_gl = "1".into();
        fp.client_rect_noise_enabled = false;
        fp.languages = "en-US,en;q=0.9".into();
        let geo = IpGeoResult {
            ip: "1.2.3.4".into(),
            country_name: "United States".into(),
            country_code: "US".into(),
            city: String::new(),
            time_zone: "America/New_York".into(),
            latitude: 40.71,
            longitude: -74.0,
            languages: "en-US,en".into(),
            latency_ms: 10,
        };
        let args = build_fingerprint_flags(&fp, 144, Some("144.0.7559.132"), Some(&geo), true);
        assert!(args.contains(&"--fingerprint=424242424".to_string()));
        assert!(args.contains(&"--fingerprint-platform=macos".to_string()));
        assert!(args.contains(&"--fingerprint-brand-version=144.0.7559.132".to_string()));
        assert!(args.contains(&"--fingerprint-hardware-concurrency=12".to_string()));
        assert!(args.contains(&"--fingerprint-screen-width=1440".to_string()));
        assert!(args.contains(&"--fingerprint-screen-height=900".to_string()));
        assert!(args.contains(&"--fingerprint-device-scale-factor=2".to_string()));
        assert!(args.contains(&"--disable-spoofing=gpu,clientrects".to_string()));
        assert!(args.contains(&"--timezone=America/New_York".to_string()));
        assert!(args.contains(&"--accept-lang=en-US,en".to_string()));
        assert!(args.contains(&"--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()));
    }

    #[test]
    fn bypass_list_keeps_loopback_direct_and_drops_negative_loopback() {
        let bypass = build_proxy_bypass_list("<-loopback>, *.corp.local; 10.0.0.0/8");
        assert_eq!(bypass, "localhost;127.0.0.1;[::1];*.localhost;*.corp.local;10.0.0.0/8");
    }

    #[test]
    fn prepares_bookmark_new_tab_extension_idempotently() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let ext_dir = prepare_bookmark_new_tab_extension(dir.path())?;
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(ext_dir.join("manifest.json"))?)?;
        assert_eq!(manifest["manifest_version"], 3);
        assert_eq!(manifest["background"]["service_worker"], "background.js");
        let bg = fs::read_to_string(ext_dir.join("background.js"))?;
        assert!(bg.contains("auto_bookmark"));
        assert!(bg.contains("chrome.tabs.create"));
        assert!(bg.contains("chrome.tabs.goBack"));
        // Calling a second time should succeed without rewriting.
        let ext_dir2 = prepare_bookmark_new_tab_extension(dir.path())?;
        assert_eq!(ext_dir, ext_dir2);
        Ok(())
    }
}
