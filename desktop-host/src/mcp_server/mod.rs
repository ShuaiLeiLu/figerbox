//! Built-in Rust MCP server (`fingerbox-host --mcp` / `http://127.0.0.1:54345/mcp`)
//! shared by both external Coding Agents (Claude Code, Codex, Cursor, Antigravity, etc.)
//! and the built-in Side Agent orchestrator.
//!
//! Includes toolset tiers (`safe` / `core` / `full`), semantic publish/payment safety gates,
//! PII redaction, per-window memory tools, and multi-window batch dispatch.

use crate::Host;
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Write},
    time::Duration,
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "fingerbox-mcp";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

mod catalog;
mod dispatch;
mod safety;
mod totp;

pub use catalog::{tool_definitions, tool_definitions_for};
pub use dispatch::{execute_tool, execute_tool_with_options};
pub use safety::{assess_tool_safety, redact_secrets_for_cloud, sanitize_profile_for_ai};
pub use totp::compute_totp;


/// Tools that always trigger approval when Human-in-the-Loop approval is enabled.
pub const SENSITIVE_TOOLS: &[&str] = &[
    "create_window",
    "close_window",
    "get_cookies",
    "clear_cache",
    "autofill_login",
    "upload_file",
    "run_rpa_steps",
    "batch_dispatch_windows",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolset {
    Safe,
    Core,
    Full,
}

impl Toolset {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("safe") => Self::Safe,
            Some("core") => Self::Core,
            _ => Self::Full,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Core => "core",
            Self::Full => "full",
        }
    }

    pub fn allows(self, tool_name: &str) -> bool {
        match self {
            Self::Full => true,
            Self::Core => !matches!(tool_name, "clear_cache"),
            Self::Safe => !matches!(
                tool_name,
                "evaluate_page" | "capture_network_json" | "get_cookies" | "clear_cache"
            ),
        }
    }
}


// ==================== MCP JSON-RPC 2.0 Transport ====================

#[allow(dead_code)]
pub fn handle_jsonrpc(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    msg: Value,
) -> Option<Value> {
    handle_jsonrpc_with_options(host, session, cache_dir, msg, Toolset::Full, false)
}

