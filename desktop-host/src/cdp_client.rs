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

fn first_page_ws(http_endpoint: &str) -> io::Result<Option<String>> {
    Ok(first_page(http_endpoint)?.and_then(|target| {
        target
            .get("webSocketDebuggerUrl")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    }))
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

pub fn dispatch_mouse(http_endpoint: &str, event_type: &str, x: i64, y: i64) -> io::Result<()> {
    let Some(page_ws) = first_page_ws(http_endpoint)? else {
        return Ok(());
    };
    let _ = cdp_send(
        &page_ws,
        "Input.dispatchMouseEvent",
        json!({
            "type": event_type,
            "x": x,
            "y": y,
            "button": "left",
            "clickCount": 1,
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

pub fn cdp_send(ws_url: &str, method: &str, params: Value, timeout: Duration) -> io::Result<Value> {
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

    let req = json!({ "id": 1, "method": method, "params": params });
    send_ws_frame(&mut stream, 0x1, req.to_string().as_bytes())?;

    let deadline = Instant::now() + timeout;
    let mut message = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err(io::Error::other("CDP 命令响应超时"));
        }
        let (opcode, fin, payload) = read_ws_frame(&mut stream)?;
        match opcode {
            0x8 => return Err(io::Error::other("CDP 连接已关闭")),
            0x9 => {
                let _ = send_ws_frame(&mut stream, 0xA, &payload);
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
                    if parsed.get("id").and_then(Value::as_u64) == Some(1) {
                        let _ = send_ws_frame(&mut stream, 0x8, &[]);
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
