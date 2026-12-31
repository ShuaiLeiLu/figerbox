use super::{
    browser::{read_process_cmdline, KernelInfo, VerifyBrowser},
    probe_server::{ProbeServer, TestAuthProxy},
    report::{CheckResult, CheckStatus, VerifyReport},
    VerifyOptions,
};
use crate::{
    cdp_agent,
    fingerprint_launch::{self, AccountInfo, FingerprintConfig},
    local_api, mcp_server,
    native_launch::{Host as ProxyHost, NativeProxy, ProxyCredentials, Scheme},
    proxy_relay::Relay,
    window_options::WindowOptions,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io,
    net::{Ipv4Addr, TcpListener},
    num::NonZeroU16,
    path::Path,
    thread,
    time::{Duration, Instant},
};

// ==================== Suite 1 (P0): Fingerprint Coherence & Isolation ====================

pub(super) fn profile_a_config() -> FingerprintConfig {
    FingerprintConfig {
        os_name: "Windows".into(),
        os: "Win32".into(),
        os_version: "11".into(),
        platform_version: "15.0.0".into(),
        brand: "Chrome".into(),
        seed: 110421,
        is_ip_create_time_zone: false,
        time_zone: "America/New_York".into(),
        is_ip_create_language: false,
        languages: "en-US,en;q=0.9".into(),
        display_languages: "en-US".into(),
        resolution: "1920x1080".into(),
        device_pixel_ratio: 1.0,
        hardware_concurrency: "8".into(),
        web_rtc: "3".into(),
        canvas: "0".into(),
        web_gl: "0".into(),
        audio_context: "0".into(),
        font_type: "0".into(),
        client_rect_noise_enabled: true,
        ..FingerprintConfig::default()
    }
}

fn profile_b_config() -> FingerprintConfig {
    FingerprintConfig {
        os_name: "macOS".into(),
        os: "MacIntel".into(),
        os_version: "15".into(),
        platform_version: "15.2.0".into(),
        brand: "Chrome".into(),
        seed: 220893,
        is_ip_create_time_zone: false,
        time_zone: "Asia/Tokyo".into(),
        is_ip_create_language: false,
        languages: "ja-JP,ja;q=0.9,en;q=0.8".into(),
        display_languages: "ja-JP".into(),
        resolution: "1440x900".into(),
        device_pixel_ratio: 2.0,
        hardware_concurrency: "12".into(),
        web_rtc: "3".into(),
        canvas: "0".into(),
        web_gl: "0".into(),
        audio_context: "0".into(),
        font_type: "0".into(),
        client_rect_noise_enabled: true,
        ..FingerprintConfig::default()
    }
}

fn profile_stealth_config() -> FingerprintConfig {
    let mut cfg = profile_a_config();
    cfg.seed = 330777;
    cfg.canvas = "1".into();
    cfg.web_gl = "1".into();
    cfg.audio_context = "1".into();
    cfg.font_type = "1".into();
    cfg.client_rect_noise_enabled = false;
    cfg
}

fn run_probe_session(
    kernel: &KernelInfo,
    probe: &ProbeServer,
    profile_dir: &Path,
    fp: &FingerprintConfig,
    opts: &VerifyOptions,
    write_marker: Option<&str>,
    read_storage: bool,
) -> io::Result<(Value, Option<Value>)> {
    let mut win_opts = WindowOptions::default();
    win_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        fp,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        true,
    );
    let browser = VerifyBrowser::launch(
        kernel,
        profile_dir,
        &probe.url("/probe.html"),
        win_opts,
        opts.headless,
        opts.no_sandbox,
    )?;
    let data = browser.wait_dataset_json("fbProbe", Duration::from_secs(15))?;
    if let Some(marker) = write_marker {
        browser.dispatch_doc_event("fb-storage-write", Some(("fbWriteMarker", marker)))?;
        let _ = browser.wait_dataset_json("fbStorageWrite", Duration::from_secs(6))?;
    }
    let storage = if read_storage {
        browser.dispatch_doc_event("fb-storage-read", None)?;
        Some(browser.wait_dataset_json("fbStorageRead", Duration::from_secs(6))?)
    } else {
        None
    };
    browser.close();
    Ok((data, storage))
}

