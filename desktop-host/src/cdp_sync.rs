use crate::{cdp_client, Host, Request};
use serde_json::{json, Value};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct SyncInner {
    active: bool,
    paused: bool,
    session: String,
    master_id: String,
    follower_ids: Vec<String>,
    click_delay_min: u64,
    click_delay_max: u64,
    typing_delay_ms: u64,
    stop_flag: Option<Arc<AtomicBool>>,
}

impl SyncInner {
    fn snapshot(&self) -> Value {
        json!({
            "active": self.active,
            "paused": self.paused,
            "masterId": self.master_id,
            "followerIds": self.follower_ids,
            "clickDelayMin": self.click_delay_min,
            "clickDelayMax": self.click_delay_max,
            "typingDelayMs": self.typing_delay_ms,
        })
    }
}

pub struct CdpSynchronizer {
    state: Arc<Mutex<SyncInner>>,
}

impl Default for CdpSynchronizer {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(SyncInner::default())),
        }
    }
}

const SYNC_WORLD_NAME: &str = "fingerbox_sync";

// Runs strictly inside a dedicated CDP isolated world (`Page.createIsolatedWorld`),
// so `globalThis` state is 100% invisible to the page's MAIN world (`Object.keys(window)`).
const HOOK_SCRIPT: &str = r#"(() => {
  if (globalThis.__fbSyncHooked) return true;
  globalThis.__fbSyncHooked = true;
  globalThis.__fbSyncQ = [];
  document.addEventListener('click', (e) => {
    globalThis.__fbSyncQ.push({ t: 'click', x: Math.round(e.clientX), y: Math.round(e.clientY) });
  }, true);
  document.addEventListener('wheel', (e) => {
    globalThis.__fbSyncQ.push({
      t: 'wheel',
      x: Math.round(e.clientX || 0),
      y: Math.round(e.clientY || 0),
      dx: Math.round(e.deltaX),
      dy: Math.round(e.deltaY),
    });
  }, { capture: true, passive: true });
  document.addEventListener('input', (e) => {
    const el = e.target;
    if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA')) {
      globalThis.__fbSyncQ.push({ t: 'input', val: el.value || '', name: el.name || '', id: el.id || '', type: el.type || '' });
    }
  }, true);
  return true;
})()"#;

const DRAIN_SCRIPT: &str = r#"(() => {
  const q = globalThis.__fbSyncQ || [];
  globalThis.__fbSyncQ = [];
  return { url: location.href, events: q };
})()"#;

