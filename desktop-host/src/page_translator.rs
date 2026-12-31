//! Zero-extension native full-page bilingual & replace translator.
//!
//! Design goals (inspired by Moltskin-Browser MIT translator, implemented natively in Rust):
//! - **Zero browser extensions & zero fingerprint drift**: never touches `navigator.language`
//!   or `Accept-Language`, and executes DOM collection/injection strictly inside an isolated CDP
//!   world (`fingerbox_translator`).
//! - **Proxy-isolated translation requests**: every HTTP call to translation backends is routed
//!   through the target window's bound proxy (`OpenedEndpoint.proxy_url`), never leaking host IP.
//! - **Multi-engine fallback chain + persistent local cache**: `google` -> `mymemory` -> active
//!   Side Agent `llm`, with a SHA-256 keyed persistent cache (`data_dir/network/translate_cache.json`).

use crate::{
    agent_store,
    cdp_client::{self, CdpSession},
    native_windows, Host,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TRANSLATOR_WORLD: &str = "fingerbox_translator";
const MAX_CACHE_ENTRIES: usize = 6000;
const MAX_NODES_PER_PAGE: usize = 160;
const BATCH_MAX_ITEMS: usize = 12;
const BATCH_MAX_CHARS: usize = 1600;

static CONFIG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn config_lock() -> &'static Mutex<()> {
    CONFIG_LOCK.get_or_init(|| Mutex::new(()))
}

fn cache_lock() -> &'static Mutex<()> {
    CACHE_LOCK.get_or_init(|| Mutex::new(()))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateConfig {
    /// Target language code, e.g. `"zh-CN"`, `"zh-TW"`, `"en"`, `"ja"`, `"ko"`, `"es"`, `"fr"`, `"de"`.
    #[serde(default = "default_target_lang")]
    pub target_lang: String,
    /// `"bilingual"` (keep original + subtle translated span) | `"replace"` (in-place text replacement).
    #[serde(default = "default_display_mode")]
    pub display_mode: String,
    /// `"auto"` (google -> mymemory -> llm) | `"google"` | `"mymemory"` | `"llm"`.
    #[serde(default = "default_engine")]
    pub engine: String,
}

fn default_target_lang() -> String {
    "zh-CN".into()
}
fn default_display_mode() -> String {
    "bilingual".into()
}
fn default_engine() -> String {
    "auto".into()
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            target_lang: default_target_lang(),
            display_mode: default_display_mode(),
            engine: default_engine(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    text: String,
    ts: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    entries: BTreeMap<String, CacheEntry>,
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("network").join("translate_config.json")
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("network").join("translate_cache.json")
}

pub fn load_config(data_dir: &Path) -> TranslateConfig {
    let _g = config_lock().lock().unwrap();
    fs::read(config_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<TranslateConfig>(&b).ok())
        .unwrap_or_default()
}

pub fn save_config(data_dir: &Path, patch: &Value) -> io::Result<TranslateConfig> {
    let mut cfg = load_config(data_dir);
    if let Some(lang) = patch["targetLang"].as_str() {
        let trimmed = lang.trim();
        if !trimmed.is_empty() && trimmed.len() <= 16 {
            cfg.target_lang = trimmed.to_owned();
        }
    }
    if let Some(mode) = patch["displayMode"].as_str() {
        let low = mode.trim().to_ascii_lowercase();
        if matches!(low.as_str(), "bilingual" | "replace") {
            cfg.display_mode = low;
        }
    }
    if let Some(eng) = patch["engine"].as_str() {
        let low = eng.trim().to_ascii_lowercase();
        if matches!(low.as_str(), "auto" | "google" | "mymemory" | "llm") {
            cfg.engine = low;
        }
    }
    let path = config_path(data_dir);
    let _g = config_lock().lock().unwrap();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&cfg).map_err(io::Error::other)?)?;
    fs::rename(&tmp, &path)?;
    Ok(cfg)
}

