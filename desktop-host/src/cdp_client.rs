use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

pub fn pick_free_port() -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

pub fn wait_for_cdp(
    port: u16,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<(String, String)> {
    let http_endpoint = format!("http://127.0.0.1:{port}");
    let version_url = format!("{http_endpoint}/json/version");
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(800))
        .build()
        .map_err(io::Error::other)?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
        }
        if let Ok(resp) = client.get(&version_url).send() {
            if let Ok(body) = resp.json::<Value>() {
                if let Some(ws) = body
                    .get("webSocketDebuggerUrl")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    return Ok((ws.to_owned(), http_endpoint));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other("等待 Chromium 调试接口超时"));
        }
        thread::sleep(Duration::from_millis(120));
    }
}

pub fn list_pages(http_endpoint: &str) -> io::Result<Vec<Value>> {
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(io::Error::other)?;
    let list_url = format!("{}/json/list", http_endpoint.trim_end_matches('/'));
    let targets: Vec<Value> = client
        .get(&list_url)
        .send()
        .map_err(io::Error::other)?
        .json()
        .map_err(io::Error::other)?;
    Ok(targets
        .into_iter()
        .filter(|t| t.get("type").and_then(Value::as_str) == Some("page"))
        .collect())
}

#[cfg(target_os = "macos")]
pub fn has_open_pages(http_endpoint: &str) -> io::Result<bool> {
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(600))
        .build()
        .map_err(io::Error::other)?;
    let list_url = format!("{}/json/list", http_endpoint.trim_end_matches('/'));
    let targets: Vec<Value> = client
        .get(&list_url)
        .send()
        .map_err(io::Error::other)?
        .json()
        .map_err(io::Error::other)?;
    Ok(targets.iter().any(|t| {
        matches!(
            t.get("type").and_then(Value::as_str),
            Some("page" | "app" | "webview")
        )
    }))
}

pub fn first_page(http_endpoint: &str) -> io::Result<Option<Value>> {
    let pages = list_pages(http_endpoint)?;
    Ok(pages.into_iter().next())
}

pub fn first_page_ws(http_endpoint: &str) -> io::Result<Option<String>> {
    Ok(first_page(http_endpoint)?.and_then(|target| {
        target
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }))
}

/// Resolve a page target by optional `target_id` (falling back to the first open page).
/// Returns `(target_id, webSocketDebuggerUrl, url)`.
pub fn resolve_page_target(
    http_endpoint: &str,
    target_id: Option<&str>,
) -> io::Result<(String, String, String)> {
    let pages = list_pages(http_endpoint)?;
    let chosen = if let Some(tid) = target_id.map(str::trim).filter(|s| !s.is_empty()) {
        pages
            .into_iter()
            .find(|p| p.get("id").and_then(Value::as_str) == Some(tid))
            .ok_or_else(|| io::Error::other(format!("未找到标签页 targetId={tid}")))?
    } else {
        pages
            .into_iter()
            .next()
            .ok_or_else(|| io::Error::other("未找到可调试的浏览器标签页"))?
    };
    let id = chosen
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ws = chosen
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("目标标签页缺少 CDP WebSocket 地址"))?
        .to_owned();
    let url = chosen
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Ok((id, ws, url))
}

pub fn eval_on_page(http_endpoint: &str, expression: &str) -> io::Result<Value> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可调试的浏览器标签页"));
    };
    cdp_send(
        &page_ws,
        "Runtime.evaluate",
        json!({
            "expression": expression,
            "awaitPromise": false,
            "returnByValue": true,
        }),
        Duration::from_secs(6),
    )
}

/// Evaluate JavaScript inside a dedicated Chromium isolated world (`Page.createIsolatedWorld`)
/// without calling `Runtime.enable`, `Debugger.enable`, or touching page `MAIN`-world globals.
pub fn eval_isolated_on_page(
    http_endpoint: &str,
    world_name: &str,
    expression: &str,
) -> io::Result<Value> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可调试的浏览器标签页"));
    };
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = session.create_isolated_world(world_name, timeout)?;
    session.eval_in_context(ctx_id, expression, timeout)
}

/// Dispatch a full native (`isTrusted: true`) mouse click sequence over a single CDP session.
pub fn dispatch_click(http_endpoint: &str, x: i64, y: i64) -> io::Result<()> {
    dispatch_click_ex(http_endpoint, x, y, false)
}

