use anyhow::{anyhow, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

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
