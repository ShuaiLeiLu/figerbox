use super::*;
use super::snapshot::locate_frame_ref;

pub fn click_target(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    requested_mode: Option<&str>,
    dialog_mode: Option<&str>,
    prompt_text: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let before_ids: Vec<String> = cdp_client::list_pages(http_endpoint)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p["id"].as_str().map(str::to_owned))
        .collect();

    let (x, y) = if let Some(raw_sel) = selector_or_ref.map(str::trim).filter(|s| !s.is_empty()) {
        let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)?;
        if resolved_sel.starts_with("frame-ref:") {
            locate_frame_ref(browser_ws, &tid, &resolved_sel)?
        } else {
            let script = build_locate_selector_js(&resolved_sel, decision.humanized, true, true, false);
            let (_t, _u, val) =
                eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
            validate_located(&val, raw_sel)?
        }
    } else if let Some((cx, cy)) = coords {
        (cx, cy)
    } else {
        return Err(io::Error::other("请提供 selector（支持 @N / loc= / CSS）或 x/y 坐标"));
    };

    let dialogs = dispatch_click_on_ws_guarded(
        window_id,
        &tid,
        &page_ws,
        x,
        y,
        decision.humanized,
        dialog_mode,
        prompt_text.unwrap_or(""),
    )?;

    // Detect newly opened popup tabs (`target="_blank"` / `window.open`)
    thread::sleep(Duration::from_millis(160));
    let popups: Vec<Value> = cdp_client::list_pages(http_endpoint)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p["id"]
                .as_str()
                .is_some_and(|id| !before_ids.iter().any(|old| old == id))
        })
        .map(|p| {
            json!({
                "targetId": p["id"],
                "title": p["title"],
                "url": p["url"],
            })
        })
        .collect();

    let mut result = json!({
        "clicked": true,
        "targetId": tid,
        "x": x,
        "y": y,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    });
    if !dialogs.is_empty() {
        result["dialogs"] = Value::Array(dialogs);
    }
    if !popups.is_empty() {
        result["popups"] = Value::Array(popups);
    }
    Ok(result)
}

fn dispatch_click_on_ws(
    window_id: &str,
    target_id: &str,
    page_ws: &str,
    x: i64,
    y: i64,
    human: bool,
) -> io::Result<()> {
    let _ = dispatch_click_on_ws_guarded(window_id, target_id, page_ws, x, y, human, None, "")?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn dispatch_click_on_ws_guarded(
    window_id: &str,
    target_id: &str,
    page_ws: &str,
    x: i64,
    y: i64,
    human: bool,
    dialog_mode: Option<&str>,
    prompt_text: &str,
) -> io::Result<Vec<Value>> {
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(page_ws, timeout)?;
    let _ = session.send("Page.enable", json!({}), Duration::from_secs(2));
    move_cursor_on_session(
        &mut session,
        window_id,
        target_id,
        x,
        y,
        human,
        0,
        "none",
        timeout,
    )?;
    let (_, mut dialogs) = session.send_with_dialog_guard(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 }),
        dialog_mode,
        prompt_text,
        timeout,
    )?;
    if human {
        thread::sleep(Duration::from_millis(humanize::sample_click_hold_ms()));
    }
    let (_, more_dialogs) = session.send_with_dialog_guard(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 }),
        dialog_mode,
        prompt_text,
        timeout,
    )?;
    dialogs.extend(more_dialogs);
    Ok(dialogs)
}

#[allow(clippy::too_many_arguments)]
fn move_cursor_on_session(
    session: &mut CdpSession,
    window_id: &str,
    target_id: &str,
    x: i64,
    y: i64,
    human: bool,
    buttons: i64,
    button: &str,
    timeout: Duration,
) -> io::Result<()> {
    if !human {
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": buttons }),
            timeout,
        )?;
        humanize::update_cursor(window_id, target_id, x as f64, y as f64, 1280.0, 800.0);
        return Ok(());
    }
    let start = humanize::get_or_seed_cursor(window_id, target_id, 1280.0, 800.0);
    let samples = humanize::generate_mouse_trajectory(
        start,
        (x as f64, y as f64),
        36.0,
        buttons == 0,
    );
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": start.0.round() as i64, "y": start.1.round() as i64, "button": button, "buttons": buttons }),
        timeout,
    )?;
    for sample in samples {
        if sample.dt_ms > 0 {
            thread::sleep(Duration::from_millis(sample.dt_ms));
        }
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": sample.x.round() as i64, "y": sample.y.round() as i64, "button": button, "buttons": buttons }),
            timeout,
        )?;
    }
    humanize::update_cursor(window_id, target_id, x as f64, y as f64, 1280.0, 800.0);
    Ok(())
}