fn pseudo_jitter(seed: u64, span: u64) -> u64 {
    if span == 0 {
        return 0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    (nanos.wrapping_mul(6364136223846793005).wrapping_add(seed)) % span
}

/// Dispatch a native (`isTrusted: true`) click with optional humanized Bézier cursor approach.
pub fn dispatch_click_ex(http_endpoint: &str, x: i64, y: i64, human: bool) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Ok(());
    };
    let timeout = Duration::from_secs(4);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    if human {
        // Approach target along a smooth 6-step quadratic arc from a nearby offset.
        let start_x = (x - 80 - pseudo_jitter(1, 60) as i64).max(4);
        let start_y = (y - 40 - pseudo_jitter(2, 50) as i64).max(4);
        let ctrl_x = (start_x + x) / 2 + (pseudo_jitter(3, 30) as i64 - 15);
        let ctrl_y = (start_y + y) / 2 + (pseudo_jitter(4, 30) as i64 - 15);
        for step in 1..=6 {
            let t = step as f64 / 6.0;
            let ease = 1.0 - (1.0 - t) * (1.0 - t);
            let inv = 1.0 - ease;
            let px = (inv * inv * start_x as f64
                + 2.0 * inv * ease * ctrl_x as f64
                + ease * ease * x as f64)
                .round() as i64;
            let py = (inv * inv * start_y as f64
                + 2.0 * inv * ease * ctrl_y as f64
                + ease * ease * y as f64)
                .round() as i64;
            let _ = session.send(
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseMoved", "x": px, "y": py }),
                timeout,
            )?;
            thread::sleep(Duration::from_millis(12 + pseudo_jitter(step as u64, 18)));
        }
    } else {
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
            timeout,
        )?;
    }
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mousePressed",
            "x": x,
            "y": y,
            "button": "left",
            "clickCount": 1,
        }),
        timeout,
    )?;
    if human {
        thread::sleep(Duration::from_millis(25 + pseudo_jitter(7, 30)));
    }
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseReleased",
            "x": x,
            "y": y,
            "button": "left",
            "clickCount": 1,
        }),
        timeout,
    )?;
    Ok(())
}

/// Type text into the currently focused element via native CDP Input (`isTrusted: true`).
#[allow(dead_code)]
pub fn dispatch_type_text(http_endpoint: &str, text: &str, human: bool) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可调试的浏览器标签页"));
    };
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    if !human {
        let _ = session.send("Input.insertText", json!({ "text": text }), timeout)?;
        return Ok(());
    }
    for (idx, ch) in text.chars().enumerate() {
        let s = ch.to_string();
        if ch.is_ascii() && !ch.is_control() {
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "keyDown", "text": s, "unmodifiedText": s }),
                timeout,
            )?;
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "keyUp", "text": s }),
                timeout,
            )?;
        } else {
            let _ = session.send("Input.insertText", json!({ "text": s }), timeout)?;
        }
        thread::sleep(Duration::from_millis(32 + pseudo_jitter(idx as u64 + 11, 52)));
    }
    Ok(())
}

/// Dispatch a named keyboard key (`Enter`, `Tab`, `Escape`, `Backspace`, arrow keys, etc.).
pub fn dispatch_key(http_endpoint: &str, key: &str) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可调试的浏览器标签页"));
    };
    let (code, vk, text) = match key.trim() {
        "Enter" | "Return" => ("Enter", 13, Some("\r")),
        "Tab" => ("Tab", 9, None),
        "Escape" | "Esc" => ("Escape", 27, None),
        "Backspace" => ("Backspace", 8, None),
        "Delete" => ("Delete", 46, None),
        "Space" | " " => ("Space", 32, Some(" ")),
        "ArrowUp" => ("ArrowUp", 38, None),
        "ArrowDown" => ("ArrowDown", 40, None),
        "ArrowLeft" => ("ArrowLeft", 37, None),
        "ArrowRight" => ("ArrowRight", 39, None),
        "Home" => ("Home", 36, None),
        "End" => ("End", 35, None),
        "PageUp" => ("PageUp", 33, None),
        "PageDown" => ("PageDown", 34, None),
        other => (other, 0, None),
    };
    let timeout = Duration::from_secs(4);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let mut down = json!({
        "type": if text.is_some() { "rawKeyDown" } else { "keyDown" },
        "key": key,
        "code": code,
        "windowsVirtualKeyCode": vk,
        "nativeVirtualKeyCode": vk,
    });
    if let Some(t) = text {
        down["text"] = json!(t);
        down["unmodifiedText"] = json!(t);
    }
    let _ = session.send("Input.dispatchKeyEvent", down, timeout)?;
    if let Some(t) = text {
        let _ = session.send(
            "Input.dispatchKeyEvent",
            json!({ "type": "char", "text": t, "unmodifiedText": t }),
            timeout,
        )?;
    }
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "key": key,
            "code": code,
            "windowsVirtualKeyCode": vk,
            "nativeVirtualKeyCode": vk,
        }),
        timeout,
    )?;
    Ok(())
}

