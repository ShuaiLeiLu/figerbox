//! Built-in Side Agent orchestrator running natively inside `desktop-host`:
//! - Dual-protocol real-time SSE streaming (OpenAI Chat Completions & Anthropic Messages)
//! - Transient HTTP 429/5xx retry backoff
//! - Scoped system prompt with per-window Persona, SOP Playbook, and Facts injection
//! - Interactive Approval Gate (semantic publish/payment detection + draftOnly guard)
//! - Interactive Human Takeover Gate (`request_human_takeover` pauses & focuses window until resumed)
//! - Persisted conversation threads & daily token usage metering
//! - Post-turn non-blocking per-window SOP auto-distiller (reused from Moltskin-Browser MIT)

use crate::{
    agent_skills,
    agent_store::{self, AgentConfig, AgentThread, ProviderEntry},
    cdp_client, humanize,
    mcp_server::{self, Toolset},
    native_windows, Host, Request as HostRequest,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self, BufRead, BufReader},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::Duration,
};

const SOP_MIN_STEPS: usize = 3;
const SOP_COOLDOWN_SECS: u64 = 6 * 3600;
const SOP_COOLDOWN_RUNS: u32 = 5;

const SOP_DISTILL_SYSTEM_PROMPT: &str = "你是浏览器自动化标准作业流程（SOP）提炼器。\n\
请根据该指纹浏览器窗口刚刚成功执行的操作轨迹（以及已有旧 SOP，若有），提炼一份供后续 AI 复用的精简「标准操作流程 SOP」。\n\n\
严格要求：\n\
1. 纯中文纯文本输出，控制在 3～5 行以内（总长不超过 380 字），禁止任何 Emoji、禁止 Markdown 标题（#）与代码块（```）。\n\
2. 只保留可复用的流程骨架，按如下结构组织：\n\
常用入口：<核心后台/功能页 URL>\n\
标准步骤：1. <动作与目标> -> 2. <动作与目标> -> 3. <动作与目标>\n\
元素与注意：<有效选择器特征、前置点击要求或避坑提示>\n\
3. 严禁记录账号密码、验证码、Token，也不要抄录某一次具体的贴文正文；若已有旧 SOP 中包含其他有效高频流程，请合并保留（最多保留 2 套核心流程）。\n\
4. 若操作轨迹仅是无意义的随意浏览且不构成可复用流程，仅输出四个字母：SKIP";

#[derive(Debug, Clone)]
struct GateDecision {
    approved: bool,
    note: String,
}

struct PendingGate {
    gate_id: String,
    decision: Option<GateDecision>,
}

struct RunState {
    cancelled: AtomicBool,
    done: AtomicBool,
    events: Mutex<Vec<Value>>,
    gate: Mutex<Option<PendingGate>>,
    gate_cv: Condvar,
}

impl RunState {
    fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            done: AtomicBool::new(false),
            events: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
            gate_cv: Condvar::new(),
        }
    }

    fn emit(&self, ev: Value) {
        self.events.lock().unwrap().push(ev);
    }

    fn wait_for_gate(&self, gate_id: &str) -> GateDecision {
        let mut guard = self.gate.lock().unwrap();
        *guard = Some(PendingGate {
            gate_id: gate_id.to_owned(),
            decision: None,
        });
        loop {
            if self.cancelled.load(Ordering::Relaxed) {
                *guard = None;
                return GateDecision {
                    approved: false,
                    note: "任务已被用户中断".into(),
                };
            }
            if let Some(ref g) = *guard {
                if let Some(dec) = g.decision.clone() {
                    *guard = None;
                    return dec;
                }
            }
            let (next_guard, _) = self
                .gate_cv
                .wait_timeout(guard, Duration::from_millis(250))
                .unwrap();
            guard = next_guard;
        }
    }

    fn resolve_gate(&self, gate_id: &str, approved: bool, note: String) -> bool {
        let mut guard = self.gate.lock().unwrap();
        if let Some(ref mut g) = *guard {
            if g.gate_id == gate_id || gate_id.is_empty() {
                g.decision = Some(GateDecision { approved, note });
                self.gate_cv.notify_all();
                return true;
            }
        }
        false
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.gate_cv.notify_all();
    }
}

pub struct AgentRuntime {
    runs: Mutex<HashMap<String, Arc<RunState>>>,
    seq: AtomicU64,
}

impl Default for AgentRuntime {
    fn default() -> Self {
        Self {
            runs: Mutex::new(HashMap::new()),
            seq: AtomicU64::new(1),
        }
    }
}

impl AgentRuntime {
    fn next_id(&self, prefix: &str) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}_{}_{}", agent_store::now_unix_secs(), n)
    }

    pub fn start_turn(
        &self,
        host: &Arc<Host>,
        session: &str,
        cache_dir: &str,
        params: &Value,
    ) -> io::Result<Value> {
        let prompt = params["prompt"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| io::Error::other("请输入指令内容"))?
            .to_owned();

        let cfg = agent_store::load_config(&host.data_dir);
        let provider = agent_store::active_provider(&cfg)
            .cloned()
            .ok_or_else(|| io::Error::other("未找到可用的模型服务商配置"))?;
        if provider.base_url.trim().is_empty() || provider.model.trim().is_empty() {
            return Err(io::Error::other("请先在 AI 助手设置中填写模型接口地址与模型名称"));
        }
        let is_local = is_local_url(&provider.base_url);
        if !is_local && provider.api_key.trim().is_empty() {
            return Err(io::Error::other(format!(
                "请先为 {} 配置 API Key（或切换为本地 Ollama）",
                provider.label
            )));
        }

        let window_ids: Vec<String> = params["windowIds"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let thread_id = params["threadId"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.next_id("thr"));

        let run_id = self.next_id("run");
        let run = Arc::new(RunState::new());
        {
            let mut map = self.runs.lock().unwrap();
            // Prune finished runs if map grows large.
            if map.len() > 24 {
                map.retain(|_, r| !r.done.load(Ordering::Relaxed));
            }
            map.insert(run_id.clone(), run.clone());
        }

        let host_c = host.clone();
        let session_c = session.to_owned();
        let cache_c = cache_dir.to_owned();
        let tid_c = thread_id.clone();
        let run_c = run.clone();

        thread::Builder::new()
            .name(format!("side-agent-{run_id}"))
            .spawn(move || {
                execute_turn_loop(
                    host_c,
                    session_c,
                    cache_c,
                    tid_c,
                    prompt,
                    window_ids,
                    cfg,
                    provider,
                    run_c.clone(),
                );
                run_c.done.store(true, Ordering::Release);
            })
            .map_err(|e| io::Error::other(format!("无法启动 AI 助手线程: {e}")))?;

        Ok(json!({
            "runId": run_id,
            "threadId": thread_id,
        }))
    }

    pub fn poll_run(&self, run_id: &str, cursor: usize) -> io::Result<Value> {
        let map = self.runs.lock().unwrap();
        let Some(run) = map.get(run_id) else {
            return Err(io::Error::other("未找到指定的执行会话"));
        };
        let events_guard = run.events.lock().unwrap();
        let total = events_guard.len();
        let start = cursor.min(total);
        let slice: Vec<Value> = events_guard[start..].to_vec();
        let done = run.done.load(Ordering::Acquire);
        Ok(json!({
            "runId": run_id,
            "cursor": total,
            "done": done,
            "events": slice,
        }))
    }

    pub fn respond_gate(&self, run_id: &str, gate_id: &str, approved: bool, note: &str) -> Value {
        let map = self.runs.lock().unwrap();
        let ok = map
            .get(run_id)
            .is_some_and(|r| r.resolve_gate(gate_id, approved, note.to_owned()));
        json!({ "ok": ok })
    }

    pub fn stop_run(&self, run_id: &str) -> Value {
        let map = self.runs.lock().unwrap();
        if let Some(run) = map.get(run_id) {
            run.cancel();
            return json!({ "stopped": true });
        }
        json!({ "stopped": false })
    }

    /// Capture a fast live JPEG viewport preview of an opened browser window for Side Agent interactive Live View.
    pub fn capture_preview(
        &self,
        host: &Host,
        session: &str,
        window_id: &str,
    ) -> io::Result<Value> {
        let endpoints = native_windows::opened_cdp_endpoints(host, session);
        let ep = endpoints
            .get(window_id)
            .cloned()
            .ok_or_else(|| io::Error::other("目标窗口未打开"))?;
        if ep.http.is_empty() {
            return Err(io::Error::other("窗口调试端口尚未就绪"));
        }
        let page = cdp_client::first_page(&ep.http)?.unwrap_or(Value::Null);
        let b64 = cdp_client::capture_screenshot(&ep.http, "jpeg", 58)?;
        let vp_val = cdp_client::eval_isolated_on_page(
            &ep.http,
            "fingerbox_agent",
            "({ w: window.innerWidth || 1280, h: window.innerHeight || 800 })",
        )
        .ok()
        .and_then(|v| v.pointer("/result/value").cloned())
        .unwrap_or_else(|| json!({ "w": 1280, "h": 800 }));
        let vw = vp_val["w"].as_f64().unwrap_or(1280.0);
        let vh = vp_val["h"].as_f64().unwrap_or(800.0);
        let cursor = humanize::last_cursor_for_window(window_id).map(|c| {
            json!({
                "x": c.x,
                "y": c.y,
                "normX": (c.x / vw.max(1.0)).clamp(0.0, 1.0),
                "normY": (c.y / vh.max(1.0)).clamp(0.0, 1.0),
                "updatedMs": c.updated_ms,
            })
        });
        Ok(json!({
            "windowId": window_id,
            "seq": ep.seq,
            "url": page["url"].as_str().unwrap_or(""),
            "title": page["title"].as_str().unwrap_or(""),
            "viewportWidth": vw.round() as i64,
            "viewportHeight": vh.round() as i64,
            "cursor": cursor,
            "imageDataUrl": format!("data:image/jpeg;base64,{b64}"),
        }))
    }
}