pub fn hover_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let (x, y) = if let Some(raw_sel) = selector_or_ref.map(str::trim).filter(|s| !s.is_empty()) {
        let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)?;
        let script = build_locate_selector_js(&resolved_sel, decision.humanized, true, false, false);
        let (_t, _u, val) =
            eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
        validate_located(&val, raw_sel)?
    } else if let Some((cx, cy)) = coords {
        (cx, cy)
    } else {
        return Err(io::Error::other("请提供 selector 或 x/y 坐标"));
    };
    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    move_cursor_on_session(&mut session, window_id, &tid, x, y, decision.humanized, 0, "none", timeout)?;
    Ok(json!({ "hovered": true, "targetId": tid, "x": x, "y": y, "mode": decision.resolved_mode }))
}

pub fn drag_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    from_selector: &str,
    to_selector: &str,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let from_sel = resolve_selector_input(window_id, Some(&tid), from_selector)?;
    let to_sel = resolve_selector_input(window_id, Some(&tid), to_selector)?;
    let (_, _, from_val) = eval_isolated_on_target(
        http_endpoint,
        Some(&tid),
        &build_locate_selector_js(&from_sel, false, true, false, false),
        Duration::from_secs(6),
    )?;
    let (fx, fy) = validate_located(&from_val, from_selector)?;
    let (_, _, to_val) = eval_isolated_on_target(
        http_endpoint,
        Some(&tid),
        &build_locate_selector_js(&to_sel, false, false, false, false),
        Duration::from_secs(6),
    )?;
    let (tx, ty) = validate_located(&to_val, to_selector)?;

    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    move_cursor_on_session(&mut session, window_id, &tid, fx, fy, decision.humanized, 0, "none", timeout)?;
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": fx, "y": fy, "button": "left", "buttons": 1, "clickCount": 1 }),
        timeout,
    )?;
    thread::sleep(Duration::from_millis(60));
    let steps = if decision.humanized { 12 } else { 4 };
    for s in 1..=steps {
        let ratio = s as f64 / steps as f64;
        let px = (fx as f64 + (tx - fx) as f64 * ratio).round() as i64;
        let py = (fy as f64 + (ty - fy) as f64 * ratio).round() as i64;
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": px, "y": py, "button": "left", "buttons": 1 }),
            timeout,
        )?;
        thread::sleep(Duration::from_millis(if decision.humanized { 18 } else { 8 }));
    }
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": tx, "y": ty, "button": "left", "buttons": 0, "clickCount": 1 }),
        timeout,
    )?;
    Ok(json!({ "dragged": true, "targetId": tid, "from": [fx, fy], "to": [tx, ty] }))
}