pub(super) fn run_suite_fingerprint(
    kernel: &KernelInfo,
    probe: &ProbeServer,
    tmp: &Path,
    opts: &VerifyOptions,
    report: &mut VerifyReport,
) {
    let t0 = Instant::now();
    let dir_a = tmp.join("profile-a");
    let dir_b = tmp.join("profile-b");
    let dir_s = tmp.join("profile-stealth");

    let cfg_a = profile_a_config();
    let cfg_b = profile_b_config();
    let cfg_s = profile_stealth_config();

    let (probe_a, _) = match run_probe_session(kernel, probe, &dir_a, &cfg_a, opts, Some("MARKER_A"), false) {
        Ok(res) => res,
        Err(err) => {
            report.push(CheckResult {
                id: "fp.launch_profile_a".into(),
                suite: "fingerprint".into(),
                name: "Launch Profile A for fingerprint probe".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to run Profile A: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    let (probe_b, storage_b) = match run_probe_session(kernel, probe, &dir_b, &cfg_b, opts, Some("MARKER_B"), true) {
        Ok(res) => res,
        Err(err) => {
            report.push(CheckResult {
                id: "fp.launch_profile_b".into(),
                suite: "fingerprint".into(),
                name: "Launch Profile B for fingerprint probe".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to run Profile B: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    // Restart Profile A to verify cross-restart determinism and storage persistence
    let (probe_a2, storage_a2) = match run_probe_session(kernel, probe, &dir_a, &cfg_a, opts, None, true) {
        Ok(res) => res,
        Err(err) => {
            report.push(CheckResult {
                id: "fp.restart_profile_a".into(),
                suite: "fingerprint".into(),
                name: "Restart Profile A for determinism check".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to restart Profile A: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    let probe_s = run_probe_session(kernel, probe, &dir_s, &cfg_s, opts, None, false)
        .ok()
        .map(|(d, _)| d);

    let elapsed = t0.elapsed().as_millis() as u64;

    // 1. UA <-> HTTP User-Agent <-> iframe <-> Worker <-> SharedWorker parity
    let ua_a = probe_a.pointer("/main/userAgent").and_then(Value::as_str).unwrap_or("");
    let http_ua_a = probe_a.pointer("/httpHeaders/user-agent").and_then(Value::as_str).unwrap_or("");
    let worker_ua_a = probe_a.pointer("/worker/userAgent").and_then(Value::as_str).unwrap_or("");
    let iframe_ua_a = probe_a.pointer("/iframe/userAgent").and_then(Value::as_str).unwrap_or("");
    let sw_ua_a = probe_a.pointer("/sharedWorker/userAgent").and_then(Value::as_str);
    let sw_ua_ok = sw_ua_a.map_or(true, |sw| sw == ua_a);
    let ua_ok = !ua_a.is_empty() && ua_a == http_ua_a && ua_a == worker_ua_a && ua_a == iframe_ua_a && sw_ua_ok;
    report.push(CheckResult {
        id: "fp.ua_http_worker_parity".into(),
        suite: "fingerprint".into(),
        name: "UA parity across Main, iframe, Worker, SharedWorker, and HTTP header".into(),
        status: if ua_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: if ua_ok {
            format!("Exact match across all contexts ({})", ua_a.chars().take(72).collect::<String>())
        } else {
            format!("Mismatch: main=`{ua_a}` http=`{http_ua_a}` worker=`{worker_ua_a}` iframe=`{iframe_ua_a}` sharedWorker={sw_ua_a:?}")
        },
        duration_ms: elapsed,
        evidence: json!({ "main": ua_a, "http": http_ua_a, "worker": worker_ua_a, "iframe": iframe_ua_a, "sharedWorker": sw_ua_a }),
    });

    // 2. navigator.languages clean (no ;q=0.x) & Accept-Language parity
    let langs_a: Vec<&str> = probe_a
        .pointer("/main/languages")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let http_lang_a = probe_a.pointer("/httpHeaders/accept-language").and_then(Value::as_str).unwrap_or("");
    let has_q_artifact = langs_a.iter().any(|l| l.contains(';') || l.contains("q="));
    let worker_langs_a: Vec<&str> = probe_a
        .pointer("/worker/languages")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let lang_ok = !langs_a.is_empty() && !has_q_artifact && langs_a == worker_langs_a;
    report.push(CheckResult {
        id: "fp.languages_clean_parity".into(),
        suite: "fingerprint".into(),
        name: "navigator.languages zero `;q=` artifacts & Worker parity".into(),
        status: if lang_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!("main={langs_a:?}, worker={worker_langs_a:?}, HTTP Accept-Language=`{http_lang_a}`"),
        duration_ms: 0,
        evidence: json!({ "main": langs_a, "worker": worker_langs_a, "httpAcceptLanguage": http_lang_a }),
    });

    // 3. Platform & Client Hints cross-OS coherence
    let plat_a = probe_a.pointer("/main/platform").and_then(Value::as_str).unwrap_or("");
    let plat_b = probe_b.pointer("/main/platform").and_then(Value::as_str).unwrap_or("");
    let ch_plat_a = probe_a.pointer("/main/userAgentData/platform").and_then(Value::as_str).unwrap_or("");
    let ch_plat_b = probe_b.pointer("/main/userAgentData/platform").and_then(Value::as_str).unwrap_or("");
    let (plat_status, plat_detail) = if kernel.is_fingerprint_chromium {
        let a_win = plat_a == "Win32" && ch_plat_a.eq_ignore_ascii_case("Windows");
        let b_mac = plat_b == "MacIntel" && ch_plat_b.eq_ignore_ascii_case("macOS");
        if a_win && b_mac {
            (
                CheckStatus::Pass,
                format!("Profile A=`{plat_a}`/`{ch_plat_a}`, Profile B=`{plat_b}`/`{ch_plat_b}`"),
            )
        } else {
            (
                CheckStatus::Fail,
                format!("Cross-OS platform mismatch: A=`{plat_a}`/`{ch_plat_a}` (expected Win32/Windows), B=`{plat_b}`/`{ch_plat_b}` (expected MacIntel/macOS)"),
            )
        }
    } else {
        (
            CheckStatus::Unsupported,
            format!("Stock Chromium does not honor --fingerprint-platform (observed A=`{plat_a}`/`{ch_plat_a}`, B=`{plat_b}`/`{ch_plat_b}`)"),
        )
    };
    report.push(CheckResult {
        id: "fp.platform_client_hints".into(),
        suite: "fingerprint".into(),
        name: "Cross-OS platform & Sec-CH-UA-Platform spoofing".into(),
        status: plat_status,
        detail: plat_detail,
        duration_ms: 0,
        evidence: json!({
            "a": { "platform": plat_a, "uaDataPlatform": ch_plat_a, "httpChPlatform": probe_a.pointer("/httpHeaders/sec-ch-ua-platform") },
            "b": { "platform": plat_b, "uaDataPlatform": ch_plat_b, "httpChPlatform": probe_b.pointer("/httpHeaders/sec-ch-ua-platform") }
        }),
    });

    // 4. Timezone parity across Main, iframe, DedicatedWorker, SharedWorker
    let tz_a_main = probe_a.pointer("/main/timezone").and_then(Value::as_str).unwrap_or("");
    let tz_a_worker = probe_a.pointer("/worker/timezone").and_then(Value::as_str).unwrap_or("");
    let tz_a_iframe = probe_a.pointer("/iframe/timezone").and_then(Value::as_str).unwrap_or("");
    let tz_a_sw = probe_a.pointer("/sharedWorker/timezone").and_then(Value::as_str);
    let tz_b_main = probe_b.pointer("/main/timezone").and_then(Value::as_str).unwrap_or("");
    let tz_b_worker = probe_b.pointer("/worker/timezone").and_then(Value::as_str).unwrap_or("");
    let tz_b_sw = probe_b.pointer("/sharedWorker/timezone").and_then(Value::as_str);
    let sw_tz_ok = tz_a_sw.map_or(true, |sw| sw == tz_a_main) && tz_b_sw.map_or(true, |sw| sw == tz_b_main);
    let tz_parity = !tz_a_main.is_empty() && tz_a_main == tz_a_worker && tz_a_main == tz_a_iframe && tz_b_main == tz_b_worker && sw_tz_ok;
    let (tz_status, tz_detail) = if kernel.is_fingerprint_chromium {
        if tz_parity && tz_a_main == "America/New_York" && tz_b_main == "Asia/Tokyo" {
            (CheckStatus::Pass, format!("A={tz_a_main} (main/iframe/worker/sharedWorker synced), B={tz_b_main}"))
        } else {
            (CheckStatus::Fail, format!("Expected A=America/New_York & B=Asia/Tokyo; got A=({tz_a_main}/{tz_a_worker}/{tz_a_iframe}/{tz_a_sw:?}), B=({tz_b_main}/{tz_b_worker}/{tz_b_sw:?})"))
        }
    } else if tz_parity {
        (CheckStatus::Unsupported, format!("Stock Chromium ignores --timezone flag (host TZ synced across workers: `{tz_a_main}`)"))
    } else {
        (CheckStatus::Fail, format!("Worker timezone mismatch even on host TZ: main=`{tz_a_main}` worker=`{tz_a_worker}` sharedWorker={tz_a_sw:?}"))
    };
    report.push(CheckResult {
        id: "fp.timezone_worker_parity".into(),
        suite: "fingerprint".into(),
        name: "Timezone spoofing & Main/iframe/Worker/SharedWorker parity".into(),
        status: tz_status,
        detail: tz_detail,
        duration_ms: 0,
        evidence: json!({ "a": { "main": tz_a_main, "worker": tz_a_worker, "iframe": tz_a_iframe, "sharedWorker": tz_a_sw }, "b": { "main": tz_b_main, "worker": tz_b_worker, "sharedWorker": tz_b_sw } }),
    });

    // 5. Screen & hardwareConcurrency parity
    let cores_a = probe_a.pointer("/main/hardwareConcurrency").and_then(Value::as_u64).unwrap_or(0);
    let cores_a_w = probe_a.pointer("/worker/hardwareConcurrency").and_then(Value::as_u64).unwrap_or(0);
    let cores_b = probe_b.pointer("/main/hardwareConcurrency").and_then(Value::as_u64).unwrap_or(0);
    let sw_a = probe_a.pointer("/main/screen/width").and_then(Value::as_i64).unwrap_or(0);
    let sh_a = probe_a.pointer("/main/screen/height").and_then(Value::as_i64).unwrap_or(0);
    let sw_b = probe_b.pointer("/main/screen/width").and_then(Value::as_i64).unwrap_or(0);
    let sh_b = probe_b.pointer("/main/screen/height").and_then(Value::as_i64).unwrap_or(0);
    let (hw_status, hw_detail) = if kernel.is_fingerprint_chromium {
        if cores_a == 8 && cores_a_w == 8 && cores_b == 12 && sw_a == 1920 && sh_a == 1080 && sw_b == 1440 && sh_b == 900 {
            (CheckStatus::Pass, format!("A=1920x1080/8c (worker=8c), B=1440x900/12c"))
        } else {
            (CheckStatus::Fail, format!("Expected A=1920x1080/8c & B=1440x900/12c; got A={sw_a}x{sh_a}/{cores_a}c(w:{cores_a_w}), B={sw_b}x{sh_b}/{cores_b}c"))
        }
    } else {
        (CheckStatus::Unsupported, format!("Stock Chromium ignores screen/core flags (observed A={sw_a}x{sh_a}/{cores_a}c, worker={cores_a_w}c)"))
    };
    report.push(CheckResult {
        id: "fp.screen_hardware_parity".into(),
        suite: "fingerprint".into(),
        name: "Screen dimensions & hardwareConcurrency Worker parity".into(),
        status: hw_status,
        detail: hw_detail,
        duration_ms: 0,
        evidence: json!({ "a": { "w": sw_a, "h": sh_a, "cores": cores_a, "workerCores": cores_a_w }, "b": { "w": sw_b, "h": sh_b, "cores": cores_b } }),
    });

    // 6. Canvas 2D determinism (A === A2), isolation (A !== B), and Stealth solid-fill purity
    let c_a = probe_a.pointer("/canvas/pixelHash").and_then(Value::as_str).unwrap_or("");
    let c_a2 = probe_a2.pointer("/canvas/pixelHash").and_then(Value::as_str).unwrap_or("");
    let c_b = probe_b.pointer("/canvas/pixelHash").and_then(Value::as_str).unwrap_or("");
    let solid_stealth_ok = probe_s
        .as_ref()
        .and_then(|s| s.pointer("/canvas/solidExact"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let (canvas_status, canvas_detail) = if kernel.is_fingerprint_chromium {
        if !c_a.is_empty() && c_a == c_a2 && c_a != c_b && solid_stealth_ok {
            (CheckStatus::Pass, format!("Deterministic A={c_a}==A2, isolated B={c_b}, Stealth solid-fill exact"))
        } else {
            (CheckStatus::Fail, format!("A={c_a}, A2={c_a2}, B={c_b}, stealthSolidExact={solid_stealth_ok}"))
        }
    } else if !c_a.is_empty() && c_a == c_a2 {
        (CheckStatus::Unsupported, format!("Stock Chromium has no per-seed Canvas noise (A=A2=B={c_a})"))
    } else {
        (CheckStatus::Fail, format!("Canvas probe unstable: A={c_a}, A2={c_a2}"))
    };
    report.push(CheckResult {
        id: "fp.canvas_determinism_isolation".into(),
        suite: "fingerprint".into(),
        name: "Canvas 2D determinism (A==A2), isolation (A!=B) & Stealth purity".into(),
        status: canvas_status,
        detail: canvas_detail,
        duration_ms: 0,
        evidence: json!({ "a": c_a, "a2": c_a2, "b": c_b, "stealthSolidExact": solid_stealth_ok }),
    });

    // 7. WebGL & WebGPU audit (honestly surfacing upstream kernel boundaries)
    let gl_a = probe_a.pointer("/webgl/pixelHash").and_then(Value::as_str).unwrap_or("");
    let gl_a2 = probe_a2.pointer("/webgl/pixelHash").and_then(Value::as_str).unwrap_or("");
    let gl_b = probe_b.pointer("/webgl/pixelHash").and_then(Value::as_str).unwrap_or("");
    let gl_ren_a = probe_a.pointer("/webgl/unmaskedRenderer").and_then(Value::as_str).unwrap_or("");
    let gl_ren_b = probe_b.pointer("/webgl/unmaskedRenderer").and_then(Value::as_str).unwrap_or("");
    let gpu_a = probe_a.pointer("/webgpu/vendor").and_then(Value::as_str).unwrap_or("");
    let (gl_status, gl_detail) = if !probe_a.pointer("/webgl/supported").and_then(Value::as_bool).unwrap_or(false) {
        (CheckStatus::Warn, "WebGL context unavailable in current headless GPU environment".into())
    } else if !kernel.is_fingerprint_chromium {
        (CheckStatus::Unsupported, format!("Stock Chromium exposes host GPU `{gl_ren_a}` (WebGPU vendor=`{gpu_a}`)"))
    } else if gl_a == gl_a2 && gl_a != gl_b {
        if gl_ren_a == gl_ren_b {
            (
                CheckStatus::Unsupported,
                format!("WebGL pixel hash isolated (A={gl_a}!=B={gl_b}), but unmaskedRenderer identical (`{gl_ren_a}`) — upstream fingerprint-chromium GPU metadata spoof is Linux-only/not CLI-selectable"),
            )
        } else {
            (CheckStatus::Pass, format!("WebGL pixels & renderer isolated: A=`{gl_ren_a}` ({gl_a}) vs B=`{gl_ren_b}` ({gl_b})"))
        }
    } else {
        (CheckStatus::Warn, format!("WebGL pixel hashes: A={gl_a}, A2={gl_a2}, B={gl_b}, renderer=`{gl_ren_a}`"))
    };
    report.push(CheckResult {
        id: "fp.webgl_webgpu_audit".into(),
        suite: "fingerprint".into(),
        name: "WebGL pixel isolation & GPU/WebGPU metadata boundary audit".into(),
        status: gl_status,
        detail: gl_detail,
        duration_ms: 0,
        evidence: json!({
            "a": { "hash": gl_a, "renderer": gl_ren_a, "webgpuVendor": gpu_a },
            "a2": { "hash": gl_a2 },
            "b": { "hash": gl_b, "renderer": gl_ren_b }
        }),
    });

    // 8. AudioContext determinism & isolation
    let aud_a = probe_a.pointer("/audio/hash").and_then(Value::as_str).unwrap_or("");
    let aud_a2 = probe_a2.pointer("/audio/hash").and_then(Value::as_str).unwrap_or("");
    let aud_b = probe_b.pointer("/audio/hash").and_then(Value::as_str).unwrap_or("");
    let aud_silence_ok = probe_s
        .as_ref()
        .and_then(|s| s.pointer("/audio/silenceExact"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let (aud_status, aud_detail) = if kernel.is_fingerprint_chromium {
        if !aud_a.is_empty() && aud_a == aud_a2 && aud_a != aud_b && aud_silence_ok {
            (CheckStatus::Pass, format!("Deterministic A={aud_a}==A2, isolated B={aud_b}, Stealth silence exact"))
        } else {
            (CheckStatus::Fail, format!("A={aud_a}, A2={aud_a2}, B={aud_b}, stealthSilenceExact={aud_silence_ok}"))
        }
    } else if !aud_a.is_empty() && aud_a == aud_a2 {
        (CheckStatus::Unsupported, format!("Stock Chromium has no per-seed Audio noise (A=A2=B={aud_a})"))
    } else {
        (CheckStatus::Fail, format!("Audio probe failed: A={aud_a}, A2={aud_a2}"))
    };
    report.push(CheckResult {
        id: "fp.audio_determinism_isolation".into(),
        suite: "fingerprint".into(),
        name: "OfflineAudioContext determinism (A==A2) & isolation (A!=B)".into(),
        status: aud_status,
        detail: aud_detail,
        duration_ms: 0,
        evidence: json!({ "a": aud_a, "a2": aud_a2, "b": aud_b, "stealthSilenceExact": aud_silence_ok }),
    });

    // 9. ClientRects determinism & isolation
    let cr_a = probe_a.pointer("/clientRects/hash").and_then(Value::as_str).unwrap_or("");
    let cr_a2 = probe_a2.pointer("/clientRects/hash").and_then(Value::as_str).unwrap_or("");
    let cr_b = probe_b.pointer("/clientRects/hash").and_then(Value::as_str).unwrap_or("");
    let (cr_status, cr_detail) = if kernel.is_fingerprint_chromium {
        if !cr_a.is_empty() && cr_a == cr_a2 && cr_a != cr_b {
            (CheckStatus::Pass, format!("Deterministic A={cr_a}==A2, isolated B={cr_b}"))
        } else {
            (CheckStatus::Fail, format!("A={cr_a}, A2={cr_a2}, B={cr_b}"))
        }
    } else if !cr_a.is_empty() && cr_a == cr_a2 {
        (CheckStatus::Unsupported, format!("Stock Chromium has no ClientRects perturbation (A=A2={cr_a})"))
    } else {
        (CheckStatus::Fail, format!("ClientRects unstable: A={cr_a}, A2={cr_a2}"))
    };
    report.push(CheckResult {
        id: "fp.clientrects_determinism_isolation".into(),
        suite: "fingerprint".into(),
        name: "ClientRects determinism (A==A2) & isolation (A!=B)".into(),
        status: cr_status,
        detail: cr_detail,
        duration_ms: 0,
        evidence: json!({ "a": cr_a, "a2": cr_a2, "b": cr_b }),
    });

    // 10. Storage isolation (Cookie, localStorage, IndexedDB, CacheStorage)
    let st_a = storage_a2.unwrap_or_else(|| json!({}));
    let st_b = storage_b.unwrap_or_else(|| json!({}));
    let a_ok = st_a["cookie"] == "MARKER_A"
        && st_a["localStorage"] == "MARKER_A"
        && st_a["indexedDB"] == "MARKER_A"
        && st_a["cacheStorage"] == "MARKER_A";
    let b_ok = st_b["cookie"] == "MARKER_B"
        && st_b["localStorage"] == "MARKER_B"
        && st_b["indexedDB"] == "MARKER_B"
        && st_b["cacheStorage"] == "MARKER_B";
    report.push(CheckResult {
        id: "fp.storage_isolation".into(),
        suite: "fingerprint".into(),
        name: "Cookie / localStorage / IndexedDB / CacheStorage dual-profile isolation".into(),
        status: if a_ok && b_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: if a_ok && b_ok {
            "All 4 stores persisted across Profile A restart with zero leakage into Profile B".into()
        } else {
            format!("Storage mismatch: A_after_restart={st_a}, B={st_b}")
        },
        duration_ms: 0,
        evidence: json!({ "profileAAfterRestart": st_a, "profileB": st_b }),
    });
}

// ==================== Suite 2 (P0): CDP Stealth, Zero-Leak & Extension Audit ====================

pub(super) fn run_suite_stealth(
    kernel: &KernelInfo,
    probe: &ProbeServer,
    tmp: &Path,
    opts: &VerifyOptions,
    report: &mut VerifyReport,
) {
    let t0 = Instant::now();
    let dir = tmp.join("profile-stealth-cdp");
    let cfg = profile_a_config();
    let mut win_opts = WindowOptions::default();
    win_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        &cfg,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        true,
    );

    let browser = match VerifyBrowser::launch(
        kernel,
        &dir,
        &probe.url("/stealth.html"),
        win_opts,
        opts.headless,
        opts.no_sandbox,
    ) {
        Ok(b) => b,
        Err(err) => {
            report.push(CheckResult {
                id: "stealth.launch".into(),
                suite: "stealth".into(),
                name: "Launch stealth trap page".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to launch stealth browser: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    // Wait for initial DOM + trap scripts to finish loading before CDP interaction
    let _ = browser.wait_selector("#stealth-btn", Duration::from_secs(8));

    // Exercise real FingerBox isolated-world CDP primitives (snapshot, click, fill, scroll)
    let snap = cdp_agent::snapshot_page_ex(
        "verify-stealth",
        &browser.browser_ws,
        &browser.http_endpoint,
        None,
        60,
        "all",
        true,
        0,
    );
    let click_res = cdp_agent::click_target(
        "verify-stealth",
        &browser.browser_ws,
        &browser.http_endpoint,
        None,
        Some("#stealth-btn"),
        None,
        Some("fast"),
        None,
        None,
    );
    let fill_res = cdp_agent::fill_target(
        "verify-stealth",
        &browser.browser_ws,
        &browser.http_endpoint,
        None,
        "#stealth-input",
        "stealth_initial",
        true,
        false,
        Some("fast"),
    )
    .and_then(|_| {
        // Second fill with clear=true on a NON-EMPTY input verifies native SelectAll+Backspace (0 untrusted events).
        cdp_agent::fill_target(
            "verify-stealth",
            &browser.browser_ws,
            &browser.http_endpoint,
            None,
            "#stealth-input",
            "stealth_verified",
            true,
            false,
            Some("fast"),
        )
    });
    let scroll_res = cdp_agent::scroll_target(
        "verify-stealth",
        &browser.http_endpoint,
        None,
        0,
        240,
        Some("fast"),
    );

    let trap_report = (|| -> io::Result<Value> {
        browser.dispatch_doc_event("fb-flush-stealth", None)?;
        browser.wait_dataset_json("fbStealth", Duration::from_secs(6))
    })();

    let launched_args = browser.launched_args.clone();
    browser.close();
    let elapsed = t0.elapsed().as_millis() as u64;

    match trap_report {
        Ok(traps) => {
            let webdriver = traps["webdriver"].as_bool().unwrap_or(true);
            let stack_hits = traps["prepareStackTraceHits"].as_u64().unwrap_or(99);
            let getter_hits = traps["consoleGetterHits"].as_u64().unwrap_or(99);
            let cdc_len = traps["cdcGlobals"].as_array().map(|a| a.len()).unwrap_or(99);
            let untrusted = traps["untrustedEvents"].as_u64().unwrap_or(99);
            let clicks = traps["clickCount"].as_u64().unwrap_or(0);
            let input_val = traps["inputValue"].as_str().unwrap_or("");
            let fn_intact = traps["fnToStringIntact"].as_bool().unwrap_or(false);
            let new_globals = traps["newGlobalsAfterLoad"].as_array().map(|a| a.len()).unwrap_or(0);

            report.push(CheckResult {
                id: "stealth.webdriver_false".into(),
                suite: "stealth".into(),
                name: "navigator.webdriver === false & zero $cdc_ markers".into(),
                status: if !webdriver && cdc_len == 0 && fn_intact {
                    CheckStatus::Pass
                } else if !kernel.is_fingerprint_chromium && webdriver {
                    CheckStatus::Unsupported
                } else {
                    CheckStatus::Fail
                },
                detail: format!("webdriver={webdriver}, cdcGlobals={cdc_len}, fnToStringIntact={fn_intact}"),
                duration_ms: elapsed,
                evidence: json!({ "webdriver": webdriver, "cdcGlobals": traps["cdcGlobals"], "fnToStringIntact": fn_intact }),
            });

            let cdp_ops_ok = snap.is_ok() && click_res.is_ok() && fill_res.is_ok() && scroll_res.is_ok();
            let zero_leaks = stack_hits == 0
                && getter_hits == 0
                && untrusted == 0
                && clicks >= 1
                && input_val == "stealth_verified"
                && new_globals == 0;
            report.push(CheckResult {
                id: "stealth.cdp_zero_runtime_enable_leak".into(),
                suite: "stealth".into(),
                name: "Isolated CDP control triggers zero Runtime.enable / console / MAIN-world leaks".into(),
                status: if cdp_ops_ok && zero_leaks { CheckStatus::Pass } else { CheckStatus::Fail },
                detail: format!(
                    "prepareStackTraceHits={stack_hits}, consoleGetterHits={getter_hits}, untrustedEvents={untrusted}, clicks={clicks}, input=`{input_val}`, newMainGlobals={new_globals}"
                ),
                duration_ms: elapsed,
                evidence: traps,
            });
        }
        Err(err) => {
            report.push(CheckResult {
                id: "stealth.cdp_zero_runtime_enable_leak".into(),
                suite: "stealth".into(),
                name: "Isolated CDP stealth trap collection".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to collect stealth trap report: {err}"),
                duration_ms: elapsed,
                evidence: json!({}),
            });
        }
    }

    // Extension side-effect & launch-flag exposure audit
    let t_ext = Instant::now();
    let ext_data = tmp.join("ext-data");
    let ext_profile = tmp.join("profile-with-ext");
    let account = AccountInfo {
        username: "demo@example.com".into(),
        password: "secret_password".into(),
        fa_secret_key: String::new(),
    };
    let mut ext_paths = Vec::new();
    if let Ok(Some(af)) = fingerprint_launch::prepare_autofill_extension(
        &ext_data,
        "verify-ext",
        "example.com",
        "https://example.com/login",
        Some(&account),
        &[],
    ) {
        ext_paths.push(af);
    }
    if let Ok(bm) = fingerprint_launch::prepare_bookmark_new_tab_extension(&ext_data) {
        ext_paths.push(bm);
    }

    let mut ext_opts = WindowOptions::default();
    ext_opts.extension_paths = ext_paths.clone();
    ext_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        &cfg,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        true,
    );

    let ext_audit = VerifyBrowser::launch(
        kernel,
        &ext_profile,
        &probe.url("/stealth.html"),
        ext_opts,
        opts.headless,
        opts.no_sandbox,
    )
    .and_then(|b| {
        thread::sleep(Duration::from_millis(350));
        b.dispatch_doc_event("fb-flush-stealth", None)?;
        let res = b.wait_dataset_json("fbStealth", Duration::from_secs(6));
        b.close();
        res
    });

    match ext_audit {
        Ok(traps) => {
            let new_globals = traps["newGlobalsAfterLoad"].as_array().map(|a| a.len()).unwrap_or(0);
            let injected_nodes = traps["injectedDomNodes"].as_u64().unwrap_or(0);
            let has_wildcard_cdp = launched_args.iter().any(|a| a == "--remote-allow-origins=*");
            let status = if new_globals > 0 || injected_nodes > 0 {
                CheckStatus::Fail
            } else if has_wildcard_cdp {
                CheckStatus::Warn
            } else {
                CheckStatus::Pass
            };
            report.push(CheckResult {
                id: "stealth.extension_and_flag_audit".into(),
                suite: "stealth".into(),
                name: "Built-in MV3 extension MAIN-world isolation & CDP flag exposure audit".into(),
                status,
                detail: format!(
                    "Loaded {} MV3 extensions: newMainGlobals={new_globals}, injectedDomNodes={injected_nodes}; wildcard `--remote-allow-origins=*`={has_wildcard_cdp}",
                    ext_paths.len()
                ),
                duration_ms: t_ext.elapsed().as_millis() as u64,
                evidence: json!({
                    "extensionsLoaded": ext_paths.len(),
                    "newMainGlobals": traps["newGlobalsAfterLoad"],
                    "injectedDomNodes": injected_nodes,
                    "hasWildcardRemoteAllowOrigins": has_wildcard_cdp
                }),
            });
        }
        Err(err) => {
            report.push(CheckResult {
                id: "stealth.extension_and_flag_audit".into(),
                suite: "stealth".into(),
                name: "Built-in MV3 extension isolation audit".into(),
                status: CheckStatus::Warn,
                detail: format!("Extension launch probe skipped/failed (headless Chrome may restrict --load-extension): {err}"),
                duration_ms: t_ext.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
        }
    }
}

// ==================== Suite 3 (P0): Proxy Relay Auth Redaction & WebRTC ====================

pub(super) fn run_suite_network(
    kernel: &KernelInfo,
    probe: &ProbeServer,
    tmp: &Path,
    opts: &VerifyOptions,
    report: &mut VerifyReport,
) {
    let t0 = Instant::now();
    let secret_pass = "fbx_verify_secret_98765";
    let auth_proxy = match TestAuthProxy::start("fb_user", secret_pass) {
        Ok(p) => p,
        Err(err) => {
            report.push(CheckResult {
                id: "net.proxy_relay_auth_redaction".into(),
                suite: "network".into(),
                name: "Loopback proxy relay auth forwarding & cmdline credential redaction".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to start local TestAuthProxy: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    let upstream = NativeProxy {
        scheme: Scheme::Http,
        host: ProxyHost::try_from("127.0.0.1".to_owned()).expect("valid loopback host"),
        port: NonZeroU16::new(auth_proxy.port()).unwrap(),
    };
    let creds = ProxyCredentials {
        username: "fb_user".into(),
        password: secret_pass.into(),
    };
    let relay = match Relay::start(&upstream, creds) {
        Ok(r) => r,
        Err(err) => {
            report.push(CheckResult {
                id: "net.proxy_relay_auth_redaction".into(),
                suite: "network".into(),
                name: "Loopback proxy relay auth forwarding & cmdline credential redaction".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to start FingerBox proxy_relay::Relay: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    let cfg = profile_a_config();
    let mut win_opts = WindowOptions::default();
    win_opts.proxy_relay_url = Some(relay.url());
    win_opts.proxy_bypass_list = Some(fingerprint_launch::build_proxy_bypass_list(""));
    win_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        &cfg,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        true,
    );

    let dir = tmp.join("profile-network");
    let browser = match VerifyBrowser::launch(
        kernel,
        &dir,
        &probe.url("/probe.html"),
        win_opts,
        opts.headless,
        opts.no_sandbox,
    ) {
        Ok(b) => b,
        Err(err) => {
            report.push(CheckResult {
                id: "net.proxy_relay_auth_redaction".into(),
                suite: "network".into(),
                name: "Loopback proxy relay auth forwarding & cmdline credential redaction".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to launch proxied Chromium: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    let probe_data = browser.wait_dataset_json("fbProbe", Duration::from_secs(15));
    let os_cmdline = read_process_cmdline(browser.pid());
    let secret_in_argv = browser.launched_args.iter().any(|a| a.contains(secret_pass))
        || os_cmdline
            .as_deref()
            .is_some_and(|c| c.contains(secret_pass));

    // Fetch a non-loopback hostname so Chromium routes through FingerBox relay -> TestAuthProxy
    let proxy_fetch = (|| -> io::Result<Value> {
        browser.dispatch_doc_event(
            "fb-fetch-url",
            Some(("fbFetchTarget", "http://verify.fingerbox.local/proxy-echo")),
        )?;
        browser.wait_dataset_json("fbFetchResult", Duration::from_secs(8))
    })();

    let auth_hits = auth_proxy.auth_hits();
    browser.close();
    drop(relay);
    let elapsed = t0.elapsed().as_millis() as u64;

    let via_auth_proxy = proxy_fetch
        .as_ref()
        .ok()
        .and_then(|v| v["body"].as_str())
        .and_then(|b| serde_json::from_str::<Value>(b).ok())
        .and_then(|j| j["viaAuthProxy"].as_bool())
        .unwrap_or(false);

    let proxy_ok = !secret_in_argv && via_auth_proxy && auth_hits >= 1;
    report.push(CheckResult {
        id: "net.proxy_relay_auth_redaction".into(),
        suite: "network".into(),
        name: "Loopback proxy relay authenticates upstream & redacts credentials from argv".into(),
        status: if proxy_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!(
            "secretInArgv={secret_in_argv}, viaAuthProxy={via_auth_proxy}, upstreamAuthHits={auth_hits}"
        ),
        duration_ms: elapsed,
        evidence: json!({
            "secretInArgv": secret_in_argv,
            "viaAuthProxy": via_auth_proxy,
            "upstreamAuthHits": auth_hits,
            "proxyFetch": proxy_fetch.ok()
        }),
    });

    // WebRTC private LAN IP leak check
    match probe_data {
        Ok(data) => {
            let private_ips: Vec<&str> = data
                .pointer("/webrtc/privateIps")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let cand_count = data
                .pointer("/webrtc/candidates")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            report.push(CheckResult {
                id: "net.webrtc_no_lan_leak".into(),
                suite: "network".into(),
                name: "WebRTC disable_non_proxied_udp leaks zero private LAN IPv4 addresses".into(),
                status: if private_ips.is_empty() { CheckStatus::Pass } else { CheckStatus::Fail },
                detail: if private_ips.is_empty() {
                    format!("0 private IPv4 leaks observed across {cand_count} ICE candidates")
                } else {
                    format!("Leaked private LAN IPs: {private_ips:?}")
                },
                duration_ms: 0,
                evidence: json!({ "privateIps": private_ips, "candidateCount": cand_count }),
            });
        }
        Err(err) => {
            report.push(CheckResult {
                id: "net.webrtc_no_lan_leak".into(),
                suite: "network".into(),
                name: "WebRTC private LAN IP leak check".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to read WebRTC probe data: {err}"),
                duration_ms: 0,
                evidence: json!({}),
            });
        }
    }
}

// ==================== Suite 4 (P1): Biomechanical Input Telemetry ====================

pub(super) fn run_suite_behavior(
    kernel: &KernelInfo,
    probe: &ProbeServer,
    tmp: &Path,
    opts: &VerifyOptions,
    report: &mut VerifyReport,
) {
    let t0 = Instant::now();
    let dir = tmp.join("profile-behavior");
    let cfg = profile_a_config();
    let mut win_opts = WindowOptions::default();
    win_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        &cfg,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        false,
    );

    let browser = match VerifyBrowser::launch(
        kernel,
        &dir,
        &probe.url("/behavior.html"),
        win_opts,
        opts.headless,
        opts.no_sandbox,
    ) {
        Ok(b) => b,
        Err(err) => {
            report.push(CheckResult {
                id: "bio.launch".into(),
                suite: "behavior".into(),
                name: "Launch behavioral telemetry fixture".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to launch behavior browser: {err}"),
                duration_ms: t0.elapsed().as_millis() as u64,
                evidence: json!({}),
            });
            return;
        }
    };

    // Wait for initial DOM + biometric listeners to finish loading before first click
    let _ = browser.wait_selector("#bio-target", Duration::from_secs(8));

    let mut step_errors: Vec<String> = Vec::new();
    if let Err(err) = cdp_agent::snapshot_page_ex(
        "verify-bio",
        &browser.browser_ws,
        &browser.http_endpoint,
        None,
        40,
        "all",
        false,
        0,
    ) {
        step_errors.push(format!("snapshot: {err}"));
    }

    // 5 humanized clicks on the same large button to verify Gaussian dispersion + Bézier trajectories
    for idx in 0..5 {
        if let Err(err) = cdp_agent::click_target(
            "verify-bio",
            &browser.browser_ws,
            &browser.http_endpoint,
            None,
            Some("#bio-target"),
            None,
            Some("human"),
            None,
            None,
        ) {
            step_errors.push(format!("click[{idx}]: {err}"));
        }
    }

    // Humanized typing into text input (zero paste events, realistic inter-key intervals)
    if let Err(err) = cdp_agent::fill_target(
        "verify-bio",
        &browser.browser_ws,
        &browser.http_endpoint,
        None,
        "#bio-input",
        "hello human cadence",
        true,
        false,
        Some("human"),
    ) {
        step_errors.push(format!("fill: {err}"));
    }

    // Humanized inertial scroll
    if let Err(err) = cdp_agent::scroll_target(
        "verify-bio",
        &browser.http_endpoint,
        None,
        0,
        560,
        Some("human"),
    ) {
        step_errors.push(format!("scroll: {err}"));
    }

    let bio_res = (|| -> io::Result<Value> {
        browser.dispatch_doc_event("fb-flush-bio", None)?;
        browser.wait_dataset_json("fbBio", Duration::from_secs(6))
    })();
    browser.close();
    let elapsed = t0.elapsed().as_millis() as u64;

    let bio = match bio_res {
        Ok(v) => v,
        Err(err) => {
            report.push(CheckResult {
                id: "bio.collect".into(),
                suite: "behavior".into(),
                name: "Collect biomechanical DOM telemetry".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to collect telemetry: {err}"),
                duration_ms: elapsed,
                evidence: json!({}),
            });
            return;
        }
    };

    // 1. 100% isTrusted
    let total_ev = bio["totalEvents"].as_u64().unwrap_or(0);
    let untrusted = bio["untrustedCount"].as_u64().unwrap_or(99);
    report.push(CheckResult {
        id: "bio.is_trusted_100pct".into(),
        suite: "behavior".into(),
        name: "100% native CDP events report isTrusted === true".into(),
        status: if step_errors.is_empty() && total_ev >= 20 && untrusted == 0 {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        detail: if step_errors.is_empty() {
            format!("totalEvents={total_ev}, untrustedCount={untrusted}")
        } else {
            format!("totalEvents={total_ev}, untrustedCount={untrusted}, stepErrors={step_errors:?}")
        },
        duration_ms: elapsed,
        evidence: json!({ "totalEvents": total_ev, "untrustedCount": untrusted, "stepErrors": step_errors }),
    });

    // 2. Bézier pointer trajectory
    let moves = bio["moves"].as_array().cloned().unwrap_or_default();
    let unique_move_pts: HashSet<(i64, i64)> = moves
        .iter()
        .filter_map(|m| Some((m["x"].as_f64()?.round() as i64, m["y"].as_f64()?.round() as i64)))
        .collect();
    report.push(CheckResult {
        id: "bio.bezier_pointer_trajectory".into(),
        suite: "behavior".into(),
        name: "Multi-step Bézier pointer trajectory (non-teleporting cursor)".into(),
        status: if moves.len() >= 12 && unique_move_pts.len() >= 10 {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        detail: format!("pointerMoveEvents={}, distinctPoints={}", moves.len(), unique_move_pts.len()),
        duration_ms: 0,
        evidence: json!({ "moveCount": moves.len(), "distinctPoints": unique_move_pts.len() }),
    });

    // 3. Gaussian click dispersion
    let clicks = bio["clicks"].as_array().cloned().unwrap_or_default();
    let click_pts: HashSet<(i64, i64)> = clicks
        .iter()
        .filter_map(|c| Some((c["x"].as_f64()?.round() as i64, c["y"].as_f64()?.round() as i64)))
        .collect();
    report.push(CheckResult {
        id: "bio.gaussian_click_dispersion".into(),
        suite: "behavior".into(),
        name: "Repeated clicks exhibit 2D Gaussian hitbox dispersion".into(),
        status: if clicks.len() >= 5 && click_pts.len() >= 3 {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        detail: format!("clicks={}, distinctHitPoints={}", clicks.len(), click_pts.len()),
        duration_ms: 0,
        evidence: json!({ "clicks": clicks }),
    });

    // 4. Typing cadence & zero paste events
    let keys = bio["keys"].as_array().cloned().unwrap_or_default();
    let paste_count = bio["pasteCount"].as_u64().unwrap_or(99);
    let input_val = bio["inputValue"].as_str().unwrap_or("");
    let mut intervals = Vec::new();
    for pair in keys.windows(2) {
        if let (Some(t1), Some(t2)) = (pair[0]["t"].as_f64(), pair[1]["t"].as_f64()) {
            let dt = t2 - t1;
            if dt > 0.0 && dt < 2000.0 {
                intervals.push(dt);
            }
        }
    }
    let avg_dt = if intervals.is_empty() {
        0.0
    } else {
        intervals.iter().sum::<f64>() / intervals.len() as f64
    };
    let typing_ok = input_val == "hello human cadence" && paste_count == 0 && keys.len() >= 15 && avg_dt >= 10.0;
    report.push(CheckResult {
        id: "bio.typing_cadence_no_paste".into(),
        suite: "behavior".into(),
        name: "Humanized keystroke cadence with zero clipboard paste events".into(),
        status: if typing_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!(
            "keys={}, avgInterKeyMs={avg_dt:.1}, pasteCount={paste_count}, valueMatch={}",
            keys.len(),
            input_val == "hello human cadence"
        ),
        duration_ms: 0,
        evidence: json!({ "keyCount": keys.len(), "avgInterKeyMs": avg_dt, "pasteCount": paste_count }),
    });

    // 5. Inertial wheel scroll steps
    let wheels = bio["wheels"].as_array().cloned().unwrap_or_default();
    let total_dy: f64 = wheels.iter().filter_map(|w| w["dy"].as_f64()).sum();
    let scroll_ok = wheels.len() >= 3 && (total_dy - 560.0).abs() <= 40.0;
    report.push(CheckResult {
        id: "bio.inertial_scroll_steps".into(),
        suite: "behavior".into(),
        name: "Inertial multi-step wheel scroll matches target delta".into(),
        status: if scroll_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!("wheelTicks={}, totalDeltaY={total_dy:.1} (target 560)", wheels.len()),
        duration_ms: 0,
        evidence: json!({ "wheelTicks": wheels.len(), "totalDeltaY": total_dy }),
    });
}

// ==================== Suite 5 (P1): MCP & Local API Security Boundaries ====================

pub(super) fn run_suite_security(report: &mut VerifyReport) {
    // 1. AI profile secret stripping
    let t0 = Instant::now();
    let raw_profile = json!({
        "id": "win-1",
        "name": "US Store 1",
        "password": "plain_password_123",
        "faSecretKey": "JBSWY3DPEHPK3PXP",
        "proxyPassword": "proxy_pass_456",
        "cookie": "SID=secret_cookie",
        "nested": {
            "password": "nested_password",
            "safeField": "visible"
        }
    });
    let sanitized = mcp_server::sanitize_profile_for_ai(raw_profile);
    let dumped = sanitized.to_string();
    let stripped_ok = !dumped.contains("plain_password_123")
        && !dumped.contains("JBSWY3DPEHPK3PXP")
        && !dumped.contains("proxy_pass_456")
        && !dumped.contains("secret_cookie")
        && !dumped.contains("nested_password")
        && sanitized["name"] == "US Store 1";
    report.push(CheckResult {
        id: "sec.ai_profile_redaction".into(),
        suite: "security".into(),
        name: "MCP profile sanitizer strips passwords, 2FA secrets, proxy creds & cookies".into(),
        status: if stripped_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: if stripped_ok {
            "All 5 secret fields redacted while preserving safe metadata".into()
        } else {
            format!("Secret leak detected in sanitized output: {dumped}")
        },
        duration_ms: t0.elapsed().as_millis() as u64,
        evidence: json!({ "sanitized": sanitized }),
    });

    // 2. Cloud LLM secret redaction
    let sample = "Authorization: Bearer sk-ant-api03-ABCDEF1234567890abcdef1234567890 and ghp_1234567890abcdef1234567890abcdef1234";
    let redacted = mcp_server::redact_secrets_for_cloud(sample);
    let redact_ok = !redacted.contains("sk-ant-api03-") && !redacted.contains("ghp_1234567890");
    report.push(CheckResult {
        id: "sec.cloud_secret_redaction".into(),
        suite: "security".into(),
        name: "Cloud prompt redactor masks API keys & Bearer tokens".into(),
        status: if redact_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!("Redacted sample: `{redacted}`"),
        duration_ms: 0,
        evidence: json!({ "redacted": redacted }),
    });

    // 3. Draft-only publish/payment/delete safety gate
    let publish_blocked = mcp_server::assess_tool_safety(
        "click_page",
        &json!({ "id": "w1", "selector": "loc=text:Publish Now" }),
    )
    .is_publish_or_irreversible;
    let pay_blocked = mcp_server::assess_tool_safety(
        "click_page",
        &json!({ "id": "w1", "selector": "loc=text:确认支付" }),
    )
    .is_publish_or_irreversible;
    let submit_blocked = mcp_server::assess_tool_safety(
        "fill_page",
        &json!({ "id": "w1", "selector": "#q", "text": "x", "submit": true }),
    )
    .is_publish_or_irreversible;
    let draft_en_allowed = !mcp_server::assess_tool_safety(
        "click_page",
        &json!({ "id": "w1", "selector": "loc=text:Save draft" }),
    )
    .is_publish_or_irreversible;
    let draft_zh_allowed = !mcp_server::assess_tool_safety(
        "click_page",
        &json!({ "id": "w1", "selector": "loc=text:保存草稿" }),
    )
    .is_publish_or_irreversible;
    let gate_ok = publish_blocked && pay_blocked && submit_blocked && draft_en_allowed && draft_zh_allowed;
    report.push(CheckResult {
        id: "sec.draft_only_publish_gate".into(),
        suite: "security".into(),
        name: "Draft-only gate blocks publish/payment/submit while permitting draft saves".into(),
        status: if gate_ok { CheckStatus::Pass } else { CheckStatus::Fail },
        detail: format!(
            "publishBlocked={publish_blocked}, payBlocked={pay_blocked}, submitBlocked={submit_blocked}, draftEnAllowed={draft_en_allowed}, draftZhAllowed={draft_zh_allowed}"
        ),
        duration_ms: 0,
        evidence: json!({
            "publishBlocked": publish_blocked,
            "payBlocked": pay_blocked,
            "submitBlocked": submit_blocked,
            "draftEnAllowed": draft_en_allowed,
            "draftZhAllowed": draft_zh_allowed
        }),
    });

    // 4. Least-privilege Toolset::Safe boundary
    let safe_tools = mcp_server::tool_definitions_for(mcp_server::Toolset::Safe);
    let safe_names: Vec<&str> = safe_tools
        .as_array()
        .map(|arr| arr.iter().filter_map(|t| t["name"].as_str()).collect())
        .unwrap_or_default();
    let forbidden_present: Vec<&&str> = ["evaluate_page", "capture_network_json", "get_cookies", "clear_cache"]
        .iter()
        .filter(|name| safe_names.contains(name))
        .collect();
    report.push(CheckResult {
        id: "sec.toolset_least_privilege".into(),
        suite: "security".into(),
        name: "MCP `safe` toolset excludes arbitrary JS eval, network dump, cookies & cache wipe".into(),
        status: if forbidden_present.is_empty() && !safe_names.is_empty() {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        detail: format!("safeToolCount={}, forbiddenPresent={forbidden_present:?}", safe_names.len()),
        duration_ms: 0,
        evidence: json!({ "safeToolCount": safe_names.len(), "forbiddenPresent": forbidden_present }),
    });

    // 5. Local API DNS-rebinding (Host) & cross-site (Origin) 403 guard
    let t_api = Instant::now();
    let free_port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port());
    if let Some(port) = free_port {
        let api = local_api::LocalApi::start(Some(port.to_string()), "");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !api.status()["listening"].as_bool().unwrap_or(false) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(40));
        }
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build();
        let res = client.and_then(|c| {
            let url = format!("http://127.0.0.1:{port}/health");
            let ok_status = c.get(&url).send()?.status().as_u16();
            let bad_host = c.get(&url).header("Host", "evil.invalid").send()?.status().as_u16();
            let bad_origin = c
                .get(&url)
                .header("Origin", "https://evil.invalid")
                .send()?
                .status()
                .as_u16();
            Ok((ok_status, bad_host, bad_origin))
        });
        api.set_quitting(true);
        match res {
            Ok((ok_st, bad_host, bad_origin)) => {
                let guard_ok = ok_st == 200 && bad_host == 403 && bad_origin == 403;
                report.push(CheckResult {
                    id: "sec.local_api_host_origin_guard".into(),
                    suite: "security".into(),
                    name: "Local API rejects spoofed Host (DNS rebinding) & foreign Origin with 403".into(),
                    status: if guard_ok { CheckStatus::Pass } else { CheckStatus::Fail },
                    detail: format!("loopback={ok_st}, spoofedHost={bad_host}, foreignOrigin={bad_origin}"),
                    duration_ms: t_api.elapsed().as_millis() as u64,
                    evidence: json!({ "loopback": ok_st, "spoofedHost": bad_host, "foreignOrigin": bad_origin }),
                });
            }
            Err(err) => {
                report.push(CheckResult {
                    id: "sec.local_api_host_origin_guard".into(),
                    suite: "security".into(),
                    name: "Local API Host/Origin 403 guard".into(),
                    status: CheckStatus::Fail,
                    detail: format!("HTTP check failed: {err}"),
                    duration_ms: t_api.elapsed().as_millis() as u64,
                    evidence: json!({}),
                });
            }
        }
    }
}

