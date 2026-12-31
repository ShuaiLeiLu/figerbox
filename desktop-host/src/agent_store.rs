//! Local-first persistent storage for the built-in Side Agent and shared window memories:
//! - Provider & safety configuration (`ai-agent/config.json`, Unix `0600` protected)
//! - Per-window isolated long-term memory & SOP playbooks (`ai-agent/memories/<window_id>.json`)
//! - Persisted conversation threads (`ai-agent/threads/<thread_id>.json`)
//! - Daily token usage metering (`ai-agent/usage.json`)

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn store_lock() -> &'static Mutex<()> {
    STORE_LOCK.get_or_init(|| Mutex::new(()))
}

fn agent_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("ai-agent")
}

fn sanitize_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".into()
    } else {
        cleaned.chars().take(96).collect()
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn utc_date_key() -> String {
    // Simple UTC YYYY-MM-DD from Unix epoch without external chrono dependency.
    let days = (now_unix_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn write_json_atomic(path: &Path, val: &impl Serialize, secret: bool) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(val).map_err(io::Error::other)?;
    fs::write(&tmp, &bytes)?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

// ==================== Provider & Agent Config ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEntry {
    pub id: String,
    pub label: String,
    /// `"openai"` (Chat Completions), `"responses"` (OpenAI Responses API), or `"anthropic"` (Claude Messages)
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub active_provider: String,
    pub providers: Vec<ProviderEntry>,
    /// `"auto"` | `"human"` | `"fast"`
    #[serde(default = "default_input_mode")]
    pub input_mode: String,
    #[serde(default = "default_true")]
    pub require_approval: bool,
    #[serde(default)]
    pub draft_only: bool,
    #[serde(default = "default_max_rounds")]
    pub max_tool_rounds: usize,
    #[serde(default = "default_true")]
    pub auto_distill_sop: bool,
    #[serde(default)]
    pub require_mcp_token: bool,
}

fn default_input_mode() -> String {
    "auto".into()
}
fn default_true() -> bool {
    true
}
fn default_max_rounds() -> usize {
    16
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            active_provider: "deepseek".into(),
            providers: vec![
                ProviderEntry {
                    id: "deepseek".into(),
                    label: "DeepSeek".into(),
                    protocol: "openai".into(),
                    base_url: "https://api.deepseek.com/v1".into(),
                    model: "deepseek-chat".into(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "openai".into(),
                    label: "OpenAI".into(),
                    protocol: "openai".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    model: "gpt-4o-mini".into(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "openai_responses".into(),
                    label: "OpenAI Responses API".into(),
                    protocol: "responses".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    model: "gpt-5".into(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "anthropic".into(),
                    label: "Anthropic Claude".into(),
                    protocol: "anthropic".into(),
                    base_url: "https://api.anthropic.com".into(),
                    model: "claude-sonnet-4-20250514".into(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "ollama".into(),
                    label: "Ollama 本地".into(),
                    protocol: "openai".into(),
                    base_url: "http://127.0.0.1:11434/v1".into(),
                    model: "qwen2.5:14b".into(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "custom_openai".into(),
                    label: "自定义 OpenAI 兼容".into(),
                    protocol: "openai".into(),
                    base_url: String::new(),
                    model: String::new(),
                    api_key: String::new(),
                },
                ProviderEntry {
                    id: "custom_anthropic".into(),
                    label: "自定义 Anthropic 兼容".into(),
                    protocol: "anthropic".into(),
                    base_url: String::new(),
                    model: String::new(),
                    api_key: String::new(),
                },
            ],
            input_mode: "auto".into(),
            require_approval: true,
            draft_only: false,
            max_tool_rounds: 16,
            auto_distill_sop: true,
            require_mcp_token: false,
        }
    }
}

pub fn mask_secret(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "***".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}***{tail}")
}

const ENC_PREFIX: &str = "enc:v1:";

fn machine_cipher_key(data_dir: &Path) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"fingerbox-ai-agent-vault-v1:");
    hasher.update(data_dir.to_string_lossy().as_bytes());
    if let Ok(user) = std::env::var("USER").or_else(|_| std::env::var("USERNAME")) {
        hasher.update(b":");
        hasher.update(user.as_bytes());
    }
    if let Ok(host) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        hasher.update(b":");
        hasher.update(host.as_bytes());
    }
    hasher.finalize().into()
}

fn xor_stream(data: &[u8], key: &[u8; 32], nonce: &[u8; 16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u64 = 0;
    let mut offset = 0;
    while offset < data.len() {
        let mut h = Sha256::new();
        h.update(key);
        h.update(nonce);
        h.update(counter.to_be_bytes());
        let block: [u8; 32] = h.finalize().into();
        for &b in block.iter() {
            if offset >= data.len() {
                break;
            }
            out.push(data[offset] ^ b);
            offset += 1;
        }
        counter += 1;
    }
    out
}

fn protect_secret(data_dir: &Path, provider_id: &str, plaintext: &str) -> String {
    let trimmed = plaintext.trim();
    if trimmed.is_empty() || trimmed.starts_with(ENC_PREFIX) || trimmed == "keychain:stored" {
        return trimmed.to_owned();
    }
    // On macOS, store API key in native Keychain when available.
    #[cfg(target_os = "macos")]
    {
        let account = format!("provider:{provider_id}");
        if std::process::Command::new("/usr/bin/security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                "com.fingerbox.ai-agent",
                "-a",
                &account,
                "-w",
                trimmed,
            ])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return "keychain:stored".into();
        }
    }
    let _ = provider_id;
    let mut nonce = [0u8; 16];
    let _ = getrandom::fill(&mut nonce);
    let key = machine_cipher_key(data_dir);
    let cipher = xor_stream(trimmed.as_bytes(), &key, &nonce);
    let mut blob = Vec::with_capacity(16 + cipher.len());
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&cipher);
    format!("{ENC_PREFIX}{}", BASE64.encode(blob))
}