pub fn handle_jsonrpc_with_options(
    host: &std::sync::Arc<Host>,
    session: &str,
    cache_dir: &str,
    msg: Value,
    toolset: Toolset,
    draft_only: bool,
) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    if method.starts_with("notifications/") || (id.is_none() && method == "initialized") {
        return None;
    }
    let id = id?;

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "tools": { "listChanged": false }
            },
            "serverInfo": {
                "name": SERVER_NAME,
                "version": SERVER_VERSION
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions_for(toolset) })),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let tool_args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if tool_name.is_empty() {
                Err((-32602, "tools/call 缺少 name 参数".into()))
            } else {
                Ok(execute_tool_with_options(
                    host, session, cache_dir, tool_name, &tool_args, toolset, draft_only,
                ))
            }
        }
        other => Err((-32601, format!("不支持的 MCP 方法: {other}"))),
    };

    Some(match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

pub fn info(host: &Host) -> Value {
    let status = host.local_api.status();
    let port = status["port"].as_u64().unwrap_or(54345);
    let exe = env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or_else(|| "fingerbox-host".into());
    json!({
        "serverName": SERVER_NAME,
        "protocolVersion": PROTOCOL_VERSION,
        "port": port,
        "listening": status["listening"].as_bool().unwrap_or(false),
        "httpUrl": format!("http://127.0.0.1:{port}/mcp"),
        "executablePath": exe,
        "toolCount": tool_definitions().as_array().map(|a| a.len()).unwrap_or(0),
        "safeToolCount": tool_definitions_for(Toolset::Safe).as_array().map(|a| a.len()).unwrap_or(0),
        "coreToolCount": tool_definitions_for(Toolset::Core).as_array().map(|a| a.len()).unwrap_or(0),
        "sensitiveTools": SENSITIVE_TOOLS,
    })
}

/// Run `fingerbox-host --mcp [--port 54345] [--toolset safe|core|full] [--draft-only] [--token fbx_...]`
/// as a standard stdio MCP server bridging to `http://127.0.0.1:<port>/mcp`.
pub fn run_stdio_bridge(
    port: u16,
    toolset: Toolset,
    draft_only: bool,
    token: Option<String>,
) -> io::Result<()> {
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(io::Error::other)?;
    let mut endpoint = format!("http://127.0.0.1:{port}/mcp?toolset={}", toolset.as_str());
    if draft_only {
        endpoint.push_str("&draftOnly=1");
    }
    let eff_token = token
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env::var("FINGERBOX_MCP_TOKEN").ok().filter(|s| !s.trim().is_empty()));
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("JSON 解析失败: {e}") }
                });
                serde_json::to_writer(&mut stdout, &err)?;
                stdout.write_all(b"\n")?;
                stdout.flush()?;
                continue;
            }
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        if method.starts_with("notifications/") || (msg.get("id").is_none() && method == "initialized") {
            continue;
        }
        let Some(id) = msg.get("id").cloned() else {
            continue;
        };

        let reply = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_definitions_for(toolset) }
            }),
            _ => {
                let mut req = client.post(&endpoint).json(&msg);
                if let Some(ref tok) = eff_token {
                    req = req.bearer_auth(tok.trim());
                }
                match req.send() {
                    Ok(resp) => resp.json::<Value>().unwrap_or_else(|e| {
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32603, "message": format!("解析桌面端响应失败: {e}") }
                        })
                    }),
                    Err(_) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": format!("无法连接 FingerBox 本地服务 (127.0.0.1:{port})，请先启动并登录 FingerBox 桌面端。")
                        }
                    }),
                }
            }
        };
        serde_json::to_writer(&mut stdout, &reply)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::safety::is_publish_or_irreversible_hint;
    use super::*;

    #[test]
    fn rfc6238_sha1_totp_test_vector() {
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(compute_totp(secret, 59).as_deref(), Some("287082"));
        let uri = "otpauth://totp/Test?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=FingerBox";
        assert_eq!(compute_totp(uri, 59).as_deref(), Some("287082"));
    }

    #[test]
    fn sanitize_profile_strips_sensitive_secrets() {
        let raw = json!({
            "id": "p1",
            "name": "Account 1",
            "username": "alice@example.com",
            "password": "super-secret-password",
            "faSecretKey": "JBSWY3DPEHPK3PXP",
            "proxyPassword": "proxy-secret",
            "cookie": "SID=secret",
        });
        let clean = sanitize_profile_for_ai(raw);
        assert!(clean.get("password").is_none());
        assert!(clean.get("faSecretKey").is_none());
        assert!(clean.get("proxyPassword").is_none());
        assert!(clean.get("cookie").is_none());
        assert_eq!(clean["hasPassword"], json!(true));
        assert_eq!(clean["has2fa"], json!(true));
        assert_eq!(clean["username"], json!("alice@example.com"));
    }

    #[test]
    fn publish_gate_distinguishes_draft_from_publish() {
        assert!(is_publish_or_irreversible_hint("button 发布笔记"));
        assert!(is_publish_or_irreversible_hint("Submit Order"));
        assert!(!is_publish_or_irreversible_hint("保存草稿"));
        assert!(!is_publish_or_irreversible_hint("Save as Draft"));
    }

    #[test]
    fn tool_catalog_respects_toolsets() {
        let full = tool_definitions_for(Toolset::Full);
        let safe = tool_definitions_for(Toolset::Safe);
        let full_arr = full.as_array().expect("full tools array");
        let safe_arr = safe.as_array().expect("safe tools array");
        assert!(full_arr.len() >= 38);
        assert!(safe_arr.len() < full_arr.len());
        assert!(!safe_arr.iter().any(|t| t["name"] == "evaluate_page"));
    }
}
