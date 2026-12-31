//! One-click external AI Coding Agent MCP & Skill installer + lightweight CLI batch runner.
//!
//! Incorporates MIT-licensed client config format conventions from Moltskin-Browser:
//! - Safe JSON/JSONC comment & trailing-comma tolerant upsert (`claude`, `cursor`, `antigravity`,
//!   `windsurf`, `gemini`, `opencode`, `claude-desktop`)
//! - Safe TOML `[mcp_servers.fingerbox]` section upsert (`codex`)
//! - Automatic `SKILL.md` installation for skill-aware agents
//! - `fingerbox-host --cli <status|windows|open|close|snapshot|run>` batch runner

use crate::mcp_server::Toolset;
use serde_json::{json, Map, Value};
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

const EMBEDDED_SKILL_MD: &str = include_str!("../../SKILL.md");

#[derive(Clone, Copy)]
enum ConfigFormat {
    /// Standard `{ "mcpServers": { "fingerbox": { command, args } } }`
    McpServersJson,
    /// Standard JSON with `type: "stdio"` (`copilot`, `droid`)
    McpServersTypedJson,
    /// Codex / Grok TOML `[mcp_servers.fingerbox]`
    CodexToml,
    /// OpenCode `{ "mcp": { "fingerbox": { type: "local", command: [...] } } }`
    OpenCodeJson,
    /// Amp `{ "amp.mcpServers": { "fingerbox": { command, args } } }`
    AmpJson,
    /// Nested `{ "mcp": { "servers": { "fingerbox": { command, args } } } }` (`openclaw`)
    NestedMcpServersJson,
}

#[derive(Clone)]
struct ClientSpec {
    id: &'static str,
    name: &'static str,
    format: ConfigFormat,
    config_path: PathBuf,
    skill_path: Option<PathBuf>,
    detect_dir: PathBuf,
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        env::var_os("HOME").map(PathBuf::from)
    }
}

fn claude_desktop_config_path(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    }
    #[cfg(windows)]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("Claude/claude_desktop_config.json")
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        home.join(".config/Claude/claude_desktop_config.json")
    }
}