fn unprotect_secret(data_dir: &Path, provider_id: &str, stored: &str) -> String {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    #[cfg(target_os = "macos")]
    if trimmed == "keychain:stored" {
        let account = format!("provider:{provider_id}");
        if let Ok(out) = std::process::Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                "com.fingerbox.ai-agent",
                "-a",
                &account,
                "-w",
            ])
            .output()
        {
            if out.status.success() {
                return String::from_utf8_lossy(&out.stdout).trim().to_owned();
            }
        }
        return String::new();
    }
    let _ = provider_id;
    if let Some(b64) = trimmed.strip_prefix(ENC_PREFIX) {
        if let Ok(blob) = BASE64.decode(b64) {
            if blob.len() > 16 {
                let mut nonce = [0u8; 16];
                nonce.copy_from_slice(&blob[..16]);
                let key = machine_cipher_key(data_dir);
                let plain = xor_stream(&blob[16..], &key, &nonce);
                return String::from_utf8_lossy(&plain).to_string();
            }
        }
        return String::new();
    }
    trimmed.to_owned()
}

pub fn load_config(data_dir: &Path) -> AgentConfig {
    let _g = store_lock().lock().unwrap();
    let path = agent_dir(data_dir).join("config.json");
    let mut cfg = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<AgentConfig>(&b).ok())
        .unwrap_or_default();
    let defaults = AgentConfig::default();
    for preset in defaults.providers {
        if !cfg.providers.iter().any(|p| p.id == preset.id) {
            cfg.providers.push(preset);
        }
    }
    for p in &mut cfg.providers {
        p.api_key = unprotect_secret(data_dir, &p.id, &p.api_key);
    }
    if cfg.max_tool_rounds < 4 || cfg.max_tool_rounds > 32 {
        cfg.max_tool_rounds = 16;
    }
    cfg
}

pub fn public_config_json(cfg: &AgentConfig) -> Value {
    let providers: Vec<Value> = cfg
        .providers
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "label": p.label,
                "protocol": p.protocol,
                "baseUrl": p.base_url,
                "model": p.model,
                "hasApiKey": !p.api_key.trim().is_empty(),
                "apiKeyHint": mask_secret(&p.api_key),
            })
        })
        .collect();
    json!({
        "activeProvider": cfg.active_provider,
        "providers": providers,
        "inputMode": cfg.input_mode,
        "requireApproval": cfg.require_approval,
        "draftOnly": cfg.draft_only,
        "maxToolRounds": cfg.max_tool_rounds,
        "autoDistillSop": cfg.auto_distill_sop,
        "requireMcpToken": cfg.require_mcp_token,
    })
}

