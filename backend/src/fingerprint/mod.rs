use crate::models::{BrowserFingerPrint, BrowserProfile, IpGeoResult, WindowBoundsRecord};
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::{json, Value};
use std::path::Path;

pub fn country_code_to_lang(code: &str) -> (&'static str, &'static str) {
    match code.to_uppercase().as_str() {
        "CN" => ("zh-CN", "zh-CN,zh;q=0.9,en;q=0.8"),
        "TW" => ("zh-TW", "zh-TW,zh;q=0.9,en;q=0.8"),
        "HK" => ("zh-HK", "zh-HK,zh-TW;q=0.9,en;q=0.8"),
        "JP" => ("ja-JP", "ja-JP,ja;q=0.9,en-US;q=0.8"),
        "KR" => ("ko-KR", "ko-KR,ko;q=0.9,en-US;q=0.8"),
        "GB" => ("en-GB", "en-GB,en;q=0.9"),
        "DE" => ("de-DE", "de-DE,de;q=0.9,en;q=0.8"),
        "FR" => ("fr-FR", "fr-FR,fr;q=0.9,en;q=0.8"),
        "ES" => ("es-ES", "es-ES,es;q=0.9,en;q=0.8"),
        "IT" => ("it-IT", "it-IT,it;q=0.9,en;q=0.8"),
        "RU" => ("ru-RU", "ru-RU,ru;q=0.9,en;q=0.8"),
        "BR" => ("pt-BR", "pt-BR,pt;q=0.9,en;q=0.8"),
        "VN" => ("vi-VN", "vi-VN,vi;q=0.9,en;q=0.8"),
        "TH" => ("th-TH", "th-TH,th;q=0.9,en;q=0.8"),
        "ID" => ("id-ID", "id-ID,id;q=0.9,en;q=0.8"),
        "SG" => ("en-SG", "en-SG,en;q=0.9,zh-CN;q=0.8"),
        "MY" => ("ms-MY", "ms-MY,ms;q=0.9,en;q=0.8"),
        "PH" => ("en-PH", "en-PH,en;q=0.9"),
        "AU" => ("en-AU", "en-AU,en;q=0.9"),
        "CA" => ("en-CA", "en-CA,en;q=0.9,fr-CA;q=0.8"),
        _ => ("en-US", "en-US,en;q=0.9"),
    }
}