pub fn fill_target(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    text: &str,
    clear: bool,
    submit: bool,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;

    if resolved_sel.starts_with("frame-ref:") {
        // Cross-origin iframe input: click via projected viewport coords, select-all/backspace if clear, then type!
        let (cx, cy) = locate_frame_ref(browser_ws, &tid, &resolved_sel)?;
        dispatch_click_on_ws(window_id, &tid, &page_ws, cx, cy, decision.humanized)?;
        if clear {
            let mut session = CdpSession::connect(&page_ws, Duration::from_secs(4))?;
            let modifiers = if cfg!(target_os = "macos") { 4 } else { 2 }; // Meta on macOS, Ctrl elsewhere
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "rawKeyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": modifiers }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "keyUp", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": modifiers }),
                Duration::from_secs(3),
            );
            let _ = cdp_client::dispatch_key(http_endpoint, "Backspace");
        }
        if !text.is_empty() {
            type_text_on_ws(&page_ws, text, decision.humanized)?;
        }
        if submit {
            thread::sleep(Duration::from_millis(if decision.humanized { 90 } else { 20 }));
            cdp_client::dispatch_key(http_endpoint, "Enter")?;
        }
        return Ok(json!({
            "filled": true,
            "crossOriginFrame": true,
            "targetId": tid,
            "selector": selector_or_ref,
            "length": text.chars().count(),
            "submitted": submit,
            "mode": decision.resolved_mode,
            "modeReason": decision.reason,
        }));
    }

    let locate_js = build_locate_selector_js(&resolved_sel, decision.humanized, true, true, true);
    let (_t, _u, loc_val) =
        eval_isolated_on_target(http_endpoint, Some(&tid), &locate_js, Duration::from_secs(6))?;
    let (cx, cy) = validate_located(&loc_val, selector_or_ref)?;

    // Click natively first to focus with 100% `isTrusted: true` events (never dispatch synthetic JS `input` events).
    dispatch_click_on_ws(window_id, &tid, &page_ws, cx, cy, decision.humanized)?;

    if clear {
        let resolver = build_resolve_target_iife(&resolved_sel);
        let check_non_empty_js = format!(
            r#"(() => {{
              const r = {resolver};
              if (!r || !r.el) return false;
              const el = r.el;
              try {{ el.focus(); }} catch (_) {{}}
              if ('value' in el && typeof el.value === 'string') return el.value.length > 0;
              if (el.isContentEditable) return (el.textContent || '').length > 0;
              return false;
            }})()"#
        );
        let has_existing = eval_isolated_on_target(
            http_endpoint,
            Some(&tid),
            &check_non_empty_js,
            Duration::from_secs(4),
        )
        .ok()
        .and_then(|(_, _, v)| v.as_bool())
        .unwrap_or(false);
        if has_existing {
            let mut session = CdpSession::connect(&page_ws, Duration::from_secs(4))?;
            let modifiers = if cfg!(target_os = "macos") { 4 } else { 2 }; // Meta on macOS, Ctrl elsewhere
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "rawKeyDown",
                    "key": "a",
                    "code": "KeyA",
                    "windowsVirtualKeyCode": 65,
                    "modifiers": modifiers,
                    "commands": ["selectAll"]
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyUp",
                    "key": "a",
                    "code": "KeyA",
                    "windowsVirtualKeyCode": 65,
                    "modifiers": modifiers
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "rawKeyDown",
                    "key": "Backspace",
                    "code": "Backspace",
                    "windowsVirtualKeyCode": 8
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyUp",
                    "key": "Backspace",
                    "code": "Backspace",
                    "windowsVirtualKeyCode": 8
                }),
                Duration::from_secs(3),
            );
        }
    }

    if !text.is_empty() {
        type_text_on_ws(&page_ws, text, decision.humanized)?;
    }
    if submit {
        thread::sleep(Duration::from_millis(if decision.humanized { 90 } else { 20 }));
        cdp_client::dispatch_key(http_endpoint, "Enter")?;
    }
    Ok(json!({
        "filled": true,
        "targetId": tid,
        "selector": selector_or_ref,
        "length": text.chars().count(),
        "submitted": submit,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    }))
}