pub fn save_config_patch(data_dir: &Path, patch: &Value) -> io::Result<AgentConfig> {
    let mut cfg = load_config(data_dir);
    if let Some(active) = patch["activeProvider"].as_str().filter(|s| !s.trim().is_empty()) {
        cfg.active_provider = active.trim().to_owned();
    }
    if let Some(mode) = patch["inputMode"].as_str() {
        if matches!(mode, "auto" | "human" | "fast") {
            cfg.input_mode = mode.to_owned();
        }
    }
    if let Some(req_app) = patch["requireApproval"].as_bool() {
        cfg.require_approval = req_app;
    }
    if let Some(draft) = patch["draftOnly"].as_bool() {
        cfg.draft_only = draft;
    }
    if let Some(rounds) = patch["maxToolRounds"].as_u64() {
        cfg.max_tool_rounds = (rounds as usize).clamp(4, 32);
    }
    if let Some(sop) = patch["autoDistillSop"].as_bool() {
        cfg.auto_distill_sop = sop;
    }
    if let Some(req_tok) = patch["requireMcpToken"].as_bool() {
        cfg.require_mcp_token = req_tok;
    }
    if let Some(arr) = patch["providers"].as_array() {
        for item in arr {
            let Some(id) = item["id"].as_str().filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            if let Some(existing) = cfg.providers.iter_mut().find(|p| p.id == id) {
                if let Some(label) = item["label"].as_str().filter(|s| !s.trim().is_empty()) {
                    existing.label = label.trim().to_owned();
                }
                if let Some(proto) = item["protocol"].as_str() {
                    if matches!(proto, "openai" | "responses" | "anthropic") {
                        existing.protocol = proto.to_owned();
                    }
                }
                if let Some(url) = item["baseUrl"].as_str() {
                    existing.base_url = url.trim().to_owned();
                }
                if let Some(model) = item["model"].as_str() {
                    existing.model = model.trim().to_owned();
                }
                // Only overwrite API key if explicitly provided (empty string keeps existing unless clearApiKey=true).
                if item["clearApiKey"].as_bool() == Some(true) {
                    existing.api_key.clear();
                } else if let Some(key) = item["apiKey"].as_str() {
                    let k = key.trim();
                    if !k.is_empty() && !k.contains("***") {
                        existing.api_key = k.to_owned();
                    }
                }
            } else {
                cfg.providers.push(ProviderEntry {
                    id: id.trim().to_owned(),
                    label: item["label"].as_str().unwrap_or(id).trim().to_owned(),
                    protocol: match item["protocol"].as_str() {
                        Some("anthropic") => "anthropic".into(),
                        Some("responses") => "responses".into(),
                        _ => "openai".into(),
                    },
                    base_url: item["baseUrl"].as_str().unwrap_or("").trim().to_owned(),
                    model: item["model"].as_str().unwrap_or("").trim().to_owned(),
                    api_key: item["apiKey"].as_str().unwrap_or("").trim().to_owned(),
                });
            }
        }
    }
    // Convenience single-provider patch fields (used when updating active provider directly).
    if let Some(active) = cfg.providers.iter_mut().find(|p| p.id == cfg.active_provider) {
        if let Some(url) = patch["baseUrl"].as_str() {
            active.base_url = url.trim().to_owned();
        }
        if let Some(model) = patch["model"].as_str() {
            active.model = model.trim().to_owned();
        }
        if let Some(proto) = patch["protocol"].as_str() {
            if matches!(proto, "openai" | "responses" | "anthropic") {
                active.protocol = proto.to_owned();
            }
        }
        if patch["clearApiKey"].as_bool() == Some(true) {
            active.api_key.clear();
        } else if let Some(key) = patch["apiKey"].as_str() {
            let k = key.trim();
            if !k.is_empty() && !k.contains("***") {
                active.api_key = k.to_owned();
            }
        }
    }

    let mut disk_cfg = cfg.clone();
    for p in &mut disk_cfg.providers {
        p.api_key = protect_secret(data_dir, &p.id, &p.api_key);
    }
    let _g = store_lock().lock().unwrap();
    write_json_atomic(&agent_dir(data_dir).join("config.json"), &disk_cfg, true)?;
    Ok(cfg)
}

