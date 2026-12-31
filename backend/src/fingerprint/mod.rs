use crate::models::{BrowserFingerPrint, BrowserProfile, IpGeoResult, WindowBoundsRecord};
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::proxy::geo::country_code_to_lang;

/// Fingerprint perturbation tier inspired by Moltskin-Browser:
/// - `Stealth`: disables Canvas/WebGL/Audio/ClientRects noise so high-sensitivity
///   ML anti-fraud engines (FingerprintJS Pro, payment/ad risk engines) see zero noise anomalies.
/// - `Isolation`: enables deterministic C++ noise for same-host multi-account hash decorrelation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseMode {
    Stealth,
    Isolation,
}

impl NoiseMode {
    pub fn from_opt(raw: Option<&str>) -> Self {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("stealth") => Self::Stealth,
            _ => Self::Isolation,
        }
    }
}

#[derive(Clone, Copy)]
struct PlatformChoice {
    os_version: &'static str,
    platform_version: &'static str,
    weight: f64,
}

#[derive(Clone, Copy)]
struct ScreenWindowChoice {
    resolution: &'static str,
    dpr: f64,
    open_width: i64,
    open_height: i64,
}

#[derive(Clone, Copy)]
struct HardwareTemplate {
    os_name: &'static str,
    os_platform: &'static str,
    arch: &'static str,
    webgl_vendor: &'static str,
    webgl_renderer: &'static str,
    weight: f64,
    platforms: &'static [PlatformChoice],
    cores: &'static [&'static str],
    memories: &'static [&'static str],
    screens: &'static [ScreenWindowChoice],
}

const WIN_PLATFORMS: &[PlatformChoice] = &[
    PlatformChoice { os_version: "11", platform_version: "15.0.0", weight: 55.0 },
    PlatformChoice { os_version: "11", platform_version: "14.0.0", weight: 25.0 },
    PlatformChoice { os_version: "10", platform_version: "10.0.0", weight: 20.0 },
];

const WIN_DESKTOP_SCREENS: &[ScreenWindowChoice] = &[
    ScreenWindowChoice { resolution: "1920x1080", dpr: 1.0, open_width: 1440, open_height: 900 },
    ScreenWindowChoice { resolution: "1920x1080", dpr: 1.0, open_width: 1600, open_height: 920 },
    ScreenWindowChoice { resolution: "2560x1440", dpr: 1.0, open_width: 1600, open_height: 960 },
    ScreenWindowChoice { resolution: "2560x1440", dpr: 1.25, open_width: 1680, open_height: 1000 },
    ScreenWindowChoice { resolution: "1600x900", dpr: 1.0, open_width: 1360, open_height: 780 },
];

const WIN_LAPTOP_SCREENS: &[ScreenWindowChoice] = &[
    ScreenWindowChoice { resolution: "1920x1080", dpr: 1.25, open_width: 1440, open_height: 880 },
    ScreenWindowChoice { resolution: "1536x864", dpr: 1.25, open_width: 1360, open_height: 760 },
    ScreenWindowChoice { resolution: "1440x900", dpr: 1.0, open_width: 1280, open_height: 780 },
    ScreenWindowChoice { resolution: "1366x768", dpr: 1.0, open_width: 1240, open_height: 680 },
];

const MAC_M1_M2_PLATFORMS: &[PlatformChoice] = &[
    PlatformChoice { os_version: "15", platform_version: "15.2.0", weight: 45.0 },
    PlatformChoice { os_version: "14", platform_version: "14.6.1", weight: 40.0 },
    PlatformChoice { os_version: "13", platform_version: "13.6.7", weight: 15.0 },
];

const MAC_M3_PLATFORMS: &[PlatformChoice] = &[
    PlatformChoice { os_version: "15", platform_version: "15.2.0", weight: 55.0 },
    PlatformChoice { os_version: "14", platform_version: "14.6.1", weight: 45.0 },
];

const MAC_M4_PLATFORMS: &[PlatformChoice] = &[
    PlatformChoice { os_version: "15", platform_version: "15.2.0", weight: 65.0 },
    PlatformChoice { os_version: "15", platform_version: "15.3.1", weight: 35.0 },
];

const MAC_AIR_13_SCREENS: &[ScreenWindowChoice] = &[
    ScreenWindowChoice { resolution: "1440x900", dpr: 2.0, open_width: 1280, open_height: 780 },
    ScreenWindowChoice { resolution: "1470x956", dpr: 2.0, open_width: 1320, open_height: 820 },
];