fn type_text_on_ws(page_ws: &str, text: &str, human: bool) -> io::Result<()> {
    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(page_ws, timeout)?;
    if !human {
        let _ = session.send("Input.insertText", json!({ "text": text }), timeout)?;
        return Ok(());
    }
    let chars: Vec<char> = text.chars().collect();
    // For long articles (> 240 chars), type a biometric lead-in then chunk bursts with physical Enter for newlines
    // so long posts finish in ~3s with zero clipboard paste events.
    let lead_in = if chars.len() > 240 { 24 } else { chars.len() };
    let mut prev_ch: Option<char> = None;
    for (idx, &ch) in chars[..lead_in].iter().enumerate() {
        let cadence = humanize::sample_key_cadence(prev_ch, ch, idx);
        if idx > 0 {
            thread::sleep(Duration::from_millis(cadence.flight_ms));
        }
        if ch == '\n' {
            send_enter_on_session(&mut session, timeout)?;
        } else {
            let s = ch.to_string();
            if ch.is_ascii() && !ch.is_control() {
                let _ = session.send(
                    "Input.dispatchKeyEvent",
                    json!({ "type": "keyDown", "text": s, "unmodifiedText": s }),
                    timeout,
                )?;
                thread::sleep(Duration::from_millis(cadence.dwell_ms));
                let _ = session.send(
                    "Input.dispatchKeyEvent",
                    json!({ "type": "keyUp", "text": s }),
                    timeout,
                )?;
            } else {
                let _ = session.send("Input.insertText", json!({ "text": s }), timeout)?;
            }
        }
        prev_ch = Some(ch);
    }
    if lead_in < chars.len() {
        let rest: String = chars[lead_in..].iter().collect();
        let lines: Vec<&str> = rest.split('\n').collect();
        for (l_idx, line) in lines.iter().enumerate() {
            if l_idx > 0 {
                send_enter_on_session(&mut session, timeout)?;
                thread::sleep(Duration::from_millis(45 + pseudo_jitter(l_idx as u64, 55)));
            }
            let line_chars: Vec<char> = line.chars().collect();
            let mut pos = 0;
            while pos < line_chars.len() {
                let step = (18 + pseudo_jitter((pos + l_idx) as u64, 16) as usize)
                    .min(line_chars.len() - pos);
                let chunk: String = line_chars[pos..pos + step].iter().collect();
                let _ = session.send("Input.insertText", json!({ "text": chunk }), timeout)?;
                pos += step;
                thread::sleep(Duration::from_millis(24 + pseudo_jitter(pos as u64, 34)));
            }
        }
    }
    Ok(())
}

fn send_enter_on_session(session: &mut CdpSession, timeout: Duration) -> io::Result<()> {
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "rawKeyDown",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
            "text": "\r",
            "unmodifiedText": "\r",
        }),
        timeout,
    )?;
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({ "type": "char", "text": "\r", "unmodifiedText": "\r" }),
        timeout,
    )?;
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
        }),
        timeout,
    )?;
    Ok(())
}

pub fn select_option(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    value_or_label: &str,
) -> io::Result<Value> {
    let (tid, _ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;
    let resolver = build_resolve_target_iife(&resolved_sel);
    let wanted_json = serde_json::to_string(value_or_label)?;
    let script = format!(
        r#"(() => {{
          const r = {resolver};
          if (r && r.stale) return {{ error: 'STALE_ELEMENT_REF' }};
          if (!r || !r.el) return {{ error: 'ELEMENT_NOT_FOUND' }};
          const el = r.el;
          if (el.tagName.toLowerCase() !== 'select') return {{ error: 'NOT_SELECT_ELEMENT' }};
          const wanted = {wanted_json};
          const low = wanted.toLowerCase();
          let matched = null;
          for (const opt of Array.from(el.options || [])) {{
            const txt = (opt.textContent || '').replace(/\s+/g, ' ').trim();
            if (opt.value === wanted || txt === wanted || opt.value.toLowerCase() === low || txt.toLowerCase() === low) {{
              matched = opt;
              break;
            }}
          }}
          if (!matched) return {{ error: 'OPTION_NOT_FOUND', available: Array.from(el.options || []).slice(0, 12).map(o => o.value + ':' + (o.textContent || '').trim()) }};
          el.value = matched.value;
          el.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
          el.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
          return {{ selected: true, value: matched.value, label: (matched.textContent || '').trim() }};
        }})()"#
    );
    let (_t, _u, val) =
        eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
    if let Some(err) = val.get("error").and_then(Value::as_str) {
        return Err(io::Error::other(format!("select_option 失败 ({err}): {val}")));
    }
    Ok(val)
}