// ==================== Orchestrator Execution Loop ====================

fn is_local_url(raw: &str) -> bool {
    reqwest::Url::parse(raw.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1"))
}

fn build_system_prompt(host: &Host, window_ids: &[String], cfg: &AgentConfig) -> String {
    let mut lines = vec![
        "你是 FingerBox 内置 AI 控窗助手（Side Agent），通过原生 Rust MCP 工具安全管理隔离指纹窗口并控制网页。".to_owned(),
        format!(
            "当前默认输入模式：mode=\"{}\"（auto=社媒/支付/登录页自动启用拟人轨迹与击键，普通页面极速直达）。",
            cfg.input_mode
        ),
        "核心工作规范：".to_owned(),
        "1. 操作网页前优先调用 snapshot_page 获取结构化 @1/@2 元素引用（穿透 Shadow DOM/iframe 并自动暴露隐藏上传框）；后续点击/输入/上传直接传 @1 等短引用，节省 Token。仅在需要视觉核验时调用 screenshot_page。".to_owned(),
        "2. 打开网址优先使用 open_or_reuse_tab 避免重复标签；多步固定操作可合并进 run_rpa_steps 一次执行。".to_owned(),
        "3. 密码与 2FA 密钥全程不出本机，需要登录时直接调用 autofill_login 或 get_totp_code，绝不向用户索要明文密码。".to_owned(),
        "4. 遇到验证码、扫码登录、手机 2FA 或人工核验时，立即调用 request_human_takeover 置顶窗口并暂停等待用户完成后交还。".to_owned(),
        "5. 请用简洁清晰的中文汇报关键步骤与结果。".to_owned(),
    ];

    if cfg.draft_only {
        lines.push(
            "【草稿保护锁已开启】严禁触发发布、发帖、提交订单、支付或删除类不可逆点击；请填写内容并保存草稿后截图向用户汇报。"
                .to_owned(),
        );
    }

    if window_ids.is_empty() {
        lines.push("当前未手动绑定窗口，请先调用 list_opened_windows 或 list_windows 确认目标窗口 ID。".to_owned());
    } else if window_ids.len() == 1 {
        lines.push(format!(
            "当前用户绑定的目标窗口 ID 为 \"{}\"；若用户提到“当前窗口/当前页面”，直接使用此 ID。",
            window_ids[0]
        ));
    } else {
        lines.push(format!(
            "当前用户同时绑定了 {} 个目标窗口 ID：{}；批量操作时优先使用 batch_dispatch_windows 并行分发。",
            window_ids.len(),
            window_ids.join(", ")
        ));
    }

    // Inject isolated per-window memory (Persona + SOP + Facts) for bound windows.
    for wid in window_ids.iter().take(4) {
        let mem = agent_store::read_window_memory(&host.data_dir, wid);
        let mut ctx_parts = Vec::new();
        if !mem.persona.is_empty() {
            ctx_parts.push(format!("账号人设：{}", mem.persona));
        }
        if !mem.sop_playbook.is_empty() {
            ctx_parts.push(format!("已沉淀标准流程 SOP：\n{}", mem.sop_playbook));
        }
        if !mem.facts.is_empty() {
            let facts_str: Vec<String> = mem
                .facts
                .iter()
                .take(12)
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            ctx_parts.push(format!("记忆要点：{}", facts_str.join("；")));
        }
        if !ctx_parts.is_empty() {
            lines.push(format!(
                "\n[窗口 {wid} 专属长期记忆]\n{}",
                ctx_parts.join("\n")
            ));
        }
    }

    let skill_catalog = agent_skills::enabled_catalog_prompt(&host.data_dir);
    if !skill_catalog.is_empty() {
        lines.push(skill_catalog);
    }

    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
fn execute_turn_loop(
    host: Arc<Host>,
    session: String,
    cache_dir: String,
    thread_id: String,
    prompt: String,
    window_ids: Vec<String>,
    cfg: AgentConfig,
    provider: ProviderEntry,
    run: Arc<RunState>,
) {
    let now = agent_store::now_unix_secs();
    let mut thread_doc = agent_store::load_thread(&host.data_dir, &thread_id).unwrap_or_else(|| {
        let title: String = prompt.chars().take(36).collect();
        AgentThread {
            id: thread_id.clone(),
            title: if title.is_empty() { "新对话".into() } else { title },
            window_ids: window_ids.clone(),
            created_at: now,
            updated_at: now,
            display_messages: Vec::new(),
            llm_messages: Vec::new(),
            total_tokens: 0,
        }
    });
    if !window_ids.is_empty() {
        thread_doc.window_ids = window_ids.clone();
    }
    run.emit(json!({
        "type": "thread",
        "threadId": thread_doc.id,
        "title": thread_doc.title,
    }));

    let user_msg_id = format!("u-{now}");
    thread_doc.display_messages.push(json!({
        "id": user_msg_id,
        "role": "user",
        "content": prompt,
    }));

    // If user starts message with `$skill-name`, preload the enabled local SKILL.md directly into the turn!
    let effective_user_prompt = if let Some(skill_name) = agent_skills::extract_explicit_skill_name(&prompt) {
        match agent_skills::load_enabled_skill(&host.data_dir, &skill_name) {
            Ok(skill_doc) => format!(
                "[已显式启用本地技能 ${skill_name}]\n{}\n\n[用户指令]\n{prompt}",
                skill_doc["content"].as_str().unwrap_or("")
            ),
            Err(_) => prompt.clone(),
        }
    } else {
        prompt.clone()
    };

    thread_doc.llm_messages.push(json!({
        "role": "user",
        "content": effective_user_prompt,
    }));
    thread_doc.updated_at = now;
    let _ = agent_store::save_thread(&host.data_dir, &thread_doc);

    let system_prompt = build_system_prompt(&host, &thread_doc.window_ids, &cfg);
    let tools_value = mcp_server::tool_definitions_for(Toolset::Full);
    let tools_arr = tools_value.as_array().cloned().unwrap_or_default();
    let is_cloud = !is_local_url(&provider.base_url);

    let http_client = match reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(180))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            run.emit(json!({ "type": "error", "message": format!("创建 HTTP 客户端失败: {e}") }));
            return;
        }
    };

    let mut sop_traces: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut gate_seq: u64 = 1;

    for step in 0..cfg.max_tool_rounds {
        if run.cancelled.load(Ordering::Relaxed) {
            break;
        }
        let msg_id = format!("a-{}-{step}", agent_store::now_unix_secs());
        run.emit(json!({ "type": "assistant_start", "messageId": msg_id }));

        // Trim LLM history if it grows too long while preserving recent turns.
        trim_history(&mut thread_doc.llm_messages, 36);

        let stream_res = call_llm_streaming_with_retry(
            &http_client,
            &provider,
            &system_prompt,
            &thread_doc.llm_messages,
            &tools_arr,
            &run,
            &msg_id,
        );

        let turn = match stream_res {
            Ok(t) => t,
            Err(err) => {
                if !run.cancelled.load(Ordering::Relaxed) {
                    let msg = format!("模型调用失败：{err}");
                    thread_doc.display_messages.push(json!({
                        "id": format!("err-{}", agent_store::now_unix_secs()),
                        "role": "assistant",
                        "content": msg,
                        "isError": true,
                    }));
                    let _ = agent_store::save_thread(&host.data_dir, &thread_doc);
                    run.emit(json!({ "type": "error", "message": msg }));
                }
                break;
            }
        };

        agent_store::record_token_usage(&host.data_dir, turn.prompt_tokens, turn.completion_tokens);
        thread_doc.total_tokens = thread_doc
            .total_tokens
            .saturating_add(turn.prompt_tokens.saturating_add(turn.completion_tokens));

        let trimmed_text = turn.text.trim().to_owned();
        run.emit(json!({
            "type": "assistant_end",
            "messageId": msg_id,
            "content": trimmed_text,
        }));

        let mut llm_assistant = json!({
            "role": "assistant",
            "content": if trimmed_text.is_empty() { Value::Null } else { json!(trimmed_text) },
        });
        if !turn.tool_calls.is_empty() {
            let tc_json: Vec<Value> = turn
                .tool_calls
                .iter()
                .map(|tc| {
                    json!({
                        "id": tc.id,
                        "type": "function",
                        "function": {
                            "name": tc.name,
                            "arguments": tc.arguments,
                        }
                    })
                })
                .collect();
            llm_assistant["tool_calls"] = Value::Array(tc_json);
        }
        thread_doc.llm_messages.push(llm_assistant);

        if !trimmed_text.is_empty() {
            thread_doc.display_messages.push(json!({
                "id": msg_id,
                "role": "assistant",
                "content": trimmed_text,
            }));
        }

        if turn.tool_calls.is_empty() {
            thread_doc.updated_at = agent_store::now_unix_secs();
            let _ = agent_store::save_thread(&host.data_dir, &thread_doc);
            break;
        }

        for tc in turn.tool_calls {
            if run.cancelled.load(Ordering::Relaxed) {
                break;
            }
            let parsed_args: Value =
                serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));

            run.emit(json!({
                "type": "tool_start",
                "callId": tc.id,
                "toolName": tc.name,
                "args": parsed_args,
            }));

            // Special interactive gates: Human Takeover (`request_human_takeover`) & Account Choice (`ask_account_choice`)
            let tool_result: Value = if tc.name == "ask_account_choice" {
                let question = parsed_args["question"]
                    .as_str()
                    .unwrap_or("请勾选本次要操作的指纹浏览器窗口：")
                    .to_owned();
                let allow_multiple = parsed_args["allowMultiple"].as_bool().unwrap_or(true);
                let cand_ids: Vec<String> = parsed_args["candidateWindowIds"]
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let endpoints = native_windows::opened_cdp_endpoints(&host, &session);
                let candidates: Vec<Value> = cand_ids
                    .iter()
                    .map(|cid| {
                        let ep = endpoints.get(cid);
                        let active_url = ep
                            .filter(|e| !e.http.is_empty())
                            .and_then(|e| cdp_client::first_page(&e.http).ok().flatten())
                            .and_then(|p| p["url"].as_str().map(str::to_owned))
                            .unwrap_or_default();
                        json!({
                            "id": cid,
                            "seq": ep.map(|e| e.seq).unwrap_or(0),
                            "opened": ep.is_some(),
                            "activeUrl": active_url,
                        })
                    })
                    .collect();

                let gate_id = format!("choice-{gate_seq}");
                gate_seq += 1;
                run.emit(json!({
                    "type": "choice_required",
                    "gateId": gate_id,
                    "question": question,
                    "allowMultiple": allow_multiple,
                    "candidates": candidates,
                }));
                let dec = run.wait_for_gate(&gate_id);
                run.emit(json!({ "type": "gate_resolved", "gateId": gate_id }));
                if dec.approved {
                    let chosen: Vec<String> = serde_json::from_str::<Vec<String>>(&dec.note)
                        .unwrap_or_else(|_| {
                            dec.note
                                .split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .collect()
                        });
                    json!({
                        "content": [{ "type": "text", "text": json!({
                            "selectedWindowIds": chosen,
                            "note": "用户已勾选目标窗口，请严格针对所选窗口继续执行。"
                        }).to_string() }],
                        "isError": false
                    })
                } else {
                    json!({
                        "content": [{ "type": "text", "text": json!({
                            "cancelledByUser": true,
                            "reason": dec.note
                        }).to_string() }],
                        "isError": true
                    })
                }
            } else if tc.name == "request_human_takeover" {
                let wid = parsed_args["id"].as_str().unwrap_or("").to_owned();
                let reason = parsed_args["reason"]
                    .as_str()
                    .unwrap_or("需要人工介入操作")
                    .to_owned();
                let instructions = parsed_args["instructions"]
                    .as_str()
                    .unwrap_or("请在弹出的指纹浏览器窗口中完成操作，完成后点击「交还 AI 继续」。")
                    .to_owned();

                if !wid.is_empty() {
                    let bring_req = HostRequest {
                        id: String::new(),
                        method: "nativeBringToFront".into(),
                        params: json!({ "id": wid }),
                        session: session.clone(),
                        logged_in: true,
                        cache_grant: String::new(),
                    };
                    let _ = native_windows::invoke(&host, &bring_req);
                }

                let gate_id = format!("takeover-{gate_seq}");
                gate_seq += 1;
                run.emit(json!({
                    "type": "takeover_required",
                    "gateId": gate_id,
                    "windowId": wid,
                    "reason": reason,
                    "instructions": instructions,
                }));
                let dec = run.wait_for_gate(&gate_id);
                run.emit(json!({ "type": "gate_resolved", "gateId": gate_id }));
                if dec.approved {
                    json!({
                        "content": [{ "type": "text", "text": json!({
                            "resumedByHuman": true,
                            "note": dec.note,
                            "nextStep": "用户已完成人工操作并交还控制权，请立即调用 snapshot_page 确认最新页面状态后继续。"
                        }).to_string() }],
                        "isError": false
                    })
                } else {
                    json!({
                        "content": [{ "type": "text", "text": json!({
                            "cancelledByHuman": true,
                            "reason": dec.note
                        }).to_string() }],
                        "isError": true
                    })
                }
            } else {
                // Check draft-only & approval gate
                let safety = mcp_server::assess_tool_safety(&tc.name, &parsed_args);
                if cfg.draft_only && safety.is_publish_or_irreversible {
                    json!({
                        "content": [{ "type": "text", "text": format!("DRAFT_ONLY_BLOCKED: 草稿保护锁已拦截（{}）。请改为保存草稿或等待用户关闭草稿锁。", safety.reason) }],
                        "isError": true
                    })
                } else if cfg.require_approval && safety.sensitive {
                    let gate_id = format!("approve-{gate_seq}");
                    gate_seq += 1;
                    run.emit(json!({
                        "type": "approval_required",
                        "gateId": gate_id,
                        "toolName": tc.name,
                        "args": parsed_args,
                        "reason": safety.reason,
                        "isPublish": safety.is_publish_or_irreversible,
                    }));
                    let dec = run.wait_for_gate(&gate_id);
                    run.emit(json!({ "type": "gate_resolved", "gateId": gate_id }));
                    if !dec.approved {
                        json!({
                            "content": [{ "type": "text", "text": json!({
                                "rejectedByUser": true,
                                "reason": if dec.note.is_empty() { "操作员拒绝了此次敏感操作" } else { dec.note.as_str() }
                            }).to_string() }],
                            "isError": true
                        })
                    } else {
                        mcp_server::execute_tool_with_options(
                            &host,
                            &session,
                            &cache_dir,
                            &tc.name,
                            &parsed_args,
                            Toolset::Full,
                            cfg.draft_only,
                        )
                    }
                } else {
                    mcp_server::execute_tool_with_options(
                        &host,
                        &session,
                        &cache_dir,
                        &tc.name,
                        &parsed_args,
                        Toolset::Full,
                        cfg.draft_only,
                    )
                }
            };

            let is_err = tool_result["isError"].as_bool().unwrap_or(false);
            let (summary_text, image_data_url) = summarize_mcp_result(&tool_result);

            if !is_err {
                record_sop_trace(&mut sop_traces, &tc.name, &parsed_args);
            }

            let ui_preview: String = summary_text.chars().take(1600).collect();
            run.emit(json!({
                "type": "tool_result",
                "callId": tc.id,
                "toolName": tc.name,
                "args": parsed_args,
                "content": ui_preview,
                "isError": is_err,
                "imageDataUrl": image_data_url,
            }));

            thread_doc.display_messages.push(json!({
                "id": format!("t-{}-{}", agent_store::now_unix_secs(), tc.id),
                "role": "tool",
                "toolName": tc.name,
                "toolArgs": parsed_args,
                "content": ui_preview,
                "isError": is_err,
                "imageDataUrl": image_data_url,
            }));

            let mut model_content: String = summary_text.chars().take(4800).collect();
            if summary_text.chars().count() > 4800 {
                model_content.push_str("\n...(已截断)");
            }
            if is_cloud {
                model_content = mcp_server::redact_secrets_for_cloud(&model_content);
            }

            // Strip old screenshots from earlier LLM history so only the latest 2 vision images stay in context.
            if image_data_url.is_some() {
                let mut seen_imgs = 0usize;
                for prev in thread_doc.llm_messages.iter_mut().rev() {
                    if prev.get("_imageDataUrl").is_some() {
                        seen_imgs += 1;
                        if seen_imgs >= 2 {
                            if let Some(obj) = prev.as_object_mut() {
                                obj.remove("_imageDataUrl");
                            }
                        }
                    }
                }
            }

            let mut llm_tool_msg = json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "name": tc.name,
                "content": model_content,
            });
            if let Some(ref img_url) = image_data_url {
                llm_tool_msg["_imageDataUrl"] = json!(img_url);
            }
            thread_doc.llm_messages.push(llm_tool_msg);
        }

        thread_doc.updated_at = agent_store::now_unix_secs();
        let _ = agent_store::save_thread(&host.data_dir, &thread_doc);
    }

    // Trigger post-turn non-blocking SOP auto-distiller if eligible.
    if cfg.auto_distill_sop && !run.cancelled.load(Ordering::Relaxed) {
        maybe_distill_sops(&host, &provider, &prompt, sop_traces);
    }

    run.emit(json!({
        "type": "done",
        "threadId": thread_doc.id,
        "totalTokens": thread_doc.total_tokens,
    }));
}