const MAC_PRO_SCREENS: &[ScreenWindowChoice] = &[
    ScreenWindowChoice { resolution: "1512x982", dpr: 2.0, open_width: 1360, open_height: 840 },
    ScreenWindowChoice { resolution: "1728x1117", dpr: 2.0, open_width: 1520, open_height: 940 },
    ScreenWindowChoice { resolution: "2560x1440", dpr: 2.0, open_width: 1600, open_height: 960 },
];

const LINUX_PLATFORMS: &[PlatformChoice] = &[
    PlatformChoice { os_version: "6.8", platform_version: "6.8.0", weight: 55.0 },
    PlatformChoice { os_version: "6.6", platform_version: "6.6.0", weight: 45.0 },
];

const LINUX_SCREENS: &[ScreenWindowChoice] = &[
    ScreenWindowChoice { resolution: "1920x1080", dpr: 1.0, open_width: 1440, open_height: 900 },
    ScreenWindowChoice { resolution: "2560x1440", dpr: 1.0, open_width: 1600, open_height: 960 },
    ScreenWindowChoice { resolution: "1600x900", dpr: 1.0, open_width: 1360, open_height: 780 },
    ScreenWindowChoice { resolution: "1440x900", dpr: 1.0, open_width: 1280, open_height: 780 },
];

const WINDOWS_TEMPLATES: &[HardwareTemplate] = &[
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (NVIDIA)",
        webgl_renderer: "ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 22.0,
        platforms: WIN_PLATFORMS,
        cores: &["8", "12", "16"],
        memories: &["8", "16"],
        screens: WIN_DESKTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (NVIDIA)",
        webgl_renderer: "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 20.0,
        platforms: WIN_PLATFORMS,
        cores: &["6", "8", "12"],
        memories: &["8", "16"],
        screens: WIN_DESKTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (Intel)",
        webgl_renderer: "ANGLE (Intel, Intel(R) Iris(R) Xe Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 20.0,
        platforms: WIN_PLATFORMS,
        cores: &["8", "12"],
        memories: &["8", "16"],
        screens: WIN_LAPTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (Intel)",
        webgl_renderer: "ANGLE (Intel, Intel(R) UHD Graphics 770 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 12.0,
        platforms: WIN_PLATFORMS,
        cores: &["4", "6", "8", "12"],
        memories: &["8", "16"],
        screens: WIN_DESKTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (AMD)",
        webgl_renderer: "ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 12.0,
        platforms: WIN_PLATFORMS,
        cores: &["6", "8", "12"],
        memories: &["8", "16"],
        screens: WIN_DESKTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (NVIDIA)",
        webgl_renderer: "ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 8.0,
        platforms: WIN_PLATFORMS,
        cores: &["8", "12", "16"],
        memories: &["16", "32"],
        screens: WIN_DESKTOP_SCREENS,
    },
    HardwareTemplate {
        os_name: "Windows",
        os_platform: "Win32",
        arch: "x86",
        webgl_vendor: "Google Inc. (AMD)",
        webgl_renderer: "ANGLE (AMD, AMD Radeon(TM) 780M Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)",
        weight: 6.0,
        platforms: WIN_PLATFORMS,
        cores: &["8", "16"],
        memories: &["8", "16"],
        screens: WIN_LAPTOP_SCREENS,
    },
];

const MACOS_TEMPLATES: &[HardwareTemplate] = &[
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M1, Unspecified Version)",
        weight: 18.0,
        platforms: MAC_M1_M2_PLATFORMS,
        cores: &["8"],
        memories: &["8"],
        screens: MAC_AIR_13_SCREENS,
    },
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)",
        weight: 24.0,
        platforms: MAC_M1_M2_PLATFORMS,
        cores: &["8"],
        memories: &["8", "16"],
        screens: MAC_AIR_13_SCREENS,
    },
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M2 Pro, Unspecified Version)",
        weight: 14.0,
        platforms: MAC_M1_M2_PLATFORMS,
        cores: &["10", "12"],
        memories: &["16"],
        screens: MAC_PRO_SCREENS,
    },
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)",
        weight: 20.0,
        platforms: MAC_M3_PLATFORMS,
        cores: &["8"],
        memories: &["8", "16"],
        screens: MAC_AIR_13_SCREENS,
    },
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M3 Pro, Unspecified Version)",
        weight: 10.0,
        platforms: MAC_M3_PLATFORMS,
        cores: &["11", "12"],
        memories: &["16"],
        screens: MAC_PRO_SCREENS,
    },
    HardwareTemplate {
        os_name: "macOS",
        os_platform: "MacIntel",
        arch: "arm",
        webgl_vendor: "Google Inc. (Apple)",
        webgl_renderer: "ANGLE (Apple, ANGLE Metal Renderer: Apple M4, Unspecified Version)",
        weight: 14.0,
        platforms: MAC_M4_PLATFORMS,
        cores: &["10"],
        memories: &["16"],
        screens: MAC_PRO_SCREENS,
    },
];