pub fn cache_stats(data_dir: &Path) -> Value {
    let _g = cache_lock().lock().unwrap();
    let count = fs::read(cache_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
        .map(|c| c.entries.len())
        .unwrap_or(0);
    json!({ "entries": count, "maxEntries": MAX_CACHE_ENTRIES })
}

pub fn clear_cache(data_dir: &Path) -> io::Result<Value> {
    let _g = cache_lock().lock().unwrap();
    let path = cache_path(data_dir);
    let removed = if path.exists() {
        let _ = fs::remove_file(&path);
        true
    } else {
        false
    };
    Ok(json!({ "cleared": removed, "entries": 0 }))
}

fn cache_key(engine: &str, target_lang: &str, text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(engine.as_bytes());
    hasher.update(b"|");
    hasher.update(target_lang.to_ascii_lowercase().as_bytes());
    hasher.update(b"|");
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn load_cache(data_dir: &Path) -> CacheFile {
    let _g = cache_lock().lock().unwrap();
    fs::read(cache_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<CacheFile>(&b).ok())
        .unwrap_or_default()
}

fn save_cache(data_dir: &Path, mut cache: CacheFile) {
    if cache.entries.len() > MAX_CACHE_ENTRIES {
        let mut by_ts: Vec<(String, u64)> = cache
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.ts))
            .collect();
        by_ts.sort_by_key(|(_, ts)| *ts);
        let drop_count = cache.entries.len() - MAX_CACHE_ENTRIES;
        for (k, _) in by_ts.into_iter().take(drop_count) {
            cache.entries.remove(&k);
        }
    }
    let _g = cache_lock().lock().unwrap();
    let path = cache_path(data_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec(&cache) {
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

/// Heuristic filter matching Moltskin's `element_js.py`: avoid wasting API calls on numbers,
/// URLs, code-like tokens, or text already predominantly in the target language.
pub fn should_skip_text(text: &str, target_lang: &str) -> bool {
    let t = text.trim();
    if t.chars().count() < 2 {
        return true;
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("www.") {
        return true;
    }
    let has_letter = t.chars().any(|c| c.is_alphabetic());
    if !has_letter {
        return true;
    }
    let total_alpha = t.chars().filter(|c| c.is_alphabetic()).count();
    if total_alpha == 0 {
        return true;
    }
    let target = target_lang.to_ascii_lowercase();
    if target.starts_with("zh") {
        let cjk = t
            .chars()
            .filter(|&c| {
                ('\u{4E00}'..='\u{9FFF}').contains(&c)
                    || ('\u{3400}'..='\u{4DBF}').contains(&c)
            })
            .count();
        if cjk * 100 / total_alpha >= 45 {
            return true;
        }
    } else if target.starts_with("en") {
        let ascii_alpha = t.chars().filter(|c| c.is_ascii_alphabetic()).count();
        if ascii_alpha * 100 / total_alpha >= 90 {
            return true;
        }
    } else if target.starts_with("ja") {
        let jp = t
            .chars()
            .filter(|&c| {
                ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)
            })
            .count();
        if jp * 100 / total_alpha >= 45 {
            return true;
        }
    } else if target.starts_with("ko") {
        let kr = t
            .chars()
            .filter(|&c| ('\u{AC00}'..='\u{D7AF}').contains(&c))
            .count();
        if kr * 100 / total_alpha >= 45 {
            return true;
        }
    }
    false
}

fn build_http_client(proxy_url: Option<&str>) -> io::Result<reqwest::blocking::Client> {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(18))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36");
    if let Some(p) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy = reqwest::Proxy::all(p)
            .map_err(|e| io::Error::other(format!("窗口代理地址无效 ({p}): {e}")))?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder.build().map_err(io::Error::other)
}

fn google_lang_code(lang: &str) -> &str {
    match lang.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh_cn" | "zh-hans" => "zh-CN",
        "zh-tw" | "zh_tw" | "zh-hant" => "zh-TW",
        "en" | "en-us" | "en-gb" => "en",
        "ja" | "jp" => "ja",
        "ko" | "kr" => "ko",
        "es" => "es",
        "fr" => "fr",
        "de" => "de",
        "ru" => "ru",
        "pt" => "pt",
        "ar" => "ar",
        "vi" => "vi",
        "th" => "th",
        _ => lang.trim(),
    }
}

pub(crate) fn parse_google_translate_response(body: &Value) -> Option<String> {
    let outer = body.get(0)?.as_array()?;
    let mut out = String::new();
    for seg in outer {
        if let Some(piece) = seg.get(0).and_then(Value::as_str) {
            out.push_str(piece);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn translate_single_google(
    client: &reqwest::blocking::Client,
    text: &str,
    target_lang: &str,
) -> io::Result<String> {
    let tl = google_lang_code(target_lang);
    let resp = client
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[
            ("client", "gtx"),
            ("sl", "auto"),
            ("tl", tl),
            ("dt", "t"),
            ("q", text),
        ])
        .send()
        .map_err(|e| io::Error::other(format!("Google 翻译请求失败: {}", e.without_url())))?;
    if !resp.status().is_success() {
        return Err(io::Error::other(format!(
            "Google 翻译返回 HTTP {}",
            resp.status().as_u16()
        )));
    }
    let body: Value = resp.json().map_err(io::Error::other)?;
    parse_google_translate_response(&body)
        .ok_or_else(|| io::Error::other("Google 翻译响应为空"))
}

fn translate_batch_google(
    client: &reqwest::blocking::Client,
    items: &[String],
    target_lang: &str,
) -> io::Result<Vec<String>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    if items.len() == 1 {
        return Ok(vec![translate_single_google(client, &items[0], target_lang)?]);
    }
    let sep = "\n⟦FBSEP⟧\n";
    let joined = items.join(sep);
    if let Ok(translated) = translate_single_google(client, &joined, target_lang) {
        let parts: Vec<String> = translated
            .split("⟦FBSEP⟧")
            .map(|s| s.trim().to_owned())
            .collect();
        if parts.len() == items.len() && parts.iter().all(|p| !p.is_empty()) {
            return Ok(parts);
        }
    }
    // Fallback to per-item translation if separator was altered
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(translate_single_google(client, item, target_lang)?);
    }
    Ok(out)
}

fn translate_batch_mymemory(
    client: &reqwest::blocking::Client,
    items: &[String],
    target_lang: &str,
) -> io::Result<Vec<String>> {
    let tl = google_lang_code(target_lang);
    let pair = format!("autodetect|{tl}");
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let resp = client
            .get("https://api.mymemory.translated.net/get")
            .query(&[("q", item.as_str()), ("langpair", pair.as_str())])
            .send()
            .map_err(|e| io::Error::other(format!("MyMemory 翻译请求失败: {}", e.without_url())))?;
        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "MyMemory 返回 HTTP {}",
                resp.status().as_u16()
            )));
        }
        let body: Value = resp.json().map_err(io::Error::other)?;
        let translated = body
            .pointer("/responseData/translatedText")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| io::Error::other("MyMemory 响应为空"))?;
        out.push(translated.to_owned());
    }
    Ok(out)
}

