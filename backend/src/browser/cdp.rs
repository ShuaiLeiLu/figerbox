use anyhow::{anyhow, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone)]
pub struct CdpEndpoints {
    pub ws_endpoint: String,
    pub http_endpoint: String,
}

/// Poll `http://127.0.0.1:<port>/json/version` until Chromium CDP is ready.
pub async fn wait_for_cdp(port: u16, timeout_ms: u64) -> Result<CdpEndpoints> {
    let http_endpoint = format!("http://127.0.0.1:{}", port);
    let version_url = format!("{}/json/version", http_endpoint);
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()?;

    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Ok(resp) = client.get(&version_url).send().await {
            if let Ok(v) = resp.json::<Value>().await {
                if let Some(ws) = v.get("webSocketDebuggerUrl").and_then(|s| s.as_str()) {
                    return Ok(CdpEndpoints {
                        ws_endpoint: ws.to_string(),
                        http_endpoint,
                    });
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(anyhow!("等待浏览器 CDP 端口 {} 超时", port));
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

pub async fn get_page_targets(http_endpoint: &str) -> Result<Vec<Value>> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()?;
    let list: Vec<Value> = client
        .get(format!("{}/json/list", http_endpoint))
        .send()
        .await?
        .json()
        .await?;
    Ok(list
        .into_iter()
        .filter(|t| t.get("type").and_then(|x| x.as_str()) == Some("page"))
        .collect())
}

/// Send one CDP JSON-RPC command over a WebSocket URL and await its matching response id.
pub async fn send_cdp_command(ws_url: &str, method: &str, params: Value) -> Result<Value> {
    let (mut ws, _) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(ws_url),
    )
    .await
    .map_err(|_| anyhow!("CDP WebSocket connect timeout"))??;

    let cmd = json!({
        "id": 1,
        "method": method,
        "params": params
    });
    ws.send(Message::Text(cmd.to_string().into())).await?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while tokio::time::Instant::now() < deadline {
        let next = tokio::time::timeout(Duration::from_secs(2), ws.next()).await;
        match next {
            Ok(Some(Ok(Message::Text(txt)))) => {
                if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                    if v.get("id").and_then(|x| x.as_i64()) == Some(1) {
                        let _ = ws.close(None).await;
                        if let Some(err) = v.get("error") {
                            return Err(anyhow!("CDP {} error: {}", method, err));
                        }
                        return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
            }
            Ok(Some(Ok(Message::Close(_)))) | Ok(None) => break,
            _ => continue,
        }
    }
    let _ = ws.close(None).await;
    Err(anyhow!("CDP {} response timeout", method))
}

/// Mirror BitBrowser `resetSizeAndPos`: uses `Browser.getWindowForTarget` + `Browser.setWindowBounds`.
pub async fn set_window_bounds(
    browser_ws: &str,
    http_endpoint: &str,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) -> Result<()> {
    let pages = get_page_targets(http_endpoint).await?;
    let target_id = pages
        .first()
        .and_then(|p| p.get("id"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("No page target found"))?;

    let win = send_cdp_command(
        browser_ws,
        "Browser.getWindowForTarget",
        json!({ "targetId": target_id }),
    )
    .await?;
    let window_id = win
        .get("windowId")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| anyhow!("Missing windowId"))?;

    let cur = send_cdp_command(
        browser_ws,
        "Browser.getWindowBounds",
        json!({ "windowId": window_id }),
    )
    .await?;
    let cur_state = cur
        .get("bounds")
        .and_then(|b| b.get("windowState"))
        .and_then(|s| s.as_str())
        .unwrap_or("normal");

    if cur_state != "normal" {
        let _ = send_cdp_command(
            browser_ws,
            "Browser.setWindowBounds",
            json!({
                "windowId": window_id,
                "bounds": { "windowState": "normal" }
            }),
        )
        .await;
    }

    send_cdp_command(
        browser_ws,
        "Browser.setWindowBounds",
        json!({
            "windowId": window_id,
            "bounds": {
                "left": left,
                "top": top,
                "width": width,
                "height": height,
                "windowState": "normal"
            }
        }),
    )
    .await?;
    Ok(())
}

pub async fn get_window_bounds(
    browser_ws: &str,
    http_endpoint: &str,
) -> Result<(i32, i32, i32, i32)> {
    let pages = get_page_targets(http_endpoint).await?;
    let target_id = pages
        .first()
        .and_then(|p| p.get("id"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("No page target"))?;

    let win = send_cdp_command(
        browser_ws,
        "Browser.getWindowForTarget",
        json!({ "targetId": target_id }),
    )
    .await?;
    let window_id = win
        .get("windowId")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| anyhow!("Missing windowId"))?;

    let cur = send_cdp_command(
        browser_ws,
        "Browser.getWindowBounds",
        json!({ "windowId": window_id }),
    )
    .await?;
    let b = &cur["bounds"];
    Ok((
        b["left"].as_i64().unwrap_or(0) as i32,
        b["top"].as_i64().unwrap_or(0) as i32,
        b["width"].as_i64().unwrap_or(1920) as i32,
        b["height"].as_i64().unwrap_or(1080) as i32,
    ))
}

pub async fn set_geolocation_on_pages(
    http_endpoint: &str,
    lat: f64,
    lon: f64,
    accuracy: f64,
) -> Result<()> {
    let pages = get_page_targets(http_endpoint).await?;
    for p in pages {
        if let Some(ws) = p.get("webSocketDebuggerUrl").and_then(|s| s.as_str()) {
            let _ = send_cdp_command(
                ws,
                "Emulation.setGeolocationOverride",
                json!({
                    "latitude": lat,
                    "longitude": lon,
                    "accuracy": accuracy.max(10.0)
                }),
            )
            .await;
        }
    }
    Ok(())
}

pub async fn get_all_cookies(http_endpoint: &str) -> Result<Value> {
    let pages = get_page_targets(http_endpoint).await?;
    let ws = pages
        .first()
        .and_then(|p| p.get("webSocketDebuggerUrl"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("No active page"))?;
    let res = send_cdp_command(ws, "Network.getAllCookies", json!({})).await?;
    Ok(res.get("cookies").cloned().unwrap_or_else(|| json!([])))
}

pub async fn set_cookies(http_endpoint: &str, cookies: Value) -> Result<()> {
    let pages = get_page_targets(http_endpoint).await?;
    let ws = pages
        .first()
        .and_then(|p| p.get("webSocketDebuggerUrl"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("No active page"))?;
    send_cdp_command(ws, "Network.setCookies", json!({ "cookies": cookies })).await?;
    Ok(())
}

pub async fn clear_cookies(http_endpoint: &str) -> Result<()> {
    let pages = get_page_targets(http_endpoint).await?;
    let ws = pages
        .first()
        .and_then(|p| p.get("webSocketDebuggerUrl"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("No active page"))?;
    send_cdp_command(ws, "Network.clearBrowserCookies", json!({})).await?;
    Ok(())
}

pub async fn close_browser_gracefully(browser_ws: &str) -> Result<()> {
    let _ = send_cdp_command(browser_ws, "Browser.close", json!({})).await;
    Ok(())
}