/// Smart paste-import: detect Base URL, API key, protocol, and best matching provider preset
/// from pasted vendor text (ported from Moltskin-Browser `paste_import.py`).
pub fn quick_import_provider(data_dir: &Path, raw_text: &str) -> io::Result<Value> {
    let text = raw_text.trim();
    if text.is_empty() {
        return Err(io::Error::other("请粘贴包含 API Key 或接口地址的文本"));
    }
    let mut base_url = String::new();
    let mut api_key = String::new();
    let mut model = String::new();

    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ',' | ';' | '，' | '。' | '；' | ')' | ']')) {
        let t = token.trim_matches(|c: char| matches!(c, '`' | '(' | '[' | '.' | ','));
        if base_url.is_empty() && (t.starts_with("https://") || t.starts_with("http://")) {
            let mut u = t.trim_end_matches('/').to_owned();
            for suffix in ["/chat/completions", "/responses", "/completions", "/messages", "/models"] {
                if u.to_ascii_lowercase().ends_with(suffix) {
                    u.truncate(u.len() - suffix.len());
                    u = u.trim_end_matches('/').to_owned();
                }
            }
            base_url = u;
        } else if api_key.is_empty()
            && t.len() >= 18
            && (t.starts_with("sk-ant-")
                || t.starts_with("sk-or-v1-")
                || t.starts_with("sk-proj-")
                || t.starts_with("sk-")
                || t.starts_with("AIza")
                || t.starts_with("xai-"))
        {
            api_key = t.to_owned();
        }
    }

    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        if model.is_empty() && (low.contains("model") || low.contains("模型")) {
            if let Some((_, rhs)) = line.split_once(':').or_else(|| line.split_once('=')) {
                let m = rhs.trim().trim_matches('"').trim_matches('\'').trim();
                if !m.is_empty() && m.len() <= 80 && !m.contains(' ') {
                    model = m.to_owned();
                }
            }
        }
        if api_key.is_empty() && (low.contains("api_key") || low.contains("apikey") || low.contains("token") || low.contains("密钥")) {
            if let Some((_, rhs)) = line.split_once(':').or_else(|| line.split_once('=')) {
                let k = rhs.trim().trim_matches('"').trim_matches('\'').trim();
                if k.len() >= 16 && !k.contains(' ') {
                    api_key = k.to_owned();
                }
            }
        }
    }

    let is_local = reqwest::Url::parse(&base_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1"));
    if api_key.is_empty() && !is_local {
        return Err(io::Error::other("未识别到 API Key（形如 sk-... / sk-ant-...），请检查粘贴内容"));
    }

    let host = reqwest::Url::parse(&base_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default();
    let is_responses = text.to_ascii_lowercase().contains("/responses");
    let is_anthropic = api_key.starts_with("sk-ant-")
        || host.contains("anthropic.com")
        || host.contains("claude")
        || base_url.to_ascii_lowercase().contains("/anthropic");

    let provider_id = if host.contains("deepseek.com") {
        "deepseek"
    } else if is_responses {
        "openai_responses"
    } else if host.contains("openai.com") || (base_url.is_empty() && api_key.starts_with("sk-proj-")) {
        "openai"
    } else if host.contains("anthropic.com") || (base_url.is_empty() && api_key.starts_with("sk-ant-")) {
        "anthropic"
    } else if is_local {
        "ollama"
    } else if is_anthropic {
        "custom_anthropic"
    } else {
        "custom_openai"
    };

    let detected_proto = if is_anthropic {
        "anthropic"
    } else if is_responses {
        "responses"
    } else {
        "openai"
    };

    let mut patch = json!({
        "activeProvider": provider_id,
        "protocol": detected_proto,
    });
    if !base_url.is_empty() {
        patch["baseUrl"] = json!(base_url);
    }
    if !api_key.is_empty() {
        patch["apiKey"] = json!(api_key);
    }
    if !model.is_empty() {
        patch["model"] = json!(model);
    }
    let cfg = save_config_patch(data_dir, &patch)?;
    Ok(json!({
        "importedProvider": provider_id,
        "protocol": detected_proto,
        "maskedKey": mask_secret(&api_key),
        "baseUrl": base_url,
        "config": public_config_json(&cfg),
        "usage": usage_summary(data_dir),
    }))
}

/// Concurrently test latency (ms) and reachability across all configured or local providers.
pub fn speedtest_providers(data_dir: &Path) -> Value {
    let cfg = load_config(data_dir);
    let mut handles = Vec::new();
    for prov in cfg.providers {
        if prov.base_url.trim().is_empty() {
            continue;
        }
        let is_local = reqwest::Url::parse(&prov.base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1"));
        if !is_local && prov.api_key.trim().is_empty() {
            continue;
        }
        handles.push(std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let base = prov.base_url.trim().trim_end_matches('/');
            let url = if base.ends_with("/v1") {
                format!("{base}/models")
            } else {
                format!("{base}/v1/models")
            };
            let client = match reqwest::blocking::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(8))
                .build()
            {
                Ok(c) => c,
                Err(e) => {
                    return json!({
                        "id": prov.id,
                        "label": prov.label,
                        "protocol": prov.protocol,
                        "ok": false,
                        "latencyMs": 0,
                        "error": e.to_string(),
                    });
                }
            };
            let mut req = client.get(&url);
            if prov.protocol.eq_ignore_ascii_case("anthropic") {
                req = req
                    .header("x-api-key", prov.api_key.trim())
                    .header("anthropic-version", "2023-06-01");
            } else if !prov.api_key.trim().is_empty() {
                req = req.bearer_auth(prov.api_key.trim());
            }
            match req.send() {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let ms = started.elapsed().as_millis() as u64;
                    json!({
                        "id": prov.id,
                        "label": prov.label,
                        "protocol": prov.protocol,
                        "model": prov.model,
                        "ok": status < 500 && status != 401 && status != 403,
                        "status": status,
                        "latencyMs": ms,
                    })
                }
                Err(e) => json!({
                    "id": prov.id,
                    "label": prov.label,
                    "protocol": prov.protocol,
                    "model": prov.model,
                    "ok": false,
                    "latencyMs": started.elapsed().as_millis() as u64,
                    "error": e.without_url().to_string(),
                }),
            }
        }));
    }
    let mut results = Vec::new();
    for h in handles {
        if let Ok(v) = h.join() {
            results.push(v);
        }
    }
    results.sort_by_key(|v| {
        (
            !v["ok"].as_bool().unwrap_or(false),
            v["latencyMs"].as_u64().unwrap_or(u64::MAX),
        )
    });
    json!({ "results": results })
}