const LINUX_TEMPLATES: &[HardwareTemplate] = &[
    HardwareTemplate {
        os_name: "Linux",
        os_platform: "Linux x86_64",
        arch: "x86",
        webgl_vendor: "Google Inc. (Mesa)",
        webgl_renderer: "ANGLE (Intel, Mesa Intel(R) UHD Graphics 630, OpenGL 4.6)",
        weight: 35.0,
        platforms: LINUX_PLATFORMS,
        cores: &["4", "6", "8"],
        memories: &["8", "16"],
        screens: LINUX_SCREENS,
    },
    HardwareTemplate {
        os_name: "Linux",
        os_platform: "Linux x86_64",
        arch: "x86",
        webgl_vendor: "Google Inc. (Mesa)",
        webgl_renderer: "ANGLE (Intel, Mesa Intel(R) Iris(R) Xe Graphics, OpenGL 4.6)",
        weight: 30.0,
        platforms: LINUX_PLATFORMS,
        cores: &["8", "12"],
        memories: &["8", "16"],
        screens: LINUX_SCREENS,
    },
    HardwareTemplate {
        os_name: "Linux",
        os_platform: "Linux x86_64",
        arch: "x86",
        webgl_vendor: "Google Inc. (AMD)",
        webgl_renderer: "ANGLE (AMD, AMD Radeon RX 6600 (RADV NAVI23), OpenGL 4.6)",
        weight: 20.0,
        platforms: LINUX_PLATFORMS,
        cores: &["6", "8", "12"],
        memories: &["16"],
        screens: LINUX_SCREENS,
    },
    HardwareTemplate {
        os_name: "Linux",
        os_platform: "Linux x86_64",
        arch: "x86",
        webgl_vendor: "Google Inc. (NVIDIA)",
        webgl_renderer: "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060/PCIe/SSE2, OpenGL 4.6)",
        weight: 15.0,
        platforms: LINUX_PLATFORMS,
        cores: &["8", "12", "16"],
        memories: &["16"],
        screens: LINUX_SCREENS,
    },
];

#[derive(Clone)]
struct HardwareCandidate {
    os_name: &'static str,
    os_platform: &'static str,
    os_version: &'static str,
    platform_version: &'static str,
    arch: &'static str,
    webgl_vendor: &'static str,
    webgl_renderer: &'static str,
    cores: &'static str,
    memory: &'static str,
    resolution: &'static str,
    dpr: f64,
    open_width: i64,
    open_height: i64,
    signature: String,
    weight: f64,
}

fn format_dpr_key(dpr: f64) -> String {
    if (dpr.fract()).abs() < 1e-6 {
        format!("{:.0}", dpr)
    } else {
        format!("{:.2}", dpr)
    }
}

/// Canonical clustering signature of the visible hardware/OS/display tuple.
pub fn hardware_signature(fp: &BrowserFingerPrint) -> String {
    let os_key = format!(
        "{}:{}:{}",
        fp.os_name.trim().to_ascii_lowercase(),
        fp.platform_version.trim(),
        fp.architecture.trim().to_ascii_lowercase(),
    );
    let gpu = fp.webgl_renderer.trim();
    let res = fp.resolution.trim().to_ascii_lowercase();
    let dpr = format_dpr_key(if fp.device_pixel_ratio > 0.0 && fp.device_pixel_ratio.is_finite() {
        fp.device_pixel_ratio
    } else {
        1.0
    });
    format!(
        "{}|{}|{}|{}|{}@{}|{}x{}",
        os_key,
        gpu,
        fp.hardware_concurrency.trim(),
        fp.device_memory.trim(),
        res,
        dpr,
        fp.open_width,
        fp.open_height,
    )
}

/// OS-version-independent pure hardware tuple (`gpu|cores|mem|screen@dpr|window`)
/// used as secondary tie-breaker so sampling without replacement avoids reusing
/// identical hardware differing only in OS minor version.
pub fn hardware_tuple_signature(sig: &str) -> &str {
    sig.split_once('|').map(|(_, rest)| rest).unwrap_or(sig)
}