fn pseudo_random_between(min: u64, max: u64) -> u64 {
    if max <= min {
        return min;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    min + (nanos % (max - min + 1))
}

impl CdpSynchronizer {
    pub fn status(&self) -> Value {
        self.state.lock().unwrap().snapshot()
    }

    pub fn stop(&self) -> Value {
        let mut inner = self.state.lock().unwrap();
        if let Some(flag) = inner.stop_flag.take() {
            flag.store(true, Ordering::Release);
        }
        inner.active = false;
        inner.paused = false;
        inner.snapshot()
    }

    pub fn pause(&self, paused: bool) -> Value {
        let mut inner = self.state.lock().unwrap();
        if inner.active {
            inner.paused = paused;
        }
        inner.snapshot()
    }

    pub fn start(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
        let master_id = request.params["masterId"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_owned();
        let follower_ids: Vec<String> = request.params["followerIds"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != master_id)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let opened = crate::native_windows::opened_cdp_endpoints(host, &request.session);
        let Some(master_ep) = opened.get(&master_id).cloned() else {
            return Err(io::Error::other("请先选择已打开的主控窗口"));
        };
        if master_ep.http.is_empty() {
            return Err(io::Error::other("主控窗口未就绪 CDP 调试连接，请重新打开该窗口"));
        }
        let valid_followers: Vec<String> = follower_ids
            .into_iter()
            .filter(|id| opened.get(id).is_some_and(|ep| !ep.http.is_empty()))
            .collect();
        if valid_followers.is_empty() {
            return Err(io::Error::other("请至少选择 2 个已打开窗口进行同步"));
        }

        let click_delay_min = request.params["clickDelayMin"].as_u64().unwrap_or(0);
        let click_delay_max = request.params["clickDelayMax"]
            .as_u64()
            .unwrap_or(150)
            .max(click_delay_min);
        let typing_delay_ms = request.params["typingDelayMs"].as_u64().unwrap_or(60).max(10);
        let auto_arrange = request.params["autoArrange"].as_bool().unwrap_or(false);

        if auto_arrange {
            let mut seqs = vec![master_ep.seq];
            for fid in &valid_followers {
                if let Some(ep) = opened.get(fid) {
                    seqs.push(ep.seq);
                }
            }
            let arrange_req = Request {
                id: request.id.clone(),
                method: "arrangeFlexable".into(),
                params: json!({ "seqlist": seqs, "orderBy": "asc" }),
                logged_in: request.logged_in,
                session: request.session.clone(),
                cache_grant: request.cache_grant.clone(),
            };
            let _ = crate::native_windows::invoke(host, &arrange_req);
        }

        // Stop any existing sync loop before starting new one
        let _ = host.cdp_sync.stop();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let snapshot = {
            let mut inner = host.cdp_sync.state.lock().unwrap();
            inner.active = true;
            inner.paused = false;
            inner.session = request.session.clone();
            inner.master_id = master_id.clone();
            inner.follower_ids = valid_followers.clone();
            inner.click_delay_min = click_delay_min;
            inner.click_delay_max = click_delay_max;
            inner.typing_delay_ms = typing_delay_ms;
            inner.stop_flag = Some(Arc::clone(&stop_flag));
            inner.snapshot()
        };

        let host_clone = Arc::clone(host);
        let state_arc = Arc::clone(&host.cdp_sync.state);
        let session_clone = request.session.clone();

        thread::spawn(move || {
            // Keep one persistent isolated-world CDP session to the master page
            // so listeners live completely outside the page's MAIN world without Runtime.enable.
            let mut master_conn: Option<(String, cdp_client::CdpSession, i64)> = None;
            let poll_timeout = Duration::from_secs(3);

            while !stop_flag.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(120));
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let (active, paused, master, followers, min_d, max_d) = {
                    let inner = state_arc.lock().unwrap();
                    (
                        inner.active,
                        inner.paused,
                        inner.master_id.clone(),
                        inner.follower_ids.clone(),
                        inner.click_delay_min,
                        inner.click_delay_max,
                    )
                };
                if !active {
                    break;
                }
                if paused {
                    continue;
                }
                let endpoints = crate::native_windows::opened_cdp_endpoints(&host_clone, &session_clone);
                let Some(master_info) = endpoints.get(&master) else {
                    let _ = host_clone.cdp_sync.stop();
                    break;
                };
                if master_info.http.is_empty() {
                    master_conn = None;
                    continue;
                }
                let Ok(Some(page_ws)) = cdp_client::first_page_ws(&master_info.http) else {
                    master_conn = None;
                    continue;
                };
                if master_conn.as_ref().is_none_or(|(ws, _, _)| ws != &page_ws) {
                    master_conn = match cdp_client::CdpSession::connect(&page_ws, poll_timeout) {
                        Ok(mut sess) => match sess.create_isolated_world(SYNC_WORLD_NAME, poll_timeout) {
                            Ok(ctx_id) => {
                                let _ = sess.eval_in_context(ctx_id, HOOK_SCRIPT, poll_timeout);
                                Some((page_ws, sess, ctx_id))
                            }
                            Err(_) => None,
                        },
                        Err(_) => None,
                    };
                }
                let Some((_, sess, ctx_id)) = master_conn.as_mut() else {
                    continue;
                };
                let res = match sess.eval_in_context(*ctx_id, HOOK_SCRIPT, poll_timeout)
                    .and_then(|_| sess.eval_in_context(*ctx_id, DRAIN_SCRIPT, poll_timeout))
                {
                    Ok(v) if v.get("exceptionDetails").is_none() => v,
                    _ => {
                        // Document navigated or isolated context expired; recreate cleanly on next tick.
                        master_conn = None;
                        continue;
                    }
                };
                let events = res
                    .pointer("/result/value/events")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if events.is_empty() {
                    continue;
                }
                for fid in followers {
                    let Some(f_info) = endpoints.get(&fid) else { continue };
                    if f_info.http.is_empty() {
                        continue;
                    }
                    let follower_http = f_info.http.clone();
                    let evs = events.clone();
                    let delay = pseudo_random_between(min_d, max_d);
                    thread::spawn(move || {
                        if delay > 0 {
                            thread::sleep(Duration::from_millis(delay));
                        }
                        for ev in evs {
                            match ev.get("t").and_then(Value::as_str) {
                                Some("click") => {
                                    let x = ev.get("x").and_then(Value::as_i64).unwrap_or(0);
                                    let y = ev.get("y").and_then(Value::as_i64).unwrap_or(0);
                                    let _ = cdp_client::dispatch_click(&follower_http, x, y);
                                }
                                Some("wheel") => {
                                    let x = ev.get("x").and_then(Value::as_i64).unwrap_or(640);
                                    let y = ev.get("y").and_then(Value::as_i64).unwrap_or(360);
                                    let dx = ev.get("dx").and_then(Value::as_i64).unwrap_or(0);
                                    let dy = ev.get("dy").and_then(Value::as_i64).unwrap_or(0);
                                    let _ = cdp_client::dispatch_wheel(&follower_http, x, y, dx, dy);
                                }
                                Some("input") => {
                                    let val = serde_json::to_string(
                                        ev.get("val").and_then(Value::as_str).unwrap_or(""),
                                    )
                                    .unwrap_or_else(|_| "\"\"".into());
                                    let id_str = ev.get("id").and_then(Value::as_str).unwrap_or("");
                                    let name_str = ev.get("name").and_then(Value::as_str).unwrap_or("");
                                    let by_id = if id_str.is_empty() {
                                        "null".into()
                                    } else {
                                        format!(
                                            "document.getElementById({})",
                                            serde_json::to_string(id_str).unwrap_or_else(|_| "\"\"".into())
                                        )
                                    };
                                    let by_name = if name_str.is_empty() {
                                        "null".into()
                                    } else {
                                        format!(
                                            "document.querySelector('[name=' + JSON.stringify({}) + ']')",
                                            serde_json::to_string(name_str).unwrap_or_else(|_| "\"\"".into())
                                        )
                                    };
                                    let script = format!(
                                        r#"(() => {{
                                          let el = document.activeElement;
                                          if (!el || (el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA')) {{
                                            el = {by_id} || {by_name} || document.querySelector('input:not([type=hidden]),textarea');
                                          }}
                                          if (el) {{
                                            el.value = {val};
                                            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
                                          }}
                                        }})()"#
                                    );
                                    let _ = cdp_client::eval_isolated_on_page(
                                        &follower_http,
                                        SYNC_WORLD_NAME,
                                        &script,
                                    );
                                }
                                _ => {}
                            }
                        }
                    });
                }
            }
        });

        Ok(snapshot)
    }

    pub fn input_text(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
        let mode = request.params["mode"].as_str().unwrap_or("unified");
        let text = request.params["text"].as_str().unwrap_or("");
        let lines: Vec<String> = request.params["lines"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let clear_before = request.params["clearBefore"].as_bool().unwrap_or(false);

        let opened = crate::native_windows::opened_cdp_endpoints(host, &request.session);
        let targets: Vec<String> = {
            let inner = host.cdp_sync.state.lock().unwrap();
            if inner.active && inner.session == request.session {
                let mut list = vec![inner.master_id.clone()];
                list.extend(inner.follower_ids.clone());
                list
            } else {
                let mut list: Vec<(i64, String)> = opened
                    .iter()
                    .map(|(id, ep)| (ep.seq, id.clone()))
                    .collect();
                list.sort_by_key(|(seq, _)| *seq);
                list.into_iter().map(|(_, id)| id).collect()
            }
        };
        if targets.is_empty() {
            return Err(io::Error::other("没有已打开的窗口"));
        }

        let mut count = 0usize;
        for (i, id) in targets.iter().enumerate() {
            let Some(ep) = opened.get(id) else { continue };
            if ep.http.is_empty() {
                continue;
            }
            let val = if mode == "diff" && !lines.is_empty() {
                lines[i % lines.len()].as_str()
            } else {
                text
            };
            let val_json = serde_json::to_string(val)?;
            let prefix = if clear_before { "\"\"" } else { "(el.value || '')" };
            let script = format!(
                r#"(() => {{
                  const el = (document.activeElement && (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'TEXTAREA' || document.activeElement.isContentEditable))
                    ? document.activeElement
                    : document.querySelector('input:not([type=hidden]),textarea');
                  if (!el) return false;
                  el.focus();
                  const nextVal = {prefix} + {val_json};
                  if ('value' in el) el.value = nextVal;
                  else el.textContent = nextVal;
                  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
                  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
                  return true;
                }})()"#
            );
            if cdp_client::eval_isolated_on_page(&ep.http, SYNC_WORLD_NAME, &script).is_ok() {
                count += 1;
            }
        }
        Ok(json!({ "count": count }))
    }

    pub fn tabs_action(host: &Arc<Host>, request: &Request) -> io::Result<Value> {
        let action = request.params["action"].as_str().unwrap_or("");
        let opened = crate::native_windows::opened_cdp_endpoints(host, &request.session);
        let (targets, master_id) = {
            let inner = host.cdp_sync.state.lock().unwrap();
            if inner.active && inner.session == request.session {
                let mut list = vec![inner.master_id.clone()];
                list.extend(inner.follower_ids.clone());
                (list, inner.master_id.clone())
            } else {
                let mut list: Vec<(i64, String)> = opened
                    .iter()
                    .map(|(id, ep)| (ep.seq, id.clone()))
                    .collect();
                list.sort_by_key(|(seq, _)| *seq);
                let ids: Vec<String> = list.into_iter().map(|(_, id)| id).collect();
                let first = ids.first().cloned().unwrap_or_default();
                (ids, first)
            }
        };
        if targets.is_empty() {
            return Err(io::Error::other("没有已打开的窗口"));
        }

        match action {
            "sync_from_master" => {
                let m_info = opened
                    .get(&master_id)
                    .ok_or_else(|| io::Error::other("未能获取主控窗口"))?;
                let m_page = cdp_client::first_page(&m_info.http)?
                    .ok_or_else(|| io::Error::other("未能获取主控窗口当前网址"))?;
                let master_url = m_page
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if master_url.is_empty() {
                    return Err(io::Error::other("未能获取主控窗口当前网址"));
                }
                for fid in &targets {
                    if fid == &master_id {
                        continue;
                    }
                    if let Some(ep) = opened.get(fid) {
                        let _ = cdp_client::navigate_page(&ep.http, &master_url);
                    }
                }
                Ok(json!({ "syncedUrl": master_url }))
            }
            "open_urls" => {
                let urls: Vec<String> = request.params["urls"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|u| {
                                if u.starts_with("http://") || u.starts_with("https://") {
                                    u.to_owned()
                                } else {
                                    format!("https://{u}")
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if urls.is_empty() {
                    return Err(io::Error::other("请先输入 URL"));
                }
                let open_first_in_current = request.params["openFirstInCurrent"].as_bool().unwrap_or(false);
                for tid in &targets {
                    let Some(ep) = opened.get(tid) else { continue };
                    for (i, u) in urls.iter().enumerate() {
                        if i == 0 && open_first_in_current {
                            let _ = cdp_client::navigate_page(&ep.http, u);
                        } else if !ep.ws.is_empty() {
                            let _ = cdp_client::cdp_send(
                                &ep.ws,
                                "Target.createTarget",
                                json!({ "url": u }),
                                Duration::from_secs(5),
                            );
                        }
                    }
                }
                Ok(json!({ "opened": urls.len() }))
            }
            "close_others" | "close_blank" => {
                for tid in &targets {
                    let Some(ep) = opened.get(tid) else { continue };
                    if ep.http.is_empty() || ep.ws.is_empty() {
                        continue;
                    }
                    let Ok(pages) = cdp_client::list_pages(&ep.http) else { continue };
                    if pages.len() <= 1 {
                        continue;
                    }
                    for (i, page) in pages.iter().enumerate() {
                        let url = page.get("url").and_then(Value::as_str).unwrap_or("");
                        let should_close = (action == "close_others" && i > 0)
                            || (action == "close_blank"
                                && (url == "about:blank" || url == "chrome://newtab/"));
                        if should_close {
                            if let Some(target_id) = page.get("id").and_then(Value::as_str) {
                                let _ = cdp_client::cdp_send(
                                    &ep.ws,
                                    "Target.closeTarget",
                                    json!({ "targetId": target_id }),
                                    Duration::from_secs(4),
                                );
                            }
                        }
                    }
                }
                Ok(json!({ "ok": true }))
            }
            "activate_all" => {
                for tid in &targets {
                    let req = Request {
                        id: request.id.clone(),
                        method: "nativeBringToFront".into(),
                        params: json!({ "id": tid }),
                        logged_in: request.logged_in,
                        session: request.session.clone(),
                        cache_grant: request.cache_grant.clone(),
                    };
                    let _ = crate::native_windows::invoke(host, &req);
                }
                Ok(json!({ "ok": true }))
            }
            _ => Ok(json!({ "ok": true })),
        }
    }
}