pub fn upload_file(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    files: &[String],
) -> io::Result<Value> {
    if files.is_empty() {
        return Err(io::Error::other("files 不能为空"));
    }
    for path in files {
        let p = std::path::Path::new(path);
        if !p.is_absolute() || !p.is_file() {
            return Err(io::Error::other(format!("待上传文件不存在或非绝对路径: {path}")));
        }
    }
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;
    let resolver = build_resolve_target_iife(&resolved_sel);
    let find_js = format!("(() => {{ const r = {resolver}; return (r && r.el) ? r.el : null; }})()");

    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = session.create_isolated_world(ISOLATED_WORLD_NAME, timeout)?;
    let eval_res = session.eval_in_context_raw(ctx_id, &find_js, false, false, timeout)?;
    let Some(object_id) = eval_res
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Err(io::Error::other(format!(
            "ELEMENT_NOT_FOUND: 未找到文件上传控件 {selector_or_ref}"
        )));
    };
    let _ = session.send(
        "DOM.setFileInputFiles",
        json!({ "objectId": object_id, "files": files }),
        timeout,
    )?;
    Ok(json!({
        "uploaded": true,
        "targetId": tid,
        "selector": selector_or_ref,
        "files": files,
    }))
}

pub fn handle_dialog(
    http_endpoint: &str,
    target_id: Option<&str>,
    accept: bool,
    prompt_text: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let mut params = json!({ "accept": accept });
    if let Some(txt) = prompt_text {
        params["promptText"] = json!(txt);
    }
    let _ = cdp_client::cdp_send(
        &page_ws,
        "Page.handleJavaScriptDialog",
        params,
        Duration::from_secs(4),
    )?;
    Ok(json!({ "handled": true, "targetId": tid, "accept": accept }))
}

pub fn wait_for_page(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    text: Option<&str>,
    state: &str,
    timeout_ms: u64,
) -> io::Result<Value> {
    let want_state = match state.trim().to_ascii_lowercase().as_str() {
        "hidden" => "hidden",
        "attached" => "attached",
        _ => "visible",
    };
    let sel_clean = selector_or_ref.map(str::trim).filter(|s| !s.is_empty());
    let text_clean = text.map(str::trim).filter(|s| !s.is_empty());
    if sel_clean.is_none() && text_clean.is_none() {
        return Err(io::Error::other("wait_for_page 需至少提供 selector 或 text"));
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(200, 60_000));
    let started = Instant::now();
    loop {
        let (tid, _ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
        let mut matched = true;
        if let Some(raw_sel) = sel_clean {
            let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)
                .unwrap_or_else(|_| raw_sel.to_owned());
            let resolver = build_resolve_target_iife(&resolved_sel);
            let check_js = format!(
                r#"(() => {{
                  const r = {resolver};
                  if (!r || !r.el || r.stale) return {{ attached: false, visible: false }};
                  const el = r.el;
                  const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
                  const vis = Boolean(rect && rect.width > 1 && rect.height > 1 && (typeof el.checkVisibility !== 'function' || el.checkVisibility({{ checkOpacity: true, checkVisibilityCSS: true }})));
                  return {{ attached: true, visible: vis }};
                }})()"#
            );
            let (_, _, res) = eval_isolated_on_target(
                http_endpoint,
                Some(&tid),
                &check_js,
                Duration::from_secs(4),
            )?;
            let attached = res["attached"].as_bool().unwrap_or(false);
            let visible = res["visible"].as_bool().unwrap_or(false);
            matched = match want_state {
                "hidden" => !visible,
                "attached" => attached,
                _ => visible,
            };
        }
        if matched {
            if let Some(needle) = text_clean {
                let needle_json = serde_json::to_string(&needle.to_lowercase())?;
                let check_txt = format!(
                    "(() => ((document.body && document.body.innerText) || '').toLowerCase().includes({needle_json}))()"
                );
                let (_, _, res) = eval_isolated_on_target(
                    http_endpoint,
                    Some(&tid),
                    &check_txt,
                    Duration::from_secs(4),
                )?;
                let has_text = res.as_bool().unwrap_or(false);
                matched = if want_state == "hidden" { !has_text } else { has_text };
            }
        }
        if matched {
            return Ok(json!({
                "matched": true,
                "targetId": tid,
                "url": page_url,
                "state": want_state,
                "elapsedMs": started.elapsed().as_millis() as u64,
            }));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "WAIT_TIMEOUT: 等待页面条件超时（state={want_state}, selector={sel_clean:?}, text={text_clean:?}）"
            )));
        }
        thread::sleep(Duration::from_millis(220));
    }
}