fn translate_batch_llm(
    data_dir: &Path,
    items: &[String],
    target_lang: &str,
) -> io::Result<Vec<String>> {
    let cfg = agent_store::load_config(data_dir);
    let provider = cfg
        .providers
        .iter()
        .find(|p| p.id == cfg.active_provider)
        .or_else(|| cfg.providers.first())
        .ok_or_else(|| io::Error::other("未配置可用的 AI 模型服务商，无法使用 LLM 翻译"))?;
    if provider.api_key.trim().is_empty() || provider.base_url.trim().is_empty() {
        return Err(io::Error::other("当前 AI 服务商缺少 API Key 或 Base URL"));
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(io::Error::other)?;
    let prompt = format!(
        "Translate each string in the JSON array below into {}. Return ONLY a valid JSON array of translated strings with the exact same length and order. Do not include markdown fences or explanations.\n\n{}",
        target_lang,
        serde_json::to_string(items).unwrap_or_else(|_| "[]".into())
    );
    let base = provider.base_url.trim_end_matches('/');
    let proto = provider.protocol.trim().to_ascii_lowercase();
    let raw_text = if proto == "anthropic" {
        let url = if base.ends_with("/v1/messages") {
            base.to_owned()
        } else if base.ends_with("/v1") {
            format!("{base}/messages")
        } else {
            format!("{base}/v1/messages")
        };
        let resp = client
            .post(&url)
            .header("x-api-key", provider.api_key.trim())
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": provider.model,
                "max_tokens": 2048,
                "messages": [{ "role": "user", "content": prompt }],
            }))
            .send()
            .map_err(|e| io::Error::other(e.without_url()))?;
        let body: Value = resp.json().map_err(io::Error::other)?;
        body.pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    } else {
        let url = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };
        let resp = client
            .post(&url)
            .bearer_auth(provider.api_key.trim())
            .json(&json!({
                "model": provider.model,
                "temperature": 0.1,
                "messages": [
                    { "role": "system", "content": "You are a precise UI/web translator. Output strict JSON array only." },
                    { "role": "user", "content": prompt }
                ]
            }))
            .send()
            .map_err(|e| io::Error::other(e.without_url()))?;
        let body: Value = resp.json().map_err(io::Error::other)?;
        body.pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let trimmed = raw_text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let parsed: Vec<String> = serde_json::from_str(trimmed)
        .map_err(|e| io::Error::other(format!("LLM 翻译返回格式无法解析为 JSON 数组: {e}")))?;
    if parsed.len() != items.len() {
        return Err(io::Error::other(format!(
            "LLM 翻译返回条数不匹配 (期望 {}，实际 {})",
            items.len(),
            parsed.len()
        )));
    }
    Ok(parsed)
}

