//! Built-in Rust MCP server (`fingerbox-host --mcp` / `http://127.0.0.1:54345/mcp`)
//! shared by both external Coding Agents (Claude Code, Codex, Cursor, Antigravity, etc.)
//! and the built-in Side Agent orchestrator.
//!
//! Includes toolset tiers (`safe` / `core` / `full`), semantic publish/payment safety gates,
//! PII redaction, per-window memory tools, and multi-window batch dispatch.

use crate::{
    agent_skills, agent_store, cdp_agent, cdp_client, local_cookies, native_windows, proxy_check,
    Host, Request as HostRequest,
};
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Write},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "fingerbox-mcp";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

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

fn is_enter_key(raw: &str) -> bool {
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

// ==================== MCP Tool Catalog (39 Tools) ====================

pub fn tool_definitions() -> Value {
    tool_definitions_for(Toolset::Full)
}

pub fn tool_definitions_for(toolset: Toolset) -> Value {
    let all = all_tool_definitions();
    let filtered: Vec<Value> = all
        .into_iter()
        .filter(|t| {
            t.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| toolset.allows(n))
        })
        .collect();
    Value::Array(filtered)
}

fn all_tool_definitions() -> Vec<Value> {
    vec![
        // ---------- Windows & Fingerprints (8) ----------
        json!({
            "name": "list_windows",
            "description": "分页查询 FingerBox 窗口列表（支持关键词、分组筛选，自动脱敏密码与 2FA 密钥）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page": { "type": "integer", "default": 0 },
                    "pageSize": { "type": "integer", "default": 20 },
                    "keyword": { "type": "string", "description": "按名称/备注/平台搜索" },
                    "groupId": { "type": "string", "description": "按分组 ID 筛选" }
                }
            }
        }),
        json!({
            "name": "get_window",
            "description": "查询单个窗口的指纹与基础配置（自动隐藏明文密码、2FA 密钥和代理密码）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "create_window",
            "description": "创建新的隔离指纹窗口（按真机模板无放回抽样，支持 stealth 高隐匿或 isolation 强隔离模式）。",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "osName": { "type": "string", "enum": ["Windows", "macOS", "Linux"], "default": "Windows" },
                    "noiseMode": { "type": "string", "enum": ["stealth", "isolation"], "default": "stealth" },
                    "groupId": { "type": "string" },
                    "platform": { "type": "string" },
                    "url": { "type": "string" },
                    "remark": { "type": "string" },
                    "tags": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "open_window",
            "description": "启动指定 ID 的隔离指纹浏览器窗口，并返回本机 CDP 调试端点（http 与 ws）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "close_window",
            "description": "关闭正在运行的指纹浏览器窗口并回写本地 Cookie。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "list_opened_windows",
            "description": "列出当前本机所有正在运行的指纹窗口及其序号、CDP 端点、活动页面 URL 与记忆标记。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "arrange_windows",
            "description": "将已打开的浏览器窗口按宫格自动平铺排列。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "seqlist": { "type": "array", "items": { "type": "integer" } }
                }
            }
        }),
        json!({
            "name": "bring_window_to_front",
            "description": "将指定运行中的指纹浏览器窗口置顶并聚焦（常用于人工扫码/验证码接管）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Proxy, Cookies & 2FA (4) ----------
        json!({
            "name": "check_proxy",
            "description": "检测代理连通性并识别出口 IP、国家/地区与时区。",
            "inputSchema": {
                "type": "object",
                "required": ["proxyType", "host", "port"],
                "properties": {
                    "proxyType": { "type": "string", "enum": ["http", "https", "socks5", "ssh"] },
                    "host": { "type": "string" },
                    "port": { "type": "integer" },
                    "proxyUserName": { "type": "string" },
                    "proxyPassword": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_cookies",
            "description": "读取指定窗口的本地 Cookie（运行中通过 CDP 实时导出，未运行则读取本机快照）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "clear_cache",
            "description": "清理指定窗口的本地浏览器缓存文件。",
            "inputSchema": {
                "type": "object",
                "required": ["ids"],
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "exceptExtensions": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "get_totp_code",
            "description": "为已绑定 2FA 密钥的窗口离线计算当前 6 位动态验证码（绝不向大模型暴露原始密钥）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Stealth Page Control (20) ----------
        json!({
            "name": "list_tabs",
            "description": "列出指定运行窗口当前打开的所有网页标签页（targetId、title、url）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "new_tab",
            "description": "在指定运行窗口中新建标签页并打开目标 URL。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "open_or_reuse_tab",
            "description": "幂等打开网址：若窗口已存在同域名/同路径标签页则复用并激活，避免重试产生重复标签。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "activate_tab",
            "description": "切换到指定运行窗口中的目标标签页。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "targetId"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "close_tab",
            "description": "关闭指定运行窗口中的目标标签页。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "targetId"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "navigate_page",
            "description": "将指定运行窗口的标签页导航到新 URL（仅允许 http/https）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "navigate_history",
            "description": "执行浏览器历史导航（后退 back / 前进 forward / 刷新 reload）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "action"],
                "properties": {
                    "id": { "type": "string" },
                    "action": { "type": "string", "enum": ["back", "forward", "reload"] },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "wait_for_page",
            "description": "轮询等待页面元素或指定文本达到目标状态（visible / hidden / attached）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string", "description": "支持 @N / loc=text: / CSS / >>>" },
                    "text": { "type": "string", "description": "等待正文出现或消失的关键词" },
                    "state": { "type": "string", "enum": ["visible", "hidden", "attached"], "default": "visible" },
                    "timeoutMs": { "type": "integer", "default": 10000 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "snapshot_page",
            "description": "在隔离世界中抓取页面结构化快照：穿透 Shadow DOM 与同源 iframe，暴露隐藏文件上传框，返回持久 @1/@2 元素引用、弹窗状态与分页正文摘要。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" },
                    "maxElements": { "type": "integer", "default": 100 },
                    "scope": { "type": "string", "enum": ["all", "viewport"], "default": "all" },
                    "includeText": { "type": "boolean", "default": true },
                    "textOffset": { "type": "integer", "default": 0 }
                }
            }
        }),
        json!({
            "name": "click_page",
            "description": "点击页面元素或坐标（支持 @1 引用、loc=text:、CSS、Shadow/iframe >>> 与跨源 iframe；支持 dialog='accept'|'dismiss' 原子处理弹窗，自动返回新开标签 popups）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string", "description": "@1 / loc=text:登录 / CSS / host >>> button" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "dialog": { "type": "string", "enum": ["accept", "dismiss"], "description": "可选：点击可能弹出 alert/confirm/prompt 时声明处理方式，防止阻塞" },
                    "promptText": { "type": "string", "description": "可选：dialog=accept 且为 prompt 弹窗时的填入文本" },
                    "purpose": { "type": "string", "description": "如为发布/提交/支付类点击可标明 publish_or_submit" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "fill_page",
            "description": "聚焦输入框并输入文本（支持 @1 引用与 Shadow/iframe；auto 模式在社媒页启用拟人击键与长文无剪贴板分段输入）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "text"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean", "default": true },
                    "submit": { "type": "boolean", "default": false },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "hover_page",
            "description": "将鼠标悬停到指定元素（@N / loc= / CSS）或坐标以触发下拉菜单/悬浮态。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "drag_page",
            "description": "将源元素拖拽到目标元素（支持 @N 引用与 CSS 选择器）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "fromSelector", "toSelector"],
                "properties": {
                    "id": { "type": "string" },
                    "fromSelector": { "type": "string" },
                    "toSelector": { "type": "string" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "select_option",
            "description": "为 <select> 下拉框按 value 或可见文案选择选项并触发原生 change 事件。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "value"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "value": { "type": "string", "description": "选项的 value 或显示文本" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "upload_file",
            "description": "直接向 <input type=\"file\">（含 snapshot_page 暴露的 hidden 控件）绑定本地绝对路径文件，无需操作系统弹窗。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "files"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "files": { "type": "array", "items": { "type": "string" } },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "handle_dialog",
            "description": "处理当前阻塞的浏览器 alert/confirm/prompt 弹窗。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "accept": { "type": "boolean", "default": true },
                    "promptText": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "download_click",
            "description": "点击下载触发元素（@N / loc= / CSS / 坐标）并等待文件完整下载落盘到隔离下载目录，返回本地路径与文件大小。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "timeoutSeconds": { "type": "integer", "default": 45 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "compare_windows_snapshots",
            "description": "并行抓取多个运行中指纹窗口（最多 8 个）的页面快照用于横向对比 URL、标题、弹窗与核心正文。",
            "inputSchema": {
                "type": "object",
                "required": ["ids"],
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "maxElements": { "type": "integer", "default": 30 }
                }
            }
        }),
        json!({
            "name": "ask_account_choice",
            "description": "当匹配到多个候选窗口无法唯一确定，或希望操作员直观勾选本次要操作的窗口时，向用户弹出可勾选的窗口选择卡片。",
            "inputSchema": {
                "type": "object",
                "required": ["question", "candidateWindowIds"],
                "properties": {
                    "question": { "type": "string" },
                    "candidateWindowIds": { "type": "array", "items": { "type": "string" } },
                    "allowMultiple": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "load_skill",
            "description": "按名称加载用户已挂载并启用的本地 SKILL.md 技能说明正文。",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "技能名称（来自系统提示中的本地技能目录）" }
                }
            }
        }),
        json!({
            "name": "press_key",
            "description": "向当前焦点发送原生按键事件（Enter / Tab / Escape / Backspace / ArrowDown 等）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "key"],
                "properties": {
                    "id": { "type": "string" },
                    "key": { "type": "string" },
                    "isSubmit": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "scroll_page",
            "description": "通过原生 CDP mouseWheel 滚动页面（deltaY > 0 向下，< 0 向上；auto/human 模式在社媒高风控页自动启用惯性动量分步滚动）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "deltaY": { "type": "integer", "default": 520 },
                    "deltaX": { "type": "integer", "default": 0 },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "screenshot_page",
            "description": "截取指定运行窗口的页面图像（JPEG Base64，支持 fullPage=true 截取整页长图，内置视觉闭环可直接看图决策）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "quality": { "type": "integer", "default": 72 },
                    "fullPage": { "type": "boolean", "default": false },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "capture_network_json",
            "description": "监听并捕获页面发出的 JSON 接口响应（可选先导航到指定 URL，按 urlPatterns 过滤）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "urlPatterns": { "type": "array", "items": { "type": "string" } },
                    "navigateUrl": { "type": "string" },
                    "waitMs": { "type": "integer", "default": 4000 },
                    "maxItems": { "type": "integer", "default": 8 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "evaluate_page",
            "description": "在页面执行 JavaScript 表达式并返回序列化结果（默认 isolated=true 隔离世界执行）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "expression"],
                "properties": {
                    "id": { "type": "string" },
                    "expression": { "type": "string" },
                    "isolated": { "type": "boolean", "default": true },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "autofill_login",
            "description": "在隔离世界中自动填充该窗口已保存的平台账号、密码和实时 2FA 验证码（全程凭据不出本机）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Human Handoff & Window Memory (4) ----------
        json!({
            "name": "request_human_takeover",
            "description": "遇到验证码、扫码登录、手机 2FA 或支付核验时置顶窗口请求人工接管；内置助手会弹出接管卡片暂停等待交还，外部 MCP 可通过 urlContains/textContains 自动等待人工完成后恢复。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "reason"],
                "properties": {
                    "id": { "type": "string" },
                    "reason": { "type": "string", "description": "简短原因，如：需要扫码登录 / Cloudflare 验证" },
                    "instructions": { "type": "string", "description": "给操作员的清晰指引" },
                    "urlContains": { "type": "string", "description": "可选：外部 MCP 模式下自动检测完成的目标 URL 片段" },
                    "textContains": { "type": "string", "description": "可选：外部 MCP 模式下自动检测完成的目标正文片段" },
                    "timeoutSeconds": { "type": "integer", "default": 120 }
                }
            }
        }),
        json!({
            "name": "read_window_memory",
            "description": "读取指定指纹窗口的独立持久记忆（账号人设 persona、标准操作流程 sopPlaybook、结构化 facts 与近期轨迹）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "save_window_memory",
            "description": "保存或更新指定窗口的独立长期记忆（人设、SOP 流程、键值对事实，窗口之间完全隔离）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "persona": { "type": "string" },
                    "sopPlaybook": { "type": "string" },
                    "key": { "type": "string" },
                    "value": { "type": "string" },
                    "deleteKey": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "list_window_memories",
            "description": "列出本机所有已沉淀记忆或 SOP 的窗口摘要。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        // ---------- Batch Automation (2) ----------
        json!({
            "name": "run_rpa_steps",
            "description": "在单次调用内执行多步可编程页面脚本（省 Token 与轮次），支持 open_or_reuse / open_url / wait / wait_for / snapshot / click / fill / select / upload / press / scroll / hover / autofill / screenshot，以及条件分支（if_exists / if_text）、循环（repeat）、跨窗口切换（switch_window）与变量提取（set_var / extract + {{var}}）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "steps"],
                "properties": {
                    "id": { "type": "string" },
                    "draftOnly": { "type": "boolean", "default": false, "description": "开启后物理拦截发布/提交/支付类点击" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": { "type": "string", "enum": ["open_or_reuse", "open_url", "wait", "wait_for", "snapshot", "click", "fill", "input", "select", "upload", "press", "scroll", "hover", "autofill", "screenshot", "set_var", "extract", "if_exists", "if_text", "repeat", "switch_window"] },
                                "url": { "type": "string" },
                                "selector": { "type": "string" },
                                "text": { "type": "string" },
                                "value": { "type": "string" },
                                "files": { "type": "array", "items": { "type": "string" } },
                                "key": { "type": "string" },
                                "state": { "type": "string" },
                                "ms": { "type": "integer" },
                                "pixels": { "type": "integer" },
                                "submit": { "type": "boolean" },
                                "clear": { "type": "boolean" },
                                "purpose": { "type": "string" },
                                "var": { "type": "string" },
                                "expression": { "type": "string" },
                                "windowId": { "type": "string" },
                                "times": { "type": "integer" },
                                "then": { "type": "array", "items": { "type": "object" } },
                                "else": { "type": "array", "items": { "type": "object" } },
                                "steps": { "type": "array", "items": { "type": "object" } }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "batch_dispatch_windows",
            "description": "同时向多个运行中窗口分发操作任务（如统一打开网址、填充文案、快照对比或点击元素），每个窗口独立返回结果。",
            "inputSchema": {
                "type": "object",
                "required": ["tasks"],
                "properties": {
                    "draftOnly": { "type": "boolean", "default": false },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": {
                                "id": { "type": "string" },
                                "url": { "type": "string" },
                                "autofill": { "type": "boolean" },
                                "clickSelector": { "type": "string" },
                                "fillSelector": { "type": "string" },
                                "text": { "type": "string" },
                                "key": { "type": "string" },
                                "snapshot": { "type": "boolean" },
                                "submit": { "type": "boolean" },
                                "purpose": { "type": "string" }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "parse_proxy_text",
            "description": "智能解析 Clash/Mihomo YAML、厂商 curl -U/-x 命令、端口段 (host:42001-42020) 或批量代理文本为结构化代理列表",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string", "description": "原始粘贴文本（支持 Clash YAML、curl 命令、端口段、URI 或 host:port:user:pass）" },
                    "defaultScheme": { "type": "string", "enum": ["socks5", "http", "https"], "description": "无协议前缀时的默认协议，默认 socks5" }
                }
            }
        }),
        json!({
            "name": "translate_page",
            "description": "免扩展原生整页双语/替换翻译（自动通过该窗口绑定代理发出翻译请求，不改 navigator.language / Accept-Language，带本地持久缓存）",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "已打开的窗口 ID" },
                    "targetId": { "type": "string", "description": "可选标签页 targetId" },
                    "targetLang": { "type": "string", "description": "目标语言，如 zh-CN / en / ja / ko（留空用全局默认）" },
                    "displayMode": { "type": "string", "enum": ["bilingual", "replace"], "description": "双语对照 bilingual 或 原位替换 replace" },
                    "engine": { "type": "string", "enum": ["auto", "google", "mymemory", "llm"], "description": "翻译引擎，默认 auto" }
                }
            }
        }),
        json!({
            "name": "restore_page_translation",
            "description": "一键还原 translate_page 对页面注入的双语对照译文或替换文本",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "已打开的窗口 ID" },
                    "targetId": { "type": "string", "description": "可选标签页 targetId" }
                }
            }
        }),
        json!({
            "name": "memory_pool_status",
            "description": "查看内存池自动休眠（Memory Governor）配置、运行中窗口闲置时长、已休眠窗口及估算节省内存",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "hibernate_window",
            "description": "手动休眠指定窗口：自动快照当前打开的 HTTP(S) 标签页并刷新保存 Cookie 后关闭浏览器进程以释放内存",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "要休眠的窗口 ID" }
                }
            }
        }),
        json!({
            "name": "wake_window",
            "description": "一键唤醒已休眠窗口并自动恢复休眠前打开的所有 HTTP(S) 标签页",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "要唤醒的窗口 ID" }
                }
            }
        }),
    ]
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