/// Capture a viewport screenshot encoded as base64 JPEG or PNG.
pub fn capture_screenshot(http_endpoint: &str, format: &str, quality: u8) -> io::Result<String> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可调试的浏览器标签页"));
    };
    let fmt = if format.eq_ignore_ascii_case("png") { "png" } else { "jpeg" };
    let mut params = json!({ "format": fmt });
    if fmt == "jpeg" {
        params["quality"] = json!(quality.clamp(20, 95));
    }
    let res = cdp_send(&page_ws, "Page.captureScreenshot", params, Duration::from_secs(8))?;
    res.get("data")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("页面截图失败"))
}

/// Capture an LLM-friendly structured snapshot of the active page strictly inside an isolated world
/// (zero DOM attribute mutations, zero MAIN-world globals, passwords masked).
#[allow(dead_code)]
pub fn snapshot_page(http_endpoint: &str, max_elements: usize) -> io::Result<Value> {
    let limit = max_elements.clamp(10, 200);
    let script = format!(
        r##"(() => {{
  const maxEl = {limit};
  const isVisible = (el) => {{
    if (!el || el.nodeType !== 1) return false;
    const st = getComputedStyle(el);
    if (st.display === 'none' || st.visibility === 'hidden' || parseFloat(st.opacity || '1') === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width >= 4 && r.height >= 4 && r.bottom >= 0 && r.right >= 0 && r.top <= (window.innerHeight + 200) && r.left <= (window.innerWidth + 200);
  }};
  const cssEscape = (s) => (typeof CSS !== 'undefined' && CSS.escape)
    ? CSS.escape(String(s || ''))
    : String(s || '').replace(/[^a-zA-Z0-9_-]/g, '\\$&');
  const buildSelector = (el) => {{
    if (el.id) return '#' + cssEscape(el.id);
    const name = el.getAttribute('name');
    if (name && document.querySelectorAll(el.tagName.toLowerCase() + '[name="' + name.replace(/"/g, '\\"') + '"]').length === 1) {{
      return el.tagName.toLowerCase() + '[name="' + name.replace(/"/g, '\\"') + '"]';
    }}
    const parts = [];
    let cur = el;
    for (let depth = 0; cur && cur.nodeType === 1 && depth < 5; depth++) {{
      let part = cur.tagName.toLowerCase();
      if (cur.id) {{ parts.unshift('#' + cssEscape(cur.id)); break; }}
      const parent = cur.parentElement;
      if (parent) {{
        const siblings = Array.from(parent.children).filter((c) => c.tagName === cur.tagName);
        if (siblings.length > 1) {{
          part += ':nth-of-type(' + (siblings.indexOf(cur) + 1) + ')';
        }}
      }}
      parts.unshift(part);
      cur = parent;
    }}
    return parts.join(' > ');
  }};
  const candidates = document.querySelectorAll('a[href], button, input:not([type="hidden"]), textarea, select, [role="button"], [role="link"], [role="textbox"], [role="tab"], [role="checkbox"], [contenteditable="true"]');
  const elements = [];
  for (const el of candidates) {{
    if (elements.length >= maxEl) break;
    if (!isVisible(el)) continue;
    const r = el.getBoundingClientRect();
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute('type') || '').toLowerCase();
    const text = (el.innerText || el.textContent || el.getAttribute('aria-label') || el.getAttribute('title') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
    const placeholder = (el.getAttribute('placeholder') || '').slice(0, 60);
    let val = '';
    if ('value' in el && typeof el.value === 'string') {{
      val = type === 'password' ? (el.value ? '***' : '') : el.value.slice(0, 60);
    }}
    elements.push({{
      ref: 'e' + (elements.length + 1),
      tag,
      type: type || undefined,
      role: el.getAttribute('role') || undefined,
      text: text || undefined,
      placeholder: placeholder || undefined,
      value: val || undefined,
      href: tag === 'a' ? (el.getAttribute('href') || '').slice(0, 120) : undefined,
      selector: buildSelector(el),
      x: Math.round(r.left + r.width / 2),
      y: Math.round(r.top + r.height / 2),
      w: Math.round(r.width),
      h: Math.round(r.height),
    }});
  }}
  const rawText = (document.body ? (document.body.innerText || '') : '').replace(/\s+/g, ' ').trim();
  return {{
    url: location.href,
    title: document.title || '',
    viewport: {{ width: window.innerWidth, height: window.innerHeight }},
    scroll: {{ x: Math.round(window.scrollX), y: Math.round(window.scrollY) }},
    textExcerpt: rawText.slice(0, 2600),
    elementCount: elements.length,
    elements,
  }};
}})()"##
    );
    let res = eval_isolated_on_page(http_endpoint, "fingerbox_agent", &script)?;
    Ok(res.pointer("/result/value").cloned().unwrap_or_else(|| json!({})))
}