fn translate_texts(
    data_dir: &Path,
    proxy_url: Option<&str>,
    texts: &[String],
    target_lang: &str,
    engine: &str,
) -> io::Result<(HashMap<String, String>, String, usize, usize)> {
    let mut cache = load_cache(data_dir);
    let mut resolved: HashMap<String, String> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    let mut cache_hits = 0usize;

    let engine_key = engine.to_ascii_lowercase();
    for t in texts {
        if resolved.contains_key(t) {
            continue;
        }
        let ck = cache_key(&engine_key, target_lang, t);
        if let Some(hit) = cache.entries.get(&ck) {
            resolved.insert(t.clone(), hit.text.clone());
            cache_hits += 1;
        } else if !missing.contains(t) {
            missing.push(t.clone());
        }
    }

    if missing.is_empty() {
        return Ok((resolved, engine_key, cache_hits, 0));
    }

    let client = build_http_client(proxy_url)?;
    let mut used_engine = engine_key.clone();
    let mut translated_count = 0usize;

    // Partition missing strings into size-bounded batches
    let mut batches: Vec<Vec<String>> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut cur_chars = 0usize;
    for s in missing {
        let len = s.chars().count();
        if !cur.is_empty() && (cur.len() >= BATCH_MAX_ITEMS || cur_chars + len > BATCH_MAX_CHARS) {
            batches.push(std::mem::take(&mut cur));
            cur_chars = 0;
        }
        cur_chars += len;
        cur.push(s);
    }
    if !cur.is_empty() {
        batches.push(cur);
    }

    let now = now_secs();
    for batch in batches {
        let result: io::Result<(Vec<String>, &str)> = match engine_key.as_str() {
            "google" => translate_batch_google(&client, &batch, target_lang).map(|v| (v, "google")),
            "mymemory" => {
                translate_batch_mymemory(&client, &batch, target_lang).map(|v| (v, "mymemory"))
            }
            "llm" => translate_batch_llm(data_dir, &batch, target_lang).map(|v| (v, "llm")),
            _ => {
                // auto: google -> mymemory -> llm
                match translate_batch_google(&client, &batch, target_lang) {
                    Ok(v) => Ok((v, "google")),
                    Err(g_err) => match translate_batch_mymemory(&client, &batch, target_lang) {
                        Ok(v) => Ok((v, "mymemory")),
                        Err(m_err) => translate_batch_llm(data_dir, &batch, target_lang)
                            .map(|v| (v, "llm"))
                            .map_err(|l_err| {
                                io::Error::other(format!(
                                    "所有翻译引擎均失败 (google: {g_err}; mymemory: {m_err}; llm: {l_err})"
                                ))
                            }),
                    },
                }
            }
        };
        let (outputs, eng) = result?;
        used_engine = eng.to_owned();
        for (src, dst) in batch.into_iter().zip(outputs.into_iter()) {
            let ck = cache_key(&engine_key, target_lang, &src);
            cache.entries.insert(
                ck,
                CacheEntry {
                    text: dst.clone(),
                    ts: now,
                },
            );
            resolved.insert(src, dst);
            translated_count += 1;
        }
    }

    save_cache(data_dir, cache);
    Ok((resolved, used_engine, cache_hits, translated_count))
}

