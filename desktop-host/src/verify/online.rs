use super::{
    browser::{eval_isolated_value, parse_optional_proxy, KernelInfo, VerifyBrowser},
    suites::profile_a_config,
    report::{CheckResult, CheckStatus, ScreenshotArtifact, VerifyReport},
    VerifyOptions,
};
use crate::{cdp_agent, cdp_client, fingerprint_launch, proxy_relay::Relay, window_options::WindowOptions};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::json;
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) fn run_suite_online(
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
                    win_opts.proxy_bypass_list =
                        Some(fingerprint_launch::build_proxy_bypass_list(""));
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
        let extracted =
            eval_isolated_value(&browser.http_endpoint, extract_js).unwrap_or_else(|_| json!({}));

        if let Some(sd) = &shots_dir {
            if let Ok((b64, _meta)) =
                cdp_agent::capture_screenshot_ex(&browser.http_endpoint, None, 80, false)
            {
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
                    (
                        CheckStatus::Warn,
                        "Page did not finish rendering table (network/WAF?)".into(),
                    )
                } else if failed == 0 {
                    (CheckStatus::Pass, format!("SannySoft passed={passed}, failed=0"))
                } else {
                    (
                        CheckStatus::Warn,
                        format!("SannySoft passed={passed}, failed={failed} ({failed_names})"),
                    )
                }
            }
            "online.browserleaks_webrtc" => {
                let no_leak = extracted["noLeak"].as_bool().unwrap_or(false);
                (
                    if no_leak {
                        CheckStatus::Pass
                    } else {
                        CheckStatus::Warn
                    },
                    format!(
                        "title=`{}`, noLeak={no_leak}",
                        extracted["title"].as_str().unwrap_or("")
                    ),
                )
            }
            "online.creepjs" => {
                let h = extracted["headless"].as_str().unwrap_or("n/a");
                let s = extracted["stealth"].as_str().unwrap_or("n/a");
                let ok = h == "0%" && s == "0%";
                (
                    if ok {
                        CheckStatus::Pass
                    } else {
                        CheckStatus::Warn
                    },
                    format!("CreepJS headless={h}, stealth={s}"),
                )
            }
            "online.rebrowser" => {
                let red = extracted["red"].as_u64().unwrap_or(0);
                let green = extracted["green"].as_u64().unwrap_or(0);
                if red == 0 && green > 0 {
                    (CheckStatus::Pass, format!("Rebrowser green={green}, red=0"))
                } else {
                    (
                        CheckStatus::Warn,
                        format!("Rebrowser green={green}, red={red} — review evidence & screenshot"),
                    )
                }
            }
            "online.browserscan" => {
                let bot_no = extracted["botNo"].as_bool().unwrap_or(false);
                let score = extracted["score"].as_str().unwrap_or("n/a");
                (
                    if bot_no {
                        CheckStatus::Pass
                    } else {
                        CheckStatus::Warn
                    },
                    format!("BrowserScan botNo={bot_no}, score={score}%"),
                )
            }
            _ => {
                let title = extracted["title"].as_str().unwrap_or("");
                (
                    if !title.is_empty() {
                        CheckStatus::Pass
                    } else {
                        CheckStatus::Warn
                    },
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