fn expand_candidates(os_choice: &str) -> Vec<HardwareCandidate> {
    let templates = match os_choice {
        "macOS" => MACOS_TEMPLATES,
        "Linux" => LINUX_TEMPLATES,
        _ => WINDOWS_TEMPLATES,
    };
    let mut out = Vec::new();
    for t in templates {
        let total_plat_w: f64 = t.platforms.iter().map(|p| p.weight).sum::<f64>().max(1.0);
        let combo_count = (t.cores.len() * t.memories.len() * t.screens.len()).max(1) as f64;
        for p in t.platforms {
            let cand_w = (t.weight * (p.weight / total_plat_w)) / combo_count;
            for &cores in t.cores {
                for &memory in t.memories {
                    for s in t.screens {
                        let sig = format!(
                            "{}:{}:{}|{}|{}|{}|{}@{}|{}x{}",
                            t.os_name.to_ascii_lowercase(),
                            p.platform_version,
                            t.arch,
                            t.webgl_renderer,
                            cores,
                            memory,
                            s.resolution,
                            format_dpr_key(s.dpr),
                            s.open_width,
                            s.open_height,
                        );
                        out.push(HardwareCandidate {
                            os_name: t.os_name,
                            os_platform: t.os_platform,
                            os_version: p.os_version,
                            platform_version: p.platform_version,
                            arch: t.arch,
                            webgl_vendor: t.webgl_vendor,
                            webgl_renderer: t.webgl_renderer,
                            cores,
                            memory,
                            resolution: s.resolution,
                            dpr: s.dpr,
                            open_width: s.open_width,
                            open_height: s.open_height,
                            signature: sig,
                            weight: cand_w,
                        });
                    }
                }
            }
        }
    }
    out
}

fn pick_weighted<'a, R: Rng>(rng: &mut R, items: &[&'a HardwareCandidate]) -> &'a HardwareCandidate {
    let total: f64 = items.iter().map(|c| c.weight.max(0.0001)).sum();
    let mut roll = rng.gen::<f64>() * total;
    for &item in items {
        roll -= item.weight.max(0.0001);
        if roll <= 0.0 {
            return item;
        }
    }
    items[items.len() - 1]
}

fn parse_resolution(raw: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = raw.split(['x', 'X', '×', '*']).collect();
    if parts.len() != 2 {
        return None;
    }
    let w = parts[0].trim().parse::<i64>().ok()?;
    let h = parts[1].trim().parse::<i64>().ok()?;
    (w > 0 && h > 0).then_some((w, h))
}

fn parse_version_major_minor(raw: &str) -> Option<(u32, u32)> {
    let mut it = raw.trim().split('.');
    let major = it.next()?.parse::<u32>().ok()?;
    let minor = it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    Some((major, minor))
}

fn infer_ua_os_family(ua: &str) -> Option<&'static str> {
    let lower = ua.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("iphone") || lower.contains("ipad") || lower.contains("cpu os") {
        Some("ios")
    } else if lower.contains("android") {
        Some("android")
    } else if lower.contains("windows") {
        Some("windows")
    } else if lower.contains("macintosh") || lower.contains("mac os x") {
        Some("macos")
    } else if lower.contains("linux") || lower.contains("x11;") {
        Some("linux")
    } else {
        None
    }
}