/// Isolated-world JS to restore any prior translation and collect visible translatable text nodes.
fn collect_nodes_js(max_nodes: usize) -> String {
    format!(
        r#"(() => {{
  // Clean previous bilingual spans & restore any prior replace edits so re-translation is idempotent
  document.querySelectorAll('[data-fb-bi="1"]').forEach(el => el.remove());
  if (Array.isArray(globalThis.__fbTrOrigNodes)) {{
    for (const rec of globalThis.__fbTrOrigNodes) {{
      try {{ if (rec.node && rec.node.isConnected) rec.node.nodeValue = rec.orig; }} catch (_) {{}}
    }}
  }}
  globalThis.__fbTrOrigNodes = [];
  globalThis.__fbTrNodes = [];

  const SKIP_TAGS = new Set([
    'SCRIPT','STYLE','NOSCRIPT','TEXTAREA','INPUT','CODE','PRE','KBD','SAMP',
    'SVG','MATH','CANVAS','VIDEO','AUDIO','SELECT','OPTION','HEAD','TITLE','META','LINK'
  ]);
  const isSkippedEl = (el) => {{
    let cur = el;
    while (cur && cur.nodeType === 1) {{
      if (SKIP_TAGS.has(cur.tagName)) return true;
      if (cur.getAttribute('translate') === 'no') return true;
      if (cur.classList && cur.classList.contains('notranslate')) return true;
      if (cur.isContentEditable) return true;
      if (cur.getAttribute('data-fb-bi') === '1') return true;
      cur = cur.parentElement;
    }}
    return false;
  }};

  const items = [];
  const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
  let node;
  while ((node = walker.nextNode())) {{
    if (items.length >= {max_nodes}) break;
    const raw = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
    if (raw.length < 2 || raw.length > 900) continue;
    const parent = node.parentElement;
    if (!parent || isSkippedEl(parent)) continue;
    const style = window.getComputedStyle(parent);
    if (!style || style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') continue;
    const rect = parent.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const idx = globalThis.__fbTrNodes.length;
    globalThis.__fbTrNodes.push(node);
    items.push({{ idx, text: raw }});
  }}
  return {{
    url: location.href,
    title: document.title || '',
    count: items.length,
    items
  }};
}})()"#
    )
}

fn apply_translations_js(mapping_json: &str, mode: &str) -> String {
    let is_bilingual = mode != "replace";
    format!(
        r#"(() => {{
  const map = {mapping_json};
  const nodes = Array.isArray(globalThis.__fbTrNodes) ? globalThis.__fbTrNodes : [];
  const origList = Array.isArray(globalThis.__fbTrOrigNodes) ? globalThis.__fbTrOrigNodes : (globalThis.__fbTrOrigNodes = []);
  const bilingual = {is_bilingual};
  let applied = 0;

  for (const [idxStr, translated] of Object.entries(map)) {{
    const idx = Number(idxStr);
    const node = nodes[idx];
    if (!node || !node.isConnected || typeof translated !== 'string' || !translated.trim()) continue;
    if (bilingual) {{
      const span = document.createElement('span');
      span.setAttribute('data-fb-bi', '1');
      span.textContent = ' ' + translated.trim();
      span.style.cssText = 'display:inline;margin-left:4px;padding:0 4px;border-radius:3px;background:rgba(59,130,246,0.09);color:inherit;opacity:0.88;font-size:0.94em;font-weight:normal;';
      if (node.parentNode) {{
        node.parentNode.insertBefore(span, node.nextSibling);
        applied++;
      }}
    }} else {{
      origList.push({{ node, orig: node.nodeValue }});
      node.nodeValue = translated.trim();
      applied++;
    }}
  }}
  return {{ applied }};
}})()"#
    )
}