/// Fill account credentials directly inside an isolated world so passwords and TOTP secrets
/// are never exposed to external LLMs or page MAIN-world globals.
pub fn autofill_login_isolated(
    http_endpoint: &str,
    username: &str,
    password: &str,
    totp_code: &str,
) -> io::Result<Value> {
    let u = serde_json::to_string(username)?;
    let p = serde_json::to_string(password)?;
    let otp = serde_json::to_string(totp_code)?;
    let script = format!(
        r#"(() => {{
  const isVisible = (el) => {{
    if (!el || el.disabled || el.readOnly) return false;
    const st = getComputedStyle(el);
    if (st.display === 'none' || st.visibility === 'hidden' || st.opacity === '0') return false;
    const r = el.getBoundingClientRect();
    return r.width > 10 && r.height > 10;
  }};
  const setVal = (el, val) => {{
    if (!el || !val) return false;
    try {{ el.focus(); }} catch {{}}
    const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
    if (proto && proto.set) proto.set.call(el, val); else el.value = val;
    el.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
    return true;
  }};
  const findVisible = (sel) => {{
    for (const el of document.querySelectorAll(sel)) {{
      if (isVisible(el)) return el;
    }}
    return null;
  }};
  const filled = {{ username: false, password: false, totp: false }};
  const uVal = {u}, pVal = {p}, otpVal = {otp};
  if (uVal) {{
    const el = findVisible('input#identifierId, input[type="email"], input[name="identifier"], input[autocomplete="username"], input[name*="user" i], input[name*="email" i], input[name*="login" i]');
    if (el) filled.username = setVal(el, uVal);
  }}
  if (pVal) {{
    const el = findVisible('input[type="password"], input[name="Passwd"], input[autocomplete="current-password"]');
    if (el) filled.password = setVal(el, pVal);
  }}
  if (otpVal) {{
    const el = findVisible('input#totpPin, input[name="totpPin"], input[autocomplete="one-time-code"], input[name*="totp" i], input[name*="2fa" i], input[aria-label*="code" i][type="tel"], input[aria-label*="验证码"]');
    if (el) filled.totp = setVal(el, otpVal);
  }}
  return filled;
}})()"#
    );
    let res = eval_isolated_on_page(http_endpoint, "fingerbox_agent", &script)?;
    Ok(res.pointer("/result/value").cloned().unwrap_or_else(|| json!({})))
}

pub fn new_tab(browser_ws: &str, url: &str) -> io::Result<Value> {
    cdp_send(browser_ws, "Target.createTarget", json!({ "url": url }), Duration::from_secs(5))
}

pub fn activate_tab(browser_ws: &str, target_id: &str) -> io::Result<()> {
    let _ = cdp_send(
        browser_ws,
        "Target.activateTarget",
        json!({ "targetId": target_id }),
        Duration::from_secs(4),
    )?;
    Ok(())
}

pub fn close_tab(browser_ws: &str, target_id: &str) -> io::Result<()> {
    let _ = cdp_send(
        browser_ws,
        "Target.closeTarget",
        json!({ "targetId": target_id }),
        Duration::from_secs(4),
    )?;
    Ok(())
}

