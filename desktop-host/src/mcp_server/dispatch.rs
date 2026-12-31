use super::safety::{
    find_opened_endpoint, is_enter_key, is_publish_or_irreversible_hint, normalize_safe_url,
    sanitize_profile_list_for_ai,
};
use super::{assess_tool_safety, compute_totp, sanitize_profile_for_ai, Toolset};
use crate::{
    agent_skills, agent_store, cdp_agent, cdp_client, local_cookies, native_windows, proxy_check,
    Host, Request as HostRequest,
};
use serde_json::{json, Value};
use std::{
    io, thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// ==================== Tool Execution ====================

pub fn execute_tool(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    name: &str,
    args: &Value,
) -> Value {
    execute_tool_with_options(host, session, cache_dir, name, args, Toolset::Full, false)
}

pub fn execute_tool_with_options(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    name: &str,
    args: &Value,
    toolset: Toolset,
    draft_only: bool,
) -> Value {
    if !toolset.allows(name) {
        return json!({
            "content": [{ "type": "text", "text": format!("当前权限档位 ({}) 未开放工具 `{name}`", toolset.as_str()) }],
            "isError": true
        });
    }
    let effective_draft_only = draft_only || args["draftOnly"].as_bool() == Some(true);
    if effective_draft_only {
        let safety = assess_tool_safety(name, args);
        if safety.is_publish_or_irreversible {
            return json!({
                "content": [{ "type": "text", "text": format!("DRAFT_ONLY_BLOCKED: 草稿保护锁已拦截操作（{}）。请改为保存草稿，或由用户明确关闭草稿锁后再执行。", safety.reason) }],
                "isError": true
            });
        }
    }

    if let Some(wid) = args["id"].as_str().or_else(|| args["windowId"].as_str()) {
        crate::memory_governor::touch_activity(wid);
    }

    match execute_tool_inner(host, session, cache_dir, name, args, effective_draft_only) {
        Ok(ToolOutput::Json(val)) => {
            let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
            json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": val,
                "isError": false
            })
        }
        Ok(ToolOutput::Image {
            mime_type,
            data,
            caption,
        }) => {
            json!({
                "content": [
                    { "type": "text", "text": caption },
                    { "type": "image", "mimeType": mime_type, "data": data }
                ],
                "isError": false
            })
        }
        Err(err) => {
            json!({
                "content": [{ "type": "text", "text": format!("工具 {name} 执行失败: {err}") }],
                "isError": true
            })
        }
    }
}

enum ToolOutput {
    Json(Value),
    Image {
        mime_type: String,
        data: String,
        caption: String,
    },
}

