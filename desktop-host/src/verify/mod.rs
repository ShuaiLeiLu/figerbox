//! Pure-Rust real-browser fingerprint, stealth, behavioral biometrics, and security verification suite.
//!
//! Invoked via `fingerbox-host --verify [options]` or `cargo run -p xtask -- verify-kernel [options]`.
//! Zero Python / Playwright dependencies: drives real Chromium profiles using FingerBox's own
//! `fingerprint_launch`, `window_options`, `proxy_relay`, `cdp_client`, `cdp_agent`, and `mcp_server`.

pub mod probe_server;
pub mod report;

use crate::{
    cdp_agent, cdp_client,
    fingerprint_launch::{self, AccountInfo, FingerprintConfig},
    kernel, local_api, mcp_server,
    native_launch::{Host as ProxyHost, NativeProxy, ProxyCredentials, Scheme, WindowFlag},
    proxy_relay::Relay,
    window_options::WindowOptions,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use probe_server::{ProbeServer, TestAuthProxy};
use report::{CheckResult, CheckStatus, ScreenshotArtifact, VerifyReport};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    env, fs, io,
    net::{Ipv4Addr, TcpListener},
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct VerifyOptions {
    pub kernel: Option<PathBuf>,
    pub online: bool,
    pub proxy: Option<String>,
    pub headless: bool,
    pub strict: bool,
    pub json_stdout: bool,
    pub out_dir: Option<PathBuf>,
    pub no_sandbox: bool,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            kernel: None,
            online: false,
            proxy: None,
            headless: true,
            strict: false,
            json_stdout: false,
            out_dir: None,
            no_sandbox: env::var_os("CI").is_some(),
        }
    }
}

pub fn parse_verify_args(args: &[String]) -> io::Result<VerifyOptions> {
    let mut opts = VerifyOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_verify_usage();
                std::process::exit(0);
            }
            "--kernel" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| io::Error::other("--kernel 需要指定浏览器可执行文件路径"))?;
                opts.kernel = Some(PathBuf::from(p));
            }
            "--online" => opts.online = true,
            "--offline" => opts.online = false,
            "--proxy" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or_else(|| io::Error::other("--proxy 需要指定代理地址，如 socks5://127.0.0.1:7890"))?;
                opts.proxy = Some(p.clone());
            }
            "--headed" => opts.headless = false,
            "--headless" => opts.headless = true,
            "--strict" => opts.strict = true,
            "--json" => opts.json_stdout = true,
            "--no-sandbox" => opts.no_sandbox = true,
            "--out-dir" => {
                i += 1;
                let d = args
                    .get(i)
                    .ok_or_else(|| io::Error::other("--out-dir 需要指定报告输出目录"))?;
                opts.out_dir = Some(PathBuf::from(d));
            }
            other if other.starts_with("--kernel=") => {
                opts.kernel = Some(PathBuf::from(other.trim_start_matches("--kernel=")));
            }
            other if other.starts_with("--proxy=") => {
                opts.proxy = Some(other.trim_start_matches("--proxy=").to_owned());
            }
            other if other.starts_with("--out-dir=") => {
                opts.out_dir = Some(PathBuf::from(other.trim_start_matches("--out-dir=")));
            }
            other => {
                return Err(io::Error::other(format!(
                    "未知校验参数 `{other}`，使用 --verify --help 查看用法"
                )));
            }
        }
        i += 1;
    }
    Ok(opts)
}

fn print_verify_usage() {
    eprintln!(
        "FingerBox Real-Browser Verification Suite (Pure Rust)\n\
         Usage:\n\
         \tfingerbox-host --verify [options]\n\
         \tcargo run -p xtask -- verify-kernel [options]\n\n\
         Options:\n\
         \t--kernel <path>     Path to fingerprint-chromium / Chrome executable (auto-detected if omitted)\n\
         \t--offline           Run offline suites P0+P1 only (default)\n\
         \t--online            Also run Suite 6 against public detectors (Sannysoft/Rebrowser/CreepJS/BrowserScan/WebRTC)\n\
         \t--proxy <url>       Proxy URL for --online checks (e.g. socks5://user:pass@host:port or http://host:port)\n\
         \t--headless          Run Chromium with --headless=new (default)\n\
         \t--headed            Run visible headed Chromium windows\n\
         \t--no-sandbox        Force --no-sandbox on Linux containers/CI\n\
         \t--out-dir <dir>     Write verify-report.md, verify-report.json, and screenshots/\n\
         \t--strict            Exit non-zero on WARN in addition to FAIL\n\
         \t--json              Print machine-readable JSON report to stdout"
    );
}

