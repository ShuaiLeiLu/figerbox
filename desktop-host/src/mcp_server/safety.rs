use super::{SENSITIVE_TOOLS};
use crate::{cdp_agent, native_windows, Host};
use serde_json::{json, Value};
use std::io;

// ==================== Semantic Publish / Irreversible Safety Gate (reused from Moltskin-Browser MIT) ====================

const DRAFT_SAFE_TOKENS: &[&str] = &[
    "save draft",
    "save as draft",
    "save to draft",
    "draft only",
    "保存草稿",
    "保存为草稿",
    "存草稿",
    "存为草稿",
    "暂存草稿",
    "提交草稿",
    "草稿箱",
];

const PUBLISH_IRREVERSIBLE_TOKENS: &[&str] = &[
    "publish",
    "post",
    "tweet",
    "submit",
    "send",
    "checkout",
    "place order",
    "pay now",
    "purchase",
    "delete",
    "remove",
    "发布",
    "发帖",
    "推文",
    "发送",
    "提交",
    "确认发布",
    "删除",
    "群发",
    "投稿",
    "立即投稿",
    "发布笔记",
    "发表",
    "上架",
    "下架",
    "改价",
    "支付",
    "付款",
    "确认支付",
    "立即购买",
    "下单",
    "注销",
];

pub fn is_publish_or_irreversible_hint(text: &str) -> bool {
    let low = text.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if DRAFT_SAFE_TOKENS.iter().any(|tok| low.contains(tok)) {
        return false;
    }
    PUBLISH_IRREVERSIBLE_TOKENS
        .iter()
        .any(|tok| low.contains(tok))
}

#[derive(Debug, Clone)]
pub struct SafetyAssessment {
    pub sensitive: bool,
    pub is_publish_or_irreversible: bool,
    pub reason: String,
}

pub(super) fn is_enter_key(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low == "enter" || low == "return" || low.split('+').any(|p| p.trim() == "enter")
}

pub fn assess_tool_safety(tool_name: &str, args: &Value) -> SafetyAssessment {
    let window_id = args["id"].as_str().unwrap_or("");
    let target_id = args["targetId"].as_str();
    let purpose = args["purpose"].as_str().unwrap_or("");

    if purpose.eq_ignore_ascii_case("publish_or_submit") {
        return SafetyAssessment {
            sensitive: true,
            is_publish_or_irreversible: true,
            reason: format!("检测到高风险发布/提交意图 ({tool_name})"),
        };
    }

    match tool_name {
        "click_page" => {
            if let Some(sel) = args["selector"].as_str() {
                let hint = cdp_agent::lookup_ref_hint(window_id, target_id, sel);
                if is_publish_or_irreversible_hint(&hint) || is_publish_or_irreversible_hint(sel) {
                    return SafetyAssessment {
                        sensitive: true,
                        is_publish_or_irreversible: true,
                        reason: format!("检测到点击发布/提交/支付/删除类按钮（{hint}）"),
                    };
                }
            }
        }
        "fill_page" => {
            if args["submit"].as_bool() == Some(true) {
                return SafetyAssessment {
                    sensitive: true,
                    is_publish_or_irreversible: true,
                    reason: "输入文本并触发回车提交（submit=true）".into(),
                };
            }
        }
        "press_key" => {
            let key = args["key"].as_str().unwrap_or("");
            if args["isSubmit"].as_bool() == Some(true) || is_enter_key(key) {
                return SafetyAssessment {
                    sensitive: true,
                    is_publish_or_irreversible: true,
                    reason: format!("按键 `{key}` 可能触发页面表单或消息提交"),
                };
            }
        }
        "run_rpa_steps" => {
            if let Some(steps) = args["steps"].as_array() {
                for st in steps {
                    let kind = st["type"].as_str().unwrap_or("");
                    if st["purpose"].as_str() == Some("publish_or_submit")
                        || (matches!(kind, "fill" | "input") && st["submit"].as_bool() == Some(true))
                        || (kind == "press" && is_enter_key(st["key"].as_str().unwrap_or("")))
                    {
                        return SafetyAssessment {
                            sensitive: true,
                            is_publish_or_irreversible: true,
                            reason: "批量步骤包含发布/提交/回车操作".into(),
                        };
                    }
                    if kind == "click" {
                        let sel = st["selector"].as_str().unwrap_or("");
                        let hint = cdp_agent::lookup_ref_hint(window_id, target_id, sel);
                        if is_publish_or_irreversible_hint(&hint) {
                            return SafetyAssessment {
                                sensitive: true,
                                is_publish_or_irreversible: true,
                                reason: format!("批量步骤包含高风险点击（{hint}）"),
                            };
                        }
                    }
                }
            }
        }
        "batch_dispatch_windows" => {
            if let Some(tasks) = args["tasks"].as_array() {
                for t in tasks {
                    let tid = t["id"].as_str().unwrap_or("");
                    if t["purpose"].as_str() == Some("publish_or_submit")
                        || t["submit"].as_bool() == Some(true)
                        || is_enter_key(t["key"].as_str().unwrap_or(""))
                    {
                        return SafetyAssessment {
                            sensitive: true,
                            is_publish_or_irreversible: true,
                            reason: "多窗口批量调度包含提交/发布动作".into(),
                        };
                    }
                    if let Some(sel) = t["clickSelector"].as_str() {
                        let hint = cdp_agent::lookup_ref_hint(tid, None, sel);
                        if is_publish_or_irreversible_hint(&hint) {
                            return SafetyAssessment {
                                sensitive: true,
                                is_publish_or_irreversible: true,
                                reason: format!("多窗口批量调度包含高风险点击（{hint}）"),
                            };
                        }
                    }
                }
            }
        }
        _ => {}
    }

    if SENSITIVE_TOOLS.contains(&tool_name) {
        return SafetyAssessment {
            sensitive: true,
            is_publish_or_irreversible: false,
            reason: format!("敏感工具调用：{tool_name}"),
        };
    }

    SafetyAssessment {
        sensitive: false,
        is_publish_or_irreversible: false,
        reason: String::new(),
    }
}