/// Dispatch a native (`isTrusted: true`) mouse wheel event via CDP Input without JS execution.
pub fn dispatch_wheel(
    http_endpoint: &str,
    x: i64,
    y: i64,
    delta_x: i64,
    delta_y: i64,
) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Ok(());
    };
    let _ = cdp_send(
        &page_ws,
        "Input.dispatchMouseEvent",
        json!({
            "type": "mouseWheel",
            "x": x,
            "y": y,
            "deltaX": delta_x,
            "deltaY": delta_y,
        }),
        Duration::from_secs(3),
    )?;
    Ok(())
}

pub fn navigate_page(http_endpoint: &str, url: &str) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Err(io::Error::other("未找到可导航的浏览器标签页"));
    };
    let _ = cdp_send(
        &page_ws,
        "Page.navigate",
        json!({ "url": url }),
        Duration::from_secs(6),
    )?;
    Ok(())
}

fn parse_loopback_ws_url(ws_url: &str) -> io::Result<(String, u16, String)> {
    let rest = ws_url
        .strip_prefix("ws://")
        .ok_or_else(|| io::Error::other("仅支持本机 ws:// CDP 连接"))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port_str) = authority
        .rsplit_once(':')
        .ok_or_else(|| io::Error::other("CDP 地址缺少端口"))?;
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
        return Err(io::Error::other("CDP 仅允许连接本机回环地址"));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| io::Error::other("CDP 端口无效"))?;
    Ok((host.to_owned(), port, path.to_owned()))
}

fn send_ws_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut header = Vec::with_capacity(14 + payload.len());
    header.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    getrandom::fill(&mut mask).map_err(io::Error::other)?;
    header.extend_from_slice(&mask);
    for (idx, byte) in payload.iter().enumerate() {
        header.push(byte ^ mask[idx & 3]);
    }
    stream.write_all(&header)?;
    stream.flush()
}

fn read_ws_frame(stream: &mut TcpStream) -> io::Result<(u8, bool, Vec<u8>)> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head)?;
    let fin = (head[0] & 0x80) != 0;
    let opcode = head[0] & 0x0f;
    let masked = (head[1] & 0x80) != 0;
    let mut len = (head[1] & 0x7f) as u64;
    if len == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        len = u16::from_be_bytes(ext) as u64;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext)?;
        len = u64::from_be_bytes(ext);
    }
    if len > 16 * 1024 * 1024 {
        return Err(io::Error::other("CDP 响应帧过大"));
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        stream.read_exact(&mut m)?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len as usize];
    stream.read_exact(&mut payload)?;
    if let Some(m) = mask {
        for (idx, byte) in payload.iter_mut().enumerate() {
            *byte ^= m[idx & 3];
        }
    }
    Ok((opcode, fin, payload))
}

/// Persistent loopback CDP WebSocket session allowing multiple commands and
/// stealth isolated-world reuse without sending `Runtime.enable`.
pub struct CdpSession {
    stream: TcpStream,
    next_id: u64,
}

impl CdpSession {
    pub fn connect(ws_url: &str, timeout: Duration) -> io::Result<Self> {
        let (host, port, path) = parse_loopback_ws_url(ws_url)?;
        let connect_host = if host == "localhost" { "127.0.0.1" } else { host.as_str() };
        let mut stream = TcpStream::connect((connect_host, port))?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;

        let mut key_bytes = [0u8; 16];
        getrandom::fill(&mut key_bytes).map_err(io::Error::other)?;
        let ws_key = BASE64.encode(key_bytes);

        let handshake = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: 127.0.0.1:{port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {ws_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(handshake.as_bytes())?;
        stream.flush()?;

        // Read HTTP 101 response headers
        let mut resp_buf = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while !resp_buf.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte)?;
            resp_buf.push(byte[0]);
            if resp_buf.len() > 16_384 {
                return Err(io::Error::other("CDP WebSocket 握手响应头过大"));
            }
        }
        let header_text = String::from_utf8_lossy(&resp_buf);
        if !header_text.starts_with("HTTP/1.1 101") {
            return Err(io::Error::other(format!("CDP WebSocket 握手失败：{header_text}")));
        }

        Ok(Self { stream, next_id: 1 })
    }

    pub fn send(&mut self, method: &str, params: Value, timeout: Duration) -> io::Result<Value> {
        self.send_on_session(None, method, params, timeout)
    }