fn summarize_mcp_result(res: &Value) -> (String, Option<String>) {
    let mut text = String::new();
    let mut img = None;
    if let Some(blocks) = res["content"].as_array() {
        for block in blocks {
            match block["type"].as_str() {
                Some("text") => {
                    if let Some(t) = block["text"].as_str() {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(t);
                    }
                }
                Some("image") => {
                    let mime = block["mimeType"].as_str().unwrap_or("image/jpeg");
                    if let Some(data) = block["data"].as_str() {
                        img = Some(format!("data:{mime};base64,{data}"));
                    }
                }
                _ => {}
            }
        }
    }
    if text.is_empty() {
        text = "(空结果)".into();
    }
    (text, img)
}

fn trim_history(messages: &mut Vec<Value>, max_len: usize) {
    if messages.len() <= max_len {
        return;
    }
    let mut cut = messages.len() - max_len;
    // Never start trimmed history on a `tool` role message (would break OpenAI/Anthropic pairing).
    while cut < messages.len() && messages[cut]["role"].as_str() != Some("user") {
        cut += 1;
    }
    if cut > 0 && cut < messages.len() {
        messages.drain(0..cut);
    }
}

fn record_sop_trace(traces: &mut BTreeMap<String, Vec<String>>, tool_name: &str, args: &Value) {
    let wid = args["id"].as_str().unwrap_or("").trim();
    if wid.is_empty() {
        return;
    }
    let desc = match tool_name {
        "navigate_page" | "open_or_reuse_tab" => {
            format!("打开页面 {}", args["url"].as_str().unwrap_or(""))
        }
        "snapshot_page" => "读取页面结构快照".into(),
        "click_page" => format!("点击 `{}`", args["selector"].as_str().unwrap_or("坐标")),
        "fill_page" => format!(
            "在 `{}` 输入文本（{}字）",
            args["selector"].as_str().unwrap_or(""),
            args["text"].as_str().unwrap_or("").chars().count()
        ),
        "select_option" => format!(
            "选择下拉项 `{}` -> `{}`",
            args["selector"].as_str().unwrap_or(""),
            args["value"].as_str().unwrap_or("")
        ),
        "upload_file" => format!("上传文件到 `{}`", args["selector"].as_str().unwrap_or("")),
        "autofill_login" => "自动填充托管登录凭据与 2FA".into(),
        "wait_for_page" => format!(
            "等待条件 `{}`",
            args["selector"]
                .as_str()
                .or_else(|| args["text"].as_str())
                .unwrap_or("加载")
        ),
        "press_key" => format!("按键 `{}`", args["key"].as_str().unwrap_or("")),
        _ => return,
    };
    traces.entry(wid.to_owned()).or_default().push(desc);
}