/// Validate cross-field hardware/OS/GPU/UA/display coherence (inspired by Moltskin's 5-rule checker).
/// Returns `Err(human_readable_chinese_message)` when a contradictory hardware combo is detected.
pub fn validate_fingerprint_compatibility(fp: &BrowserFingerPrint) -> Result<(), String> {
    let os_family = match fp.os_name.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" | "darwin" => "macos",
        "linux" => "linux",
        _ => "windows",
    };
    let ostype = fp.ostype.trim().to_ascii_lowercase();
    let is_mobile = ostype == "android" || ostype == "ios";
    let target_family = if ostype == "android" {
        "android"
    } else if ostype == "ios" {
        "ios"
    } else {
        os_family
    };

    let gpu_text = format!("{} {}", fp.webgl_vendor, fp.webgl_renderer).to_ascii_lowercase();

    // 1. OS family vs WebGL GPU backend family.
    if !gpu_text.trim().is_empty() {
        if (gpu_text.contains("apple") || gpu_text.contains("metal renderer"))
            && target_family != "macos"
            && target_family != "ios"
        {
            return Err(format!(
                "WebGL 显卡（{}）仅适用于 macOS/iOS 平台，不能搭配 {}，请调整操作系统或重新随机生成指纹。",
                fp.webgl_renderer.trim(),
                fp.os_name
            ));
        }
        if (gpu_text.contains("direct3d") || gpu_text.contains("d3d11") || gpu_text.contains("d3d9"))
            && target_family != "windows"
        {
            return Err(format!(
                "WebGL 显卡（{}）属于 Windows Direct3D 后端，不能搭配 {}，请调整操作系统或显卡型号。",
                fp.webgl_renderer.trim(),
                fp.os_name
            ));
        }
        if (gpu_text.contains("mesa") || gpu_text.contains("radv")) && target_family != "linux" {
            return Err(format!(
                "WebGL 显卡（{}）属于 Linux Mesa 驱动，不能搭配 {}，请调整操作系统或显卡型号。",
                fp.webgl_renderer.trim(),
                fp.os_name
            ));
        }
    }

    // 2. Apple Silicon generation vs minimum shipping macOS version & valid core count.
    let cores = fp.hardware_concurrency.trim().parse::<u32>().ok();
    if target_family == "macos" && gpu_text.contains("apple m") {
        let ver = parse_version_major_minor(&fp.platform_version)
            .or_else(|| parse_version_major_minor(&fp.os_version));
        let chip_rules: &[(&str, &str, u32, &[u32])] = &[
            ("apple m4 max", "Apple M4 Max", 15, &[14, 16]),
            ("apple m4 pro", "Apple M4 Pro", 15, &[12, 14]),
            ("apple m4", "Apple M4", 15, &[10]),
            ("apple m3 max", "Apple M3 Max", 14, &[14, 16]),
            ("apple m3 pro", "Apple M3 Pro", 14, &[11, 12]),
            ("apple m3", "Apple M3", 14, &[8]),
            ("apple m2 max", "Apple M2 Max", 12, &[12]),
            ("apple m2 pro", "Apple M2 Pro", 12, &[10, 12]),
            ("apple m2", "Apple M2", 12, &[8]),
            ("apple m1 max", "Apple M1 Max", 11, &[10]),
            ("apple m1 pro", "Apple M1 Pro", 11, &[8, 10]),
            ("apple m1", "Apple M1", 11, &[8]),
        ];
        for &(needle, label, min_major, valid_cores) in chip_rules {
            if gpu_text.contains(needle) {
                if let Some((maj, _)) = ver {
                    if maj < min_major {
                        return Err(format!(
                            "{label} 机型最低需要 macOS {min_major}.0，当前平台版本 {} 与显卡代际冲突。",
                            fp.platform_version.trim()
                        ));
                    }
                }
                if let Some(c) = cores {
                    if !valid_cores.contains(&c) {
                        let list = valid_cores
                            .iter()
                            .map(|v| format!("{v} 核"))
                            .collect::<Vec<_>>()
                            .join(" / ");
                        return Err(format!(
                            "{label} 机型规格为 {list}，不能搭配 {c} 核 CPU。"
                        ));
                    }
                }
                break;
            }
        }
    }

    // 3. CPU logical core bounds per platform.
    if let Some(c) = cores {
        if target_family == "ios" && c > 6 {
            return Err(format!("iOS 机型不支持 {c} 核逻辑处理器（最高 6 核）。"));
        }
        if target_family == "android" && c > 10 {
            return Err(format!("Android 机型不支持 {c} 核逻辑处理器（最高 10 核）。"));
        }
        if target_family == "windows" && c > 1 && c % 2 == 1 {
            return Err(format!("Windows x86_64 机型不存在 {c} 核逻辑处理器，请改选偶数核心。"));
        }
    }

    // 4. Explicit User-Agent OS family vs configured OS/device family.
    if let Some(ua_family) = infer_ua_os_family(&fp.user_agent) {
        if ua_family != target_family {
            return Err(format!(
                "User-Agent 属于 {} 系统，与当前选择的平台（{}）冲突，请点击“换一换”同步更新。",
                ua_family,
                if is_mobile { fp.ostype.as_str() } else { fp.os_name.as_str() }
            ));
        }
    }

    // 5. Screen form-factor & startup window bounds vs simulated screen resolution.
    if let Some((sw, sh)) = parse_resolution(&fp.resolution) {
        let looks_mobile_screen = sw < 600 && sh > sw;
        if is_mobile && sw >= 1024 {
            return Err(format!(
                "移动设备（{}）不能搭配桌面屏幕分辨率 {}。",
                fp.ostype, fp.resolution
            ));
        }
        if !is_mobile && looks_mobile_screen {
            return Err(format!(
                "桌面平台（{}）不能搭配手机竖屏分辨率 {}。",
                fp.os_name, fp.resolution
            ));
        }
        if !is_mobile && (fp.open_width > sw || fp.open_height > sh) {
            return Err(format!(
                "启动窗口尺寸 {}×{} 超出所选屏幕分辨率 {}×{}，请调小窗口尺寸或改选更大分辨率。",
                fp.open_width, fp.open_height, sw, sh
            ));
        }
    }

    Ok(())
}