// ==================== Scoped Revocable External MCP Tokens (`fbx_...`) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopedMcpTokenRecord {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub token_hash: String,
    /// `"safe"` | `"core"` | `"full"`
    pub toolset: String,
    #[serde(default)]
    pub draft_only: bool,
    pub created_at: u64,
    #[serde(default)]
    pub revoked: bool,
}

fn tokens_path(data_dir: &Path) -> PathBuf {
    agent_dir(data_dir).join("mcp_tokens.json")
}

fn hash_token(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"fingerbox-mcp-token-v1:");
    h.update(raw.trim().as_bytes());
    let digest: [u8; 32] = h.finalize().into();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn load_tokens(data_dir: &Path) -> Vec<ScopedMcpTokenRecord> {
    let _g = store_lock().lock().unwrap();
    fs::read(tokens_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<ScopedMcpTokenRecord>>(&b).ok())
        .unwrap_or_default()
}

pub fn list_mcp_tokens(data_dir: &Path) -> Value {
    let cfg = load_config(data_dir);
    let tokens: Vec<Value> = load_tokens(data_dir)
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "prefix": t.prefix,
                "toolset": t.toolset,
                "draftOnly": t.draft_only,
                "createdAt": t.created_at,
                "revoked": t.revoked,
            })
        })
        .collect();
    json!({
        "requireMcpToken": cfg.require_mcp_token,
        "tokens": tokens,
    })
}

pub fn create_mcp_token(
    data_dir: &Path,
    name: &str,
    toolset: &str,
    draft_only: bool,
) -> io::Result<Value> {
    let mut rand_bytes = [0u8; 24];
    getrandom::fill(&mut rand_bytes).map_err(io::Error::other)?;
    let hex: String = rand_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let plaintext = format!("fbx_{hex}");
    let prefix: String = plaintext.chars().take(12).collect();
    let ts = match toolset.trim().to_ascii_lowercase().as_str() {
        "safe" => "safe",
        "core" => "core",
        _ => "full",
    };
    let now = now_unix_secs();
    let rec = ScopedMcpTokenRecord {
        id: format!("tok_{now}_{}", &hex[..6]),
        name: if name.trim().is_empty() {
            format!("External Agent ({ts})")
        } else {
            name.trim().chars().take(60).collect()
        },
        prefix: prefix.clone(),
        token_hash: hash_token(&plaintext),
        toolset: ts.to_owned(),
        draft_only,
        created_at: now,
        revoked: false,
    };

    let mut items = load_tokens(data_dir);
    items.insert(0, rec.clone());
    if items.len() > 64 {
        items.truncate(64);
    }
    {
        let _g = store_lock().lock().unwrap();
        write_json_atomic(&tokens_path(data_dir), &items, true)?;
    }

    Ok(json!({
        "token": plaintext,
        "record": {
            "id": rec.id,
            "name": rec.name,
            "prefix": rec.prefix,
            "toolset": rec.toolset,
            "draftOnly": rec.draft_only,
            "createdAt": rec.created_at,
            "revoked": rec.revoked,
        },
        "tokens": list_mcp_tokens(data_dir)["tokens"],
    }))
}

pub fn revoke_mcp_token(data_dir: &Path, token_id: &str) -> io::Result<Value> {
    let mut items = load_tokens(data_dir);
    let mut found = false;
    for item in &mut items {
        if item.id == token_id {
            item.revoked = true;
            found = true;
        }
    }
    if found {
        let _g = store_lock().lock().unwrap();
        write_json_atomic(&tokens_path(data_dir), &items, true)?;
    }
    Ok(json!({
        "revoked": found,
        "tokens": list_mcp_tokens(data_dir)["tokens"],
    }))
}

/// Verify an optional Bearer token for `/mcp`.
/// Returns `Ok(Some((toolset, draft_only)))` when a valid scoped `fbx_` token matches,
/// `Ok(None)` when no token is provided and `requireMcpToken` is false,
/// or `Err(reason)` if token is required or invalid/revoked.
pub fn verify_mcp_bearer_token(
    data_dir: &Path,
    bearer: Option<&str>,
) -> Result<Option<(String, bool)>, String> {
    let cfg = load_config(data_dir);
    let raw = bearer.map(str::trim).filter(|s| !s.is_empty());
    match raw {
        None => {
            if cfg.require_mcp_token {
                Err("已开启外部 MCP 令牌强制校验，请提供有效的 Authorization: Bearer fbx_... 令牌".into())
            } else {
                Ok(None)
            }
        }
        Some(tok) => {
            let hashed = hash_token(tok);
            let items = load_tokens(data_dir);
            if let Some(found) = items.iter().find(|t| t.token_hash == hashed) {
                if found.revoked {
                    return Err(format!("MCP 令牌 {} 已被吊销", found.prefix));
                }
                return Ok(Some((found.toolset.clone(), found.draft_only)));
            }
            Err("无效的外部 MCP 令牌（未找到匹配的 fbx_ 令牌）".into())
        }
    }
}