pub fn open_or_reuse_tab(browser_ws: &str, http_endpoint: &str, url: &str) -> io::Result<Value> {
    let pages = cdp_client::list_pages(http_endpoint)?;
    let target_parsed = reqwest::Url::parse(url).ok();
    let target_host = target_parsed
        .as_ref()
        .and_then(|u| u.host_str())
        .map(str::to_ascii_lowercase);
    let target_path = target_parsed.as_ref().map(|u| u.path().to_owned());

    // Prefer exact URL match, then same origin + path prefix, then same host.
    let mut best: Option<(u8, String, String)> = None;
    for p in &pages {
        let tid = p["id"].as_str().unwrap_or("");
        let purl = p["url"].as_str().unwrap_or("");
        if tid.is_empty() {
            continue;
        }
        if purl == url {
            best = Some((3, tid.to_owned(), purl.to_owned()));
            break;
        }
        if let (Some(want_host), Ok(parsed)) = (target_host.as_deref(), reqwest::Url::parse(purl)) {
            if parsed.host_str().map(str::to_ascii_lowercase).as_deref() == Some(want_host) {
                let score = if target_path.as_deref() == Some(parsed.path()) { 2 } else { 1 };
                if best.as_ref().map_or(true, |(s, _, _)| score > *s) {
                    best = Some((score, tid.to_owned(), purl.to_owned()));
                }
            }
        }
    }

    if let Some((score, tid, existing_url)) = best {
        cdp_client::activate_tab(browser_ws, &tid)?;
        if score < 3 {
            let (_, page_ws, _) = cdp_client::resolve_page_target(http_endpoint, Some(&tid))?;
            let _ = cdp_client::cdp_send(
                &page_ws,
                "Page.navigate",
                json!({ "url": url }),
                Duration::from_secs(6),
            )?;
        }
        return Ok(json!({
            "reused": true,
            "targetId": tid,
            "previousUrl": existing_url,
            "url": url,
        }));
    }

    let created = cdp_client::new_tab(browser_ws, url)?;
    let tid = created["targetId"].as_str().unwrap_or("").to_owned();
    if !tid.is_empty() {
        let _ = cdp_client::activate_tab(browser_ws, &tid);
    }
    Ok(json!({
        "reused": false,
        "targetId": tid,
        "url": url,
    }))
}

pub fn navigate_history(
    http_endpoint: &str,
    target_id: Option<&str>,
    action: &str,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    match action.trim().to_ascii_lowercase().as_str() {
        "reload" => {
            let _ = session.send("Page.reload", json!({ "ignoreCache": false }), timeout)?;
            Ok(json!({ "action": "reload", "targetId": tid }))
        }
        "back" | "forward" => {
            let hist = session.send("Page.getNavigationHistory", json!({}), timeout)?;
            let idx = hist["currentIndex"].as_i64().unwrap_or(0);
            let entries = hist["entries"].as_array().cloned().unwrap_or_default();
            let next_idx = if action.eq_ignore_ascii_case("back") {
                idx - 1
            } else {
                idx + 1
            };
            if next_idx < 0 || (next_idx as usize) >= entries.len() {
                return Err(io::Error::other(format!("无法执行 {action}：已到达历史记录边界")));
            }
            let entry_id = entries[next_idx as usize]["id"]
                .as_i64()
                .ok_or_else(|| io::Error::other("历史记录项缺少 entryId"))?;
            let _ = session.send(
                "Page.navigateToHistoryEntry",
                json!({ "entryId": entry_id }),
                timeout,
            )?;
            Ok(json!({
                "action": action,
                "targetId": tid,
                "url": entries[next_idx as usize]["url"],
            }))
        }
        other => Err(io::Error::other(format!("不支持的历史操作: {other}（应为 back/forward/reload）"))),
    }
}

pub fn evaluate_page(
    http_endpoint: &str,
    target_id: Option<&str>,
    expression: &str,
    isolated: bool,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let res = if isolated {
        let ctx_id = session.create_isolated_world(ISOLATED_WORLD_NAME, timeout)?;
        session.eval_in_context_raw(ctx_id, expression, true, true, timeout)?
    } else {
        session.send(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true,
            }),
            timeout,
        )?
    };
    Ok(json!({
        "targetId": tid,
        "isolated": isolated,
        "result": res.pointer("/result/value").cloned().unwrap_or(Value::Null),
    }))
}