fn maybe_distill_sops(
    host: &Arc<Host>,
    provider: &ProviderEntry,
    user_goal: &str,
    traces: BTreeMap<String, Vec<String>>,
) {
    for (wid, steps) in traces {
        if steps.len() < SOP_MIN_STEPS {
            continue;
        }
        let mem = match agent_store::bump_window_sop_runs(&host.data_dir, &wid) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let now = agent_store::now_unix_secs();
        let should_distill = mem.sop_playbook.is_empty()
            || mem.sop_runs_since >= SOP_COOLDOWN_RUNS
            || now.saturating_sub(mem.sop_updated_at) >= SOP_COOLDOWN_SECS;
        if !should_distill {
            continue;
        }
        let data_dir = host.data_dir.clone();
        let prov = provider.clone();
        let goal = user_goal.chars().take(240).collect::<String>();
        let old_sop = mem.sop_playbook.clone();
        let _ = thread::Builder::new()
            .name(format!("sop-distill-{wid}"))
            .spawn(move || {
                let mut user_prompt = format!("用户目标：{goal}\n\n成功执行轨迹：\n");
                for (i, s) in steps.iter().take(20).enumerate() {
                    user_prompt.push_str(&format!("{}. {s}\n", i + 1));
                }
                if !old_sop.is_empty() {
                    user_prompt.push_str(&format!("\n已有旧 SOP：\n{old_sop}\n"));
                }
                if let Ok(text) = call_llm_simple_text(&prov, SOP_DISTILL_SYSTEM_PROMPT, &user_prompt) {
                    let clean = text.trim();
                    if !clean.is_empty() && !clean.eq_ignore_ascii_case("SKIP") && clean.len() >= 16 {
                        let _ = agent_store::save_window_memory_patch(
                            &data_dir,
                            &wid,
                            None,
                            Some(clean),
                            None,
                            None,
                            None,
                            None,
                            Some(&format!("自动提炼 SOP（目标：{goal}）")),
                        );
                    }
                }
            });
    }
}