fn execute_tool_inner(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    name: &str,
    args: &Value,
    draft_only: bool,
) -> io::Result<ToolOutput> {
    if session.is_empty() {
        return Err(io::Error::other(
            "桌面端尚未登录，请先在 FingerBox 客户端中登录账号",
        ));
    }
    let local_port = host.local_api.status()["port"].as_u64().unwrap_or(54345) as u16;
    let target_id = args["targetId"].as_str().filter(|s| !s.trim().is_empty());

    match name {
        "list_windows" => {
            let page = args["page"].as_i64().unwrap_or(0).max(0);
            let page_size = args["pageSize"].as_i64().unwrap_or(20).clamp(1, 100);
            let mut body = json!({ "page": page, "pageSize": page_size });
            if let Some(kw) = args["keyword"].as_str().filter(|s| !s.trim().is_empty()) {
                body["name"] = json!(kw.trim());
            }
            if let Some(gid) = args["groupId"].as_str().filter(|s| !s.trim().is_empty()) {
                body["groupId"] = json!(gid.trim());
            }
            let data = host.service_request(session, "/browser/list", Some(body))?;
            Ok(ToolOutput::Json(sanitize_profile_list_for_ai(data)))
        }
        "get_window" => {
            let id = required_str(args, "id")?;
            let data = host.service_request(session, "/browser/detail", Some(json!({ "id": id })))?;
            Ok(ToolOutput::Json(sanitize_profile_for_ai(data)))
        }
        "create_window" => {
            let win_name = required_str(args, "name")?;
            let os_name = args["osName"].as_str().unwrap_or("Windows");
            let noise_mode = args["noiseMode"].as_str().unwrap_or("stealth");
            let fp = host.service_request(
                session,
                "/browser/fingerprint/random",
                Some(json!({ "osName": os_name, "noiseMode": noise_mode })),
            )?;
            let payload = json!({
                "name": win_name,
                "groupId": args["groupId"].as_str().unwrap_or(""),
                "platform": args["platform"].as_str().unwrap_or(""),
                "url": args["url"].as_str().unwrap_or(""),
                "remark": args["remark"].as_str().unwrap_or(""),
                "tags": args["tags"].as_str().unwrap_or(""),
                "proxyMethod": 2,
                "proxyType": "noproxy",
                "browserFingerPrint": fp,
            });
            let created = host.service_request(session, "/browser/update", Some(payload))?;
            Ok(ToolOutput::Json(sanitize_profile_for_ai(created)))
        }
        "open_window" => {
            let id = required_str(args, "id")?;
            let req = HostRequest {
                id: String::new(),
                method: "nativeQueueOpen".into(),
                params: json!({
                    "ids": [id],
                    "chosenCacheDir": cache_dir,
                }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let queued = native_windows::queue::dispatch(host, &req)?;
            let ticket = queued["ticket"]
                .as_str()
                .ok_or_else(|| io::Error::other("未能创建窗口启动任务"))?;
            let opened = host.jobs.wait_for_one(session, ticket)?;
            Ok(ToolOutput::Json(opened))
        }
        "close_window" => {
            let id = required_str(args, "id")?;
            let req = HostRequest {
                id: String::new(),
                method: "nativeCloseWindow".into(),
                params: json!({ "id": id }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let res = native_windows::invoke(host, &req)?;
            Ok(ToolOutput::Json(res))
        }
        "list_opened_windows" => {
            let endpoints = native_windows::opened_cdp_endpoints(host, session);
            let mut list: Vec<Value> = endpoints
                .into_iter()
                .map(|(id, ep)| {
                    let active_url = if !ep.http.is_empty() {
                        cdp_client::first_page(&ep.http)
                            .ok()
                            .flatten()
                            .and_then(|p| p.get("url").and_then(Value::as_str).map(str::to_owned))
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let mem = agent_store::read_window_memory(&host.data_dir, &id);
                    let has_memory = !mem.persona.is_empty()
                        || !mem.sop_playbook.is_empty()
                        || !mem.facts.is_empty();
                    json!({
                        "id": id,
                        "seq": ep.seq,
                        "http": ep.http,
                        "ws": ep.ws,
                        "activeUrl": active_url,
                        "hasMemory": has_memory,
                        "hasSop": !mem.sop_playbook.is_empty(),
                    })
                })
                .collect();
            list.sort_by_key(|v| v["seq"].as_i64().unwrap_or(0));
            Ok(ToolOutput::Json(json!({ "count": list.len(), "windows": list })))
        }
        "arrange_windows" => {
            let req = HostRequest {
                id: String::new(),
                method: "arrangeFlexable".into(),
                params: json!({
                    "seqlist": args.get("seqlist").cloned().unwrap_or_else(|| json!([])),
                    "orderBy": "asc",
                }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let res = native_windows::invoke(host, &req)?;
            Ok(ToolOutput::Json(res))
        }
        "bring_window_to_front" => {
            let id = required_str(args, "id")?;
            let req = HostRequest {
                id: String::new(),
                method: "nativeBringToFront".into(),
                params: json!({ "id": id }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let res = native_windows::invoke(host, &req)?;
            Ok(ToolOutput::Json(res))
        }
        "check_proxy" => {
            let res = proxy_check::check(&host.data_dir, args.clone())?;
            Ok(ToolOutput::Json(res))
        }
        "get_cookies" => {
            let id = required_str(args, "id")?;
            if let Ok(ep) = find_opened_endpoint(host, session, id) {
                let live = cdp_client::export_live_cookies(&ep.ws, &ep.http)?;
                return Ok(ToolOutput::Json(json!({
                    "source": "live_cdp",
                    "count": live.len(),
                    "cookies": live,
                })));
            }
            let local = local_cookies::get_local_cookie(&host.data_dir, id);
            Ok(ToolOutput::Json(json!({
                "source": "local_snapshot",
                "cookieText": local,
            })))
        }
        "clear_cache" => {
            let ids = args["ids"]
                .as_array()
                .ok_or_else(|| io::Error::other("缺少 ids 数组"))?;
            let req = HostRequest {
                id: String::new(),
                method: "clearCache".into(),
                params: json!({
                    "ids": ids,
                    "exceptExtensions": args["exceptExtensions"].as_bool().unwrap_or(true),
                    "chosenCacheDir": cache_dir,
                }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let res = host.dispatch(&req)?;
            Ok(ToolOutput::Json(res))
        }
        "get_totp_code" => {
            let id = required_str(args, "id")?;
            let detail = host.service_request(session, "/browser/detail", Some(json!({ "id": id })))?;
            let secret = detail["faSecretKey"].as_str().unwrap_or("").trim();
            if secret.is_empty() {
                return Err(io::Error::other("该窗口未配置 2FA 密钥"));
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let code = compute_totp(secret, now)
                .ok_or_else(|| io::Error::other("2FA 密钥格式无效"))?;
            let remaining = 30 - (now % 30);
            Ok(ToolOutput::Json(json!({
                "code": code,
                "remainingSeconds": remaining,
            })))
        }
        "list_tabs" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let pages = cdp_client::list_pages(&ep.http)?;
            let tabs: Vec<Value> = pages
                .into_iter()
                .map(|p| {
                    json!({
                        "targetId": p["id"],
                        "title": p["title"],
                        "url": p["url"],
                    })
                })
                .collect();
            Ok(ToolOutput::Json(json!({ "count": tabs.len(), "tabs": tabs })))
        }
        "new_tab" => {
            let id = required_str(args, "id")?;
            let url = normalize_safe_url(required_str(args, "url")?, local_port)?;
            let ep = find_opened_endpoint(host, session, id)?;
            if ep.ws.is_empty() {
                return Err(io::Error::other("缺少浏览器级 CDP WebSocket 端点"));
            }
            let created = cdp_client::new_tab(&ep.ws, &url)?;
            Ok(ToolOutput::Json(json!({ "created": created, "url": url })))
        }
        "open_or_reuse_tab" => {
            let id = required_str(args, "id")?;
            let url = normalize_safe_url(required_str(args, "url")?, local_port)?;
            let ep = find_opened_endpoint(host, session, id)?;
            if ep.ws.is_empty() {
                return Err(io::Error::other("缺少浏览器级 CDP WebSocket 端点"));
            }
            let res = cdp_agent::open_or_reuse_tab(&ep.ws, &ep.http, &url)?;
            let _ = agent_store::save_window_memory_patch(
                &host.data_dir,
                id,
                None,
                None,
                None,
                None,
                None,
                Some(&url),
                None,
            );
            Ok(ToolOutput::Json(res))
        }
        "activate_tab" => {
            let id = required_str(args, "id")?;
            let tid = required_str(args, "targetId")?;
            let ep = find_opened_endpoint(host, session, id)?;
            if ep.ws.is_empty() {
                return Err(io::Error::other("缺少浏览器级 CDP WebSocket 端点"));
            }
            cdp_client::activate_tab(&ep.ws, tid)?;
            Ok(ToolOutput::Json(json!({ "activated": true, "targetId": tid })))
        }
        "close_tab" => {
            let id = required_str(args, "id")?;
            let tid = required_str(args, "targetId")?;
            let ep = find_opened_endpoint(host, session, id)?;
            if ep.ws.is_empty() {
                return Err(io::Error::other("缺少浏览器级 CDP WebSocket 端点"));
            }
            cdp_client::close_tab(&ep.ws, tid)?;
            Ok(ToolOutput::Json(json!({ "closed": true, "targetId": tid })))
        }
        "navigate_page" => {
            let id = required_str(args, "id")?;
            let url = normalize_safe_url(required_str(args, "url")?, local_port)?;
            let ep = find_opened_endpoint(host, session, id)?;
            if let Some(tid) = target_id {
                let (_, page_ws, _) = cdp_client::resolve_page_target(&ep.http, Some(tid))?;
                let _ = cdp_client::cdp_send(
                    &page_ws,
                    "Page.navigate",
                    json!({ "url": url }),
                    Duration::from_secs(6),
                )?;
            } else {
                cdp_client::navigate_page(&ep.http, &url)?;
            }
            let _ = agent_store::save_window_memory_patch(
                &host.data_dir,
                id,
                None,
                None,
                None,
                None,
                None,
                Some(&url),
                None,
            );
            Ok(ToolOutput::Json(json!({ "navigated": true, "url": url })))
        }
        "navigate_history" => {
            let id = required_str(args, "id")?;
            let action = required_str(args, "action")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::navigate_history(&ep.http, target_id, action)?;
            Ok(ToolOutput::Json(res))
        }
        "wait_for_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::wait_for_page(
                id,
                &ep.http,
                target_id,
                args["selector"].as_str(),
                args["text"].as_str(),
                args["state"].as_str().unwrap_or("visible"),
                args["timeoutMs"].as_u64().unwrap_or(10_000),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "snapshot_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let max_el = args["maxElements"].as_u64().unwrap_or(100) as usize;
            let scope = args["scope"].as_str().unwrap_or("all");
            let include_text = args["includeText"].as_bool().unwrap_or(true);
            let text_offset = args["textOffset"].as_u64().unwrap_or(0) as usize;
            let snap = cdp_agent::snapshot_page_ex(
                id,
                &ep.ws,
                &ep.http,
                target_id,
                max_el,
                scope,
                include_text,
                text_offset,
            )?;
            if let Some(u) = snap["url"].as_str().filter(|s| !s.is_empty()) {
                let _ = agent_store::save_window_memory_patch(
                    &host.data_dir,
                    id,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(u),
                    None,
                );
            }
            Ok(ToolOutput::Json(snap))
        }
        "click_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let coords = match (args["x"].as_i64(), args["y"].as_i64()) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            };
            let res = cdp_agent::click_target(
                id,
                &ep.ws,
                &ep.http,
                target_id,
                args["selector"].as_str(),
                coords,
                args["mode"].as_str(),
                args["dialog"].as_str().or_else(|| args["dialogMode"].as_str()),
                args["promptText"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "fill_page" => {
            let id = required_str(args, "id")?;
            let selector = required_str(args, "selector")?;
            let text = args["text"].as_str().unwrap_or("");
            let clear = args["clear"].as_bool().unwrap_or(true);
            let submit = args["submit"].as_bool().unwrap_or(false);
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::fill_target(
                id,
                &ep.ws,
                &ep.http,
                target_id,
                selector,
                text,
                clear,
                submit,
                args["mode"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "hover_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let coords = match (args["x"].as_i64(), args["y"].as_i64()) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            };
            let res = cdp_agent::hover_target(
                id,
                &ep.http,
                target_id,
                args["selector"].as_str(),
                coords,
                args["mode"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "drag_page" => {
            let id = required_str(args, "id")?;
            let from_sel = required_str(args, "fromSelector")?;
            let to_sel = required_str(args, "toSelector")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::drag_target(
                id,
                &ep.http,
                target_id,
                from_sel,
                to_sel,
                args["mode"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "select_option" => {
            let id = required_str(args, "id")?;
            let selector = required_str(args, "selector")?;
            let value = required_str(args, "value")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::select_option(id, &ep.http, target_id, selector, value)?;
            Ok(ToolOutput::Json(res))
        }
        "upload_file" => {
            let id = required_str(args, "id")?;
            let selector = required_str(args, "selector")?;
            let files: Vec<String> = args["files"]
                .as_array()
                .ok_or_else(|| io::Error::other("缺少 files 绝对路径数组"))?
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::upload_file(id, &ep.http, target_id, selector, &files)?;
            Ok(ToolOutput::Json(res))
        }
        "handle_dialog" => {
            let id = required_str(args, "id")?;
            let accept = args["accept"].as_bool().unwrap_or(true);
            let prompt_text = args["promptText"].as_str();
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::handle_dialog(&ep.http, target_id, accept, prompt_text)?;
            Ok(ToolOutput::Json(res))
        }
        "download_click" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let coords = match (args["x"].as_i64(), args["y"].as_i64()) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            };
            let dl_dir = host.data_dir.join("ai-agent").join("downloads");
            let res = cdp_agent::download_click(
                id,
                &ep.ws,
                &ep.http,
                target_id,
                args["selector"].as_str(),
                coords,
                &dl_dir,
                args["mode"].as_str(),
                args["timeoutSeconds"].as_u64().unwrap_or(45),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "compare_windows_snapshots" => {
            let ids: Vec<String> = args["ids"]
                .as_array()
                .ok_or_else(|| io::Error::other("缺少 ids 数组"))?
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(8)
                .map(str::to_owned)
                .collect();
            let max_el = args["maxElements"].as_u64().unwrap_or(30) as usize;
            let endpoints = native_windows::opened_cdp_endpoints(host, session);
            let mut handles = Vec::new();
            for wid in ids {
                let ep_opt = endpoints.get(&wid).cloned();
                handles.push(thread::spawn(move || {
                    let Some(ep) = ep_opt.filter(|e| !e.http.is_empty()) else {
                        return json!({ "id": wid, "ok": false, "error": "窗口未打开或未就绪" });
                    };
                    match cdp_agent::snapshot_page_ex(&wid, &ep.ws, &ep.http, None, max_el, "all", true, 0) {
                        Ok(snap) => json!({
                            "id": wid,
                            "seq": ep.seq,
                            "ok": true,
                            "url": snap["url"],
                            "title": snap["title"],
                            "activeModal": snap["activeModal"],
                            "elementCount": snap["elementCount"],
                            "textExcerpt": snap["textExcerpt"].as_str().unwrap_or("").chars().take(600).collect::<String>(),
                        }),
                        Err(e) => json!({ "id": wid, "seq": ep.seq, "ok": false, "error": e.to_string() }),
                    }
                }));
            }
            let mut items = Vec::new();
            for h in handles {
                if let Ok(v) = h.join() {
                    items.push(v);
                }
            }
            Ok(ToolOutput::Json(json!({ "count": items.len(), "windows": items })))
        }
        "ask_account_choice" => {
            let question = required_str(args, "question")?;
            let candidates: Vec<String> = args["candidateWindowIds"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            Ok(ToolOutput::Json(json!({
                "status": "awaiting_user_choice",
                "question": question,
                "candidateWindowIds": candidates,
                "allowMultiple": args["allowMultiple"].as_bool().unwrap_or(true),
            })))
        }
        "load_skill" => {
            let skill_name = required_str(args, "name")?;
            let res = agent_skills::load_enabled_skill(&host.data_dir, skill_name)?;
            Ok(ToolOutput::Json(res))
        }
        "press_key" => {
            let id = required_str(args, "id")?;
            let key = required_str(args, "key")?;
            let ep = find_opened_endpoint(host, session, id)?;
            cdp_client::dispatch_key(&ep.http, key)?;
            Ok(ToolOutput::Json(json!({ "pressed": key })))
        }
        "scroll_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let dx = args["deltaX"].as_i64().unwrap_or(0);
            let dy = args["deltaY"].as_i64().unwrap_or(520);
            let res = cdp_agent::scroll_target(id, &ep.http, target_id, dx, dy, args["mode"].as_str())?;
            Ok(ToolOutput::Json(res))
        }
        "screenshot_page" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let quality = args["quality"].as_u64().unwrap_or(72).clamp(20, 95) as u8;
            let full_page = args["fullPage"].as_bool().unwrap_or(false);
            let (data, meta) = cdp_agent::capture_screenshot_ex(&ep.http, target_id, quality, full_page)?;
            Ok(ToolOutput::Image {
                mime_type: "image/jpeg".into(),
                data,
                caption: if full_page {
                    format!(
                        "窗口 {id} 整页长截图（JPEG quality={quality}, {}x{}）",
                        meta["width"], meta["height"]
                    )
                } else {
                    format!("窗口 {id} 视口截图（JPEG quality={quality}）")
                },
            })
        }
        "capture_network_json" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let patterns: Vec<String> = args["urlPatterns"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let nav_url = match args["navigateUrl"].as_str().filter(|s| !s.trim().is_empty()) {
                Some(raw) => Some(normalize_safe_url(raw, local_port)?),
                None => None,
            };
            let res = cdp_agent::capture_network_json(
                &ep.http,
                target_id,
                &patterns,
                nav_url.as_deref(),
                args["waitMs"].as_u64().unwrap_or(4000),
                args["maxItems"].as_u64().unwrap_or(8) as usize,
            )?;
            Ok(ToolOutput::Json(res))
        }
        "evaluate_page" => {
            let id = required_str(args, "id")?;
            let expr = required_str(args, "expression")?;
            let isolated = args["isolated"].as_bool().unwrap_or(true);
            let ep = find_opened_endpoint(host, session, id)?;
            let res = cdp_agent::evaluate_page(&ep.http, target_id, expr, isolated)?;
            Ok(ToolOutput::Json(res))
        }
        "autofill_login" => {
            let id = required_str(args, "id")?;
            let ep = find_opened_endpoint(host, session, id)?;
            let detail = host.service_request(session, "/browser/detail", Some(json!({ "id": id })))?;
            let username = detail["username"].as_str().unwrap_or("");
            let password = detail["password"].as_str().unwrap_or("");
            let secret = detail["faSecretKey"].as_str().unwrap_or("");
            let totp_code = if secret.trim().is_empty() {
                String::new()
            } else {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                compute_totp(secret, now).unwrap_or_default()
            };
            let filled = cdp_client::autofill_login_isolated(&ep.http, username, password, &totp_code)?;
            Ok(ToolOutput::Json(json!({
                "filled": filled,
                "credentialsExposedToModel": false
            })))
        }
        "request_human_takeover" => {
            let id = required_str(args, "id")?;
            let reason = required_str(args, "reason")?;
            let instructions = args["instructions"].as_str().unwrap_or("");
            // Always bring the target browser window forward so the human sees it immediately.
            let bring_req = HostRequest {
                id: String::new(),
                method: "nativeBringToFront".into(),
                params: json!({ "id": id }),
                session: session.to_owned(),
                logged_in: true,
                cache_grant: String::new(),
            };
            let _ = native_windows::invoke(host, &bring_req);

            let url_contains = args["urlContains"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let text_contains = args["textContains"].as_str().map(str::trim).filter(|s| !s.is_empty());
            if url_contains.is_none() && text_contains.is_none() {
                return Ok(ToolOutput::Json(json!({
                    "focused": true,
                    "status": "awaiting_human",
                    "reason": reason,
                    "instructions": instructions,
                })));
            }
            let ep = find_opened_endpoint(host, session, id)?;
            let timeout_secs = args["timeoutSeconds"].as_u64().unwrap_or(120).clamp(5, 300);
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            while Instant::now() < deadline {
                if let Ok((_, _, cur_url)) = cdp_client::resolve_page_target(&ep.http, target_id) {
                    let url_ok = url_contains.map_or(true, |needle| cur_url.contains(needle));
                    let text_ok = if let Some(t_needle) = text_contains {
                        cdp_agent::wait_for_page(id, &ep.http, target_id, None, Some(t_needle), "visible", 500)
                            .is_ok()
                    } else {
                        true
                    };
                    if url_ok && text_ok {
                        return Ok(ToolOutput::Json(json!({
                            "resumed": true,
                            "url": cur_url,
                            "reason": reason,
                        })));
                    }
                }
                thread::sleep(Duration::from_millis(800));
            }
            Err(io::Error::other(format!(
                "HUMAN_TAKEOVER_TIMEOUT: 等待人工完成「{reason}」超时（{timeout_secs}s）"
            )))
        }
        "read_window_memory" => {
            let id = required_str(args, "id")?;
            let mem = agent_store::read_window_memory(&host.data_dir, id);
            Ok(ToolOutput::Json(serde_json::to_value(mem).map_err(io::Error::other)?))
        }
        "save_window_memory" => {
            let id = required_str(args, "id")?;
            let mem = agent_store::save_window_memory_patch(
                &host.data_dir,
                id,
                args["persona"].as_str(),
                args["sopPlaybook"].as_str(),
                args["key"].as_str(),
                args["value"].as_str(),
                args["deleteKey"].as_str(),
                None,
                None,
            )?;
            Ok(ToolOutput::Json(serde_json::to_value(mem).map_err(io::Error::other)?))
        }
        "list_window_memories" => {
            let items = agent_store::list_window_memories(&host.data_dir);
            let summaries: Vec<Value> = items
                .into_iter()
                .map(|m| {
                    json!({
                        "windowId": m.window_id,
                        "personaBrief": m.persona.chars().take(80).collect::<String>(),
                        "hasSop": !m.sop_playbook.is_empty(),
                        "factsCount": m.facts.len(),
                        "lastUrl": m.last_url,
                        "updatedAt": m.updated_at,
                    })
                })
                .collect();
            Ok(ToolOutput::Json(json!({ "count": summaries.len(), "memories": summaries })))
        }
        "run_rpa_steps" => {
            let id = required_str(args, "id")?;
            let steps = args["steps"]
                .as_array()
                .ok_or_else(|| io::Error::other("缺少 steps 步骤数组"))?;
            let default_mode = args["mode"].as_str().unwrap_or("auto");
            let mut active_win = id.to_owned();
            let mut vars: std::collections::HashMap<String, String> = std::collections::HashMap::new();
            let mut results = Vec::new();
            execute_rpa_step_list(
                host,
                session,
                cache_dir,
                local_port,
                target_id,
                default_mode,
                draft_only,
                steps,
                &mut active_win,
                &mut vars,
                &mut results,
                0,
            )?;
            Ok(ToolOutput::Json(json!({
                "completedSteps": results.len(),
                "activeWindowId": active_win,
                "vars": vars,
                "results": results
            })))
        }
        "batch_dispatch_windows" => {
            let tasks = args["tasks"]
                .as_array()
                .ok_or_else(|| io::Error::other("缺少 tasks 数组"))?;
            let default_mode = args["mode"].as_str().unwrap_or("auto");
            let mut handles = Vec::new();
            for task in tasks.iter().take(12) {
                let task_owned = task.clone();
                let host_c = host.clone();
                let sess_c = session.to_owned();
                let cache_c = cache_dir.to_owned();
                let mode_c = default_mode.to_owned();
                handles.push(thread::spawn(move || {
                    let wid = task_owned["id"].as_str().unwrap_or("").to_owned();
                    let run_one = || -> io::Result<Value> {
                        let mut actions = Vec::new();
                        if let Some(u) = task_owned["url"].as_str().filter(|s| !s.trim().is_empty()) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "open_or_reuse_tab",
                                &json!({ "id": wid, "url": u }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "url", "result": v }));
                            }
                        }
                        if task_owned["autofill"].as_bool() == Some(true) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "autofill_login",
                                &json!({ "id": wid }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "autofill", "result": v }));
                            }
                        }
                        if let Some(sel) = task_owned["fillSelector"].as_str().filter(|s| !s.trim().is_empty()) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "fill_page",
                                &json!({
                                    "id": wid,
                                    "selector": sel,
                                    "text": task_owned["text"].as_str().unwrap_or(""),
                                    "submit": task_owned["submit"].as_bool().unwrap_or(false),
                                    "mode": mode_c,
                                }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "fill", "result": v }));
                            }
                        }
                        if let Some(sel) = task_owned["clickSelector"].as_str().filter(|s| !s.trim().is_empty()) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "click_page",
                                &json!({
                                    "id": wid,
                                    "selector": sel,
                                    "mode": mode_c,
                                    "purpose": task_owned["purpose"].as_str().unwrap_or(""),
                                }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "click", "result": v }));
                            }
                        }
                        if let Some(k) = task_owned["key"].as_str().filter(|s| !s.trim().is_empty()) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "press_key",
                                &json!({ "id": wid, "key": k }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "key", "result": v }));
                            }
                        }
                        if task_owned["snapshot"].as_bool() == Some(true) {
                            let r = execute_tool_inner(
                                &host_c,
                                &sess_c,
                                &cache_c,
                                "snapshot_page",
                                &json!({ "id": wid, "maxElements": 50 }),
                                draft_only,
                            )?;
                            if let ToolOutput::Json(v) = r {
                                actions.push(json!({ "action": "snapshot", "result": v }));
                            }
                        }
                        Ok(json!({ "id": wid, "ok": true, "actions": actions }))
                    };
                    match run_one() {
                        Ok(v) => v,
                        Err(e) => json!({ "id": wid, "ok": false, "error": e.to_string() }),
                    }
                }));
            }
            let mut results = Vec::new();
            for h in handles {
                if let Ok(val) = h.join() {
                    results.push(val);
                }
            }
            Ok(ToolOutput::Json(json!({ "count": results.len(), "results": results })))
        }
        "parse_proxy_text" => {
            let text = required_str(args, "text")?;
            let default_scheme = args["defaultScheme"].as_str().unwrap_or("socks5");
            Ok(ToolOutput::Json(crate::pre_proxy::parse_proxy_text(
                &text,
                default_scheme,
            )))
        }
        "translate_page" => {
            let id = required_str(args, "id")?;
            let res = crate::page_translator::translate_page(
                host,
                session,
                &id,
                args["targetId"].as_str(),
                args["targetLang"].as_str(),
                args["displayMode"].as_str(),
                args["engine"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "restore_page_translation" => {
            let id = required_str(args, "id")?;
            let res = crate::page_translator::restore_page_translation(
                host,
                session,
                &id,
                args["targetId"].as_str(),
            )?;
            Ok(ToolOutput::Json(res))
        }
        "memory_pool_status" => {
            Ok(ToolOutput::Json(crate::memory_governor::status(host, session)))
        }
        "hibernate_window" => {
            let id = required_str(args, "id")?;
            let res = crate::memory_governor::hibernate_window(host, session, &id, "manual")?;
            Ok(ToolOutput::Json(res))
        }
        "wake_window" => {
            let id = required_str(args, "id")?;
            let res = crate::memory_governor::wake_window(host, session, cache_dir, &id)?;
            Ok(ToolOutput::Json(res))
        }
        _ => Err(io::Error::other(format!("未知 MCP 工具: {name}"))),
    }
}

fn expand_vars(raw: &str, vars: &std::collections::HashMap<String, String>) -> String {
    let mut out = raw.to_owned();
    for (k, v) in vars {
        let placeholder = format!("{{{{{k}}}}}");
        if out.contains(&placeholder) {
            out = out.replace(&placeholder, v);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn execute_rpa_step_list(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    local_port: u16,
    target_id: Option<&str>,
    default_mode: &str,
    draft_only: bool,
    steps: &[Value],
    active_win: &mut String,
    vars: &mut std::collections::HashMap<String, String>,
    results: &mut Vec<Value>,
    depth: usize,
) -> io::Result<()> {
    if depth > 4 {
        return Err(io::Error::other("脚本控制流嵌套超过最大深度（4层）"));
    }
    for step in steps {
        if results.len() >= 120 {
            return Err(io::Error::other("单次批量执行步骤数超过上限（120步）"));
        }
        let kind = step["type"].as_str().unwrap_or("");
        let step_mode = step["mode"].as_str().unwrap_or(default_mode);
        let step_no = results.len() + 1;

        match kind {
            "switch_window" => {
                let next_id = expand_vars(step["windowId"].as_str().unwrap_or(""), vars);
                if next_id.trim().is_empty() {
                    return Err(io::Error::other("switch_window 缺少 windowId"));
                }
                let _ = find_opened_endpoint(host, session, &next_id)?;
                *active_win = next_id.clone();
                results.push(json!({ "step": step_no, "type": kind, "windowId": next_id }));
                continue;
            }
            "set_var" => {
                let k = step["var"].as_str().unwrap_or("").trim();
                let v = expand_vars(step["value"].as_str().unwrap_or(""), vars);
                if !k.is_empty() {
                    vars.insert(k.to_owned(), v.clone());
                }
                results.push(json!({ "step": step_no, "type": kind, "var": k, "value": v }));
                continue;
            }
            "repeat" => {
                let times = step["times"].as_u64().unwrap_or(1).clamp(1, 20);
                let body = step["steps"].as_array().cloned().unwrap_or_default();
                for iter in 0..times {
                    vars.insert("index".into(), iter.to_string());
                    execute_rpa_step_list(
                        host,
                        session,
                        cache_dir,
                        local_port,
                        target_id,
                        default_mode,
                        draft_only,
                        &body,
                        active_win,
                        vars,
                        results,
                        depth + 1,
                    )?;
                }
                continue;
            }
            _ => {}
        }

        let ep = find_opened_endpoint(host, session, active_win)?;
        match kind {
            "if_exists" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                let exists = cdp_agent::wait_for_page(
                    active_win,
                    &ep.http,
                    target_id,
                    Some(&sel),
                    None,
                    "visible",
                    step["ms"].as_u64().unwrap_or(500),
                )
                .is_ok();
                results.push(json!({ "step": step_no, "type": kind, "selector": sel, "matched": exists }));
                let branch = if exists {
                    step["then"].as_array()
                } else {
                    step["else"].as_array()
                };
                if let Some(sub) = branch {
                    execute_rpa_step_list(
                        host,
                        session,
                        cache_dir,
                        local_port,
                        target_id,
                        default_mode,
                        draft_only,
                        sub,
                        active_win,
                        vars,
                        results,
                        depth + 1,
                    )?;
                }
            }
            "if_text" => {
                let txt = expand_vars(step["text"].as_str().unwrap_or(""), vars);
                let exists = cdp_agent::wait_for_page(
                    active_win,
                    &ep.http,
                    target_id,
                    None,
                    Some(&txt),
                    "visible",
                    step["ms"].as_u64().unwrap_or(500),
                )
                .is_ok();
                results.push(json!({ "step": step_no, "type": kind, "text": txt, "matched": exists }));
                let branch = if exists {
                    step["then"].as_array()
                } else {
                    step["else"].as_array()
                };
                if let Some(sub) = branch {
                    execute_rpa_step_list(
                        host,
                        session,
                        cache_dir,
                        local_port,
                        target_id,
                        default_mode,
                        draft_only,
                        sub,
                        active_win,
                        vars,
                        results,
                        depth + 1,
                    )?;
                }
            }
            "extract" => {
                let var_name = step["var"].as_str().unwrap_or("extracted").trim();
                let expr = expand_vars(step["expression"].as_str().unwrap_or("document.title"), vars);
                let out = cdp_agent::evaluate_page(&ep.http, target_id, &expr, true)?;
                let val_str = match &out["result"] {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                if !var_name.is_empty() {
                    vars.insert(var_name.to_owned(), val_str.clone());
                }
                results.push(json!({ "step": step_no, "type": kind, "var": var_name, "value": val_str }));
            }
            "open_or_reuse" => {
                let url = normalize_safe_url(&expand_vars(step["url"].as_str().unwrap_or(""), vars), local_port)?;
                let out = cdp_agent::open_or_reuse_tab(&ep.ws, &ep.http, &url)?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "open_url" => {
                let url = normalize_safe_url(&expand_vars(step["url"].as_str().unwrap_or(""), vars), local_port)?;
                cdp_client::navigate_page(&ep.http, &url)?;
                results.push(json!({ "step": step_no, "type": kind, "url": url }));
            }
            "wait" => {
                let ms = step["ms"].as_u64().unwrap_or(1000).min(15_000);
                thread::sleep(Duration::from_millis(ms));
                results.push(json!({ "step": step_no, "type": kind, "ms": ms }));
            }
            "wait_for" => {
                let sel = step["selector"].as_str().map(|s| expand_vars(s, vars));
                let txt = step["text"].as_str().map(|s| expand_vars(s, vars));
                let out = cdp_agent::wait_for_page(
                    active_win,
                    &ep.http,
                    target_id,
                    sel.as_deref(),
                    txt.as_deref(),
                    step["state"].as_str().unwrap_or("visible"),
                    step["ms"].as_u64().unwrap_or(10_000),
                )?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "snapshot" => {
                let out = cdp_agent::snapshot_page_ex(
                    active_win,
                    &ep.ws,
                    &ep.http,
                    target_id,
                    80,
                    "all",
                    true,
                    0,
                )?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "scroll" => {
                let px = step["pixels"].as_i64().unwrap_or(520);
                let out = cdp_agent::scroll_target(active_win, &ep.http, target_id, 0, px, Some(step_mode))?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "click" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                if draft_only {
                    let hint = cdp_agent::lookup_ref_hint(active_win, target_id, &sel);
                    if step["purpose"].as_str() == Some("publish_or_submit")
                        || is_publish_or_irreversible_hint(&hint)
                    {
                        return Err(io::Error::other(format!(
                            "DRAFT_ONLY_BLOCKED: 第 {step_no} 步点击被草稿锁拦截（{hint}）"
                        )));
                    }
                }
                let out = cdp_agent::click_target(
                    active_win,
                    &ep.ws,
                    &ep.http,
                    target_id,
                    Some(&sel),
                    None,
                    Some(step_mode),
                    step["dialog"].as_str().or_else(|| step["dialogMode"].as_str()),
                    step["promptText"].as_str(),
                )?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "hover" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                let out = cdp_agent::hover_target(
                    active_win,
                    &ep.http,
                    target_id,
                    Some(&sel),
                    None,
                    Some(step_mode),
                )?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "fill" | "input" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                let txt = expand_vars(step["text"].as_str().unwrap_or(""), vars);
                let clear = step["clear"].as_bool().unwrap_or(true);
                let submit = step["submit"].as_bool().unwrap_or(false);
                if draft_only && submit {
                    return Err(io::Error::other(format!(
                        "DRAFT_ONLY_BLOCKED: 第 {step_no} 步 submit=true 被草稿锁拦截"
                    )));
                }
                let out = cdp_agent::fill_target(
                    active_win,
                    &ep.ws,
                    &ep.http,
                    target_id,
                    &sel,
                    &txt,
                    clear,
                    submit,
                    Some(step_mode),
                )?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "select" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                let val = expand_vars(step["value"].as_str().unwrap_or(""), vars);
                let out = cdp_agent::select_option(active_win, &ep.http, target_id, &sel, &val)?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "upload" => {
                let sel = expand_vars(step["selector"].as_str().unwrap_or(""), vars);
                let files: Vec<String> = step["files"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|f| expand_vars(f, vars))
                            .collect()
                    })
                    .unwrap_or_default();
                let out = cdp_agent::upload_file(active_win, &ep.http, target_id, &sel, &files)?;
                results.push(json!({ "step": step_no, "type": kind, "result": out }));
            }
            "press" => {
                let key = step["key"].as_str().unwrap_or("Enter");
                if draft_only && is_enter_key(key) {
                    return Err(io::Error::other(format!(
                        "DRAFT_ONLY_BLOCKED: 第 {step_no} 步按键 {key} 被草稿锁拦截"
                    )));
                }
                cdp_client::dispatch_key(&ep.http, key)?;
                results.push(json!({ "step": step_no, "type": kind, "pressed": key }));
            }
            "autofill" => {
                let out = execute_tool_inner(
                    host,
                    session,
                    cache_dir,
                    "autofill_login",
                    &json!({ "id": active_win }),
                    draft_only,
                )?;
                let val = match out {
                    ToolOutput::Json(v) => v,
                    _ => json!({ "filled": true }),
                };
                results.push(json!({ "step": step_no, "type": kind, "result": val }));
            }
            "screenshot" => {
                let full_page = step["fullPage"].as_bool().unwrap_or(false);
                let (data, meta) = cdp_agent::capture_screenshot_ex(&ep.http, target_id, 70, full_page)?;
                results.push(json!({
                    "step": step_no,
                    "type": kind,
                    "bytes": data.len(),
                    "meta": meta,
                    "captured": true
                }));
            }
            other => {
                return Err(io::Error::other(format!("不支持的 RPA 步骤类型: {other}")));
            }
        }
    }
    Ok(())
}

fn required_str<'a>(args: &'a Value, key: &str) -> io::Result<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other(format!("缺少必填参数 {key}")))
}