pub fn run_verify_cli(raw_args: &[String]) -> io::Result<()> {
    let opts = parse_verify_args(raw_args)?;
    let report = run_verification(&opts)?;

    if let Some(dir) = &opts.out_dir {
        let (md_path, json_path) = report.write_artifacts(dir)?;
        if !opts.json_stdout {
            eprintln!("Reports written to:\n  - {}\n  - {}", md_path.display(), json_path.display());
        }
    }

    if opts.json_stdout {
        println!(
            "{}",
            serde_json::to_string_pretty(&report.to_json_value()).unwrap_or_default()
        );
    } else {
        print!("{}", report.render_terminal_summary());
    }

    if report.has_failures(opts.strict) {
        return Err(io::Error::other(format!(
            "Verification failed (fail={}, warn={}, strict={})",
            report.summary.fail, report.summary.warn, opts.strict
        )));
    }
    Ok(())
}

// ==================== Kernel Discovery & Classification ====================

#[derive(Debug, Clone)]
struct KernelInfo {
    path: PathBuf,
    version_text: String,
    major: u32,
    full_version: Option<String>,
    is_fingerprint_chromium: bool,
    kind: String,
}

fn discover_kernel(explicit: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(io::Error::other(format!(
            "指定的内核文件不存在: {}",
            p.display()
        )));
    }
    if let Ok(env_path) = env::var("FINGERBOX_VERIFY_KERNEL") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Ok(p);
        }
    }

    // 1. Check FingerBox installed kernels
    let mut search_roots = Vec::new();
    if let Some(data_dir) = env::var_os("FINGERBOX_DATA_DIR") {
        search_roots.push(PathBuf::from(data_dir).join("chrome-bin"));
    }
    if let Some(home) = env::var_os("HOME") {
        let h = PathBuf::from(home);
        search_roots.push(h.join(".local/share/fingerbox/chrome-bin"));
        search_roots.push(h.join(".config/fingerbox/chrome-bin"));
        search_roots.push(h.join("Library/Application Support/FingerBox/chrome-bin"));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        search_roots.push(PathBuf::from(appdata).join("FingerBox/chrome-bin"));
    }
    search_roots.extend(kernel::legacy_kernel_roots());

    if let Ok(catalog) = kernel::catalog() {
        for root in &search_roots {
            for entry in &catalog {
                for sub in [entry.version.as_str(), entry.major.as_str()] {
                    let candidate_dir = root.join(sub);
                    if let Some(exe) = kernel::executable(&candidate_dir, 4) {
                        return Ok(exe);
                    }
                }
            }
            if let Some(exe) = kernel::executable(root, 4) {
                return Ok(exe);
            }
        }
    }

    // 2. Fallback to system Chromium / Chrome binaries
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ]
    } else if cfg!(windows) {
        &[
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ]
    } else {
        &[
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/opt/google/chrome/chrome",
        ]
    };
    for c in candidates {
        let p = Path::new(c);
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
    }

    Err(io::Error::other(
        "未检测到可用浏览器内核，请通过 --kernel <path> 指定 fingerprint-chromium 或 Chromium 可执行文件",
    ))
}

fn inspect_kernel(path: &Path) -> KernelInfo {
    let version_text = Command::new(path)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".into());

    let mut full_version = None;
    let mut major = 148u32;
    for tok in version_text.split_whitespace() {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
            full_version = Some(tok.to_owned());
            if let Ok(m) = parts[0].parse::<u32>() {
                major = m;
            }
            break;
        }
    }

    let lower_path = path.display().to_string().to_ascii_lowercase();
    let lower_ver = version_text.to_ascii_lowercase();
    let mut is_fp = lower_path.contains("fingerprint")
        || lower_path.contains("ungoogled")
        || lower_path.contains("chrome-bin");

    // Stream-scan binary in 64 KiB chunks instead of loading ~200 MB into memory.
    if !is_fp && !lower_ver.contains("google chrome") && binary_contains_needle(path, b"--fingerprint-platform") {
        is_fp = true;
    }

    let kind = if is_fp {
        "fingerprint-chromium".to_owned()
    } else {
        "stock-chromium".to_owned()
    };

    KernelInfo {
        path: path.to_path_buf(),
        version_text,
        major,
        full_version,
        is_fingerprint_chromium: is_fp,
        kind,
    }
}