// ==================== Dual-Protocol LLM Streaming Client ====================

struct ToolCallItem {
    id: String,
    name: String,
    arguments: String,
}

struct StreamTurnResult {
    text: String,
    tool_calls: Vec<ToolCallItem>,
    prompt_tokens: u64,
    completion_tokens: u64,
}

fn call_llm_streaming_with_retry(
    client: &reqwest::blocking::Client,
    provider: &ProviderEntry,
    system_prompt: &str,
    history: &[Value],
    tools: &[Value],
    run: &RunState,
    msg_id: &str,
) -> io::Result<StreamTurnResult> {
    let delays = [1200u64, 2500u64];
    let mut last_err = None;
    for attempt in 0..=delays.len() {
        if run.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"));
        }
        let res = if provider.protocol.eq_ignore_ascii_case("anthropic") {
            stream_anthropic(client, provider, system_prompt, history, tools, run, msg_id)
        } else if provider.protocol.eq_ignore_ascii_case("responses") {
            stream_openai_responses(client, provider, system_prompt, history, tools, run, msg_id)
        } else {
            stream_openai(client, provider, system_prompt, history, tools, run, msg_id)
        };
        match res {
            Ok(ok) => return Ok(ok),
            Err(err) => {
                let msg = err.to_string();
                let transient = msg.contains("HTTP 429")
                    || msg.contains("HTTP 502")
                    || msg.contains("HTTP 503")
                    || msg.contains("HTTP 504")
                    || msg.contains("HTTP 529")
                    || msg.to_ascii_lowercase().contains("overloaded");
                last_err = Some(err);
                if transient && attempt < delays.len() {
                    thread::sleep(Duration::from_millis(delays[attempt]));
                    continue;
                }
                break;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("模型请求失败")))
}

fn openai_chat_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

fn openai_responses_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/responses") {
        trimmed.to_owned()
    } else if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        format!("{prefix}/responses")
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/responses")
    } else {
        format!("{trimmed}/v1/responses")
    }
}

fn convert_history_to_responses_input(history: &[Value]) -> Vec<Value> {
    let mut items = Vec::new();
    for msg in history {
        match msg["role"].as_str() {
            Some("user") => {
                let txt = msg["content"].as_str().unwrap_or("");
                items.push(json!({
                    "role": "user",
                    "content": [{ "type": "input_text", "text": txt }]
                }));
            }
            Some("assistant") => {
                if let Some(txt) = msg["content"].as_str().filter(|s| !s.trim().is_empty()) {
                    items.push(json!({
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": txt }]
                    }));
                }
                if let Some(tcs) = msg["tool_calls"].as_array() {
                    for tc in tcs {
                        items.push(json!({
                            "type": "function_call",
                            "call_id": tc["id"].as_str().unwrap_or("call_1"),
                            "name": tc["function"]["name"].as_str().unwrap_or(""),
                            "arguments": tc["function"]["arguments"].as_str().unwrap_or("{}"),
                        }));
                    }
                }
            }
            Some("tool") => {
                items.push(json!({
                    "type": "function_call_output",
                    "call_id": msg["tool_call_id"].as_str().unwrap_or("call_1"),
                    "output": msg["content"].as_str().unwrap_or(""),
                }));
                if let Some(img_url) = msg["_imageDataUrl"].as_str().filter(|s| !s.is_empty()) {
                    items.push(json!({
                        "role": "user",
                        "content": [
                            { "type": "input_text", "text": "[工具返回的浏览器视口截图]" },
                            { "type": "input_image", "image_url": img_url }
                        ]
                    }));
                }
            }
            _ => {}
        }
    }
    items
}