    pub fn send_on_session(
        &mut self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> io::Result<Value> {
        self.stream.set_read_timeout(Some(timeout))?;
        self.stream.set_write_timeout(Some(timeout))?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut req = json!({ "id": id, "method": method, "params": params });
        if let Some(sid) = session_id.filter(|s| !s.is_empty()) {
            req["sessionId"] = json!(sid);
        }
        send_ws_frame(&mut self.stream, 0x1, req.to_string().as_bytes())?;

        let deadline = Instant::now() + timeout;
        let mut message = Vec::new();
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::other("CDP 命令响应超时"));
            }
            let (opcode, fin, payload) = read_ws_frame(&mut self.stream)?;
            match opcode {
                0x8 => return Err(io::Error::other("CDP 连接已关闭")),
                0x9 => {
                    let _ = send_ws_frame(&mut self.stream, 0xA, &payload);
                    continue;
                }
                0xA => continue,
                0x1 | 0x2 | 0x0 => {
                    message.extend_from_slice(&payload);
                    if !fin {
                        continue;
                    }
                    let text = std::mem::take(&mut message);
                    if let Ok(parsed) = serde_json::from_slice::<Value>(&text) {
                        if parsed.get("id").and_then(Value::as_u64) == Some(id) {
                            if let Some(err) = parsed.get("error") {
                                return Err(io::Error::other(
                                    err.get("message")
                                        .and_then(Value::as_str)
                                        .unwrap_or("CDP 命令执行失败"),
                                ));
                            }
                            return Ok(parsed.get("result").cloned().unwrap_or_else(|| json!({})));
                        }
                    }
                }
                _ => continue,
            }
        }
    }

    /// Send a CDP input command while watching for blocking `Page.javascriptDialogOpening` events.
    /// If `dialog_mode` is `Some("accept" | "dismiss")`, handles the dialog atomically and returns it.
    /// If `dialog_mode` is `None`, auto-dismisses the unexpected modal so CDP never hangs and returns
    /// an `UNEXPECTED_DIALOG` error telling the agent to inspect the page before retrying.
    pub fn send_with_dialog_guard(
        &mut self,
        method: &str,
        params: Value,
        dialog_mode: Option<&str>,
        prompt_text: &str,
        timeout: Duration,
    ) -> io::Result<(Value, Vec<Value>)> {
        self.stream.set_read_timeout(Some(timeout))?;
        self.stream.set_write_timeout(Some(timeout))?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let req = json!({ "id": id, "method": method, "params": params });
        send_ws_frame(&mut self.stream, 0x1, req.to_string().as_bytes())?;

        let explicit_mode = dialog_mode
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .filter(|m| matches!(m.as_str(), "accept" | "dismiss"));
        let mut handled_dialogs: Vec<Value> = Vec::new();
        let mut unexpected_msg: Option<String> = None;

        let deadline = Instant::now() + timeout;
        let mut message = Vec::new();
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::other("CDP 命令响应超时"));
            }
            let (opcode, fin, payload) = read_ws_frame(&mut self.stream)?;
            match opcode {
                0x8 => return Err(io::Error::other("CDP 连接已关闭")),
                0x9 => {
                    let _ = send_ws_frame(&mut self.stream, 0xA, &payload);
                    continue;
                }
                0xA => continue,
                0x1 | 0x2 | 0x0 => {
                    message.extend_from_slice(&payload);
                    if !fin {
                        continue;
                    }
                    let text = std::mem::take(&mut message);
                    if let Ok(parsed) = serde_json::from_slice::<Value>(&text) {
                        if parsed.get("method").and_then(Value::as_str)
                            == Some("Page.javascriptDialogOpening")
                        {
                            let d_params = &parsed["params"];
                            let d_type = d_params["type"].as_str().unwrap_or("alert");
                            let d_msg = d_params["message"].as_str().unwrap_or("");
                            let accept = explicit_mode.as_deref() == Some("accept");
                            let reply_id = self.next_id;
                            self.next_id = self.next_id.wrapping_add(1).max(1);
                            let mut h_params = json!({ "accept": accept });
                            if accept && !prompt_text.is_empty() {
                                h_params["promptText"] = json!(prompt_text);
                            }
                            let h_req = json!({
                                "id": reply_id,
                                "method": "Page.handleJavaScriptDialog",
                                "params": h_params,
                            });
                            let _ = send_ws_frame(&mut self.stream, 0x1, h_req.to_string().as_bytes());
                            handled_dialogs.push(json!({
                                "type": d_type,
                                "message": d_msg.chars().take(300).collect::<String>(),
                                "handled": if accept { "accept" } else { "dismiss" },
                            }));
                            if explicit_mode.is_none() && unexpected_msg.is_none() {
                                unexpected_msg = Some(format!(
                                    "UNEXPECTED_DIALOG: 遇到未声明的 {d_type} 弹窗（已自动关闭防卡死）。请先检查页面状态：{}",
                                    d_msg.chars().take(300).collect::<String>()
                                ));
                            }
                            continue;
                        }
                        if parsed.get("id").and_then(Value::as_u64) == Some(id) {
                            if let Some(err) = parsed.get("error") {
                                return Err(io::Error::other(
                                    err.get("message")
                                        .and_then(Value::as_str)
                                        .unwrap_or("CDP 命令执行失败"),
                                ));
                            }
                            if let Some(u_msg) = unexpected_msg {
                                return Err(io::Error::other(u_msg));
                            }
                            return Ok((
                                parsed.get("result").cloned().unwrap_or_else(|| json!({})),
                                handled_dialogs,
                            ));
                        }
                    }
                }
                _ => continue,
            }
        }
    }

    pub fn create_isolated_world(&mut self, world_name: &str, timeout: Duration) -> io::Result<i64> {
        let tree = self.send("Page.getFrameTree", json!({}), timeout)?;
        let frame_id = tree
            .pointer("/frameTree/frame/id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| io::Error::other("无法获取页面主 Frame ID"))?
            .to_owned();
        let created = self.send(
            "Page.createIsolatedWorld",
            json!({
                "frameId": frame_id,
                "worldName": world_name,
            }),
            timeout,
        )?;
        created
            .get("executionContextId")
            .and_then(Value::as_i64)
            .ok_or_else(|| io::Error::other("无法创建隔离执行上下文"))
    }

    pub fn eval_in_context(
        &mut self,
        context_id: i64,
        expression: &str,
        timeout: Duration,
    ) -> io::Result<Value> {
        self.eval_in_context_raw(context_id, expression, true, false, timeout)
    }

    pub fn eval_in_context_raw(
        &mut self,
        context_id: i64,
        expression: &str,
        return_by_value: bool,
        await_promise: bool,
        timeout: Duration,
    ) -> io::Result<Value> {
        self.send(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "contextId": context_id,
                "awaitPromise": await_promise,
                "returnByValue": return_by_value,
            }),
            timeout,
        )
    }

    /// Read the next asynchronous CDP event frame until `timeout` expires.
    /// Returns `Ok(None)` on read timeout.
    pub fn next_event(&mut self, timeout: Duration) -> io::Result<Option<Value>> {
        self.stream.set_read_timeout(Some(timeout))?;
        let mut message = Vec::new();
        loop {
            match read_ws_frame(&mut self.stream) {
                Ok((opcode, fin, payload)) => match opcode {
                    0x8 => return Err(io::Error::other("CDP 连接已关闭")),
                    0x9 => {
                        let _ = send_ws_frame(&mut self.stream, 0xA, &payload);
                        continue;
                    }
                    0xA => continue,
                    0x1 | 0x2 | 0x0 => {
                        message.extend_from_slice(&payload);
                        if !fin {
                            continue;
                        }
                        let text = std::mem::take(&mut message);
                        if let Ok(parsed) = serde_json::from_slice::<Value>(&text) {
                            if parsed.get("method").and_then(Value::as_str).is_some() {
                                return Ok(Some(parsed));
                            }
                        }
                    }
                    _ => continue,
                },
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None);
                }
                Err(err) => return Err(err),
            }
        }
    }
}