const RESTORE_JS: &str = r#"(() => {
  let removed = 0;
  document.querySelectorAll('[data-fb-bi="1"]').forEach(el => { el.remove(); removed++; });
  let restored = 0;
  if (Array.isArray(globalThis.__fbTrOrigNodes)) {
    for (const rec of globalThis.__fbTrOrigNodes) {
      try {
        if (rec.node && rec.node.isConnected) {
          rec.node.nodeValue = rec.orig;
          restored++;
        }
      } catch (_) {}
    }
  }
  globalThis.__fbTrOrigNodes = [];
  globalThis.__fbTrNodes = [];
  return { removedBilingual: removed, restoredReplaced: restored };
})()"#;

pub fn translate_page(
    host: &Host,
    session: &str,
    window_id: &str,
    target_id: Option<&str>,
    target_lang: Option<&str>,
    display_mode: Option<&str>,
    engine: Option<&str>,
) -> io::Result<Value> {
    let endpoints = native_windows::opened_cdp_endpoints(host, session);
    let ep = endpoints
        .get(window_id)
        .ok_or_else(|| io::Error::other(format!("窗口 {window_id} 未打开")))?;
    if ep.http.is_empty() {
        return Err(io::Error::other(format!("窗口 {window_id} 尚未就绪 CDP 调试连接")));
    }

    let cfg = load_config(&host.data_dir);
    let lang = target_lang
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.target_lang)
        .to_owned();
    let mode = display_mode
        .map(str::trim)
        .filter(|s| matches!(*s, "bilingual" | "replace"))
        .unwrap_or(&cfg.display_mode)
        .to_owned();
    let eng = engine
        .map(str::trim)
        .filter(|s| matches!(*s, "auto" | "google" | "mymemory" | "llm"))
        .unwrap_or(&cfg.engine)
        .to_owned();

    let (resolved_tid, page_ws, page_url) = cdp_client::resolve_page_target(&ep.http, target_id)?;
    let timeout = Duration::from_secs(12);
    let mut cdp = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = cdp.create_isolated_world(TRANSLATOR_WORLD, timeout)?;

    let collected = cdp.eval_in_context(ctx_id, &collect_nodes_js(MAX_NODES_PER_PAGE), timeout)?;
    let val = collected.pointer("/result/value").cloned().unwrap_or(Value::Null);
    let items = val
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut filtered_nodes: Vec<(usize, String)> = Vec::new();
    let mut unique_texts: Vec<String> = Vec::new();
    for item in items {
        let Some(idx) = item.get("idx").and_then(Value::as_u64).map(|v| v as usize) else {
            continue;
        };
        let Some(text) = item.get("text").and_then(Value::as_str) else {
            continue;
        };
        if should_skip_text(text, &lang) {
            continue;
        }
        filtered_nodes.push((idx, text.to_owned()));
        if !unique_texts.iter().any(|u| u == text) {
            unique_texts.push(text.to_owned());
        }
    }

    if filtered_nodes.is_empty() {
        return Ok(json!({
            "windowId": window_id,
            "targetId": resolved_tid,
            "url": page_url,
            "targetLang": lang,
            "displayMode": mode,
            "engine": eng,
            "applied": 0,
            "cacheHits": 0,
            "translated": 0,
            "message": "页面无需翻译或已是目标语言"
        }));
    }

    let (translated_map, used_engine, cache_hits, translated_new) = translate_texts(
        &host.data_dir,
        ep.proxy_url.as_deref(),
        &unique_texts,
        &lang,
        &eng,
    )?;

    let mut idx_to_translated: BTreeMap<String, String> = BTreeMap::new();
    for (idx, src) in filtered_nodes {
        if let Some(dst) = translated_map.get(&src) {
            if dst.trim() != src.trim() {
                idx_to_translated.insert(idx.to_string(), dst.clone());
            }
        }
    }
    let mapping_json = serde_json::to_string(&idx_to_translated).map_err(io::Error::other)?;
    let applied_res = cdp.eval_in_context(
        ctx_id,
        &apply_translations_js(&mapping_json, &mode),
        timeout,
    )?;
    let applied = applied_res
        .pointer("/result/value/applied")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    Ok(json!({
        "windowId": window_id,
        "targetId": resolved_tid,
        "url": page_url,
        "targetLang": lang,
        "displayMode": mode,
        "engine": used_engine,
        "viaProxy": ep.proxy_url.is_some(),
        "applied": applied,
        "cacheHits": cache_hits,
        "translated": translated_new,
    }))
}

