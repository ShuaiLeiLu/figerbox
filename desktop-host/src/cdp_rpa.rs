use crate::{cdp_client, Host, Request};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    io,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct CdpRpaRunner {
    aborted: Arc<Mutex<HashSet<String>>>,
}

impl CdpRpaRunner {
    pub fn stop(&self, task_id: &str) -> Value {
        if !task_id.is_empty() {
            self.aborted.lock().unwrap().insert(task_id.to_owned());
        }
        json!({ "stopped": true })
    }

    fn is_aborted(&self, task_id: &str) -> bool {
        self.aborted.lock().unwrap().contains(task_id)
    }

    fn sleep_interruptible(&self, task_id: &str, total_ms: u64) {
        let mut remaining = total_ms;
        while remaining > 0 {
            if self.is_aborted(task_id) {
                return;
            }
            let chunk = remaining.min(150);
            thread::sleep(Duration::from_millis(chunk));
            remaining -= chunk;
        }
    }

    pub fn run_task(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
        let task = if request.params.get("task").is_some_and(Value::is_object) {
            &request.params["task"]
        } else {
            &request.params
        };
        let task_id = task["id"].as_str().unwrap_or("").trim().to_owned();
        if task_id.is_empty() {
            return Err(io::Error::other("无效的 RPA 任务"));
        }
        let browser_ids: Vec<String> = task["browserIds"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if browser_ids.is_empty() {
            return Err(io::Error::other("该任务未绑定任何浏览器窗口"));
        }
        let task_type = task["taskType"].as_str().unwrap_or("rpa").to_owned();
        let concurrency = task["concurrency"].as_u64().unwrap_or(2).clamp(1, 10) as usize;
        let timeout_sec = task["timeoutSec"].as_u64().unwrap_or(120).max(10);
        let auto_close = task["autoClose"].as_bool().unwrap_or(true);
        let steps: Vec<Value> = task["steps"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        host.cdp_rpa.aborted.lock().unwrap().remove(&task_id);
        let _ = host.service_request(
            &request.session,
            "/rpa/status",
            Some(json!({ "id": task_id, "status": "running", "touch_run": true })),
        );

        let total = browser_ids.len();
        let queue = Arc::new(Mutex::new(VecDeque::from(browser_ids)));
        let worker_count = concurrency.min(total);

        let host_bg = Arc::clone(host);
        let session_bg = request.session.clone();
        let cache_grant_bg = request.cache_grant.clone();
        let chosen_cache_dir_bg = request.params.get("chosenCacheDir").cloned();
        let task_id_bg = task_id.clone();

        thread::spawn(move || {
            thread::scope(|scope| {
                for _ in 0..worker_count {
                    let host_ref = Arc::clone(&host_bg);
                    let queue_ref = Arc::clone(&queue);
                    let task_id_ref = task_id_bg.clone();
                    let task_type_ref = task_type.clone();
                    let steps_ref = steps.clone();
                    let session_ref = session_bg.clone();
                    let cache_grant_ref = cache_grant_bg.clone();
                    let chosen_cache_dir = chosen_cache_dir_bg.clone();

                    scope.spawn(move || {
                        loop {
                            if host_ref.cdp_rpa.is_aborted(&task_id_ref) {
                                break;
                            }
                            let next_bid = queue_ref.lock().unwrap().pop_front();
                            let Some(bid) = next_bid else { break };
                            run_single_window(
                                &host_ref,
                                &session_ref,
                                &cache_grant_ref,
                                chosen_cache_dir.as_ref(),
                                &task_id_ref,
                                &task_type_ref,
                                &bid,
                                &steps_ref,
                                timeout_sec,
                                auto_close,
                            );
                        }
                    });
                }
            });

            let _ = host_bg.service_request(
                &session_bg,
                "/rpa/status",
                Some(json!({ "id": task_id_bg, "status": "idle", "touch_run": false })),
            );
        });

        Ok(json!({ "taskId": task_id, "total": total }))
    }
}

#[allow(clippy::too_many_arguments)]
fn run_single_window(
    host: &Arc<Host>,
    session: &str,
    cache_grant: &str,
    chosen_cache_dir: Option<&Value>,
    task_id: &str,
    task_type: &str,
    bid: &str,
    steps: &[Value],
    timeout_sec: u64,
    auto_close: bool,
) {
    let log_step = |status: &str, content: &str| {
        let _ = host.service_request(
            session,
            "/rpa/log/add",
            Some(json!({
                "taskId": task_id,
                "browserId": bid,
                "browserSeq": 0,
                "status": status,
                "content": content,
            })),
        );
    };

    let started = Instant::now();
    let mut opened_by_rpa = false;

    let result: io::Result<()> = (|| {
        let mut endpoints = crate::native_windows::opened_cdp_endpoints(host, session);
        let http_endpoint = if let Some(ep) = endpoints.get(bid).filter(|e| !e.http.is_empty()) {
            ep.http.clone()
        } else {
            log_step("info", "正在启动浏览器窗口...");
            let mut params = json!({ "id": bid });
            if let Some(dir) = chosen_cache_dir {
                params["chosenCacheDir"] = dir.clone();
            }
            let open_req = Request {
                id: format!("rpa-open-{bid}"),
                method: "nativeOpenForRpa".into(),
                params,
                logged_in: true,
                session: session.to_owned(),
                cache_grant: cache_grant.to_owned(),
            };
            let opened = crate::native_windows::invoke(host, &open_req)?;
            if opened["openedHere"].as_bool() == Some(true) {
                opened_by_rpa = true;
            }
            host.cdp_rpa.sleep_interruptible(task_id, 1500);
            endpoints = crate::native_windows::opened_cdp_endpoints(host, session);
            endpoints
                .get(bid)
                .map(|e| e.http.clone())
                .filter(|h| !h.is_empty())
                .ok_or_else(|| io::Error::other("无法连接窗口 CDP 调试页面"))?
        };

        for (idx, st) in steps.iter().enumerate() {
            if host.cdp_rpa.is_aborted(task_id) {
                log_step("stopped", "任务被手动停止");
                break;
            }
            if started.elapsed().as_secs() > timeout_sec {
                return Err(io::Error::other(format!("执行超时 ({timeout_sec}s)")));
            }
            let typ = st["type"].as_str().unwrap_or("open_url");
            match typ {
                "open_url" | "url" => {
                    let raw_url = st["url"]
                        .as_str()
                        .or_else(|| st["value"].as_str())
                        .unwrap_or("")
                        .trim();
                    if !raw_url.is_empty() {
                        let target_url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
                            raw_url.to_owned()
                        } else {
                            format!("https://{raw_url}")
                        };
                        cdp_client::navigate_page(&http_endpoint, &target_url)?;
                        log_step("info", &format!("步骤 {}: 访问 {target_url}", idx + 1));
                        let default_wait = if task_type == "cookie_robot" { 3500 } else { 2000 };
                        let wait_ms = st["waitMs"].as_u64().unwrap_or(default_wait).max(1000);
                        host.cdp_rpa.sleep_interruptible(task_id, wait_ms);
                    }
                }
                "delay" | "wait" => {
                    let ms = st["ms"]
                        .as_u64()
                        .or_else(|| st["value"].as_u64())
                        .or_else(|| st["value"].as_str().and_then(|s| s.parse().ok()))
                        .unwrap_or(2000)
                        .max(200);
                    log_step("info", &format!("步骤 {}: 等待 {ms}ms", idx + 1));
                    host.cdp_rpa.sleep_interruptible(task_id, ms);
                }
                "scroll" => {
                    let px = st["pixels"]
                        .as_i64()
                        .or_else(|| st["value"].as_i64())
                        .or_else(|| st["value"].as_str().and_then(|s| s.parse().ok()))
                        .unwrap_or(600);
                    if cdp_client::dispatch_wheel(&http_endpoint, 640, 360, 0, px).is_err() {
                        let _ = cdp_client::eval_isolated_on_page(
                            &http_endpoint,
                            "fingerbox_rpa",
                            &format!("window.scrollBy({{ top: {px}, behavior: 'smooth' }})"),
                        )?;
                    }
                    log_step("info", &format!("步骤 {}: 滚动页面 {px}px", idx + 1));
                    host.cdp_rpa.sleep_interruptible(task_id, 800);
                }
                "click" => {
                    if let Some(selector) = st["selector"].as_str().filter(|s| !s.is_empty()) {
                        let sel = serde_json::to_string(selector)?;
                        let locate_script = format!(
                            r#"(() => {{
                              const el = document.querySelector({sel});
                              if (!el) return null;
                              el.scrollIntoView({{ block: 'center', inline: 'center' }});
                              const r = el.getBoundingClientRect();
                              if (r.width > 0 && r.height > 0) {{
                                return {{ x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }};
                              }}
                              el.click();
                              return {{ fallback: true }};
                            }})()"#
                        );
                        let located = cdp_client::eval_isolated_on_page(
                            &http_endpoint,
                            "fingerbox_rpa",
                            &locate_script,
                        )?;
                        if let (Some(x), Some(y)) = (
                            located.pointer("/result/value/x").and_then(Value::as_i64),
                            located.pointer("/result/value/y").and_then(Value::as_i64),
                        ) {
                            let _ = cdp_client::dispatch_click(&http_endpoint, x, y);
                        }
                        log_step("info", &format!("步骤 {}: 点击元素 {selector}", idx + 1));
                        host.cdp_rpa.sleep_interruptible(task_id, 600);
                    }
                }
                "input" => {
                    if let Some(selector) = st["selector"].as_str().filter(|s| !s.is_empty()) {
                        let sel = serde_json::to_string(selector)?;
                        let text = st["text"]
                            .as_str()
                            .or_else(|| st["value"].as_str())
                            .unwrap_or("");
                        let val = serde_json::to_string(text)?;
                        let _ = cdp_client::eval_isolated_on_page(
                            &http_endpoint,
                            "fingerbox_rpa",
                            &format!("(() => {{ const el = document.querySelector({sel}); if (el) {{ el.focus(); el.value = {val}; el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); }} return !!el; }})()"),
                        )?;
                        log_step("info", &format!("步骤 {}: 填写元素 {selector}", idx + 1));
                        host.cdp_rpa.sleep_interruptible(task_id, 500);
                    }
                }
                "eval" => {
                    if let Some(script) = st["script"].as_str().filter(|s| !s.is_empty()) {
                        let _ = cdp_client::eval_on_page(&http_endpoint, script)?;
                        log_step("info", &format!("步骤 {}: 执行自定义脚本", idx + 1));
                    }
                }
                _ => {}
            }
        }

        if !host.cdp_rpa.is_aborted(task_id) {
            log_step(
                "success",
                &format!("执行完成 (耗时 {:.1}s)", started.elapsed().as_secs_f64()),
            );
        }
        Ok(())
    })();

    if let Err(err) = result {
        log_step("error", &format!("执行失败: {err}"));
    }

    if opened_by_rpa && auto_close {
        let close_req = Request {
            id: format!("rpa-close-{bid}"),
            method: "nativeCloseWindow".into(),
            params: json!({ "id": bid }),
            logged_in: true,
            session: session.to_owned(),
            cache_grant: cache_grant.to_owned(),
        };
        let _ = crate::native_windows::invoke(host, &close_req);
    }
}
