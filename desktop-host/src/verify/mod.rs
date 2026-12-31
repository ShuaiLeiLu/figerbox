//! Pure-Rust real-browser fingerprint, stealth, behavioral biometrics, and security verification suite.
//!
//! Invoked via `fingerbox-host --verify [options]` or `cargo run -p xtask -- verify-kernel [options]`.
//! Zero Python / Playwright dependencies: drives real Chromium profiles using FingerBox's own
//! `fingerprint_launch`, `window_options`, `proxy_relay`, `cdp_client`, `cdp_agent`, and `mcp_server`.

mod browser;
mod online;
pub mod probe_server;
pub mod report;
mod suites;

use browser::{discover_kernel, inspect_kernel};
use online::run_suite_online;
use probe_server::ProbeServer;
use report::{CheckResult, CheckStatus, VerifyReport};
use serde_json::json;
use std::{env, io, path::PathBuf};
use suites::{
    run_suite_behavior, run_suite_fingerprint, run_suite_network, run_suite_security,
    run_suite_stealth,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::probe_server::TestAuthProxy;
    use serde_json::Value;
    use std::{fs, path::Path, time::Duration};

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
        assert!(browser::binary_contains_needle(&file_path, b"--fingerprint-platform"));
        assert!(!browser::binary_contains_needle(&file_path, b"--nonexistent-flag"));
    }
}