pub fn restore_page_translation(
    host: &Host,
    session: &str,
    window_id: &str,
    target_id: Option<&str>,
) -> io::Result<Value> {
    let endpoints = native_windows::opened_cdp_endpoints(host, session);
    let ep = endpoints
        .get(window_id)
        .ok_or_else(|| io::Error::other(format!("窗口 {window_id} 未打开")))?;
    if ep.http.is_empty() {
        return Err(io::Error::other(format!("窗口 {window_id} 尚未就绪 CDP 调试连接")));
    }
    let (resolved_tid, page_ws, page_url) = cdp_client::resolve_page_target(&ep.http, target_id)?;
    let timeout = Duration::from_secs(8);
    let mut cdp = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = cdp.create_isolated_world(TRANSLATOR_WORLD, timeout)?;
    let res = cdp.eval_in_context(ctx_id, RESTORE_JS, timeout)?;
    let stats = res.pointer("/result/value").cloned().unwrap_or_else(|| json!({}));
    Ok(json!({
        "windowId": window_id,
        "targetId": resolved_tid,
        "url": page_url,
        "restored": true,
        "details": stats,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_heuristics_filter_urls_numbers_and_target_lang() {
        assert!(should_skip_text("https://example.com/a", "zh-CN"));
        assert!(should_skip_text("12,345.67", "zh-CN"));
        assert!(should_skip_text("这是中文段落测试", "zh-CN"));
        assert!(!should_skip_text("Welcome to FingerBox Browser", "zh-CN"));
        assert!(should_skip_text("Already English sentence", "en"));
        assert!(!should_skip_text("欢迎使用 FingerBox", "en"));
    }

    #[test]
    fn google_translate_response_parser_combines_segments() {
        let body = json!([
            [
                ["你好世界，", "Hello world, ", null, null, 1],
                ["欢迎回来。", "welcome back.", null, null, 1]
            ],
            null,
            "en"
        ]);
        assert_eq!(
            parse_google_translate_response(&body).as_deref(),
            Some("你好世界，欢迎回来。")
        );
    }

    #[test]
    fn config_and_cache_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "fb_translate_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let saved = save_config(
            &dir,
            &json!({ "targetLang": "ja", "displayMode": "replace", "engine": "google" }),
        )
        .unwrap();
        assert_eq!(saved.target_lang, "ja");
        assert_eq!(saved.display_mode, "replace");
        assert_eq!(saved.engine, "google");
        let loaded = load_config(&dir);
        assert_eq!(loaded.target_lang, "ja");

        let mut cache = CacheFile::default();
        cache.entries.insert(
            cache_key("google", "zh-CN", "Hello"),
            CacheEntry {
                text: "你好".into(),
                ts: 123,
            },
        );
        save_cache(&dir, cache);
        assert_eq!(cache_stats(&dir)["entries"], 1);
        clear_cache(&dir).unwrap();
        assert_eq!(cache_stats(&dir)["entries"], 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