pub fn capture_network_json(
    http_endpoint: &str,
    target_id: Option<&str>,
    url_patterns: &[String],
    navigate_url: Option<&str>,
    wait_ms: u64,
    max_items: usize,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let _ = session.send("Network.enable", json!({}), timeout)?;
    if let Some(u) = navigate_url.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = session.send("Page.navigate", json!({ "url": u }), timeout)?;
    }

    let deadline = Instant::now() + Duration::from_millis(wait_ms.clamp(500, 15_000));
    let cap = max_items.clamp(1, 20);
    let mut matched_requests: Vec<(String, String, i64)> = Vec::new();
    while Instant::now() < deadline && matched_requests.len() < cap {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let slice = remaining.min(Duration::from_millis(250));
        match session.next_event(slice) {
            Ok(Some(ev)) => {
                if ev["method"].as_str() == Some("Network.responseReceived") {
                    let params = &ev["params"];
                    let resp = &params["response"];
                    let req_id = params["requestId"].as_str().unwrap_or("");
                    let rurl = resp["url"].as_str().unwrap_or("");
                    let mime = resp["mimeType"].as_str().unwrap_or("").to_ascii_lowercase();
                    let status = resp["status"].as_i64().unwrap_or(0);
                    let pattern_ok = url_patterns.is_empty()
                        || url_patterns
                            .iter()
                            .any(|pat| !pat.is_empty() && rurl.contains(pat.as_str()));
                    if !req_id.is_empty()
                        && pattern_ok
                        && (mime.contains("json") || !url_patterns.is_empty())
                    {
                        matched_requests.push((req_id.to_owned(), rurl.to_owned(), status));
                    }
                }
            }
            Ok(None) => continue,
            Err(_) => break,
        }
    }

    let mut captured = Vec::new();
    for (req_id, rurl, status) in matched_requests {
        if let Ok(body_res) = session.send(
            "Network.getResponseBody",
            json!({ "requestId": req_id }),
            Duration::from_secs(3),
        ) {
            let body_str = body_res["body"].as_str().unwrap_or("");
            let parsed_json = serde_json::from_str::<Value>(body_str).ok();
            let preview = if let Some(j) = parsed_json {
                j
            } else {
                json!(body_str.chars().take(1200).collect::<String>())
            };
            captured.push(json!({
                "url": rurl,
                "status": status,
                "body": preview,
            }));
        }
    }
    let _ = session.send("Network.disable", json!({}), Duration::from_secs(2));
    Ok(json!({
        "targetId": tid,
        "count": captured.len(),
        "responses": captured,
    }))
}