/// Fetch live available models from the active (or specified) provider's `/models` endpoint.
pub fn fetch_provider_models(data_dir: &Path, override_base: Option<&str>, override_key: Option<&str>, override_proto: Option<&str>) -> io::Result<Value> {
    let cfg = load_config(data_dir);
    let active = active_provider(&cfg)
        .ok_or_else(|| io::Error::other("未找到模型服务商配置"))?;
    let base = override_base
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(active.base_url.as_str())
        .trim_end_matches('/');
    let key = override_key
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("***"))
        .unwrap_or(active.api_key.as_str());
    let proto = override_proto
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(active.protocol.as_str());
    if base.is_empty() {
        return Err(io::Error::other("请先填写 Base URL"));
    }

    let url = if proto.eq_ignore_ascii_case("anthropic") {
        if base.ends_with("/v1") {
            format!("{base}/models")
        } else {
            format!("{base}/v1/models")
        }
    } else if base.ends_with("/v1") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    };

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(io::Error::other)?;
    let mut req = client.get(&url);
    if proto.eq_ignore_ascii_case("anthropic") {
        req = req
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01");
    } else if !key.is_empty() {
        req = req.bearer_auth(key);
    }
    let resp = req.send().map_err(|e| io::Error::other(e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().unwrap_or_default();
        return Err(io::Error::other(format!(
            "拉取模型列表失败 (HTTP {}): {}",
            status.as_u16(),
            body.chars().take(160).collect::<String>()
        )));
    }
    let body: Value = resp.json().map_err(io::Error::other)?;
    let mut models: Vec<String> = body["data"]
        .as_array()
        .or_else(|| body["models"].as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    m["id"]
                        .as_str()
                        .or_else(|| m["name"].as_str())
                        .or_else(|| m.as_str())
                        .map(str::to_owned)
                })
                .take(80)
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    Ok(json!({
        "ok": true,
        "count": models.len(),
        "models": models,
    }))
}

pub fn active_provider(cfg: &AgentConfig) -> Option<&ProviderEntry> {
    cfg.providers
        .iter()
        .find(|p| p.id == cfg.active_provider)
        .or_else(|| cfg.providers.first())
}

// ==================== Per-Window Memory & SOP ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowMemory {
    pub window_id: String,
    #[serde(default)]
    pub persona: String,
    #[serde(default)]
    pub sop_playbook: String,
    #[serde(default)]
    pub facts: BTreeMap<String, String>,
    #[serde(default)]
    pub recent_actions: Vec<String>,
    #[serde(default)]
    pub last_url: String,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub sop_updated_at: u64,
    #[serde(default)]
    pub sop_runs_since: u32,
}

fn memory_path(data_dir: &Path, window_id: &str) -> PathBuf {
    agent_dir(data_dir)
        .join("memories")
        .join(format!("{}.json", sanitize_id(window_id)))
}

pub fn read_window_memory(data_dir: &Path, window_id: &str) -> WindowMemory {
    let _g = store_lock().lock().unwrap();
    let path = memory_path(data_dir, window_id);
    fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<WindowMemory>(&b).ok())
        .unwrap_or_else(|| WindowMemory {
            window_id: window_id.to_owned(),
            ..Default::default()
        })
}

pub fn save_window_memory_patch(
    data_dir: &Path,
    window_id: &str,
    persona: Option<&str>,
    sop_playbook: Option<&str>,
    fact_key: Option<&str>,
    fact_value: Option<&str>,
    delete_fact_key: Option<&str>,
    last_url: Option<&str>,
    append_action: Option<&str>,
) -> io::Result<WindowMemory> {
    let mut mem = read_window_memory(data_dir, window_id);
    mem.window_id = window_id.to_owned();
    if let Some(p) = persona {
        mem.persona = p.trim().chars().take(1200).collect();
    }
    if let Some(s) = sop_playbook {
        mem.sop_playbook = s.trim().chars().take(2000).collect();
        mem.sop_updated_at = now_unix_secs();
        mem.sop_runs_since = 0;
    }
    if let Some(k) = fact_key.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(v) = fact_value {
            let clean_v: String = v.trim().chars().take(400).collect();
            if clean_v.is_empty() {
                mem.facts.remove(k);
            } else {
                mem.facts.insert(k.chars().take(80).collect(), clean_v);
                while mem.facts.len() > 32 {
                    if let Some(first_key) = mem.facts.keys().next().cloned() {
                        mem.facts.remove(&first_key);
                    } else {
                        break;
                    }
                }
            }
        }
    }
    if let Some(dk) = delete_fact_key.map(str::trim).filter(|s| !s.is_empty()) {
        mem.facts.remove(dk);
    }
    if let Some(u) = last_url.map(str::trim).filter(|s| !s.is_empty()) {
        mem.last_url = u.chars().take(300).collect();
    }
    if let Some(act) = append_action.map(str::trim).filter(|s| !s.is_empty()) {
        mem.recent_actions.push(act.chars().take(180).collect());
        if mem.recent_actions.len() > 16 {
            let drain = mem.recent_actions.len() - 16;
            mem.recent_actions.drain(0..drain);
        }
    }
    mem.updated_at = now_unix_secs();
    let _g = store_lock().lock().unwrap();
    write_json_atomic(&memory_path(data_dir, window_id), &mem, false)?;
    Ok(mem)
}