/// Redact common API keys / Bearer tokens before sending webpage text to remote cloud LLMs.
pub fn redact_secrets_for_cloud(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for piece in input.split_inclusive(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}')
    }) {
        let trimmed = piece.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}'));
        let suffix = &piece[trimmed.len()..];
        let is_secret = trimmed.len() >= 18
            && (trimmed.starts_with("sk-")
                || trimmed.starts_with("ghp_")
                || trimmed.starts_with("gho_")
                || trimmed.starts_with("xoxb-")
                || trimmed.starts_with("xoxp-")
                || trimmed.starts_with("AKIA"));
        if is_secret {
            out.push_str("[REDACTED_SECRET]");
            out.push_str(suffix);
        } else {
            out.push_str(piece);
        }
    }
    out
}


// ==================== Credential Sanitization & URL Guards ====================

fn strip_nested_secrets(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| {
                !matches!(
                    k.as_str(),
                    "password"
                        | "faSecretKey"
                        | "proxyPassword"
                        | "cookie"
                        | "cookies"
                        | "secretKey"
                        | "apiKey"
                        | "accessToken"
                        | "refreshToken"
                )
            });
            for v in map.values_mut() {
                strip_nested_secrets(v);
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                strip_nested_secrets(item);
            }
        }
        _ => {}
    }
}

pub fn sanitize_profile_for_ai(mut value: Value) -> Value {
    if let Some(obj) = value.as_object_mut() {
        let has_pwd = obj
            .get("password")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        let has_2fa = obj
            .get("faSecretKey")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        strip_nested_secrets(&mut value);
        if let Some(obj) = value.as_object_mut() {
            obj.insert("hasPassword".into(), json!(has_pwd));
            obj.insert("has2fa".into(), json!(has_2fa));
        }
    }
    value
}

pub(super) fn sanitize_profile_list_for_ai(mut value: Value) -> Value {
    if let Some(list) = value.get_mut("list").and_then(Value::as_array_mut) {
        for item in list.iter_mut() {
            let owned = std::mem::take(item);
            *item = sanitize_profile_for_ai(owned);
        }
    }
    value
}

pub(super) fn find_opened_endpoint(
    host: &Host,
    session: &str,
    window_id: &str,
) -> io::Result<native_windows::OpenedEndpoint> {
    let endpoints = native_windows::opened_cdp_endpoints(host, session);
    let ep = endpoints
        .get(window_id)
        .cloned()
        .ok_or_else(|| io::Error::other(format!("窗口 {window_id} 未打开，请先调用 open_window")))?;
    if ep.http.is_empty() {
        return Err(io::Error::other(format!("窗口 {window_id} 尚未就绪 CDP 调试连接")));
    }
    Ok(ep)
}

pub(super) fn normalize_safe_url(raw: &str, local_port: u16) -> io::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(io::Error::other("URL 不能为空"));
    }
    let normalized = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = reqwest::Url::parse(&normalized)
        .map_err(|e| io::Error::other(format!("无效 URL `{trimmed}`: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(io::Error::other(format!(
            "安全拦截：仅允许访问 http/https 网页，已拒绝 `{}` 协议",
            parsed.scheme()
        )));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
        && parsed.port() == Some(local_port)
    {
        return Err(io::Error::other("安全拦截：禁止访问 FingerBox 本机控制端口"));
    }
    Ok(normalized)
}