/// Click a download trigger and wait for the downloaded file to finish writing into `download_dir`
/// (ported from Moltskin-Browser `download_click_op`).
#[allow(clippy::too_many_arguments)]
pub fn download_click(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    download_dir: &std::path::Path,
    requested_mode: Option<&str>,
    timeout_secs: u64,
) -> io::Result<Value> {
    std::fs::create_dir_all(download_dir)?;
    let snapshot_dir = |dir: &std::path::Path| -> HashMap<String, (u64, u128)> {
        let mut m = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if let Ok(meta) = e.metadata() {
                    if meta.is_file() {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos())
                            .unwrap_or(0);
                        m.insert(
                            e.file_name().to_string_lossy().to_string(),
                            (meta.len(), mtime),
                        );
                    }
                }
            }
        }
        m
    };

    let before = snapshot_dir(download_dir);
    let abs_dir = download_dir
        .canonicalize()
        .unwrap_or_else(|_| download_dir.to_path_buf());
    if !browser_ws.is_empty() {
        let _ = cdp_client::cdp_send(
            browser_ws,
            "Browser.setDownloadBehavior",
            json!({
                "behavior": "allow",
                "downloadPath": abs_dir.to_string_lossy(),
                "eventsEnabled": true,
            }),
            Duration::from_secs(4),
        );
    }

    let click_res = click_target(
        window_id,
        browser_ws,
        http_endpoint,
        target_id,
        selector_or_ref,
        coords,
        requested_mode,
        None,
        None,
    )?;

    let wait_secs = timeout_secs.clamp(3, 180);
    let deadline = Instant::now() + Duration::from_secs(wait_secs);
    loop {
        let mut in_progress = false;
        let mut newest: Option<(std::path::PathBuf, u64, u128)> = None;
        if let Ok(entries) = std::fs::read_dir(&abs_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".crdownload") || name.ends_with(".part") || name.ends_with(".tmp")
                {
                    in_progress = true;
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let sig = (meta.len(), mtime);
                if before.get(&name) != Some(&sig) {
                    if newest.as_ref().map_or(true, |(_, _, prev_t)| mtime > *prev_t) {
                        newest = Some((entry.path(), meta.len(), mtime));
                    }
                }
            }
        }
        if let Some((path, size, _)) = newest {
            if !in_progress {
                let fname = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                return Ok(json!({
                    "downloaded": true,
                    "targetId": click_res["targetId"],
                    "path": path.to_string_lossy(),
                    "name": fname,
                    "size": size,
                    "dir": abs_dir.to_string_lossy(),
                }));
            }
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "DOWNLOAD_TIMEOUT: 等待文件下载超时（{wait_secs}s，目录：{}）",
                abs_dir.to_string_lossy()
            )));
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// Scroll with adaptive inertial momentum wheel steps (humanized on social/high-risk pages).
pub fn scroll_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    delta_x: i64,
    delta_y: i64,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let (cx, cy) = humanize::get_or_seed_cursor(window_id, &tid, 1280.0, 800.0);
    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(&page_ws, timeout)?;

    if !decision.humanized {
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": cx.round() as i64,
                "y": cy.round() as i64,
                "deltaX": delta_x,
                "deltaY": delta_y,
            }),
            timeout,
        )?;
        return Ok(json!({
            "scrolled": true,
            "targetId": tid,
            "deltaX": delta_x,
            "deltaY": delta_y,
            "steps": 1,
            "mode": decision.resolved_mode,
        }));
    }

    let steps = humanize::generate_scroll_steps(delta_x, delta_y);
    let step_count = steps.len();
    for step in steps {
        if step.dt_ms > 0 {
            thread::sleep(Duration::from_millis(step.dt_ms));
        }
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": cx.round() as i64,
                "y": cy.round() as i64,
                "deltaX": step.delta_x,
                "deltaY": step.delta_y,
            }),
            timeout,
        )?;
    }
    Ok(json!({
        "scrolled": true,
        "targetId": tid,
        "deltaX": delta_x,
        "deltaY": delta_y,
        "steps": step_count,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    }))
}

/// Capture either a viewport screenshot or a full-document long screenshot (`full_page = true`).
pub fn capture_screenshot_ex(
    http_endpoint: &str,
    target_id: Option<&str>,
    quality: u8,
    full_page: bool,
) -> io::Result<(String, Value)> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(12);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let q = quality.clamp(20, 95);
    let mut params = json!({
        "format": "jpeg",
        "quality": q,
    });
    let mut width = 0i64;
    let mut height = 0i64;
    if full_page {
        if let Ok(metrics) = session.send("Page.getLayoutMetrics", json!({}), Duration::from_secs(4)) {
            let cw = metrics
                .pointer("/cssContentSize/width")
                .or_else(|| metrics.pointer("/contentSize/width"))
                .and_then(Value::as_f64)
                .unwrap_or(1280.0)
                .clamp(320.0, 2560.0);
            let ch = metrics
                .pointer("/cssContentSize/height")
                .or_else(|| metrics.pointer("/contentSize/height"))
                .and_then(Value::as_f64)
                .unwrap_or(900.0)
                .clamp(240.0, 12_000.0);
            width = cw.round() as i64;
            height = ch.round() as i64;
            params["captureBeyondViewport"] = json!(true);
            params["clip"] = json!({
                "x": 0,
                "y": 0,
                "width": cw,
                "height": ch,
                "scale": 1,
            });
        }
    }
    let res = session.send("Page.captureScreenshot", params, timeout)?;
    let data = res
        .get("data")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("页面截图失败"))?
        .to_owned();
    Ok((
        data,
        json!({
            "targetId": tid,
            "fullPage": full_page,
            "width": width,
            "height": height,
        }),
    ))
}