pub fn bump_window_sop_runs(data_dir: &Path, window_id: &str) -> io::Result<WindowMemory> {
    let mut mem = read_window_memory(data_dir, window_id);
    mem.window_id = window_id.to_owned();
    mem.sop_runs_since = mem.sop_runs_since.saturating_add(1);
    mem.updated_at = now_unix_secs();
    let _g = store_lock().lock().unwrap();
    write_json_atomic(&memory_path(data_dir, window_id), &mem, false)?;
    Ok(mem)
}

pub fn clear_window_memory(data_dir: &Path, window_id: &str) -> io::Result<bool> {
    let _g = store_lock().lock().unwrap();
    let path = memory_path(data_dir, window_id);
    if path.exists() {
        fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn list_window_memories(data_dir: &Path) -> Vec<WindowMemory> {
    let _g = store_lock().lock().unwrap();
    let dir = agent_dir(data_dir).join("memories");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok(mem) = serde_json::from_slice::<WindowMemory>(&bytes) {
                    out.push(mem);
                }
            }
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

// ==================== Conversation Threads ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentThread {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub window_ids: Vec<String>,
    pub created_at: u64,
    pub updated_at: u64,
    /// UI-rendered message bubbles (user / assistant / tool / system notices)
    #[serde(default)]
    pub display_messages: Vec<Value>,
    /// Canonical OpenAI-style conversation turns (excluding ephemeral system prompt at index 0)
    #[serde(default)]
    pub llm_messages: Vec<Value>,
    #[serde(default)]
    pub total_tokens: u64,
}

fn thread_path(data_dir: &Path, thread_id: &str) -> PathBuf {
    agent_dir(data_dir)
        .join("threads")
        .join(format!("{}.json", sanitize_id(thread_id)))
}

pub fn load_thread(data_dir: &Path, thread_id: &str) -> Option<AgentThread> {
    let _g = store_lock().lock().unwrap();
    let bytes = fs::read(thread_path(data_dir, thread_id)).ok()?;
    serde_json::from_slice::<AgentThread>(&bytes).ok()
}

pub fn save_thread(data_dir: &Path, thread: &AgentThread) -> io::Result<()> {
    let _g = store_lock().lock().unwrap();
    write_json_atomic(&thread_path(data_dir, &thread.id), thread, false)
}

pub fn delete_thread(data_dir: &Path, thread_id: &str) -> io::Result<bool> {
    let _g = store_lock().lock().unwrap();
    let path = thread_path(data_dir, thread_id);
    if path.exists() {
        fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn list_threads(data_dir: &Path) -> Vec<Value> {
    let _g = store_lock().lock().unwrap();
    let dir = agent_dir(data_dir).join("threads");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut rows: Vec<(u64, Value)> = Vec::new();
    for entry in entries.flatten() {
        if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok(t) = serde_json::from_slice::<AgentThread>(&bytes) {
                    rows.push((
                        t.updated_at,
                        json!({
                            "id": t.id,
                            "title": t.title,
                            "windowIds": t.window_ids,
                            "createdAt": t.created_at,
                            "updatedAt": t.updated_at,
                            "messageCount": t.display_messages.len(),
                            "totalTokens": t.total_tokens,
                        }),
                    ));
                }
            }
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    rows.into_iter().take(60).map(|(_, v)| v).collect()
}

// ==================== Daily Token Usage Metering ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub calls: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStore {
    pub by_date: BTreeMap<String, DailyUsage>,
}

pub fn record_token_usage(data_dir: &Path, prompt_tokens: u64, completion_tokens: u64) {
    let _g = store_lock().lock().unwrap();
    let path = agent_dir(data_dir).join("usage.json");
    let mut store = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<UsageStore>(&b).ok())
        .unwrap_or_default();
    let key = utc_date_key();
    let entry = store.by_date.entry(key).or_default();
    entry.prompt_tokens = entry.prompt_tokens.saturating_add(prompt_tokens);
    entry.completion_tokens = entry.completion_tokens.saturating_add(completion_tokens);
    entry.total_tokens = entry
        .total_tokens
        .saturating_add(prompt_tokens.saturating_add(completion_tokens));
    entry.calls = entry.calls.saturating_add(1);
    while store.by_date.len() > 30 {
        if let Some(oldest) = store.by_date.keys().next().cloned() {
            store.by_date.remove(&oldest);
        } else {
            break;
        }
    }
    let _ = write_json_atomic(&path, &store, false);
}

pub fn usage_summary(data_dir: &Path) -> Value {
    let _g = store_lock().lock().unwrap();
    let path = agent_dir(data_dir).join("usage.json");
    let store = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<UsageStore>(&b).ok())
        .unwrap_or_default();
    let today = utc_date_key();
    let today_usage = store.by_date.get(&today).cloned().unwrap_or_default();
    let mut total_30d: u64 = 0;
    let mut calls_30d: u64 = 0;
    for u in store.by_date.values() {
        total_30d = total_30d.saturating_add(u.total_tokens);
        calls_30d = calls_30d.saturating_add(u.calls);
    }
    json!({
        "todayDate": today,
        "today": today_usage,
        "total30d": total_30d,
        "calls30d": calls_30d,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_is_encrypted_at_rest_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let saved = save_config_patch(
            dir.path(),
            &json!({
                "activeProvider": "deepseek",
                "apiKey": "sk-super-secret-test-key-987654321",
                "draftOnly": true,
                "inputMode": "auto",
            }),
        )
        .unwrap();
        assert_eq!(
            active_provider(&saved).unwrap().api_key,
            "sk-super-secret-test-key-987654321"
        );
        // Raw file on disk must never contain plaintext API key
        let raw = fs::read_to_string(dir.path().join("ai-agent").join("config.json")).unwrap();
        assert!(!raw.contains("sk-super-secret-test-key-987654321"));
        // Reloading decrypts transparently
        let reloaded = load_config(dir.path());
        assert_eq!(
            active_provider(&reloaded).unwrap().api_key,
            "sk-super-secret-test-key-987654321"
        );
        assert!(reloaded.draft_only);
        // Public config masks key
        let pub_json = public_config_json(&reloaded);
        assert!(!pub_json.to_string().contains("sk-super-secret-test-key-987654321"));
    }

    #[test]
    fn smart_paste_import_detects_anthropic_and_openai_providers() {
        let dir = tempfile::tempdir().unwrap();
        let res = quick_import_provider(
            dir.path(),
            "Base URL: https://api.anthropic.com/v1/messages\nAPI Key: sk-ant-api03-abcdefghijklmnop123456\nmodel: claude-sonnet-4-20250514",
        )
        .unwrap();
        assert_eq!(res["importedProvider"], "anthropic");
        assert_eq!(res["protocol"], "anthropic");
        let cfg = load_config(dir.path());
        let active = active_provider(&cfg).unwrap();
        assert_eq!(active.model, "claude-sonnet-4-20250514");
        assert_eq!(active.api_key, "sk-ant-api03-abcdefghijklmnop123456");

        let res2 = quick_import_provider(
            dir.path(),
            "https://api.deepseek.com/v1/chat/completions sk-deepseek1234567890abcdef",
        )
        .unwrap();
        assert_eq!(res2["importedProvider"], "deepseek");
        assert_eq!(res2["protocol"], "openai");
    }

    #[test]
    fn window_memory_threads_and_usage_persist_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let mem = save_window_memory_patch(
            dir.path(),
            "win_01",
            Some("美区数码博主"),
            Some("常用入口：https://x.com/compose/post\n标准步骤：1. 填文案 -> 2. 存草稿"),
            Some("常用标签"),
            Some("#ai #tech"),
            None,
            Some("https://x.com/home"),
            Some("抓取页面快照"),
        )
        .unwrap();
        assert_eq!(mem.persona, "美区数码博主");
        assert_eq!(mem.facts.get("常用标签").map(String::as_str), Some("#ai #tech"));
        assert_eq!(list_window_memories(dir.path()).len(), 1);

        record_token_usage(dir.path(), 1200, 350);
        let usage = usage_summary(dir.path());
        assert_eq!(usage["today"]["totalTokens"], json!(1550));
        assert_eq!(usage["today"]["calls"], json!(1));
    }

    #[test]
    fn scoped_mcp_tokens_enforce_restrictions_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let created = create_mcp_token(dir.path(), "Claude Safe", "safe", true).unwrap();
        let raw_tok = created["token"].as_str().unwrap().to_owned();
        let tok_id = created["record"]["id"].as_str().unwrap().to_owned();
        assert!(raw_tok.starts_with("fbx_"));

        let verified = verify_mcp_bearer_token(dir.path(), Some(&raw_tok))
            .unwrap()
            .unwrap();
        assert_eq!(verified, ("safe".to_owned(), true));

        // Require token mode rejects missing token
        let _ = save_config_patch(dir.path(), &json!({ "requireMcpToken": true })).unwrap();
        assert!(verify_mcp_bearer_token(dir.path(), None).is_err());

        // Revocation blocks previously valid token
        let _ = revoke_mcp_token(dir.path(), &tok_id).unwrap();
        assert!(verify_mcp_bearer_token(dir.path(), Some(&raw_tok)).is_err());
    }
}