fn binary_contains_needle(path: &Path, needle: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let overlap = needle.len().saturating_sub(1);
    let mut buf = vec![0u8; 64 * 1024 + overlap];
    let mut carry = 0usize;
    loop {
        let Ok(n) = file.read(&mut buf[carry..]) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let total = carry + n;
        if buf[..total].windows(needle.len()).any(|w| w == needle) {
            return true;
        }
        if total >= overlap && overlap > 0 {
            buf.copy_within(total - overlap..total, 0);
            carry = overlap;
        } else {
            carry = 0;
        }
    }
}

// ==================== Real Chromium Process Harness ====================

struct VerifyBrowser {
    child: Child,
    browser_ws: String,
    http_endpoint: String,
    launched_args: Vec<String>,
}

impl VerifyBrowser {
    fn launch(
        kernel: &KernelInfo,
        profile_dir: &Path,
        url: &str,
        mut options: WindowOptions,
        headless: bool,
        no_sandbox: bool,
    ) -> io::Result<Self> {
        fs::create_dir_all(profile_dir.join("Default"))?;
        let port = cdp_client::pick_free_port()?;
        options.debug_port = Some(port);

        let try_spawn = |use_no_sandbox: bool| -> io::Result<Self> {
            let mut cmd_opts = WindowOptions::default();
            cmd_opts.fingerprint_args = options.fingerprint_args.clone();
            cmd_opts.proxy_relay_url = options.proxy_relay_url.clone();
            cmd_opts.proxy = options.proxy.clone();
            cmd_opts.proxy_bypass_list = options.proxy_bypass_list.clone();
            cmd_opts.extension_paths = options.extension_paths.clone();
            cmd_opts.debug_port = Some(port);
            let mut extra_flags: Vec<String> = Vec::new();
            if headless {
                extra_flags.push("--headless=new".into());
            }
            if use_no_sandbox {
                extra_flags.push("--no-sandbox".into());
                extra_flags.push("--disable-setuid-sandbox".into());
            }
            extra_flags.push("--disable-dev-shm-usage".into());
            extra_flags.push("--window-size=1280,820".into());
            for f in extra_flags {
                if let Ok(wf) = WindowFlag::try_from(f) {
                    cmd_opts.flags.push(wf);
                }
            }

            let parsed_url = reqwest::Url::parse(url).map_err(io::Error::other)?;
            let mut cmd = cmd_opts.command(&kernel.path, profile_dir, &[parsed_url]);
            let launched_args: Vec<String> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();

            // Redirect stderr to a profile-local log file (never an unread pipe, which can deadlock Chromium at 64 KiB).
            let stderr_path = profile_dir.join("verify-stderr.log");
            let stderr_stdio = fs::File::create(&stderr_path)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());

            let child = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(stderr_stdio)
                .spawn()?;

            let child_cell = std::cell::RefCell::new(child);
            let deadline = Instant::now() + Duration::from_secs(18);
            let wait_res = cdp_client::wait_for_cdp(port, &|| {
                Instant::now() >= deadline
                    || child_cell
                        .borrow_mut()
                        .try_wait()
                        .ok()
                        .flatten()
                        .is_some()
            });
            let mut child = child_cell.into_inner();
            match wait_res {
                Ok((browser_ws, http_endpoint)) => Ok(Self {
                    child,
                    browser_ws,
                    http_endpoint,
                    launched_args,
                }),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let tail = fs::read_to_string(&stderr_path)
                        .ok()
                        .map(|s| {
                            s.lines()
                                .rev()
                                .take(5)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect::<Vec<_>>()
                                .join(" | ")
                        })
                        .filter(|s| !s.is_empty());
                    match tail {
                        Some(msg) => Err(io::Error::other(format!("{err} (stderr: {msg})"))),
                        None => Err(err),
                    }
                }
            }
        };

        match try_spawn(no_sandbox) {
            Ok(b) => Ok(b),
            Err(first_err) if cfg!(target_os = "linux") && !no_sandbox => try_spawn(true).map_err(|_| first_err),
            Err(err) => Err(err),
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait_dataset_json(&self, attr_key: &str, timeout: Duration) -> io::Result<Value> {
        let deadline = Instant::now() + timeout;
        let expr = format!(
            "(() => document.documentElement && document.documentElement.dataset && document.documentElement.dataset[{:?}] || '')()",
            attr_key
        );
        loop {
            if let Ok(val) = eval_isolated_value(&self.http_endpoint, &expr) {
                if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                    if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                        return Ok(parsed);
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other(format!(
                    "等待页面探针数据超时 (dataset.{attr_key})"
                )));
            }
            thread::sleep(Duration::from_millis(80));
        }
    }

    fn dispatch_doc_event(&self, event_name: &str, set_dataset: Option<(&str, &str)>) -> io::Result<()> {
        let set_stmt = match set_dataset {
            Some((k, v)) => format!(
                "document.documentElement.dataset[{:?}] = {:?};",
                k, v
            ),
            None => String::new(),
        };
        let expr = format!(
            "(() => {{ {set_stmt} document.dispatchEvent(new Event({:?})); return true; }})()",
            event_name
        );
        let _ = eval_isolated_value(&self.http_endpoint, &expr)?;
        Ok(())
    }

    fn close(mut self) {
        // Request graceful Chromium shutdown via CDP `Browser.close` so LevelDB (localStorage/IndexedDB)
        // flushes cleanly to disk before process exit; fall back to SIGKILL if it does not exit in time.
        let _ = cdp_client::cdp_send(
            &self.browser_ws,
            "Browser.close",
            json!({}),
            Duration::from_secs(3),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for VerifyBrowser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn eval_isolated_value(http_endpoint: &str, expression: &str) -> io::Result<Value> {
    let raw = cdp_client::eval_isolated_on_page(http_endpoint, "fingerbox_verify", expression)?;
    Ok(raw
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

fn read_process_cmdline(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        fs::read(format!("/proc/{pid}/cmdline"))
            .ok()
            .map(|bytes| {
                bytes
                    .split(|&b| b == 0)
                    .map(|part| String::from_utf8_lossy(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

// ==================== Main Verification Entry ====================

pub fn run_verification(opts: &VerifyOptions) -> io::Result<VerifyReport> {
    let kernel_path = discover_kernel(opts.kernel.as_deref())?;
    let kernel = inspect_kernel(&kernel_path);
    let mode = if opts.online { "online" } else { "offline" };
    let mut report = VerifyReport::new(
        mode,
        opts.headless,
        &kernel.path,
        &kernel.version_text,
        &kernel.kind,
    );

    let probe = ProbeServer::start()?;
    let tmp = tempfile::tempdir()?;

    // P0: Suite 1 — Fingerprint Coherence & Multi-Profile Isolation
    run_suite_fingerprint(&kernel, &probe, tmp.path(), opts, &mut report);

    // P0: Suite 2 — CDP Stealth, Zero Runtime.enable Leak & Extension Side-Effect Audit
    run_suite_stealth(&kernel, &probe, tmp.path(), opts, &mut report);

    // P0: Suite 3 — Proxy Relay Auth Redaction & WebRTC Protection
    run_suite_network(&kernel, &probe, tmp.path(), opts, &mut report);

    // P1: Suite 4 — Biomechanical Input Telemetry Audit
    run_suite_behavior(&kernel, &probe, tmp.path(), opts, &mut report);

    // P1: Suite 5 — MCP & Local API Security Boundary Audit
    run_suite_security(&mut report);

    // P2: Suite 6 — Optional Online Public Anti-Bot & Fingerprint Detectors
    if opts.online {
        run_suite_online(&kernel, tmp.path(), opts, &mut report);
    } else {
        report.push(CheckResult {
            id: "online.public_detectors".into(),
            suite: "online".into(),
            name: "Public detector audit (Sannysoft / Rebrowser / CreepJS / BrowserScan / WebRTC)".into(),
            status: CheckStatus::Skipped,
            detail: "Skipped in offline mode; pass --online [--proxy <url>] to run live detector audit".into(),
            duration_ms: 0,
            evidence: json!({}),
        });
    }

    Ok(report)
}

// ==================== Suite 1 (P0): Fingerprint Coherence & Isolation ====================

fn profile_a_config() -> FingerprintConfig {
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

fn run_suite_fingerprint(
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

fn run_suite_stealth(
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

fn run_suite_network(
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

fn run_suite_behavior(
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

fn run_suite_security(report: &mut VerifyReport) {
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

// ==================== Suite 6 (P2): Optional Online Public Detector Audit ====================

fn parse_optional_proxy(raw: &str) -> io::Result<(NativeProxy, Option<ProxyCredentials>)> {
    let url = reqwest::Url::parse(raw).map_err(io::Error::other)?;
    let scheme = match url.scheme().to_ascii_lowercase().as_str() {
        "http" => Scheme::Http,
        "https" => Scheme::Https,
        "socks5" | "socks5h" => Scheme::Socks5,
        other => return Err(io::Error::other(format!("不支持的代理协议: {other}"))),
    };
    let host_str = url
        .host_str()
        .ok_or_else(|| io::Error::other("代理 URL 缺少主机名"))?
        .to_owned();
    let port = url
        .port()
        .and_then(NonZeroU16::new)
        .ok_or_else(|| io::Error::other("代理 URL 缺少有效端口"))?;
    let creds = if !url.username().is_empty() || url.password().is_some() {
        Some(ProxyCredentials {
            username: url.username().to_owned(),
            password: url.password().unwrap_or("").to_owned(),
        })
    } else {
        None
    };
    let host = ProxyHost::try_from(host_str).map_err(io::Error::other)?;
    Ok((NativeProxy { scheme, host, port }, creds))
}

fn run_suite_online(
    kernel: &KernelInfo,
    tmp: &Path,
    opts: &VerifyOptions,
    report: &mut VerifyReport,
) {
    let dir = tmp.join("profile-online");
    let cfg = profile_a_config();
    let mut win_opts = WindowOptions::default();
    let mut _relay_guard: Option<Relay> = None;

    let has_proxy = if let Some(raw_proxy) = &opts.proxy {
        match parse_optional_proxy(raw_proxy) {
            Ok((proxy, Some(creds))) => match Relay::start(&proxy, creds) {
                Ok(r) => {
                    win_opts.proxy_relay_url = Some(r.url());
                    win_opts.proxy_bypass_list = Some(fingerprint_launch::build_proxy_bypass_list(""));
                    _relay_guard = Some(r);
                    true
                }
                Err(err) => {
                    report.push(CheckResult {
                        id: "online.proxy_setup".into(),
                        suite: "online".into(),
                        name: "Online detector proxy setup".into(),
                        status: CheckStatus::Fail,
                        detail: format!("Failed to start proxy relay: {err}"),
                        duration_ms: 0,
                        evidence: json!({}),
                    });
                    return;
                }
            },
            Ok((proxy, None)) => {
                win_opts.proxy = Some(proxy);
                win_opts.proxy_bypass_list = Some(fingerprint_launch::build_proxy_bypass_list(""));
                true
            }
            Err(err) => {
                report.push(CheckResult {
                    id: "online.proxy_setup".into(),
                    suite: "online".into(),
                    name: "Online detector proxy setup".into(),
                    status: CheckStatus::Fail,
                    detail: format!("Invalid --proxy URL: {err}"),
                    duration_ms: 0,
                    evidence: json!({}),
                });
                return;
            }
        }
    } else {
        false
    };

    win_opts.fingerprint_args = fingerprint_launch::build_fingerprint_flags(
        &cfg,
        kernel.major,
        kernel.full_version.as_deref(),
        None,
        has_proxy,
    );

    let browser = match VerifyBrowser::launch(
        kernel,
        &dir,
        "about:blank",
        win_opts,
        opts.headless,
        opts.no_sandbox,
    ) {
        Ok(b) => b,
        Err(err) => {
            report.push(CheckResult {
                id: "online.launch".into(),
                suite: "online".into(),
                name: "Launch browser for online detector audit".into(),
                status: CheckStatus::Fail,
                detail: format!("Failed to launch online audit browser: {err}"),
                duration_ms: 0,
                evidence: json!({}),
            });
            return;
        }
    };

    let shots_dir = opts.out_dir.as_ref().map(|d| d.join("screenshots"));
    if let Some(sd) = &shots_dir {
        let _ = fs::create_dir_all(sd);
    }

    let detectors: &[(&str, &str, &str, u64, &str)] = &[
        (
            "online.sannysoft",
            "Bot.SannySoft",
            "https://bot.sannysoft.com/",
            4500,
            r#"(() => {
              const rows = Array.from(document.querySelectorAll('table tr'));
              let passed = 0, failed = 0, failedNames = [];
              for (const tr of rows) {
                const tds = tr.querySelectorAll('td');
                if (tds.length < 2) continue;
                const cls = (tds[1].className || '').toLowerCase();
                if (cls.includes('failed')) { failed++; failedNames.push((tds[0].innerText || '').trim()); }
                else if (cls.includes('passed')) { passed++; }
              }
              return { title: document.title, passed, failed, failedNames };
            })()"#,
        ),
        (
            "online.rebrowser",
            "Rebrowser Bot Detector",
            "https://bot-detector.rebrowser.net/",
            5500,
            r#"(() => {
              const text = (document.body && document.body.innerText) || '';
              const red = document.querySelectorAll('.fail, .red, [data-status="fail"]').length;
              const green = document.querySelectorAll('.pass, .green, [data-status="pass"]').length;
              return { title: document.title, red, green, snippet: text.slice(0, 600) };
            })()"#,
        ),
        (
            "online.browserleaks_webrtc",
            "BrowserLeaks WebRTC",
            "https://browserleaks.com/webrtc",
            5000,
            r#"(() => {
              const text = (document.body && document.body.innerText) || '';
              const noLeak = /no\s+leak/i.test(text);
              return { title: document.title, noLeak, snippet: text.slice(0, 500) };
            })()"#,
        ),
        (
            "online.creepjs",
            "CreepJS",
            "https://abrahamjuliot.github.io/creepjs/",
            8000,
            r#"(() => {
              const text = (document.body && document.body.innerText) || '';
              const headless = (text.match(/headless[^0-9]*([0-9]+%)/i) || [])[1] || '';
              const stealth = (text.match(/stealth[^0-9]*([0-9]+%)/i) || [])[1] || '';
              return { title: document.title, headless, stealth, snippet: text.slice(0, 500) };
            })()"#,
        ),
        (
            "online.browserscan",
            "BrowserScan",
            "https://www.browserscan.net/",
            7000,
            r#"(() => {
              const text = (document.body && document.body.innerText) || '';
              const botNo = /bot\s*detection[^a-z]*(no|normal|human)/i.test(text);
              const score = (text.match(/(\d{2,3})%/) || [])[1] || '';
              return { title: document.title, botNo, score, snippet: text.slice(0, 500) };
            })()"#,
        ),
    ];

    for (id, name, url, wait_ms, extract_js) in detectors {
        let t_site = Instant::now();
        if let Err(err) = cdp_client::navigate_page(&browser.http_endpoint, url) {
            report.push(CheckResult {
                id: (*id).into(),
                suite: "online".into(),
                name: (*name).into(),
                status: CheckStatus::Warn,
                detail: format!("Navigation failed: {err}"),
                duration_ms: t_site.elapsed().as_millis() as u64,
                evidence: json!({ "url": url }),
            });
            continue;
        }
        thread::sleep(Duration::from_millis(*wait_ms));
        let extracted = eval_isolated_value(&browser.http_endpoint, extract_js).unwrap_or_else(|_| json!({}));

        if let Some(sd) = &shots_dir {
            if let Ok((b64, _meta)) = cdp_agent::capture_screenshot_ex(&browser.http_endpoint, None, 80, false) {
                if let Ok(raw_bytes) = B64.decode(b64.as_bytes()) {
                    let fname = format!("{}.jpg", id.replace('.', "_"));
                    if fs::write(sd.join(&fname), &raw_bytes).is_ok() {
                        report.screenshots.push(ScreenshotArtifact {
                            site: (*name).into(),
                            url: (*url).into(),
                            file_name: fname,
                            bytes: raw_bytes.len(),
                        });
                    }
                }
            }
        }

        let (status, detail) = match *id {
            "online.sannysoft" => {
                let passed = extracted["passed"].as_u64().unwrap_or(0);
                let failed = extracted["failed"].as_u64().unwrap_or(0);
                let failed_names = &extracted["failedNames"];
                if passed == 0 && failed == 0 {
                    (CheckStatus::Warn, "Page did not finish rendering table (network/WAF?)".into())
                } else if failed == 0 {
                    (CheckStatus::Pass, format!("SannySoft passed={passed}, failed=0"))
                } else {
                    (CheckStatus::Warn, format!("SannySoft passed={passed}, failed={failed} ({failed_names})"))
                }
            }
            "online.browserleaks_webrtc" => {
                let no_leak = extracted["noLeak"].as_bool().unwrap_or(false);
                (
                    if no_leak { CheckStatus::Pass } else { CheckStatus::Warn },
                    format!("title=`{}`, noLeak={no_leak}", extracted["title"].as_str().unwrap_or("")),
                )
            }
            "online.creepjs" => {
                let h = extracted["headless"].as_str().unwrap_or("n/a");
                let s = extracted["stealth"].as_str().unwrap_or("n/a");
                let ok = h == "0%" && s == "0%";
                (
                    if ok { CheckStatus::Pass } else { CheckStatus::Warn },
                    format!("CreepJS headless={h}, stealth={s}"),
                )
            }
            "online.rebrowser" => {
                let red = extracted["red"].as_u64().unwrap_or(0);
                let green = extracted["green"].as_u64().unwrap_or(0);
                if red == 0 && green > 0 {
                    (CheckStatus::Pass, format!("Rebrowser green={green}, red=0"))
                } else {
                    (CheckStatus::Warn, format!("Rebrowser green={green}, red={red} — review evidence & screenshot"))
                }
            }
            "online.browserscan" => {
                let bot_no = extracted["botNo"].as_bool().unwrap_or(false);
                let score = extracted["score"].as_str().unwrap_or("n/a");
                (
                    if bot_no { CheckStatus::Pass } else { CheckStatus::Warn },
                    format!("BrowserScan botNo={bot_no}, score={score}%"),
                )
            }
            _ => {
                let title = extracted["title"].as_str().unwrap_or("");
                (
                    if !title.is_empty() { CheckStatus::Pass } else { CheckStatus::Warn },
                    format!("Captured live detector (`{title}`) — review evidence & screenshot"),
                )
            }
        };

        report.push(CheckResult {
            id: (*id).into(),
            suite: "online".into(),
            name: (*name).into(),
            status,
            detail,
            duration_ms: t_site.elapsed().as_millis() as u64,
            evidence: extracted,
        });
    }

    browser.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_verify_args_supports_offline_online_proxy_and_out_dir() {
        let args: Vec<String> = [
            "--kernel",
            "/opt/chrome",
            "--online",
            "--proxy",
            "socks5://u:p@127.0.0.1:7890",
            "--headed",
            "--strict",
            "--out-dir=/tmp/fb-verify",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let opts = parse_verify_args(&args).unwrap();
        assert_eq!(opts.kernel.as_deref(), Some(Path::new("/opt/chrome")));
        assert!(opts.online);
        assert_eq!(opts.proxy.as_deref(), Some("socks5://u:p@127.0.0.1:7890"));
        assert!(!opts.headless);
        assert!(opts.strict);
        assert_eq!(opts.out_dir.as_deref(), Some(Path::new("/tmp/fb-verify")));
    }

    #[test]
    fn security_suite_passes_all_in_process_controls() {
        let mut report = VerifyReport::new(
            "offline",
            true,
            Path::new("/dev/null"),
            "test",
            "fingerprint-chromium",
        );
        run_suite_security(&mut report);
        assert_eq!(report.summary.total, 5);
        assert_eq!(report.summary.fail, 0, "security failures: {:?}", report.checks);
        assert_eq!(report.summary.pass, 5);
    }

    #[test]
    fn embedded_probe_server_and_auth_proxy_respond_cleanly() {
        let probe = ProbeServer::start().unwrap();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let headers_json: Value = client
            .get(probe.url("/headers"))
            .header("User-Agent", "FingerBoxTest/1.0")
            .send()
            .unwrap()
            .json()
            .unwrap();
        assert_eq!(headers_json["headers"]["user-agent"], "FingerBoxTest/1.0");

        let auth_proxy = TestAuthProxy::start("alice", "s3cr3t").unwrap();
        let unauth = client
            .get(format!("http://127.0.0.1:{}/proxy-echo", auth_proxy.port()))
            .send()
            .unwrap();
        assert_eq!(unauth.status().as_u16(), 407);
        assert_eq!(auth_proxy.reject_hits(), 1);
    }

    #[test]
    fn binary_contains_needle_detects_pattern_across_64k_chunk_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("mock-kernel.bin");
        let mut payload = vec![b'A'; 64 * 1024 - 5];
        payload.extend_from_slice(b"--fingerprint-platform");
        payload.extend_from_slice(&vec![b'B'; 1024]);
        fs::write(&file_path, &payload).unwrap();
        assert!(binary_contains_needle(&file_path, b"--fingerprint-platform"));
        assert!(!binary_contains_needle(&file_path, b"--nonexistent-flag"));
    }
}