/// Generate a coherent, spec-verified fingerprint with optional sampling without replacement
/// against existing team hardware signatures and selectable noise tier (`Stealth` vs `Isolation`).
pub fn generate_coherent_fingerprint(
    preferred_os: Option<&str>,
    noise_mode: NoiseMode,
    used_signatures: Option<&mut HashMap<String, usize>>,
) -> BrowserFingerPrint {
    let mut rng = rand::thread_rng();
    let os_choice = match preferred_os {
        Some(s) if s.eq_ignore_ascii_case("macos") || s.eq_ignore_ascii_case("mac") => "macOS",
        Some(s) if s.eq_ignore_ascii_case("linux") => "Linux",
        Some(s) if s.eq_ignore_ascii_case("windows") || s.eq_ignore_ascii_case("win") => "Windows",
        _ => *["Windows", "Windows", "Windows", "macOS", "Linux"]
            .choose(&mut rng)
            .unwrap(),
    };

    let candidates = expand_candidates(os_choice);
    let picked: HardwareCandidate = if let Some(used) = used_signatures {
        let min_use = candidates
            .iter()
            .map(|c| used.get(&c.signature).copied().unwrap_or(0))
            .min()
            .unwrap_or(0);
        let mut eligible: Vec<&HardwareCandidate> = candidates
            .iter()
            .filter(|c| used.get(&c.signature).copied().unwrap_or(0) == min_use)
            .collect();

        // Secondary preference: avoid reusing the same pure hardware tuple differing only by OS version.
        if eligible.len() > 1 && !used.is_empty() {
            let mut hw_counts: HashMap<&str, usize> = HashMap::new();
            for (sig, &cnt) in used.iter() {
                if cnt > 0 {
                    *hw_counts.entry(hardware_tuple_signature(sig)).or_insert(0) += cnt;
                }
            }
            let min_hw = eligible
                .iter()
                .map(|c| hw_counts.get(hardware_tuple_signature(&c.signature)).copied().unwrap_or(0))
                .min()
                .unwrap_or(0);
            let hw_filtered: Vec<&HardwareCandidate> = eligible
                .iter()
                .copied()
                .filter(|c| hw_counts.get(hardware_tuple_signature(&c.signature)).copied().unwrap_or(0) == min_hw)
                .collect();
            if !hw_filtered.is_empty() {
                eligible = hw_filtered;
            }
        }

        let chosen = pick_weighted(&mut rng, &eligible).clone();
        *used.entry(chosen.signature.clone()).or_insert(0) += 1;
        chosen
    } else {
        let refs: Vec<&HardwareCandidate> = candidates.iter().collect();
        pick_weighted(&mut rng, &refs).clone()
    };

    let seed: u32 = rng.gen_range(100_000_000..999_999_999);
    let brand_version = "148.0.7778.215";
    let major = "148";

    let ua = match picked.os_name {
        "macOS" => format!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
            major
        ),
        "Linux" => format!(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
            major
        ),
        _ => format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
            major
        ),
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
    let comp_name = match picked.os_name {
        "macOS" => format!("MacBook-{:04X}", rng.gen_range(0x1000u16..0xFFFFu16)),
        "Linux" => format!("workstation-{:04x}", rng.gen_range(0x1000u16..0xFFFFu16)),
        _ => format!("DESKTOP-{:06X}", rng.gen_range(0x100000u32..0xFFFFFFu32)),
    };

    let (noise_flag, client_rects_noise) = match noise_mode {
        NoiseMode::Stealth => ("1", false),
        NoiseMode::Isolation => ("0", true),
    };

    BrowserFingerPrint {
        core_product: "chrome".into(),
        core_version: major.into(),
        ostype: "PC".into(),
        os: picked.os_platform.into(),
        os_name: picked.os_name.into(),
        os_version: picked.os_version.into(),
        platform_version: picked.platform_version.into(),
        brand: "Chrome".into(),
        brand_version: brand_version.into(),
        architecture: picked.arch.into(),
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
        open_width: picked.open_width,
        open_height: picked.open_height,
        resolution_type: "0".into(),
        resolution: picked.resolution.into(),
        device_pixel_ratio: picked.dpr,
        font_type: "0".into(),
        canvas: noise_flag.into(),
        web_gl: noise_flag.into(),
        audio_context: noise_flag.into(),
        client_rect_noise_enabled: client_rects_noise,
        hardware_concurrency: picked.cores.into(),
        device_memory: picked.memory.into(),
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
        webgl_vendor: picked.webgl_vendor.into(),
        webgl_renderer: picked.webgl_renderer.into(),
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

/// Generate a coherent, realistic fingerprint matching BitBrowser's schema & C++ fingerprint-chromium capabilities.
pub fn generate_random_fingerprint(preferred_os: Option<&str>) -> BrowserFingerPrint {
    generate_coherent_fingerprint(preferred_os, NoiseMode::Isolation, None)
}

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
    let cleaned_accept: String = accept_lang
        .split(',')
        .map(|part| part.split(';').next().unwrap_or("").trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    if !cleaned_accept.is_empty() {
        args.push(format!("--accept-lang={cleaned_accept}"));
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

    // Window position & size: keep saved position, always apply configured open_width/open_height
    if let Some(b) = saved_bounds {
        args.push(format!("--window-position={},{}", b.left, b.top));
    }
    let w = fp.open_width.max(400);
    let h = fp.open_height.max(300);
    args.push(format!("--window-size={},{}", w, h));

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

    // URLs to open
    for u in startup_urls(&profile.platform, &profile.url) {
        args.push(u);
    }

    args
}

pub fn startup_urls(platform: &str, url: &str) -> Vec<String> {
    // Startup URLs (same order as BitBrowser pp())
    let mut urls: Vec<String> = Vec::new();
    if !platform.trim().is_empty() {
        urls.push(normalize_url(platform.trim()));
    }
    let raw_url = url.trim();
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
    urls
}

pub fn native_startup_urls(platform: &str, url: &str) -> Vec<String> {
    // The platform picker stores labels alongside the actual startup URL.
    // Only interpret this optional field as an address when it looks like one.
    let value = platform.trim();
    let address = url::Url::parse(&normalize_url(value)).ok();
    let address_like = value.contains("://")
        || value.split(['/', '?', '#']).next().is_some_and(|host| {
            host.contains('.') || host.starts_with('[') || host == "localhost" || host.starts_with("localhost:")
        });
    let include = value == "about:blank" || (address_like && address.is_some_and(|address| {
        matches!(address.scheme(), "http" | "https") && address.host().is_some()
    }));
    startup_urls(if include { value } else { "" }, url)
}

#[cfg(test)]
mod native_startup_tests {
    use super::native_startup_urls;

    #[test]
    fn platform_labels_keep_the_configured_startup_url() {
        for label in ["X / Twitter", "Amazon", "1688"] {
            assert_eq!(native_startup_urls(label, "example.test/login"), ["https://example.test/login"]);
        }
        assert_eq!(
            native_startup_urls("internal.example.test", "https://portal.example.test"),
            ["https://internal.example.test", "https://portal.example.test"]
        );
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_chromium_args_always_uses_configured_open_size() {
        let mut profile: BrowserProfile = serde_json::from_value(json!({})).unwrap();
        profile.browser_finger_print.open_width = 1600;
        profile.browser_finger_print.open_height = 900;
        let saved_bounds = WindowBoundsRecord {
            profile_id: "p1".into(),
            left: 120,
            top: 60,
            width: 800,
            height: 600,
        };

        let args = build_chromium_args_str(
            &profile,
            "/tmp/p1",
            0,
            None,
            None,
            Some(&saved_bounds),
            &[],
        );

        assert!(args.iter().any(|a| a == "--window-position=120,60"));
        assert!(args.iter().any(|a| a == "--window-size=1600,900"));
        assert!(!args.iter().any(|a| a == "--window-size=800,600"));
    }

    #[test]
    fn all_hardware_templates_pass_compatibility_validation() {
        for os in ["Windows", "macOS", "Linux"] {
            for mode in [NoiseMode::Stealth, NoiseMode::Isolation] {
                for _ in 0..30 {
                    let fp = generate_coherent_fingerprint(Some(os), mode, None);
                    assert_eq!(fp.os_name, os);
                    assert!(
                        validate_fingerprint_compatibility(&fp).is_ok(),
                        "generated {os} preset failed validation: {:?}",
                        validate_fingerprint_compatibility(&fp)
                    );
                    if mode == NoiseMode::Stealth {
                        assert_eq!(fp.canvas, "1");
                        assert_eq!(fp.web_gl, "1");
                        assert_eq!(fp.audio_context, "1");
                        assert!(!fp.client_rect_noise_enabled);
                    } else {
                        assert_eq!(fp.canvas, "0");
                        assert_eq!(fp.web_gl, "0");
                        assert_eq!(fp.audio_context, "0");
                        assert!(fp.client_rect_noise_enabled);
                    }
                }
            }
        }
    }

    #[test]
    fn sampling_without_replacement_avoids_hardware_collisions() {
        let mut used = HashMap::new();
        let mut seen_sigs = std::collections::HashSet::new();
        // Linux pool has > 50 distinct candidates; drawing 25 should produce 0 collisions.
        for _ in 0..25 {
            let fp = generate_coherent_fingerprint(Some("Linux"), NoiseMode::Stealth, Some(&mut used));
            let sig = hardware_signature(&fp);
            assert!(seen_sigs.insert(sig), "unexpected duplicate hardware signature before pool exhaustion");
        }
        assert_eq!(seen_sigs.len(), 25);
    }

    #[test]
    fn compatibility_validator_catches_contradictory_combos() {
        // 1. Apple Metal GPU on Windows
        let mut fp = generate_coherent_fingerprint(Some("Windows"), NoiseMode::Stealth, None);
        fp.webgl_renderer = "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)".into();
        assert!(validate_fingerprint_compatibility(&fp).is_err());

        // 2. Apple M4 on macOS 13
        let mut mac_fp = generate_coherent_fingerprint(Some("macOS"), NoiseMode::Stealth, None);
        mac_fp.webgl_renderer = "ANGLE (Apple, ANGLE Metal Renderer: Apple M4, Unspecified Version)".into();
        mac_fp.hardware_concurrency = "10".into();
        mac_fp.platform_version = "13.6.7".into();
        assert!(validate_fingerprint_compatibility(&mac_fp).is_err());

        // 3. Odd core count on Windows x86_64
        let mut odd_win = generate_coherent_fingerprint(Some("Windows"), NoiseMode::Stealth, None);
        odd_win.hardware_concurrency = "11".into();
        assert!(validate_fingerprint_compatibility(&odd_win).is_err());

        // 4. Mismatched UA family
        let mut bad_ua = generate_coherent_fingerprint(Some("Windows"), NoiseMode::Stealth, None);
        bad_ua.user_agent = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/148.0.0.0 Safari/537.36".into();
        assert!(validate_fingerprint_compatibility(&bad_ua).is_err());

        // 5. Window larger than screen resolution
        let mut oversized = generate_coherent_fingerprint(Some("Windows"), NoiseMode::Stealth, None);
        oversized.resolution = "1366x768".into();
        oversized.open_width = 1920;
        oversized.open_height = 1080;
        assert!(validate_fingerprint_compatibility(&oversized).is_err());
    }

    #[test]
    fn build_chromium_args_omits_wildcard_remote_allow_origins_and_cleans_accept_lang() {
        let mut profile: BrowserProfile = serde_json::from_value(json!({})).unwrap();
        profile.browser_finger_print.is_ip_create_language = false;
        profile.browser_finger_print.languages = "en-US,en;q=0.9,zh-CN;q=0.8".into();
        profile.browser_finger_print.ssl_disable_features = "0x002f,0x0035".into();
        let args = build_chromium_args_str(&profile, "/tmp/p1", 9222, None, None, None, &[]);
        assert!(
            !args.iter().any(|a| a.starts_with("--remote-allow-origins")),
            "must not expose wildcard --remote-allow-origins=*: {args:?}"
        );
        assert!(args.iter().any(|a| a == "--accept-lang=en-US,en,zh-CN"));
        assert_eq!(
            args.iter()
                .filter(|a| a.starts_with("--cipher-suite-blacklist="))
                .count(),
            1,
            "cipher-suite-blacklist should only be emitted once"
        );
    }
}