impl Drop for CdpSession {
    fn drop(&mut self) {
        let _ = send_ws_frame(&mut self.stream, 0x8, &[]);
    }
}

pub fn cdp_send(ws_url: &str, method: &str, params: Value, timeout: Duration) -> io::Result<Value> {
    let mut session = CdpSession::connect(ws_url, timeout)?;
    session.send(method, params, timeout)
}

pub fn set_geolocation(http_endpoint: &str, lat: f64, lon: f64, accuracy: f64) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Ok(());
    };
    let _ = cdp_send(
        &page_ws,
        "Emulation.setGeolocationOverride",
        json!({ "latitude": lat, "longitude": lon, "accuracy": accuracy }),
        Duration::from_secs(4),
    )?;
    Ok(())
}

pub fn inject_cookies(
    browser_ws: &str,
    http_endpoint: &str,
    cookies: &[Value],
) -> io::Result<usize> {
    if cookies.is_empty() {
        return Ok(0);
    }
    if cdp_send(
        browser_ws,
        "Storage.setCookies",
        json!({ "cookies": cookies }),
        Duration::from_secs(6),
    )
    .is_ok()
    {
        return Ok(cookies.len());
    }
    if let Some(page_ws) = first_page_ws(http_endpoint)? {
        if cdp_send(
            &page_ws,
            "Network.setCookies",
            json!({ "cookies": cookies }),
            Duration::from_secs(6),
        )
        .is_ok()
        {
            return Ok(cookies.len());
        }
        let mut ok_count = 0;
        for cookie in cookies {
            if let Ok(res) = cdp_send(&page_ws, "Network.setCookie", cookie.clone(), Duration::from_secs(2)) {
                if res.get("success").and_then(Value::as_bool) != Some(false) {
                    ok_count += 1;
                }
            }
        }
        return Ok(ok_count);
    }
    Ok(0)
}