fn stream_openai_responses(
    client: &reqwest::blocking::Client,
    provider: &ProviderEntry,
    system_prompt: &str,
    history: &[Value],
    tools: &[Value],
    run: &RunState,
    msg_id: &str,
) -> io::Result<StreamTurnResult> {
    let resp_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "name": t["name"],
                "description": t["description"],
                "parameters": t["inputSchema"],
                "strict": false,
            })
        })
        .collect();
    let input = convert_history_to_responses_input(history);
    let mut body = json!({
        "model": provider.model.trim(),
        "instructions": system_prompt,
        "input": input,
        "stream": true,
        "store": false,
    });
    if !resp_tools.is_empty() {
        body["tools"] = Value::Array(resp_tools);
    }

    let url = openai_responses_url(&provider.base_url);
    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .json(&body);
    if !provider.api_key.trim().is_empty() {
        req = req.bearer_auth(provider.api_key.trim());
    }
    let resp = req.send().map_err(|e| io::Error::other(e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        let err_txt = resp.text().unwrap_or_default();
        return Err(io::Error::other(format!(
            "HTTP {}: {}",
            status.as_u16(),
            err_txt.chars().take(240).collect::<String>()
        )));
    }

    let mut full_text = String::new();
    let mut tc_by_item_id: HashMap<String, ToolCallItem> = HashMap::new();
    let mut tc_order: Vec<String> = Vec::new();
    let mut prompt_tokens: u64 = 0;
    let mut completion_tokens: u64 = 0;

    let reader = BufReader::new(resp);
    for line_res in reader.lines() {
        if run.cancelled.load(Ordering::Relaxed) {
            break;
        }
        let line = line_res?;
        let Some(payload) = line.trim().strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            if payload == "[DONE]" {
                break;
            }
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        match ev["type"].as_str() {
            Some("response.output_text.delta") => {
                if let Some(delta) = ev["delta"].as_str().filter(|s| !s.is_empty()) {
                    full_text.push_str(delta);
                    run.emit(json!({ "type": "text_delta", "messageId": msg_id, "delta": delta }));
                }
            }
            Some("response.output_item.added") => {
                if ev.pointer("/item/type").and_then(Value::as_str) == Some("function_call") {
                    let item_id = ev
                        .pointer("/item/id")
                        .and_then(Value::as_str)
                        .unwrap_or("fc_1")
                        .to_owned();
                    let call_id = ev
                        .pointer("/item/call_id")
                        .and_then(Value::as_str)
                        .unwrap_or(&item_id)
                        .to_owned();
                    let name = ev
                        .pointer("/item/name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let args = ev
                        .pointer("/item/arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if !tc_by_item_id.contains_key(&item_id) {
                        tc_order.push(item_id.clone());
                    }
                    tc_by_item_id.insert(
                        item_id,
                        ToolCallItem {
                            id: call_id,
                            name,
                            arguments: args,
                        },
                    );
                }
            }
            Some("response.function_call_arguments.delta") => {
                let item_id = ev["item_id"].as_str().unwrap_or("");
                if let Some(delta) = ev["delta"].as_str() {
                    if let Some(tc) = tc_by_item_id.get_mut(item_id) {
                        tc.arguments.push_str(delta);
                    }
                }
            }
            Some("response.output_item.done") => {
                if ev.pointer("/item/type").and_then(Value::as_str) == Some("function_call") {
                    let item_id = ev
                        .pointer("/item/id")
                        .and_then(Value::as_str)
                        .unwrap_or("fc_1")
                        .to_owned();
                    let call_id = ev
                        .pointer("/item/call_id")
                        .and_then(Value::as_str)
                        .unwrap_or(&item_id)
                        .to_owned();
                    let name = ev
                        .pointer("/item/name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let args = ev
                        .pointer("/item/arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}")
                        .to_owned();
                    if !tc_by_item_id.contains_key(&item_id) {
                        tc_order.push(item_id.clone());
                    }
                    tc_by_item_id.insert(
                        item_id,
                        ToolCallItem {
                            id: call_id,
                            name,
                            arguments: args,
                        },
                    );
                }
            }
            Some("response.completed") => {
                if let Some(p) = ev.pointer("/response/usage/input_tokens").and_then(Value::as_u64) {
                    prompt_tokens = p;
                }
                if let Some(c) = ev.pointer("/response/usage/output_tokens").and_then(Value::as_u64) {
                    completion_tokens = c;
                }
            }
            _ => {}
        }
    }

    let tool_calls: Vec<ToolCallItem> = tc_order
        .into_iter()
        .filter_map(|id| tc_by_item_id.remove(&id))
        .filter(|tc| !tc.name.is_empty())
        .map(|mut tc| {
            if tc.arguments.trim().is_empty() {
                tc.arguments = "{}".into();
            }
            tc
        })
        .collect();

    Ok(StreamTurnResult {
        text: full_text,
        tool_calls,
        prompt_tokens,
        completion_tokens,
    })
}

fn anthropic_messages_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/messages") {
        trimmed.to_owned()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/messages")
    } else {
        format!("{trimmed}/v1/messages")
    }
}

fn stream_openai(
    client: &reqwest::blocking::Client,
    provider: &ProviderEntry,
    system_prompt: &str,
    history: &[Value],
    tools: &[Value],
    run: &RunState,
    msg_id: &str,
) -> io::Result<StreamTurnResult> {
    let mut messages = Vec::with_capacity(history.len() + 2);
    messages.push(json!({ "role": "system", "content": system_prompt }));
    let mut pending_vision_urls: Vec<String> = Vec::new();
    for msg in history {
        let mut clean = msg.clone();
        let img_url = clean
            .as_object_mut()
            .and_then(|o| o.remove("_imageDataUrl"))
            .and_then(|v| v.as_str().map(str::to_owned));
        let is_tool = clean["role"].as_str() == Some("tool");
        if !is_tool && !pending_vision_urls.is_empty() {
            let mut parts = vec![json!({
                "type": "text",
                "text": "[附带工具返回的浏览器视口截图，请结合页面视觉内容判断下一步操作]"
            })];
            for u in pending_vision_urls.drain(..) {
                parts.push(json!({ "type": "image_url", "image_url": { "url": u } }));
            }
            messages.push(json!({ "role": "user", "content": parts }));
        }
        messages.push(clean);
        if is_tool {
            if let Some(u) = img_url {
                pending_vision_urls.push(u);
            }
        }
    }
    if !pending_vision_urls.is_empty() {
        let mut parts = vec![json!({
            "type": "text",
            "text": "[附带工具返回的浏览器视口截图，请结合页面视觉内容判断下一步操作]"
        })];
        for u in pending_vision_urls.drain(..) {
            parts.push(json!({ "type": "image_url", "image_url": { "url": u } }));
        }
        messages.push(json!({ "role": "user", "content": parts }));
    }

    let openai_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t["name"],
                    "description": t["description"],
                    "parameters": t["inputSchema"],
                }
            })
        })
        .collect();

    let mut body = json!({
        "model": provider.model.trim(),
        "messages": messages,
        "temperature": 0.2,
        "stream": true,
    });
    if !openai_tools.is_empty() {
        body["tools"] = Value::Array(openai_tools);
        body["tool_choice"] = json!("auto");
    }

    let url = openai_chat_url(&provider.base_url);
    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .json(&body);
    if !provider.api_key.trim().is_empty() {
        req = req.bearer_auth(provider.api_key.trim());
    }
    let resp = req.send().map_err(|e| io::Error::other(e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        let err_txt = resp.text().unwrap_or_default();
        return Err(io::Error::other(format!(
            "HTTP {}: {}",
            status.as_u16(),
            err_txt.chars().take(240).collect::<String>()
        )));
    }

    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Fallback: some OpenAI-compatible relays ignore stream=true and return plain application/json.
    if content_type.contains("application/json") {
        let data: Value = resp.json().map_err(io::Error::other)?;
        let choice = &data["choices"][0]["message"];
        let text = choice["content"].as_str().unwrap_or("").to_owned();
        if !text.is_empty() {
            run.emit(json!({ "type": "text_delta", "messageId": msg_id, "delta": text }));
        }
        let mut tool_calls = Vec::new();
        if let Some(arr) = choice["tool_calls"].as_array() {
            for tc in arr {
                tool_calls.push(ToolCallItem {
                    id: tc["id"].as_str().unwrap_or("call_1").to_owned(),
                    name: tc["function"]["name"].as_str().unwrap_or("").to_owned(),
                    arguments: tc["function"]["arguments"].as_str().unwrap_or("{}").to_owned(),
                });
            }
        }
        let p_tok = data["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        let c_tok = data["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        return Ok(StreamTurnResult {
            text,
            tool_calls,
            prompt_tokens: p_tok,
            completion_tokens: c_tok,
        });
    }

    let mut full_text = String::new();
    let mut tc_map: BTreeMap<usize, ToolCallItem> = BTreeMap::new();
    let mut prompt_tokens: u64 = 0;
    let mut completion_tokens: u64 = 0;

    let reader = BufReader::new(resp);
    for line_res in reader.lines() {
        if run.cancelled.load(Ordering::Relaxed) {
            break;
        }
        let line = line_res?;
        let trimmed = line.trim();
        let Some(payload) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            if payload == "[DONE]" {
                break;
            }
            continue;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        if let Some(u) = chunk.get("usage").filter(|v| v.is_object()) {
            if let Some(p) = u["prompt_tokens"].as_u64() {
                prompt_tokens = p;
            }
            if let Some(c) = u["completion_tokens"].as_u64() {
                completion_tokens = c;
            }
        }
        let delta = &chunk["choices"][0]["delta"];
        if let Some(txt) = delta["content"].as_str().filter(|s| !s.is_empty()) {
            full_text.push_str(txt);
            run.emit(json!({ "type": "text_delta", "messageId": msg_id, "delta": txt }));
        }
        if let Some(arr) = delta["tool_calls"].as_array() {
            for item in arr {
                let idx = item["index"].as_u64().unwrap_or(0) as usize;
                let entry = tc_map.entry(idx).or_insert_with(|| ToolCallItem {
                    id: format!("call_{idx}"),
                    name: String::new(),
                    arguments: String::new(),
                });
                if let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) {
                    entry.id = id.to_owned();
                }
                if let Some(name) = item["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                    entry.name.push_str(name);
                }
                if let Some(arg_part) = item["function"]["arguments"].as_str() {
                    entry.arguments.push_str(arg_part);
                }
            }
        }
    }

    if prompt_tokens == 0 {
        prompt_tokens = (system_prompt.len() as u64 / 4) + (history.len() as u64 * 120);
    }
    if completion_tokens == 0 {
        completion_tokens = (full_text.len() as u64 / 3).max(16);
    }

    Ok(StreamTurnResult {
        text: full_text,
        tool_calls: tc_map
            .into_values()
            .filter(|tc| !tc.name.is_empty())
            .collect(),
        prompt_tokens,
        completion_tokens,
    })
}