/// Generate a coherent, realistic fingerprint matching BitBrowser's schema & C++ fingerprint-chromium capabilities.
pub fn generate_random_fingerprint(preferred_os: Option<&str>) -> BrowserFingerPrint {
    let mut rng = rand::thread_rng();
    let os_choice = match preferred_os {
        Some(s) if s.eq_ignore_ascii_case("macos") || s.eq_ignore_ascii_case("mac") => "macOS",
        Some(s) if s.eq_ignore_ascii_case("linux") => "Linux",
        Some(s) if s.eq_ignore_ascii_case("windows") || s.eq_ignore_ascii_case("win") => "Windows",
        _ => *["Windows", "Windows", "Windows", "macOS", "Linux"]
            .choose(&mut rng)
            .unwrap(),
    };

    let seed: u32 = rng.gen_range(100_000_000..999_999_999);
    let cores = *["4", "6", "8", "12", "16"].choose(&mut rng).unwrap();
    let mem = *["4", "8", "8", "16"].choose(&mut rng).unwrap();
    let res = *[
        "1920x1080",
        "1440x900",
        "1536x864",
        "1600x900",
        "2560x1440",
        "1366x768",
    ]
    .choose(&mut rng)
    .unwrap();
    let brand_version = "148.0.7778.215";
    let major = "148";

    let (os, os_version, platform_version, arch, ua) = match os_choice {
        "macOS" => {
            let (ov, pv, ua_mac) = *[
                ("15", "15.2.0", "10_15_7"),
                ("14", "14.6.1", "10_15_7"),
                ("13", "13.6.7", "10_15_7"),
            ]
            .choose(&mut rng)
            .unwrap();
            (
                "MacIntel",
                ov,
                pv,
                "arm",
                format!(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X {}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
                    ua_mac, major
                ),
            )
        }
        "Linux" => (
            "Linux x86_64",
            "6.6",
            "6.6.0",
            "x86",
            format!(
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
                major
            ),
        ),
        _ => {
            let (ov, pv) = *[("11", "15.0.0"), ("11", "14.0.0"), ("10", "10.0.0")]
                .choose(&mut rng)
                .unwrap();
            (
                "Win32",
                ov,
                pv,
                "x86",
                format!(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
                    major
                ),
            )
        }
    };

    let mac = format!(
        "{:02X}-{:02X}-{:02X}-{:02X}-{:02X}-{:02X}",
        0x02 | (rng.gen::<u8>() & 0xFC),
        rng.gen::<u8>(),
        rng.gen::<u8>(),
        rng.gen::<u8>(),
        rng.gen::<u8>(),
        rng.gen::<u8>()
    );
    let comp_name = format!("DESKTOP-{:06X}", rng.gen_range(0x100000u32..0xFFFFFFu32));
    let (webgl_vendor, webgl_renderer) = match os_choice {
        "macOS" => ("Google Inc. (Apple)", "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)"),
        "Linux" => ("Google Inc. (Mesa)", "ANGLE (Intel, Mesa Intel(R) UHD Graphics 630, OpenGL 4.6)"),
        _ => ("Google Inc. (NVIDIA)", "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    };

    BrowserFingerPrint {
        core_product: "chrome".into(),
        core_version: major.into(),
        ostype: "PC".into(),
        os: os.into(),
        os_name: os_choice.into(),
        os_version: os_version.into(),
        platform_version: platform_version.into(),
        brand: "Chrome".into(),
        brand_version: brand_version.into(),
        architecture: arch.into(),
        bitness: 64,
        user_agent: ua,
        seed,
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
        open_width: 1280,
        open_height: 720,
        resolution_type: "0".into(),
        resolution: res.into(),
        device_pixel_ratio: 1.0,
        font_type: "0".into(),
        canvas: "0".into(),
        web_gl: "0".into(),
        audio_context: "0".into(),
        client_rect_noise_enabled: true,
        hardware_concurrency: cores.into(),
        device_memory: mem.into(),
        do_not_track: "0".into(),
        color_depth: "24".into(),
        disable_gpu: false,
        mute_audio: false,
        disable_notifications: false,
        abort_image: false,
        abort_image_max_size: 10,
        abort_media: false,
        disable_translate_popup: false,
        credentials_enable_service: false,
        disable_clipboard: false,
        memory_saver: false,
        enable_background_mode: false,
        clear_cookies_before_launch: false,
        clear_histories_before_launch: false,
        random_fingerprint_on_launch: false,
        webgl_meta_mode: "0".into(),
        webgl_vendor: webgl_vendor.into(),
        webgl_renderer: webgl_renderer.into(),
        media_device: "0".into(),
        speech_voices: "0".into(),
        device_info_mode: "0".into(),
        computer_name: comp_name,
        mac_address: mac,
        port_scan_protect: true,
        port_scan_whitelist: String::new(),
        ssl_disable_features: String::new(),
        custom_fonts: String::new(),
        custom_plugins: String::new(),
        launch_args: String::new(),
    }
}

/// Build Chromium C++ launch arguments for `adryfish/fingerprint-chromium`,
/// mirroring BitBrowser's `tp()` and `Wa()` anti-detection strategy.
pub fn build_chromium_args(
    profile: &BrowserProfile,
    user_data_dir: &Path,
    debug_port: u16,
    proxy_server: Option<&str>,
    geo: Option<&IpGeoResult>,
    saved_bounds: Option<&WindowBoundsRecord>,
    extra_args: &[String],
) -> Vec<String> {
    build_chromium_args_str(
        profile,
        &user_data_dir.to_string_lossy(),
        debug_port,
        proxy_server,
        geo,
        saved_bounds,
        extra_args,
    )
}

/// String-path variant so the Linux Docker backend preserves Windows host paths cleanly.
pub fn build_chromium_args_str(
    profile: &BrowserProfile,
    user_data_dir: &str,
    debug_port: u16,
    proxy_server: Option<&str>,
    geo: Option<&IpGeoResult>,
    saved_bounds: Option<&WindowBoundsRecord>,
    extra_args: &[String],
) -> Vec<String> {
    let fp = &profile.browser_finger_print;
    let mut args: Vec<String> = vec![
        format!("--user-data-dir={}", user_data_dir),
        format!("--remote-debugging-port={}", debug_port),
        "--remote-allow-origins=*".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-background-mode".into(),
        "--password-store=basic".into(),
        "--metrics-recording-only".into(),
        "--no-service-autorun".into(),
    ];

    // Native C++ fingerprint-chromium flags (zero JS injection!)
    args.push(format!("--fingerprint={}", fp.seed));

    let fp_platform = match fp.os_name.to_lowercase().as_str() {
        "macos" | "mac" => "macos",
        "linux" => "linux",
        _ => "windows",
    };
    args.push(format!("--fingerprint-platform={}", fp_platform));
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
    args.push(format!("--fingerprint-brand={}", brand));
    if !fp.brand_version.trim().is_empty() {
        args.push(format!(
            "--fingerprint-brand-version={}",
            fp.brand_version.trim()
        ));
    }

    if let Ok(cores) = fp.hardware_concurrency.trim().parse::<u32>() {
        if cores > 0 {
            args.push(format!("--fingerprint-hardware-concurrency={}", cores));
        }
    }

    // Native C++ screen dimensions & DPR in fingerprint-chromium (zero JS hook!)
    let res_parts: Vec<&str> = fp.resolution.split(['x', 'X', '×', '*']).collect();
    if res_parts.len() == 2 {
        if let (Ok(sw), Ok(sh)) = (
            res_parts[0].trim().parse::<u32>(),
            res_parts[1].trim().parse::<u32>(),
        ) {
            if sw >= 320 && sh >= 240 {
                args.push(format!("--fingerprint-screen-width={}", sw));
                args.push(format!("--fingerprint-screen-height={}", sh));
            }
        }
    }
    if fp.device_pixel_ratio > 0.0 && fp.device_pixel_ratio.is_finite() {
        args.push(format!(
            "--fingerprint-device-scale-factor={}",
            fp.device_pixel_ratio
        ));
    }

    // Selective spoofing disable list matching fingerprint-chromium flags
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

    // Timezone (auto from IP or manual)
    let tz = if fp.is_ip_create_time_zone {
        geo.map(|g| g.time_zone.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(fp.time_zone.as_str())
    } else {
        fp.time_zone.as_str()
    };
    if !tz.trim().is_empty() {
        args.push(format!("--timezone={}", tz.trim()));
    }

    // Language & Accept-Language
    let (ui_lang, accept_lang) = if fp.is_ip_create_language {
        if let Some(g) = geo {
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
    if !accept_lang.trim().is_empty() {
        args.push(format!("--accept-lang={}", accept_lang.trim()));
    }

    // WebRTC leak protection (BitBrowser modes: 0=proxy/replace, 2=disable, 3=disable_non_proxied_udp)
    if fp.web_rtc == "2" || fp.web_rtc == "3" || proxy_server.is_some() {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into());
        args.push("--disable-non-proxied-udp".into());
    }

    // Proxy server (direct for unauth, or local Rust bridge for auth/SSH)
    // Explicitly bypass loopback so desktop OAuth callbacks (e.g. http://localhost:51944/auth/callback)
    // always reach the local machine directly instead of failing through remote SOCKS5/HTTP proxies.
    if let Some(ps) = proxy_server {
        args.push(format!("--proxy-server={}", ps));
        args.push("--proxy-bypass-list=localhost;127.0.0.1;[::1];*.localhost".into());
    }

    // Window position & size
    if let Some(b) = saved_bounds {
        args.push(format!("--window-position={},{}", b.left, b.top));
        args.push(format!(
            "--window-size={},{}",
            b.width.max(400),
            b.height.max(300)
        ));
    } else {
        let w = fp.open_width.max(400);
        let h = fp.open_height.max(300);
        args.push(format!("--window-size={},{}", w, h));
    }

    if fp.ignore_https_errors {
        args.push("--ignore-certificate-errors".into());
    }
    if fp.disable_gpu {
        args.push("--disable-gpu".into());
    }
    if fp.mute_audio {
        args.push("--mute-audio".into());
    }
    let ssl_blacklist: Vec<&str> = fp
        .ssl_disable_features
        .split([',', ';', ' '])
        .map(|s| s.trim())
        .filter(|s| s.starts_with("0x") && s.len() == 6 && s[2..].chars().all(|c| c.is_ascii_hexdigit()))
        .collect();
    if !ssl_blacklist.is_empty() {
        args.push(format!("--cipher-suite-blacklist={}", ssl_blacklist.join(",")));
    }

    // Custom launch args
    if !fp.launch_args.trim().is_empty() {
        for part in fp.launch_args.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                args.push(trimmed.to_string());
            }
        }
    }
    for a in extra_args {
        if !a.trim().is_empty() {
            args.push(a.trim().to_string());
        }
    }

    // Startup URLs (same order as BitBrowser pp())
    let mut urls: Vec<String> = Vec::new();
    if !profile.platform.trim().is_empty() {
        urls.push(normalize_url(profile.platform.trim()));
    }
    let raw_url = profile.url.trim();
    if !raw_url.is_empty() {
        let parts: Vec<&str> = if raw_url.starts_with("data:") {
            vec![raw_url]
        } else {
            raw_url.split([',', '\n']).collect()
        };
        for u in parts {
            let trimmed = u.trim();
            if !trimmed.is_empty() {
                let nu = normalize_url(trimmed);
                if !urls.contains(&nu) {
                    urls.push(nu);
                }
            }
        }
    }
    // 1:1 BitBrowser preference-driven CLI flags
    if fp.abort_image && fp.abort_image_max_size <= 0 {
        args.push("--blink-settings=imagesEnabled=false".into());
    }
    if fp.abort_media {
        args.push("--autoplay-policy=document-user-activation-required".into());
    }
    // Mobile device emulation (Android / iOS)
    if fp.ostype.eq_ignore_ascii_case("Android") || fp.ostype.eq_ignore_ascii_case("iOS") {
        args.push("--touch-events=enabled".into());
        args.push("--enable-viewport".into());
        args.push("--use-mobile-user-agent".into());
    }
    // SSL feature disable flag (if specified)
    if !fp.ssl_disable_features.trim().is_empty() {
        args.push(format!("--cipher-suite-blacklist={}", fp.ssl_disable_features.trim()));
    }

    // URLs to open
    for u in urls {
        args.push(u);
    }

    args
}

fn normalize_url(raw: &str) -> String {
    if raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("about:")
        || raw.starts_with("chrome://")
        || raw.starts_with("data:")
    {
        raw.to_string()
    } else {
        format!("https://{}", raw)
    }
}

/// Compute `Default/Preferences` overlay mirroring BitBrowser's `lp()` function (1:1 keys).
pub fn build_profile_preferences_patch(profile: &BrowserProfile) -> Value {
    let fp = &profile.browser_finger_print;
    let mut patch = json!({
        "signin": { "allowed": false, "allowed_on_next_startup": false },
        "browser": { "check_default_browser": false },
        "credentials_enable_service": !fp.credentials_enable_service,
        "background_mode": { "enabled": fp.enable_background_mode },
        "performance_tuning": {
            "high_efficiency_mode": { "state": if fp.memory_saver { 1 } else { 0 } }
        }
    });
    if fp.disable_translate_popup {
        patch["translate"] = json!({ "enabled": false });
        patch["translate_ignored_count_for_language"] = json!({ "en": 2 });
    }
    let mut cs = serde_json::Map::new();
    if fp.disable_notifications {
        cs.insert("notifications".into(), json!(2));
    }
    if fp.position == "2" {
        cs.insert("geolocation".into(), json!(2));
    } else if fp.position == "1" {
        cs.insert("geolocation".into(), json!(1));
    }
    if fp.disable_clipboard {
        cs.insert("clipboard".into(), json!(2));
    }
    if fp.abort_image && fp.abort_image_max_size <= 0 {
        cs.insert("images".into(), json!(2));
    }
    if !cs.is_empty() {
        patch["profile"] = json!({ "default_content_setting_values": Value::Object(cs) });
    }
    patch
}

/// Write `Default/Preferences` mirroring BitBrowser's `lp()` function
pub fn prepare_profile_preferences(user_data_dir: &Path, profile: &BrowserProfile) -> anyhow::Result<()> {
    let default_dir = user_data_dir.join("Default");
    std::fs::create_dir_all(&default_dir)?;
    let pref_path = default_dir.join("Preferences");

    let mut prefs: Value = if pref_path.exists() {
        std::fs::read_to_string(&pref_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    } else {
        json!({})
    };

    let patch = build_profile_preferences_patch(profile);
    if let (Some(obj), Some(patch_obj)) = (prefs.as_object_mut(), patch.as_object()) {
        for (k, v) in patch_obj {
            if k == "profile" {
                let mut content_settings = obj
                    .get("profile")
                    .and_then(|p| p.get("default_content_setting_values"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let (Some(cs), Some(pcs)) = (
                    content_settings.as_object_mut(),
                    v.get("default_content_setting_values").and_then(|x| x.as_object()),
                ) {
                    for (ck, cv) in pcs {
                        cs.insert(ck.clone(), cv.clone());
                    }
                }
                let profile_obj = obj.entry("profile").or_insert_with(|| json!({}));
                if let Some(po) = profile_obj.as_object_mut() {
                    po.insert("default_content_setting_values".into(), content_settings);
                }
            } else {
                obj.insert(k.clone(), v.clone());
            }
        }
    }

    std::fs::write(&pref_path, serde_json::to_string_pretty(&prefs)?)?;
    Ok(())
}