pub fn export_live_cookies(browser_ws: &str, http_endpoint: &str) -> io::Result<Vec<Value>> {
    if !browser_ws.is_empty() {
        if let Ok(res) = cdp_send(browser_ws, "Storage.getCookies", json!({}), Duration::from_secs(5)) {
            if let Some(arr) = res.get("cookies").and_then(Value::as_array) {
                return Ok(arr.clone());
            }
        }
    }
    if !http_endpoint.is_empty() {
        if let Some(page_ws) = first_page_ws(http_endpoint)? {
            let res = cdp_send(&page_ws, "Network.getAllCookies", json!({}), Duration::from_secs(5))?;
            if let Some(arr) = res.get("cookies").and_then(Value::as_array) {
                return Ok(arr.clone());
            }
        }
    }
    Ok(Vec::new())
}

pub fn set_window_bounds(
    browser_ws: &str,
    http_endpoint: &str,
    position: Option<[i32; 2]>,
    size: [i32; 2],
) -> io::Result<bool> {
    if browser_ws.is_empty() || http_endpoint.is_empty() {
        return Ok(false);
    }
    let mut target_id = None;
    for attempt in 0..6 {
        if let Ok(Some(page)) = first_page(http_endpoint) {
            if let Some(id) = page
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                target_id = Some(id.to_owned());
                break;
            }
        }
        if attempt < 5 {
            thread::sleep(Duration::from_millis(100));
        }
    }
    let Some(target_id) = target_id else {
        return Ok(false);
    };
    let info = cdp_send(
        browser_ws,
        "Browser.getWindowForTarget",
        json!({ "targetId": target_id }),
        Duration::from_secs(3),
    )?;
    let Some(window_id) = info.get("windowId").and_then(Value::as_i64) else {
        return Ok(false);
    };
    let current = info.get("bounds");
    let state = current
        .and_then(|b| b.get("windowState"))
        .and_then(Value::as_str)
        .unwrap_or("normal");
    let cur_w = current.and_then(|b| b.get("width")).and_then(Value::as_i64);
    let cur_h = current.and_then(|b| b.get("height")).and_then(Value::as_i64);
    if state == "normal" && cur_w == Some(i64::from(size[0])) && cur_h == Some(i64::from(size[1])) {
        return Ok(true);
    }
    if state != "normal" {
        let _ = cdp_send(
            browser_ws,
            "Browser.setWindowBounds",
            json!({
                "windowId": window_id,
                "bounds": { "windowState": "normal" }
            }),
            Duration::from_secs(3),
        );
    }
    let mut bounds = serde_json::Map::new();
    if let Some([left, top]) = position {
        bounds.insert("left".into(), json!(left));
        bounds.insert("top".into(), json!(top));
    }
    bounds.insert("width".into(), json!(size[0]));
    bounds.insert("height".into(), json!(size[1]));
    bounds.insert("windowState".into(), json!("normal"));
    let _ = cdp_send(
        browser_ws,
        "Browser.setWindowBounds",
        json!({
            "windowId": window_id,
            "bounds": Value::Object(bounds),
        }),
        Duration::from_secs(3),
    )?;
    Ok(true)
}