fn all_clients() -> Vec<ClientSpec> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let cd_cfg = claude_desktop_config_path(&home);
    let cd_dir = cd_cfg.parent().unwrap_or(&home).to_path_buf();
    vec![
        ClientSpec {
            id: "claude",
            name: "Claude Code",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".claude.json"),
            skill_path: Some(home.join(".claude/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".claude"),
        },
        ClientSpec {
            id: "codex",
            name: "OpenAI Codex",
            format: ConfigFormat::CodexToml,
            config_path: home.join(".codex/config.toml"),
            skill_path: Some(home.join(".codex/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".codex"),
        },
        ClientSpec {
            id: "cursor",
            name: "Cursor",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".cursor/mcp.json"),
            skill_path: Some(home.join(".cursor/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".cursor"),
        },
        ClientSpec {
            id: "antigravity",
            name: "Antigravity",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".gemini/antigravity/mcp_config.json"),
            skill_path: Some(home.join(".gemini/config/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".gemini"),
        },
        ClientSpec {
            id: "windsurf",
            name: "Windsurf",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".codeium/windsurf/mcp_config.json"),
            skill_path: None,
            detect_dir: home.join(".codeium/windsurf"),
        },
        ClientSpec {
            id: "gemini",
            name: "Gemini CLI",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".gemini/settings.json"),
            skill_path: Some(home.join(".gemini/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".gemini"),
        },
        ClientSpec {
            id: "opencode",
            name: "OpenCode",
            format: ConfigFormat::OpenCodeJson,
            config_path: home.join(".config/opencode/opencode.json"),
            skill_path: None,
            detect_dir: home.join(".config/opencode"),
        },
        ClientSpec {
            id: "claude-desktop",
            name: "Claude Desktop",
            format: ConfigFormat::McpServersJson,
            config_path: cd_cfg,
            skill_path: None,
            detect_dir: cd_dir,
        },
        ClientSpec {
            id: "cline",
            name: "Cline",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".cline/data/settings/cline_mcp_settings.json"),
            skill_path: Some(home.join(".cline/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".cline"),
        },
        ClientSpec {
            id: "roo",
            name: "Roo Code",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".roo/mcp.json"),
            skill_path: Some(home.join(".roo/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".roo"),
        },
        ClientSpec {
            id: "kilo",
            name: "Kilo Code",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".kilocode/mcp.json"),
            skill_path: Some(home.join(".kilocode/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".kilocode"),
        },
        ClientSpec {
            id: "kiro",
            name: "Kiro",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".kiro/settings/mcp.json"),
            skill_path: Some(home.join(".kiro/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".kiro"),
        },
        ClientSpec {
            id: "copilot",
            name: "GitHub Copilot CLI",
            format: ConfigFormat::McpServersTypedJson,
            config_path: home.join(".copilot/mcp-config.json"),
            skill_path: Some(home.join(".copilot/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".copilot"),
        },
        ClientSpec {
            id: "droid",
            name: "Factory Droid",
            format: ConfigFormat::McpServersTypedJson,
            config_path: home.join(".factory/mcp.json"),
            skill_path: Some(home.join(".factory/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".factory"),
        },
        ClientSpec {
            id: "kimi",
            name: "Kimi Code CLI",
            format: ConfigFormat::McpServersJson,
            config_path: home.join(".kimi/mcp.json"),
            skill_path: Some(home.join(".kimi/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".kimi"),
        },
        ClientSpec {
            id: "amp",
            name: "Amp (Sourcegraph)",
            format: ConfigFormat::AmpJson,
            config_path: home.join(".config/amp/settings.json"),
            skill_path: Some(home.join(".config/amp/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".config/amp"),
        },
        ClientSpec {
            id: "openclaw",
            name: "OpenClaw",
            format: ConfigFormat::NestedMcpServersJson,
            config_path: home.join(".openclaw/openclaw.json"),
            skill_path: Some(home.join(".openclaw/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".openclaw"),
        },
        ClientSpec {
            id: "grok",
            name: "Grok Build",
            format: ConfigFormat::CodexToml,
            config_path: home.join(".grok/config.toml"),
            skill_path: Some(home.join(".grok/skills/fingerbox-browser/SKILL.md")),
            detect_dir: home.join(".grok"),
        },
    ]
}

// ==================== JSONC & TOML Helpers ====================

fn strip_jsonc(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escaped = false;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if in_str {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        out.push(ch);
        i += 1;
    }
    // Remove simple trailing commas before } or ]
    let mut cleaned = String::with_capacity(out.len());
    let chars: Vec<char> = out.chars().collect();
    let mut j = 0;
    while j < chars.len() {
        if chars[j] == ',' {
            let mut k = j + 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && (chars[k] == '}' || chars[k] == ']') {
                j += 1;
                continue;
            }
        }
        cleaned.push(chars[j]);
        j += 1;
    }
    cleaned
}

fn load_json_obj(path: &Path) -> Value {
    let Ok(raw) = fs::read_to_string(path) else {
        return json!({});
    };
    if raw.trim().is_empty() {
        return json!({});
    }
    serde_json::from_str::<Value>(&raw)
        .or_else(|_| serde_json::from_str::<Value>(&strip_jsonc(&raw)))
        .unwrap_or_else(|_| json!({}))
}

fn write_text_atomic(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("fb.tmp");
    fs::write(&tmp, content.as_bytes())?;
    fs::rename(&tmp, path)
}

fn inspect_client(spec: &ClientSpec) -> Value {
    let detected = spec.detect_dir.exists() || spec.config_path.exists();
    let mut installed = false;
    let mut toolset = String::new();
    match spec.format {
        ConfigFormat::McpServersJson | ConfigFormat::McpServersTypedJson => {
            if spec.config_path.is_file() {
                let obj = load_json_obj(&spec.config_path);
                if let Some(entry) = obj.pointer("/mcpServers/fingerbox").filter(|v| v.is_object()) {
                    installed = true;
                    toolset = extract_toolset_from_value(&entry["args"]);
                }
            }
        }
        ConfigFormat::AmpJson => {
            if spec.config_path.is_file() {
                let obj = load_json_obj(&spec.config_path);
                if let Some(entry) = obj.get("amp.mcpServers").and_then(|s| s.get("fingerbox")).filter(|v| v.is_object()) {
                    installed = true;
                    toolset = extract_toolset_from_value(&entry["args"]);
                }
            }
        }
        ConfigFormat::NestedMcpServersJson => {
            if spec.config_path.is_file() {
                let obj = load_json_obj(&spec.config_path);
                if let Some(entry) = obj.pointer("/mcp/servers/fingerbox").filter(|v| v.is_object()) {
                    installed = true;
                    toolset = extract_toolset_from_value(&entry["args"]);
                }
            }
        }
        ConfigFormat::OpenCodeJson => {
            if spec.config_path.is_file() {
                let obj = load_json_obj(&spec.config_path);
                if let Some(entry) = obj.pointer("/mcp/fingerbox").filter(|v| v.is_object()) {
                    installed = true;
                    toolset = extract_toolset_from_value(&entry["command"]);
                }
            }
        }
        ConfigFormat::CodexToml => {
            if let Ok(raw) = fs::read_to_string(&spec.config_path) {
                if raw.contains("[mcp_servers.fingerbox]") {
                    installed = true;
                    toolset = if raw.contains("\"--toolset\", \"safe\"") {
                        "safe".into()
                    } else if raw.contains("\"--toolset\", \"core\"") {
                        "core".into()
                    } else {
                        "full".into()
                    };
                }
            }
        }
    }
    let skill_installed = spec
        .skill_path
        .as_ref()
        .is_some_and(|p| p.is_file());
    json!({
        "id": spec.id,
        "name": spec.name,
        "detected": detected,
        "installed": installed,
        "toolset": toolset,
        "skillInstalled": skill_installed,
        "configPath": spec.config_path.to_string_lossy(),
    })
}

fn extract_toolset_from_value(arr: &Value) -> String {
    if let Some(items) = arr.as_array() {
        for pair in items.windows(2) {
            if pair[0].as_str() == Some("--toolset") {
                if let Some(ts) = pair[1].as_str() {
                    return ts.to_owned();
                }
            }
        }
    }
    "full".into()
}

fn upsert_codex_toml(
    existing: &str,
    exe: &str,
    port: u16,
    toolset: Toolset,
    token: Option<&str>,
) -> String {
    let cleaned = remove_codex_toml(existing);
    let escaped_exe = exe.replace('\\', "\\\\").replace('"', "\\\"");
    let mut args = vec![
        "\"--mcp\"".to_owned(),
        "\"--port\"".to_owned(),
        format!("\"{port}\""),
        "\"--toolset\"".to_owned(),
        format!("\"{}\"", toolset.as_str()),
    ];
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("\"--token\"".to_owned());
        args.push(format!("\"{}\"", tok.replace('"', "\\\"")));
    }
    let block = format!(
        "[mcp_servers.fingerbox]\ncommand = \"{escaped_exe}\"\nargs = [{}]\n",
        args.join(", ")
    );
    let trimmed = cleaned.trim_end();
    if trimmed.is_empty() {
        block
    } else {
        format!("{trimmed}\n\n{block}")
    }
}

fn remove_codex_toml(existing: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == "[mcp_servers.fingerbox]" {
            skipping = true;
            continue;
        }
        if skipping && trimmed.starts_with('[') && trimmed.ends_with(']') {
            skipping = false;
        }
        if !skipping {
            out.push(line);
        }
    }
    let joined = out.join("\n").trim().to_owned();
    if joined.is_empty() {
        String::new()
    } else {
        format!("{joined}\n")
    }
}

pub fn detect_clients() -> Value {
    let list: Vec<Value> = all_clients().iter().map(inspect_client).collect();
    json!({ "clients": list })
}

pub fn install_clients(
    client_ids: &[String],
    port: u16,
    toolset: Toolset,
    install_skill: bool,
    token: Option<&str>,
) -> io::Result<Value> {
    let exe = env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .unwrap_or_else(|| "fingerbox-host".into());
    let specs = all_clients();
    let targets: Vec<&ClientSpec> = if client_ids.is_empty() {
        specs
            .iter()
            .filter(|s| s.detect_dir.exists() || s.config_path.exists())
            .collect()
    } else {
        specs
            .iter()
            .filter(|s| client_ids.iter().any(|id| id.eq_ignore_ascii_case(s.id)))
            .collect()
    };

    let mut args = vec![
        "--mcp".to_owned(),
        "--port".to_owned(),
        port.to_string(),
        "--toolset".to_owned(),
        toolset.as_str().to_owned(),
    ];
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--token".to_owned());
        args.push(tok.to_owned());
    }

    let mut results = Vec::new();
    for spec in targets {
        let write_res: io::Result<()> = (|| {
            match spec.format {
                ConfigFormat::McpServersJson | ConfigFormat::McpServersTypedJson => {
                    let mut root = load_json_obj(&spec.config_path);
                    if !root.is_object() {
                        root = json!({});
                    }
                    let obj = root.as_object_mut().unwrap();
                    let servers = obj
                        .entry("mcpServers")
                        .or_insert_with(|| Value::Object(Map::new()));
                    if !servers.is_object() {
                        *servers = Value::Object(Map::new());
                    }
                    let mut entry = json!({
                        "command": exe,
                        "args": args,
                    });
                    if matches!(spec.format, ConfigFormat::McpServersTypedJson) {
                        entry["type"] = json!("stdio");
                    }
                    servers
                        .as_object_mut()
                        .unwrap()
                        .insert("fingerbox".into(), entry);
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
                ConfigFormat::AmpJson => {
                    let mut root = load_json_obj(&spec.config_path);
                    if !root.is_object() {
                        root = json!({});
                    }
                    let obj = root.as_object_mut().unwrap();
                    let servers = obj
                        .entry("amp.mcpServers")
                        .or_insert_with(|| Value::Object(Map::new()));
                    if !servers.is_object() {
                        *servers = Value::Object(Map::new());
                    }
                    servers.as_object_mut().unwrap().insert(
                        "fingerbox".into(),
                        json!({ "command": exe, "args": args }),
                    );
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
                ConfigFormat::NestedMcpServersJson => {
                    let mut root = load_json_obj(&spec.config_path);
                    if !root.is_object() {
                        root = json!({});
                    }
                    let obj = root.as_object_mut().unwrap();
                    let mcp = obj.entry("mcp").or_insert_with(|| Value::Object(Map::new()));
                    if !mcp.is_object() {
                        *mcp = Value::Object(Map::new());
                    }
                    let servers = mcp
                        .as_object_mut()
                        .unwrap()
                        .entry("servers")
                        .or_insert_with(|| Value::Object(Map::new()));
                    if !servers.is_object() {
                        *servers = Value::Object(Map::new());
                    }
                    servers.as_object_mut().unwrap().insert(
                        "fingerbox".into(),
                        json!({ "command": exe, "args": args }),
                    );
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
                ConfigFormat::OpenCodeJson => {
                    let mut root = load_json_obj(&spec.config_path);
                    if !root.is_object() {
                        root = json!({});
                    }
                    let obj = root.as_object_mut().unwrap();
                    let mcp = obj.entry("mcp").or_insert_with(|| Value::Object(Map::new()));
                    if !mcp.is_object() {
                        *mcp = Value::Object(Map::new());
                    }
                    let mut cmd = vec![exe.clone()];
                    cmd.extend(args.clone());
                    mcp.as_object_mut().unwrap().insert(
                        "fingerbox".into(),
                        json!({
                            "type": "local",
                            "command": cmd,
                            "enabled": true,
                        }),
                    );
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
                ConfigFormat::CodexToml => {
                    let existing = fs::read_to_string(&spec.config_path).unwrap_or_default();
                    let next = upsert_codex_toml(&existing, &exe, port, toolset, token);
                    write_text_atomic(&spec.config_path, &next)?;
                }
            }
            if install_skill {
                if let Some(ref sp) = spec.skill_path {
                    write_text_atomic(sp, EMBEDDED_SKILL_MD)?;
                }
            }
            Ok(())
        })();

        match write_res {
            Ok(()) => results.push(json!({
                "id": spec.id,
                "name": spec.name,
                "ok": true,
                "configPath": spec.config_path.to_string_lossy(),
                "toolset": toolset.as_str(),
            })),
            Err(e) => results.push(json!({
                "id": spec.id,
                "name": spec.name,
                "ok": false,
                "error": e.to_string(),
            })),
        }
    }

    Ok(json!({
        "installed": results,
        "clients": detect_clients()["clients"],
    }))
}

pub fn uninstall_client(client_id: &str) -> io::Result<Value> {
    let specs = all_clients();
    let Some(spec) = specs
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(client_id))
    else {
        return Err(io::Error::other(format!("未知的客户端 ID: {client_id}")));
    };
    if spec.config_path.is_file() {
        match spec.format {
            ConfigFormat::McpServersJson | ConfigFormat::McpServersTypedJson => {
                let mut root = load_json_obj(&spec.config_path);
                if let Some(servers) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
                    servers.remove("fingerbox");
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
            }
            ConfigFormat::AmpJson => {
                let mut root = load_json_obj(&spec.config_path);
                if let Some(servers) = root.get_mut("amp.mcpServers").and_then(Value::as_object_mut) {
                    servers.remove("fingerbox");
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
            }
            ConfigFormat::NestedMcpServersJson => {
                let mut root = load_json_obj(&spec.config_path);
                if let Some(servers) = root
                    .pointer_mut("/mcp/servers")
                    .and_then(Value::as_object_mut)
                {
                    servers.remove("fingerbox");
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
            }
            ConfigFormat::OpenCodeJson => {
                let mut root = load_json_obj(&spec.config_path);
                if let Some(mcp) = root.get_mut("mcp").and_then(Value::as_object_mut) {
                    mcp.remove("fingerbox");
                    let pretty = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
                    write_text_atomic(&spec.config_path, &(pretty + "\n"))?;
                }
            }
            ConfigFormat::CodexToml => {
                let existing = fs::read_to_string(&spec.config_path).unwrap_or_default();
                let next = remove_codex_toml(&existing);
                write_text_atomic(&spec.config_path, &next)?;
            }
        }
    }
    if let Some(ref sp) = spec.skill_path {
        if sp.is_file() {
            let _ = fs::remove_file(sp);
        }
    }
    Ok(json!({
        "removed": spec.id,
        "clients": detect_clients()["clients"],
    }))
}

// ==================== Lightweight External CLI Batch Runner ====================

/// Handle `fingerbox-host --cli <subcommand> ...` talking to Local API `127.0.0.1:<port>/mcp`.
pub fn run_cli_subcommand(args: &[String], port: u16) -> io::Result<()> {
    let sub = args.first().map(String::as_str).unwrap_or("help");
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(io::Error::other)?;
    let mcp_url = format!("http://127.0.0.1:{port}/mcp");

    let call_mcp = |tool_name: &str, tool_args: Value| -> io::Result<Value> {
        let resp = client
            .post(&mcp_url)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": tool_name, "arguments": tool_args }
            }))
            .send()
            .map_err(|_| {
                io::Error::other(format!(
                    "无法连接 FingerBox 本地服务 (127.0.0.1:{port})，请先启动并登录桌面客户端。"
                ))
            })?;
        let body: Value = resp.json().map_err(io::Error::other)?;
        if let Some(err) = body.get("error") {
            return Err(io::Error::other(err.to_string()));
        }
        Ok(body["result"].clone())
    };

    match sub {
        "status" => {
            let health: Value = client
                .get(format!("http://127.0.0.1:{port}/health"))
                .send()
                .map_err(io::Error::other)?
                .json()
                .map_err(io::Error::other)?;
            println!("{}", serde_json::to_string_pretty(&health).unwrap_or_default());
        }
        "windows" => {
            let res = call_mcp("list_opened_windows", json!({}))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "open" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli open <windowId>"))?;
            let res = call_mcp("open_window", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "close" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli close <windowId>"))?;
            let res = call_mcp("close_window", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "snapshot" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli snapshot <windowId>"))?;
            let res = call_mcp("snapshot_page", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "tabs" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli tabs <windowId>"))?;
            let res = call_mcp("list_tabs", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "navigate" => {
            let (Some(id), Some(url)) = (args.get(1), args.get(2)) else {
                return Err(io::Error::other("用法: --cli navigate <windowId> <url>"));
            };
            let res = call_mcp("open_or_reuse_tab", json!({ "id": id, "url": url }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "click" => {
            let (Some(id), Some(sel)) = (args.get(1), args.get(2)) else {
                return Err(io::Error::other("用法: --cli click <windowId> <@N|selector>"));
            };
            let res = call_mcp("click_page", json!({ "id": id, "selector": sel }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "fill" => {
            let (Some(id), Some(sel), Some(text)) = (args.get(1), args.get(2), args.get(3)) else {
                return Err(io::Error::other("用法: --cli fill <windowId> <@N|selector> <text>"));
            };
            let res = call_mcp("fill_page", json!({ "id": id, "selector": sel, "text": text }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "upload" => {
            let (Some(id), Some(sel), Some(file)) = (args.get(1), args.get(2), args.get(3)) else {
                return Err(io::Error::other("用法: --cli upload <windowId> <@N|selector> <absPath>"));
            };
            let res = call_mcp("upload_file", json!({ "id": id, "selector": sel, "files": [file] }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "download" => {
            let (Some(id), Some(sel)) = (args.get(1), args.get(2)) else {
                return Err(io::Error::other("用法: --cli download <windowId> <@N|selector>"));
            };
            let res = call_mcp("download_click", json!({ "id": id, "selector": sel }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "autofill" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli autofill <windowId>"))?;
            let res = call_mcp("autofill_login", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "totp" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli totp <windowId>"))?;
            let res = call_mcp("get_totp_code", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "compare" => {
            let ids: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
            if ids.is_empty() {
                return Err(io::Error::other("用法: --cli compare <windowId1> <windowId2> ..."));
            }
            let res = call_mcp("compare_windows_snapshots", json!({ "ids": ids }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "memory" => {
            let id = args.get(1).ok_or_else(|| io::Error::other("用法: --cli memory <windowId>"))?;
            let res = call_mcp("read_window_memory", json!({ "id": id }))?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        "run" => {
            let id = args
                .get(1)
                .ok_or_else(|| io::Error::other("用法: --cli run <windowId> [--draft-only] [--file steps.json] (或 stdin 传入 JSON 步骤数组)"))?;
            let draft_only = args.iter().any(|a| a == "--draft-only");
            let mut file_path: Option<&str> = None;
            for pair in args.windows(2) {
                if pair[0] == "--file" || pair[0] == "-f" {
                    file_path = Some(pair[1].as_str());
                }
            }
            let raw_json = if let Some(fp) = file_path {
                fs::read_to_string(fp)?
            } else {
                let mut buf = String::new();
                io::stdin().read_to_string(&mut buf)?;
                buf
            };
            let steps: Value = serde_json::from_str(&raw_json)
                .map_err(|e| io::Error::other(format!("解析步骤 JSON 失败: {e}")))?;
            let res = call_mcp(
                "run_rpa_steps",
                json!({ "id": id, "steps": steps, "draftOnly": draft_only }),
            )?;
            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        }
        _ => {
            println!(
                "FingerBox CLI 批量控窗工具\n\
                 用法:\n  \
                 fingerbox-host --cli status\n  \
                 fingerbox-host --cli windows\n  \
                 fingerbox-host --cli open <windowId>\n  \
                 fingerbox-host --cli close <windowId>\n  \
                 fingerbox-host --cli snapshot <windowId>\n  \
                 fingerbox-host --cli run <windowId> [--draft-only] [--file steps.json]\n  \
                 fingerbox-host --install-mcp [--clients claude,codex,cursor,antigravity] [--toolset safe|core|full]\n  \
                 fingerbox-host --mcp [--port 54345] [--toolset safe|core|full] [--draft-only]"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_stripping_and_codex_toml_upsert_remove_preserve_other_entries() {
        let jsonc = "{\n  // comment\n  \"mcpServers\": {\n    \"other\": { \"command\": \"foo\", },\n  },\n}\n";
        let parsed: Value = serde_json::from_str(&strip_jsonc(jsonc)).unwrap();
        assert_eq!(parsed["mcpServers"]["other"]["command"], "foo");

        let toml_before = "[mcp_servers.other]\ncommand = \"other\"\n";
        let updated = upsert_codex_toml(toml_before, "/usr/bin/fingerbox-host", 54345, Toolset::Safe, Some("fbx_test123"));
        assert!(updated.contains("[mcp_servers.other]"));
        assert!(updated.contains("[mcp_servers.fingerbox]"));
        assert!(updated.contains("\"--toolset\", \"safe\""));
        assert!(updated.contains("\"--token\", \"fbx_test123\""));

        let removed = remove_codex_toml(&updated);
        assert!(removed.contains("[mcp_servers.other]"));
        assert!(!removed.contains("[mcp_servers.fingerbox]"));
    }

    #[test]
    fn all_18_external_clients_are_registered_uniquely() {
        let clients = all_clients();
        assert_eq!(clients.len(), 18);
        let mut ids: Vec<&str> = clients.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 18);
    }
}