fn sanitize_profile_list_for_ai(mut value: Value) -> Value {
    if let Some(list) = value.get_mut("list").and_then(Value::as_array_mut) {
        for item in list.iter_mut() {
            let owned = std::mem::take(item);
            *item = sanitize_profile_for_ai(owned);
        }
    }
    value
}

fn find_opened_endpoint(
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

fn normalize_safe_url(raw: &str, local_port: u16) -> io::Result<String> {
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

// ==================== Offline RFC 6238 TOTP (SHA-1) ====================

fn decode_base32_secret(raw: &str) -> Vec<u8> {
    let trimmed = raw.trim();
    let cleaned = if trimmed.to_ascii_lowercase().starts_with("otpauth://") {
        trimmed
            .split_once("secret=")
            .map(|(_, rest)| rest.split('&').next().unwrap_or(""))
            .unwrap_or("")
    } else {
        trimmed
    };
    let mut out = Vec::new();
    let mut bits: u32 = 0;
    let mut val: u32 = 0;
    for ch in cleaned.chars() {
        let up = ch.to_ascii_uppercase();
        let idx = match up {
            'A'..='Z' => (up as u32) - ('A' as u32),
            '2'..='7' => (up as u32) - ('2' as u32) + 26,
            _ => continue,
        };
        val = (val << 5) | idx;
        bits += 5;
        if bits >= 8 {
            out.push(((val >> (bits - 8)) & 0xff) as u8);
            bits -= 8;
        }
    }
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1(key);
        k_block[..20].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = Vec::with_capacity(64 + msg.len());
    let mut opad = Vec::with_capacity(84);
    for &b in &k_block {
        ipad.push(b ^ 0x36);
        opad.push(b ^ 0x5c);
    }
    ipad.extend_from_slice(msg);
    let inner = sha1(&ipad);
    opad.extend_from_slice(&inner);
    sha1(&opad)
}

pub fn compute_totp(secret: &str, unix_secs: u64) -> Option<String> {
    let key = decode_base32_secret(secret);
    if key.is_empty() {
        return None;
    }
    let counter = (unix_secs / 30).to_be_bytes();
    let digest = hmac_sha1(&key, &counter);
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((u32::from(digest[offset] & 0x7f)) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    Some(format!("{:06}", bin % 1_000_000))
}

#[cfg(test)]
mod tests {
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