fn convert_history_to_anthropic(history: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < history.len() {
        let msg = &history[i];
        match msg["role"].as_str() {
            Some("user") => {
                let txt = msg["content"].as_str().unwrap_or("");
                out.push(json!({ "role": "user", "content": txt }));
                i += 1;
            }
            Some("assistant") => {
                let mut blocks: Vec<Value> = Vec::new();
                if let Some(txt) = msg["content"].as_str().filter(|s| !s.trim().is_empty()) {
                    blocks.push(json!({ "type": "text", "text": txt }));
                }
                if let Some(tcs) = msg["tool_calls"].as_array() {
                    for tc in tcs {
                        let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
                        let input: Value =
                            serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": tc["id"].as_str().unwrap_or("toolu_1"),
                            "name": tc["function"]["name"].as_str().unwrap_or(""),
                            "input": input,
                        }));
                    }
                }
                if !blocks.is_empty() {
                    out.push(json!({ "role": "assistant", "content": blocks }));
                }
                i += 1;
            }
            Some("tool") => {
                // Group consecutive tool results into a single Anthropic user message (with native vision image blocks!).
                let mut blocks = Vec::new();
                while i < history.len() && history[i]["role"].as_str() == Some("tool") {
                    let tm = &history[i];
                    let text_content = tm["content"].as_str().unwrap_or("");
                    let tool_use_id = tm["tool_call_id"].as_str().unwrap_or("toolu_1");
                    if let Some(data_url) = tm["_imageDataUrl"].as_str() {
                        if let Some((meta, b64)) = data_url.split_once(";base64,") {
                            let media_type = meta.strip_prefix("data:").unwrap_or("image/jpeg");
                            blocks.push(json!({
                                "type": "tool_result",
                                "tool_use_id": tool_use_id,
                                "content": [
                                    { "type": "text", "text": text_content },
                                    {
                                        "type": "image",
                                        "source": {
                                            "type": "base64",
                                            "media_type": media_type,
                                            "data": b64
                                        }
                                    }
                                ]
                            }));
                            i += 1;
                            continue;
                        }
                    }
                    blocks.push(json!({
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": text_content,
                    }));
                    i += 1;
                }
                out.push(json!({ "role": "user", "content": blocks }));
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

fn stream_anthropic(
    client: &reqwest::blocking::Client,
    provider: &ProviderEntry,
    system_prompt: &str,
    history: &[Value],
    tools: &[Value],
    run: &RunState,
    msg_id: &str,
) -> io::Result<StreamTurnResult> {
    let anthropic_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["inputSchema"],
            })
        })
        .collect();
    let messages = convert_history_to_anthropic(history);

    let mut body = json!({
        "model": provider.model.trim(),
        "max_tokens": 4096,
        "system": system_prompt,
        "messages": messages,
        "temperature": 0.2,
        "stream": true,
    });
    if !anthropic_tools.is_empty() {
        body["tools"] = Value::Array(anthropic_tools);
    }

    let url = anthropic_messages_url(&provider.base_url);
    let resp = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .header("x-api-key", provider.api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .map_err(|e| io::Error::other(e.without_url()))?;

    let status = resp.status();
    if !status.is_success() {
        let err_txt = resp.text().unwrap_or_default();
        return Err(io::Error::other(format!(
            "HTTP {}: {}",
            status.as_u16(),
            err_txt.chars().take(240).collect::<String>()
        )));
    }

    let mut full_text = String::new();
    let mut tc_map: BTreeMap<usize, ToolCallItem> = BTreeMap::new();
    let mut prompt_tokens: u64 = 0;
    let mut completion_tokens: u64 = 0;

    let reader = BufReader::new(resp);
    for line_res in reader.lines() {
        if run.cancelled.load(Ordering::Relaxed) {
            break;
        }
        let line = line_res?;
        let Some(payload) = line.trim().strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        match ev["type"].as_str() {
            Some("message_start") => {
                if let Some(p) = ev.pointer("/message/usage/input_tokens").and_then(Value::as_u64) {
                    prompt_tokens = p;
                }
            }
            Some("content_block_start") => {
                let idx = ev["index"].as_u64().unwrap_or(0) as usize;
                if ev.pointer("/content_block/type").and_then(Value::as_str) == Some("tool_use") {
                    let id = ev
                        .pointer("/content_block/id")
                        .and_then(Value::as_str)
                        .unwrap_or("toolu_1")
                        .to_owned();
                    let name = ev
                        .pointer("/content_block/name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    tc_map.insert(
                        idx,
                        ToolCallItem {
                            id,
                            name,
                            arguments: String::new(),
                        },
                    );
                }
            }
            Some("content_block_delta") => {
                let idx = ev["index"].as_u64().unwrap_or(0) as usize;
                match ev.pointer("/delta/type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        if let Some(txt) = ev.pointer("/delta/text").and_then(Value::as_str) {
                            if !txt.is_empty() {
                                full_text.push_str(txt);
                                run.emit(json!({
                                    "type": "text_delta",
                                    "messageId": msg_id,
                                    "delta": txt,
                                }));
                            }
                        }
                    }
                    Some("input_json_delta") => {
                        if let Some(part) = ev.pointer("/delta/partial_json").and_then(Value::as_str) {
                            if let Some(entry) = tc_map.get_mut(&idx) {
                                entry.arguments.push_str(part);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some("message_delta") => {
                if let Some(c) = ev.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    completion_tokens = c;
                }
            }
            Some("message_stop") => break,
            _ => {}
        }
    }

    Ok(StreamTurnResult {
        text: full_text,
        tool_calls: tc_map
            .into_values()
            .filter(|tc| !tc.name.is_empty())
            .map(|mut tc| {
                if tc.arguments.trim().is_empty() {
                    tc.arguments = "{}".into();
                }
                tc
            })
            .collect(),
        prompt_tokens,
        completion_tokens,
    })
}

fn call_llm_simple_text(
    provider: &ProviderEntry,
    system_prompt: &str,
    user_prompt: &str,
) -> io::Result<String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(io::Error::other)?;
    if provider.protocol.eq_ignore_ascii_case("anthropic") {
        let resp = client
            .post(anthropic_messages_url(&provider.base_url))
            .header("Content-Type", "application/json")
            .header("x-api-key", provider.api_key.trim())
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": provider.model.trim(),
                "max_tokens": 512,
                "system": system_prompt,
                "messages": [{ "role": "user", "content": user_prompt }],
                "temperature": 0.2,
            }))
            .send()
            .map_err(|e| io::Error::other(e.without_url()))?;
        if !resp.status().is_success() {
            return Err(io::Error::other("Anthropic SOP 请求失败"));
        }
        let body: Value = resp.json().map_err(io::Error::other)?;
        let txt = body["content"]
            .as_array()
            .and_then(|arr| arr.iter().find(|b| b["type"] == "text"))
            .and_then(|b| b["text"].as_str())
            .unwrap_or("")
            .to_owned();
        Ok(txt)
    } else {
        let mut req = client
            .post(openai_chat_url(&provider.base_url))
            .header("Content-Type", "application/json")
            .json(&json!({
                "model": provider.model.trim(),
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ],
                "temperature": 0.2,
            }));
        if !provider.api_key.trim().is_empty() {
            req = req.bearer_auth(provider.api_key.trim());
        }
        let resp = req.send().map_err(|e| io::Error::other(e.without_url()))?;
        if !resp.status().is_success() {
            return Err(io::Error::other("OpenAI SOP 请求失败"));
        }
        let body: Value = resp.json().map_err(io::Error::other)?;
        Ok(body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn anthropic_history_conversion_embeds_vision_image_in_tool_result() {
        let history = vec![
            json!({ "role": "user", "content": "截个图看看" }),
            json!({
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_shot_1",
                    "type": "function",
                    "function": { "name": "screenshot_page", "arguments": "{\"id\":\"w1\"}" }
                }]
            }),
            json!({
                "role": "tool",
                "tool_call_id": "call_shot_1",
                "name": "screenshot_page",
                "content": "窗口 w1 视口截图",
                "_imageDataUrl": "data:image/jpeg;base64,AAAA"
            }),
        ];
        let converted = convert_history_to_anthropic(&history);
        assert_eq!(converted.len(), 3);
        let tool_block = &converted[2]["content"][0];
        assert_eq!(tool_block["type"], "tool_result");
        assert_eq!(tool_block["content"][1]["type"], "image");
        assert_eq!(tool_block["content"][1]["source"]["media_type"], "image/jpeg");
        assert_eq!(tool_block["content"][1]["source"]["data"], "AAAA");
    }

    #[test]
    fn openai_and_anthropic_sse_streaming_parsers_handle_text_and_tool_calls() {
        // 1. Mock OpenAI SSE server
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let sse = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Connection: close\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"snapshot_page\",\"arguments\":\"{\\\"id\\\":\"}}]}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"w1\\\"}\"}}]}}]}\n\n",
                "data: [DONE]\n\n"
            );
            let _ = stream.write_all(sse.as_bytes());
        });

        let client = reqwest::blocking::Client::builder().no_proxy().build().unwrap();
        let provider = ProviderEntry {
            id: "mock".into(),
            label: "Mock".into(),
            protocol: "openai".into(),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            model: "mock-model".into(),
            api_key: String::new(),
        };
        let run = RunState::new();
        let res = stream_openai(&client, &provider, "sys", &[json!({"role":"user","content":"hi"})], &[], &run, "m1").unwrap();
        let _ = server.join();
        assert_eq!(res.text, "你好世界");
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].name, "snapshot_page");
        assert_eq!(res.tool_calls[0].arguments, r#"{"id":"w1"}"#);

        // 2. Mock Anthropic SSE server
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port2 = listener2.local_addr().unwrap().port();
        let server2 = thread::spawn(move || {
            let (mut stream, _) = listener2.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let sse = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Connection: close\r\n\r\n",
                "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":42}}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Claude \"}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"OK\"}}\n\n",
                "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"click_page\"}}\n\n",
                "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"id\\\":\\\"w1\\\",\\\"selector\\\":\\\"@1\\\"}\"}}\n\n",
                "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":18}}\n\n",
                "data: {\"type\":\"message_stop\"}\n\n"
            );
            let _ = stream.write_all(sse.as_bytes());
        });

        let provider2 = ProviderEntry {
            id: "mock_ant".into(),
            label: "MockAnt".into(),
            protocol: "anthropic".into(),
            base_url: format!("http://127.0.0.1:{port2}"),
            model: "claude-sonnet-4-20250514".into(),
            api_key: "sk-ant-test".into(),
        };
        let run2 = RunState::new();
        let res2 = stream_anthropic(&client, &provider2, "sys", &[json!({"role":"user","content":"hi"})], &[], &run2, "m2").unwrap();
        let _ = server2.join();
        assert_eq!(res2.text, "Claude OK");
        assert_eq!(res2.prompt_tokens, 42);
        assert_eq!(res2.completion_tokens, 18);
        assert_eq!(res2.tool_calls.len(), 1);
        assert_eq!(res2.tool_calls[0].name, "click_page");
        assert_eq!(res2.tool_calls[0].arguments, r#"{"id":"w1","selector":"@1"}"#);
    }

    #[test]
    fn gate_wait_and_resolve_coordinates_cleanly() {
        let run = Arc::new(RunState::new());
        let run_c = run.clone();
        let resolver = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            assert!(run_c.resolve_gate("choice-1", true, r#"["w1","w2"]"#.into()));
        });
        let dec = run.wait_for_gate("choice-1");
        let _ = resolver.join();
        assert!(dec.approved);
        assert_eq!(dec.note, r#"["w1","w2"]"#);
    }

    #[test]
    fn openai_responses_sse_streaming_parses_text_and_function_calls() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let sse = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/event-stream\r\n",
                "Connection: close\r\n\r\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Responses \"}\n\n",
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Ready\"}\n\n",
                "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",\"call_id\":\"call_r1\",\"name\":\"screenshot_page\",\"arguments\":\"\"}}\n\n",
                "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"{\\\"id\\\":\\\"w1\\\",\\\"fullPage\\\":true}\"}\n\n",
                "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":55,\"output_tokens\":21}}}\n\n"
            );
            let _ = stream.write_all(sse.as_bytes());
        });

        let client = reqwest::blocking::Client::builder().no_proxy().build().unwrap();
        let provider = ProviderEntry {
            id: "mock_resp".into(),
            label: "MockResp".into(),
            protocol: "responses".into(),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            model: "gpt-5".into(),
            api_key: "sk-test".into(),
        };
        let run = RunState::new();
        let res = stream_openai_responses(
            &client,
            &provider,
            "sys",
            &[json!({"role":"user","content":"截图"})],
            &[],
            &run,
            "m_resp",
        )
        .unwrap();
        let _ = server.join();
        assert_eq!(res.text, "Responses Ready");
        assert_eq!(res.prompt_tokens, 55);
        assert_eq!(res.completion_tokens, 21);
        assert_eq!(res.tool_calls.len(), 1);
        assert_eq!(res.tool_calls[0].id, "call_r1");
        assert_eq!(res.tool_calls[0].name, "screenshot_page");
        assert_eq!(res.tool_calls[0].arguments, r#"{"id":"w1","fullPage":true}"#);
    }
}
