//! High-reliability stealth CDP primitives for both the built-in Side Agent and external MCP clients.
//!
//! Incorporates MIT-licensed interaction patterns from Moltskin-Browser:
//! - Isolated-world DOM snapshots with open Shadow DOM & same-origin `<iframe>` piercing (`>>>`),
//!   modal/dialog prioritization, hidden `<input type="file">` exposure, and FNV-1a guarded `snap-ref:` tokens
//! - Short `@1` / `@2` persistent reference cache per window/tab + `loc=text:` / `loc=role:` / `loc=href:` locators
//! - Hit-tested occlusion/disabled/readonly/hidden/stale validation with Gaussian hitbox sampling
//! - Adaptive `auto` input mode (`human` biometric trajectories on social/commerce/payment/auth sites, `fast` elsewhere)
//! - Practical primitives: `wait_for_page`, `open_or_reuse_tab`, `upload_file`, `handle_dialog`,
//!   `select_option`, `hover_page`, `drag_page`, `navigate_history`, `capture_network_json`, `evaluate_page`.

use crate::{
    cdp_client::{self, CdpSession},
    humanize,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const ISOLATED_WORLD_NAME: &str = "fingerbox_agent";

// ==================== Adaptive Input Mode (reused from Moltskin-Browser MIT) ====================

const SOCIAL_MEDIA_DOMAINS: &[&str] = &[
    "x.com",
    "twitter.com",
    "tiktok.com",
    "tiktokv.com",
    "instagram.com",
    "facebook.com",
    "fb.com",
    "messenger.com",
    "threads.net",
    "threads.com",
    "whatsapp.com",
    "meta.com",
    "youtube.com",
    "youtu.be",
    "linkedin.com",
    "reddit.com",
    "pinterest.com",
    "snapchat.com",
    "discord.com",
    "discordapp.com",
    "telegram.org",
    "t.me",
    "twitch.tv",
    "quora.com",
    "bsky.app",
    "tumblr.com",
    "xiaohongshu.com",
    "xhslink.com",
    "douyin.com",
    "iesdouyin.com",
    "weibo.com",
    "weibo.cn",
    "bilibili.com",
    "kuaishou.com",
    "zhihu.com",
    "weixin.qq.com",
];

const HIGH_RISK_DOMAINS: &[&str] = &[
    "tiktokglobalshop.com",
    "shopify.com",
    "myshopify.com",
    "shop.app",
    "temu.com",
    "pinduoduo.com",
    "aliexpress.com",
    "aliexpress.us",
    "alibaba.com",
    "1688.com",
    "taobao.com",
    "tmall.com",
    "jd.com",
    "etsy.com",
    "walmart.com",
    "target.com",
    "bestbuy.com",
    "shein.com",
    "mercari.com",
    "rakuten.co.jp",
    "ozon.ru",
    "wildberries.ru",
    "ticketmaster.com",
    "nike.com",
    "stockx.com",
    "stubhub.com",
    "airbnb.com",
    "booking.com",
    "indeed.com",
    "glassdoor.com",
    "zillow.com",
    "accounts.google.com",
    "mail.google.com",
    "ads.google.com",
    "appleid.apple.com",
    "idmsa.apple.com",
    "icloud.com",
    "login.microsoftonline.com",
    "login.live.com",
    "account.microsoft.com",
    "outlook.live.com",
    "outlook.office.com",
    "login.yahoo.com",
    "mail.yahoo.com",
    "proton.me",
    "protonmail.com",
    "okta.com",
    "auth0.com",
    "paypal.com",
    "stripe.com",
    "wise.com",
    "payoneer.com",
    "airwallex.com",
    "revolut.com",
    "coinbase.com",
    "binance.com",
    "okx.com",
    "bybit.com",
    "kraken.com",
    "chase.com",
    "bankofamerica.com",
    "wellsfargo.com",
    "citi.com",
    "americanexpress.com",
    "chatgpt.com",
    "auth.openai.com",
    "claude.ai",
    "gemini.google.com",
    "grok.com",
    "perplexity.ai",
    "chat.deepseek.com",
];

const MULTI_TLD_BRANDS: &[&str] = &[
    "amazon",
    "ebay",
    "shopee",
    "lazada",
    "mercadolibre",
    "mercadolivre",
    "sellercentral",
];

const LOW_RISK_SUBDOMAINS: &[&str] = &[
    "docs",
    "doc",
    "developer",
    "developers",
    "dev",
    "status",
    "help",
    "support",
    "blog",
    "learn",
    "academy",
    "about",
    "careers",
    "press",
];

const HIGH_RISK_SUBDOMAINS: &[&str] = &[
    "accounts",
    "account",
    "login",
    "signin",
    "auth",
    "sso",
    "passport",
    "seller",
    "sellercentral",
    "ads",
    "checkout",
    "pay",
    "billing",
    "verify",
];

const HIGH_RISK_PATH_SEGMENTS: &[&str] = &[
    "login",
    "signin",
    "sign-in",
    "signup",
    "sign-up",
    "register",
    "oauth",
    "oauth2",
    "sso",
    "2fa",
    "mfa",
    "otp",
    "verify",
    "verification",
    "checkpoint",
    "challenge",
    "captcha",
    "checkout",
    "payment",
    "payments",
    "billing",
    "account-recovery",
];

#[derive(Debug, Clone)]
pub struct InputModeDecision {
    pub humanized: bool,
    pub resolved_mode: &'static str,
    pub reason: String,
}

fn match_domain(host: &str, domains: &[&'static str]) -> Option<&'static str> {
    for &d in domains {
        if host == d || host.ends_with(&format!(".{d}")) {
            return Some(d);
        }
    }
    None
}

fn is_local_host(host: &str) -> bool {
    if host.is_empty()
        || matches!(host, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0")
        || !host.contains('.')
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".lan")
    {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => v6.is_loopback(),
        };
    }
    false
}

pub fn classify_url_input_mode(url: &str) -> InputModeDecision {
    let trimmed = url.trim();
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return InputModeDecision {
            humanized: false,
            resolved_mode: "fast",
            reason: "non_http".into(),
        };
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return InputModeDecision {
            humanized: false,
            resolved_mode: "fast",
            reason: "non_http".into(),
        };
    }
    let host = parsed
        .host_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .to_owned();
    if is_local_host(&host) {
        return InputModeDecision {
            humanized: false,
            resolved_mode: "fast",
            reason: "local_host".into(),
        };
    }
    if let Some(social) = match_domain(&host, SOCIAL_MEDIA_DOMAINS) {
        return InputModeDecision {
            humanized: true,
            resolved_mode: "human",
            reason: format!("social_domain:{social}"),
        };
    }
    let first_label = host.split('.').next().unwrap_or("");
    if !LOW_RISK_SUBDOMAINS.contains(&first_label) {
        if let Some(hr) = match_domain(&host, HIGH_RISK_DOMAINS) {
            return InputModeDecision {
                humanized: true,
                resolved_mode: "human",
                reason: format!("high_risk_domain:{hr}"),
            };
        }
        for &brand in MULTI_TLD_BRANDS {
            if host == brand
                || host.starts_with(&format!("{brand}."))
                || host.contains(&format!(".{brand}."))
            {
                return InputModeDecision {
                    humanized: true,
                    resolved_mode: "human",
                    reason: format!("high_risk_domain:{brand}"),
                };
            }
        }
    }
    for seg in parsed.path().to_ascii_lowercase().split('/') {
        if !seg.is_empty() && HIGH_RISK_PATH_SEGMENTS.contains(&seg) {
            return InputModeDecision {
                humanized: true,
                resolved_mode: "human",
                reason: format!("high_risk_path:/{seg}"),
            };
        }
    }
    if HIGH_RISK_SUBDOMAINS.contains(&first_label) {
        return InputModeDecision {
            humanized: true,
            resolved_mode: "human",
            reason: format!("high_risk_subdomain:{first_label}"),
        };
    }
    InputModeDecision {
        humanized: false,
        resolved_mode: "fast",
        reason: "normal_task".into(),
    }
}

pub fn resolve_input_mode(url: &str, requested: Option<&str>) -> InputModeDecision {
    match requested
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("human" | "biometric" | "stealth" | "slow") => InputModeDecision {
            humanized: true,
            resolved_mode: "human",
            reason: "explicit_human".into(),
        },
        Some("fast" | "direct" | "instant" | "raw") => InputModeDecision {
            humanized: false,
            resolved_mode: "fast",
            reason: "explicit_fast".into(),
        },
        _ => classify_url_input_mode(url),
    }
}

// ==================== Persistent @N Ref Store ====================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CachedElementRef {
    pub short_ref: String, // "@1"
    pub snap_ref: String,  // "snap-ref:..."
    pub selector: String,
    pub label: String,
    pub tag: String,
    pub role: String,
    pub input_type: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, Default)]
struct WindowRefCache {
    last_target_id: String,
    /// target_id -> (short_ref "@1" -> CachedElementRef)
    by_target: HashMap<String, HashMap<String, CachedElementRef>>,
}

static REF_STORE: OnceLock<Mutex<HashMap<String, WindowRefCache>>> = OnceLock::new();

fn ref_store() -> &'static Mutex<HashMap<String, WindowRefCache>> {
    REF_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn normalize_short_ref(raw: &str) -> Option<String> {
    let t = raw.trim();
    let rest = if let Some(r) = t.strip_prefix("@e") {
        r
    } else if let Some(r) = t.strip_prefix('@') {
        r
    } else if let Some(r) = t.strip_prefix('e') {
        r
    } else {
        return None;
    };
    if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!("@{rest}"))
    } else {
        None
    }
}

pub fn remember_snapshot(window_id: &str, target_id: &str, elements: &[Value]) {
    let mut map = HashMap::new();
    for (idx, el) in elements.iter().enumerate() {
        let short_ref = format!("@{}", idx + 1);
        let snap_ref = el["snapRef"].as_str().unwrap_or("").to_owned();
        let selector = el["selector"].as_str().unwrap_or("").to_owned();
        let label = el["label"].as_str().unwrap_or("").to_owned();
        let tag = el["tag"].as_str().unwrap_or("").to_owned();
        let role = el["role"].as_str().unwrap_or("").to_owned();
        let input_type = el["type"].as_str().unwrap_or("").to_owned();
        let hidden = el["hidden"].as_bool().unwrap_or(false);
        map.insert(
            short_ref.clone(),
            CachedElementRef {
                short_ref,
                snap_ref,
                selector,
                label,
                tag,
                role,
                input_type,
                hidden,
            },
        );
    }
    let mut guard = ref_store().lock().unwrap();
    let entry = guard.entry(window_id.to_owned()).or_default();
    entry.last_target_id = target_id.to_owned();
    entry.by_target.insert(target_id.to_owned(), map);
    if entry.by_target.len() > 16 {
        let keep = target_id.to_owned();
        entry.by_target.retain(|k, _| k == &keep);
    }
}

pub fn lookup_cached_ref(window_id: &str, target_id: Option<&str>, raw: &str) -> Option<CachedElementRef> {
    let short = normalize_short_ref(raw)?;
    let guard = ref_store().lock().unwrap();
    let win = guard.get(window_id)?;
    let tid = target_id
        .filter(|s| !s.is_empty())
        .unwrap_or(win.last_target_id.as_str());
    if let Some(found) = win.by_target.get(tid).and_then(|m| m.get(&short)) {
        return Some(found.clone());
    }
    for m in win.by_target.values() {
        if let Some(found) = m.get(&short) {
            return Some(found.clone());
        }
    }
    None
}

/// Returns `"selector label"` hint for safety/publish-gate inspection.
pub fn lookup_ref_hint(window_id: &str, target_id: Option<&str>, selector_or_ref: &str) -> String {
    if let Some(cached) = lookup_cached_ref(window_id, target_id, selector_or_ref) {
        return format!("{} {} {}", cached.tag, cached.label, cached.selector)
            .trim()
            .to_owned();
    }
    selector_or_ref.to_owned()
}

/// Translate `@N` / `eN` / `loc=...` into a concrete selector string understood by `_resolve_target_iife`.
pub fn resolve_selector_input(
    window_id: &str,
    target_id: Option<&str>,
    raw: &str,
) -> io::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(io::Error::other("选择器或元素引用不能为空"));
    }
    if let Some(short) = normalize_short_ref(trimmed) {
        let Some(cached) = lookup_cached_ref(window_id, target_id, &short) else {
            return Err(io::Error::other(format!(
                "STALE_ELEMENT_REF: 未找到元素引用 {short}，请先调用 snapshot_page 获取最新页面快照"
            )));
        };
        if !cached.snap_ref.is_empty() {
            return Ok(cached.snap_ref);
        }
        return Ok(cached.selector);
    }
    if let Some(rest) = trimmed.strip_prefix("loc=") {
        let rest = rest.trim();
        if let Some(t) = rest.strip_prefix("text:") {
            return Ok(format!("text={}", t.trim()));
        }
        if let Some(c) = rest.strip_prefix("css:") {
            return Ok(c.trim().to_owned());
        }
        if let Some(h) = rest.strip_prefix("href:") {
            let escaped = h.trim().replace('"', "\\\"");
            return Ok(format!(r#"a[href*="{escaped}"]"#));
        }
        if let Some(r) = rest.strip_prefix("role:") {
            let parts: Vec<&str> = r.splitn(2, ':').collect();
            let role = parts[0].trim();
            if parts.len() == 2 && !parts[1].trim().is_empty() {
                return Ok(format!("text={}", parts[1].trim()));
            }
            let escaped = role.replace('"', "\\\"");
            return Ok(format!(r#"[role="{escaped}"], {escaped}"#));
        }
    }
    Ok(trimmed.to_owned())
}

// ==================== Isolated-World JS Scripts (reused from Moltskin-Browser MIT) ====================

const SNAPSHOT_JS_TEMPLATE: &str = r##"
(() => {
  const safeEnd = (text, index) => {
    const unit = text.charCodeAt(index);
    const prev = text.charCodeAt(index - 1);
    return unit >= 0xdc00 && unit <= 0xdfff && prev >= 0xd800 && prev <= 0xdbff ? index - 1 : index;
  };
  const cleanText = (value) => (value && value.toWellFormed) ? value.toWellFormed() : String(value || '');
  const clipText = (value, cap) => cleanText(String(value || '').slice(0, safeEnd(String(value || ''), cap)));
  const viewport = __VIEWPORT_ONLY__
    ? { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }
    : null;
  const visibleRect = (el, win, clip, offsetX, offsetY) => {
    const r = el.getBoundingClientRect();
    if (r.width <= 1 || r.height <= 1) return null;
    if (clip && (r.right + offsetX <= clip.left || r.left + offsetX >= clip.right ||
                 r.bottom + offsetY <= clip.top || r.top + offsetY >= clip.bottom)) return null;
    const style = (win || window).getComputedStyle(el);
    if (!style || style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) {
      return null;
    }
    if (typeof el.checkVisibility === 'function' && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) {
      return null;
    }
    return r;
  };
  const siblingGroups = new WeakMap();
  const nthOfType = (el, parent) => {
    if (!parent || parent.childElementCount <= 1) return 0;
    let groups = siblingGroups.get(parent);
    if (!groups) {
      groups = new Map();
      for (const child of parent.children) {
        let positions = groups.get(child.tagName);
        if (!positions) {
          positions = new Map();
          groups.set(child.tagName, positions);
        }
        positions.set(child, positions.size + 1);
      }
      siblingGroups.set(parent, groups);
    }
    const positions = groups.get(el.tagName);
    return positions.size > 1 ? positions.get(el) : 0;
  };
  const cssEsc = (s) => (typeof CSS !== 'undefined' && CSS.escape)
    ? CSS.escape(String(s || ''))
    : String(s || '').replace(/[^a-zA-Z0-9_-]/g, '\\$&');
  const cssPathInRoot = (el, rootNode) => {
    const scope = rootNode || document;
    const isDoc = scope.nodeType === 9;
    const stopNode = isDoc ? scope.documentElement : scope;
    if (el.id && /^[A-Za-z_][A-Za-z0-9_\-:.]*$/.test(el.id)) {
      const byId = '#' + cssEsc(el.id);
      try { if (scope.querySelectorAll(byId).length === 1) return byId; } catch (_) {}
    }
    for (const attr of ['data-testid', 'name', 'aria-label', 'placeholder']) {
      const v = el.getAttribute(attr);
      if (v && v.length <= 64) {
        const candidate = `${el.tagName.toLowerCase()}[${attr}="${cssEsc(v)}"]`;
        try { if (scope.querySelectorAll(candidate).length === 1) return candidate; } catch (_) {}
      }
    }
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur !== stopNode) {
      let tag = cur.tagName.toLowerCase();
      if (cur.id && /^[A-Za-z_][A-Za-z0-9_\-:.]*$/.test(cur.id)) {
        const byId = '#' + cssEsc(cur.id);
        try {
          if (scope.querySelectorAll(byId).length === 1) { parts.unshift(byId); break; }
        } catch (_) {
          if (rootNode === document) {
            try { opaqueFrames.push(cssPathInRoot(host, rootNode)); } catch (__) {}
          }
        }
      }
      const parent = cur.parentElement;
      const index = nthOfType(cur, parent || (!isDoc && cur.parentNode === scope ? scope : null));
      if (index) tag += `:nth-of-type(${index})`;
      parts.unshift(tag);
      cur = parent;
    }
    return parts.join(' > ');
  };
  const labelTextOnly = (labelEl) => {
    if (!labelEl) return '';
    const pieces = [];
    const walkText = (node) => {
      if (!node) return;
      if (node.nodeType === 3) {
        const t = (node.nodeValue || '').trim();
        if (t) pieces.push(t);
        return;
      }
      if (node.nodeType !== 1) return;
      const tn = node.tagName.toUpperCase();
      if (tn === 'INPUT' || tn === 'SELECT' || tn === 'TEXTAREA' || tn === 'OPTION' || tn === 'SCRIPT' || tn === 'STYLE') return;
      for (const ch of node.childNodes) walkText(ch);
    };
    walkText(labelEl);
    return pieces.join(' ').replace(/\s+/g, ' ').trim();
  };
  const getAccessibleLabel = (el, rootNode) => {
    const ariaLabel = (el.getAttribute('aria-label') || '').trim();
    if (ariaLabel) return ariaLabel;
    const labelledBy = (el.getAttribute('aria-labelledby') || '').trim();
    if (labelledBy && rootNode) {
      const parts = labelledBy.split(/\s+/).map((id) => {
        const target = rootNode.getElementById ? rootNode.getElementById(id) : rootNode.querySelector('#' + cssEsc(id));
        return target ? (target.innerText || target.textContent || '').trim() : '';
      }).filter(Boolean);
      if (parts.length) return parts.join(' ');
    }
    const tag = el.tagName.toLowerCase();
    const inputType = tag === 'input' ? (el.getAttribute('type') || '').toLowerCase() : '';
    if (tag === 'input' && (inputType === 'submit' || inputType === 'button' || inputType === 'reset')) {
      const btnVal = (el.value || '').trim();
      if (btnVal) return btnVal;
      const ttl = (el.getAttribute('title') || '').trim();
      if (ttl) return ttl;
    }
    if (tag === 'input' || tag === 'textarea' || tag === 'select') {
      if (el.id && rootNode && rootNode.querySelector) {
        try {
          const explicit = rootNode.querySelector(`label[for="${cssEsc(el.id)}"]`);
          const txt = labelTextOnly(explicit);
          if (txt) return txt;
        } catch (_) {
          if (rootNode === document) {
            try { opaqueFrames.push(cssPathInRoot(host, rootNode)); } catch (__) {}
          }
        }
      }
      if (el.closest) {
        const txt = labelTextOnly(el.closest('label'));
        if (txt) return txt;
      }
      const ph = (el.getAttribute('placeholder') || '').trim();
      if (ph) return ph;
      const ttl = (el.getAttribute('title') || '').trim();
      if (ttl) return ttl;
      const nm = (el.getAttribute('name') || '').trim();
      if (nm) return nm;
      return '';
    }
    const txt = (el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim();
    if (txt) return txt;
    const ttl = (el.getAttribute('title') || '').trim();
    if (ttl) return ttl;
    const img = el.querySelector && el.querySelector('img[alt]');
    if (img && img.getAttribute('alt')) return img.getAttribute('alt').trim();
    return '';
  };
  const interactiveSelector = [
    'a[href]', 'button', 'input:not([type="hidden"])', 'textarea', 'select', 'summary',
    '[role="button"]', '[role="link"]', '[role="textbox"]', '[role="searchbox"]',
    '[role="checkbox"]', '[role="radio"]', '[role="switch"]', '[role="combobox"]',
    '[role="listbox"]', '[role="option"]', '[role="menuitem"]', '[role="menuitemcheckbox"]',
    '[role="menuitemradio"]', '[role="tab"]', '[role="slider"]', '[role="spinbutton"]',
    '[contenteditable]:not([contenteditable="false"])'
  ].join(',');
  const elements = [];
  const extraTexts = [];
  const opaqueFrames = [];
  const seenRoots = new Set();
  const fnv1a = (str) => {
    let h = 0x811c9dc5;
    for (let i = 0; i < str.length; i++) {
      h ^= str.charCodeAt(i);
      h = Math.imul(h, 0x01000193);
    }
    return (h >>> 0).toString(16).padStart(8, '0');
  };
  const currentPageKey = () => fnv1a(`${location.origin || ''}|${location.pathname || ''}|${location.search || ''}|${location.hash || ''}`);
  const nodeGuard = (el) => {
    const tag = (el && el.tagName ? el.tagName : '').toLowerCase();
    const role = ((el && el.getAttribute && el.getAttribute('role')) || '').trim().toLowerCase();
    const type = ((el && el.getAttribute && el.getAttribute('type')) || '').trim().toLowerCase();
    const name = ((el && el.getAttribute && el.getAttribute('name')) || '').trim().slice(0, 60);
    const href = ((el && el.getAttribute && el.getAttribute('href')) || '').trim().slice(0, 120);
    const ariaLabel = ((el && el.getAttribute && el.getAttribute('aria-label')) || '').trim().slice(0, 80);
    const isForm = tag === 'input' || tag === 'textarea' || tag === 'select' || Boolean(el && el.isContentEditable) || role === 'textbox' || role === 'searchbox' || role === 'combobox';
    const text = isForm ? '' : ((el && (el.innerText || el.textContent)) || '').replace(/\s+/g, ' ').trim().slice(0, 80);
    const testid = (el && el.dataset && el.dataset.testid) ? String(el.dataset.testid).slice(0, 60) : '';
    return fnv1a(`${tag}|${role}|${type}|${name}|${href}|${ariaLabel}|${text}|${testid}`);
  };
  const resolveOffsets = (el) => {
    let ox = 0, oy = 0;
    let doc = el && el.ownerDocument;
    let guardDepth = 0;
    while (doc && doc !== document && guardDepth++ < 8) {
      const win = doc.defaultView;
      const frame = win && win.frameElement;
      if (!frame || !frame.getBoundingClientRect) break;
      const fr = frame.getBoundingClientRect();
      const parentWin = frame.ownerDocument && frame.ownerDocument.defaultView;
      const st = parentWin && parentWin.getComputedStyle ? parentWin.getComputedStyle(frame) : null;
      ox += fr.left + (st ? parseFloat(st.borderLeftWidth || '0') || 0 : 0);
      oy += fr.top + (st ? parseFloat(st.borderTopWidth || '0') || 0 : 0);
      doc = frame.ownerDocument;
    }
    return { offsetX: ox, offsetY: oy };
  };
  const prevSnap = globalThis.__fingerboxSnap;
  const snapGen = ((prevSnap && Number(prevSnap.gen)) || 0) + 1;
  const pageKey = currentPageKey();
  const snapNodes = new Map();
  const prevHistory = (prevSnap && prevSnap.pageKey === pageKey && prevSnap.history instanceof Map)
    ? prevSnap.history
    : new Map();
  prevHistory.set(String(snapGen), snapNodes);
  while (prevHistory.size > 8) {
    const oldestKey = prevHistory.keys().next().value;
    if (oldestKey === undefined) break;
    prevHistory.delete(oldestKey);
  }
  globalThis.__fingerboxSnap = {
    gen: snapGen,
    pageKey,
    currentPageKey,
    nodes: snapNodes,
    history: prevHistory,
    guard: nodeGuard,
    resolveOffsets,
  };
  const collectRoot = (rootNode, win, prefix, offsetX, offsetY, depth, inShadow, inIframe, clip) => {
    if (!rootNode || depth > 4 || elements.length >= __MAX_ELEMENTS__ || seenRoots.has(rootNode)) return;
    seenRoots.add(rootNode);
    let nodes = [];
    try { nodes = Array.from(rootNode.querySelectorAll(interactiveSelector)); } catch (_) { return; }
    if (rootNode === document && nodes.length > 1) {
      try {
        const dialogs = Array.from(document.querySelectorAll('dialog[open], [role="dialog"], [aria-modal="true"]'))
          .filter((d) => {
            const dr = visibleRect(d, win, viewport, 0, 0);
            return Boolean(dr && dr.width >= 40 && dr.height >= 40);
          });
        if (dialogs.length) {
          const dialogRank = (el) => {
            for (let i = dialogs.length - 1; i >= 0; i--) {
              if (dialogs[i].contains(el)) return i;
            }
            return -1;
          };
          nodes = nodes
            .map((el, idx) => ({ el, idx, rank: dialogRank(el) }))
            .sort((a, b) => (b.rank - a.rank) || (a.idx - b.idx))
            .map((x) => x.el);
        }
      } catch (_) {}
    }
    for (const el of nodes) {
      if (elements.length >= __MAX_ELEMENTS__) break;
      const tag = el.tagName.toLowerCase();
      const type = (el.getAttribute('type') || '').toLowerCase();
      const isFileInput = tag === 'input' && type === 'file';
      const r = visibleRect(el, win, clip, offsetX, offsetY);
      if (!r) {
        if (!isFileInput) continue;
        if (el.closest && el.closest('template, [inert], dialog:not([open])')) continue;
      }
      let rawLabel = getAccessibleLabel(el, rootNode).replace(/\s+/g, ' ').trim();
      if (isFileInput) {
        const accept = (el.getAttribute('accept') || '').trim();
        if (!rawLabel && el.parentElement) {
          const nearTxt = (el.parentElement.innerText || el.parentElement.textContent || '').replace(/\s+/g, ' ').trim();
          if (nearTxt && nearTxt.length <= 48) rawLabel = nearTxt;
        }
        const metaBits = [];
        if (accept) metaBits.push(`accept=${accept.slice(0, 48)}`);
        if (el.multiple) metaBits.push('multiple');
        if (metaBits.length) rawLabel = rawLabel ? `${rawLabel} (${metaBits.join(', ')})` : metaBits.join(', ');
        else if (!rawLabel) rawLabel = 'file upload';
      }
      const label = clipText(rawLabel, 120);
      const localSel = cssPathInRoot(el, rootNode);
      const fullSel = prefix ? `${prefix} >>> ${localSel}` : localSel;
      const nodeId = elements.length + 1;
      const guard = nodeGuard(el);
      snapNodes.set(nodeId, { el, guard });
      const snapRef = `snap-ref:${pageKey}:${snapGen}:${nodeId}:${guard}`;
      const item = {
        ref: '@' + nodeId,
        snapRef,
        selector: fullSel.length > 240 ? snapRef : cleanText(fullSel),
        tag,
        role: cleanText(el.getAttribute('role') || '') || undefined,
        label: label || undefined,
        x: r ? Math.round(r.left + offsetX + r.width / 2) : Math.round(offsetX),
        y: r ? Math.round(r.top + offsetY + r.height / 2) : Math.round(offsetY),
        w: r ? Math.round(r.width) : 0,
        h: r ? Math.round(r.height) : 0,
      };
      if (!r) item.hidden = true;
      if (type) item.type = type;
      const ariaDisabled = ((el.getAttribute && el.getAttribute('aria-disabled')) || '').toLowerCase() === 'true';
      if (('disabled' in el && el.disabled) || ariaDisabled) item.disabled = true;
      if (el.readOnly || ((el.getAttribute && el.getAttribute('aria-readonly')) || '').toLowerCase() === 'true') item.readonly = true;
      if (inShadow) item.inShadow = true;
      if (inIframe) item.inIframe = true;
      if (tag === 'a') {
        const rawHref = el.getAttribute('href') || '';
        item.href = rawHref.length > 200 ? clipText(rawHref, 200) + '…' : cleanText(rawHref);
      }
      if (tag === 'select') {
        const rawValue = String(el.value || '');
        const selOpt = el.selectedOptions && el.selectedOptions[0];
        const selText = selOpt ? (selOpt.textContent || '').replace(/\s+/g, ' ').trim() : '';
        item.value = clipText(selText && rawValue && selText !== rawValue ? `${rawValue}:${selText}` : (rawValue || selText), 100);
        const allOpts = Array.from(el.options || []);
        const opts = allOpts.slice(0, 8).map((o) => {
          const ot = (o.textContent || '').replace(/\s+/g, ' ').trim();
          return o.value && ot && o.value !== ot ? `${o.value}:${ot}` : (o.value || ot);
        });
        if (opts.length) item.options = opts.map(cleanText);
      } else if (tag === 'input' || tag === 'textarea') {
        const rawValue = String(el.value || '');
        item.value = type === 'password' ? (rawValue ? '***' : '') : clipText(rawValue, 160);
        if (type === 'checkbox' || type === 'radio') item.checked = Boolean(el.checked);
      } else if (el.isContentEditable) {
        item.value = clipText(String(el.innerText || '').trim(), 200);
      }
      elements.push(item);
    }
    if (elements.length >= __MAX_ELEMENTS__) return;
    let allEls = [];
    try { allEls = rootNode.querySelectorAll('*'); } catch (_) { return; }
    for (const host of allEls) {
      if (elements.length >= __MAX_ELEMENTS__) break;
      if (host.shadowRoot) {
        if (__INCLUDE_TEXT__ && extraTexts.length < 6) {
          const stxt = (host.shadowRoot.textContent || '').replace(/\s+/g, ' ').trim();
          if (stxt && stxt.length >= 12) extraTexts.push(clipText(stxt, 400));
        }
        const hostSel = cssPathInRoot(host, rootNode);
        const nextPrefix = prefix ? `${prefix} >>> ${hostSel}` : hostSel;
        collectRoot(host.shadowRoot, win, nextPrefix, offsetX, offsetY, depth + 1, true, inIframe, clip);
      }
      if (host.tagName === 'IFRAME' || host.tagName === 'FRAME') {
        const fr = visibleRect(host, win, clip, offsetX, offsetY);
        if (!fr) continue;
        try {
          const childDoc = host.contentDocument;
          const childWin = host.contentWindow;
          if (!childDoc || !childWin) {
            if (rootNode === document) opaqueFrames.push(cssPathInRoot(host, rootNode));
            continue;
          }
          const st = (win || window).getComputedStyle(host);
          const bl = parseFloat(st.borderLeftWidth || '0') || 0;
          const bt = parseFloat(st.borderTopWidth || '0') || 0;
          const frameSel = cssPathInRoot(host, rootNode);
          const nextPrefix = prefix ? `${prefix} >>> ${frameSel}` : frameSel;
          if (__INCLUDE_TEXT__ && childDoc.body && childDoc.body.innerText) {
            const ft = childDoc.body.innerText.replace(/\n{3,}/g, '\n\n').trim();
            if (ft) extraTexts.push(clipText(ft, 500));
          }
          const x = offsetX + fr.left + bl;
          const y = offsetY + fr.top + bt;
          const childClip = clip && {
            left: Math.max(clip.left, x), right: Math.min(clip.right, x + childWin.innerWidth),
            top: Math.max(clip.top, y), bottom: Math.min(clip.bottom, y + childWin.innerHeight),
          };
          collectRoot(childDoc, childWin, nextPrefix, x, y, depth + 1, inShadow, true, childClip);
        } catch (_) {
          if (rootNode === document) {
            try { opaqueFrames.push(cssPathInRoot(host, rootNode)); } catch (__) {}
          }
        }
      }
    }
  };
  collectRoot(document, window, '', 0, 0, 0, false, false, viewport);
  let bodyText = __INCLUDE_TEXT__
    ? ((document.body && document.body.innerText) || '').replace(/\n{3,}/g, '\n\n').trim()
    : '';
  let activeModal = '';
  try {
    const topDlg = Array.from(document.querySelectorAll('dialog[open], [role="dialog"], [aria-modal="true"]'))
      .filter((d) => { const dr = visibleRect(d, window, viewport, 0, 0); return Boolean(dr && dr.width >= 40 && dr.height >= 40); })
      .pop();
    if (topDlg) {
      const dt = (topDlg.innerText || '').replace(/\n{3,}/g, '\n\n').trim();
      const heading = topDlg.querySelector && topDlg.querySelector('h1,h2,h3,[role="heading"]');
      activeModal = clipText(
        (topDlg.getAttribute('aria-label') || (heading && (heading.innerText || heading.textContent)) || dt.split('\n')[0] || 'dialog').replace(/\s+/g, ' ').trim(),
        80
      );
      if (__INCLUDE_TEXT__ && __TEXT_OFFSET__ === 0 && dt && !bodyText.startsWith(dt.slice(0, 80))) {
        bodyText = `${dt}\n\n${bodyText}`;
      }
    }
  } catch (_) {}
  if (__INCLUDE_TEXT__ && extraTexts.length) {
    bodyText = (bodyText ? bodyText + '\n\n' : '') + extraTexts.join('\n\n');
  }
  const start = safeEnd(bodyText, Math.min(__TEXT_OFFSET__, bodyText.length));
  const end = safeEnd(bodyText, Math.min(start + 3200, bodyText.length));
  const scrollHeight = Math.max(
    (document.documentElement && document.documentElement.scrollHeight) || 0,
    (document.body && document.body.scrollHeight) || 0,
    window.innerHeight || 0
  );
  const scrollY = Math.round(window.scrollY || 0);
  const innerH = window.innerHeight || 800;
  const maxScroll = Math.max(0, scrollHeight - innerH);
  const scrollPct = maxScroll > 0 ? Math.min(100, Math.max(0, Math.round((scrollY / maxScroll) * 100))) : 0;
  return {
    url: location.href,
    title: cleanText(document.title || ''),
    readyState: document.readyState,
    viewport: {
      width: window.innerWidth,
      height: innerH,
      scrollX: Math.round(window.scrollX || 0),
      scrollY,
      scrollHeight: Math.round(scrollHeight),
      scrollPct,
      moreAbove: scrollY > 40,
      moreBelow: (scrollY + innerH) < (scrollHeight - 40),
    },
    ...(activeModal ? { activeModal } : {}),
    textExcerpt: cleanText(bodyText.slice(start, end)),
    textOffset: start,
    nextTextOffset: end < bodyText.length ? end : null,
    ...(opaqueFrames.length ? { opaqueFrames } : {}),
    elementCount: elements.length,
    elements,
  };
})()
"##;

fn build_resolve_target_iife(selector: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into());
    format!(
        r##"(() => {{
      const raw = {sel_json};
      const isVisibleNode = (n) => {{
        if (!n || !n.getBoundingClientRect) return false;
        const r = n.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0) return false;
        if (typeof n.checkVisibility === 'function' && !n.checkVisibility({{ checkOpacity: true, checkVisibilityCSS: true }})) return false;
        return true;
      }};
      const isUnoccluded = (n) => {{
        try {{
          const r = n.getBoundingClientRect();
          const cx = r.left + r.width / 2;
          const cy = r.top + r.height / 2;
          const doc = n.ownerDocument || document;
          const win = doc.defaultView || window;
          if (cx < 0 || cy < 0 || cx >= (win.innerWidth || 1280) || cy >= (win.innerHeight || 800)) return false;
          let curTarget = n;
          let curRoot = (n.getRootNode && n.getRootNode().elementFromPoint) ? n.getRootNode() : doc;
          let guard = 0;
          while (curRoot && guard++ < 10) {{
            const hit = curRoot.elementFromPoint ? curRoot.elementFromPoint(cx, cy) : null;
            if (!hit) return false;
            if (hit !== curTarget && !curTarget.contains(hit) && !hit.contains(curTarget)) return false;
            if (curRoot === doc) break;
            if (curRoot.host) {{
              curTarget = curRoot.host;
              curRoot = (curTarget.getRootNode && curTarget.getRootNode().elementFromPoint) ? curTarget.getRootNode() : doc;
            }} else break;
          }}
          return true;
        }} catch (_) {{ return true; }}
      }};
      const isInteractive = (n) => {{
        const t = (n.tagName || '').toLowerCase();
        if (t === 'a' || t === 'button' || t === 'label' || t === 'input' || t === 'textarea' || t === 'select') return true;
        const role = ((n.getAttribute && n.getAttribute('role')) || '').toLowerCase();
        return role === 'button' || role === 'link' || role === 'tab' || role === 'menuitem' || role === 'option' || role === 'checkbox' || role === 'radio';
      }};
      const searchText = (root, needle, offsetX, offsetY, depth, acc) => {{
        if (!root || depth > 4) return;
        try {{
          const candidates = Array.from(root.querySelectorAll('a,button,label,input,textarea,select,[role="button"],[role="link"],[role="tab"],[role="menuitem"],[role="option"],span,div,li,p,h1,h2,h3'));
          for (const n of candidates) {{
            const txt = (n.innerText || n.textContent || n.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
            if (!txt || !txt.includes(needle)) continue;
            const vis = isVisibleNode(n);
            const unocc = vis && isUnoccluded(n);
            acc.push({{ el: n, offsetX, offsetY, visTier: unocc ? 2 : (vis ? 1 : 0), exact: txt === needle ? 1 : 0, interactive: isInteractive(n) ? 1 : 0, len: txt.length, order: acc.length }});
          }}
          for (const host of Array.from(root.querySelectorAll('*'))) {{
            if (host.shadowRoot) searchText(host.shadowRoot, needle, offsetX, offsetY, depth + 1, acc);
            if ((host.tagName === 'IFRAME' || host.tagName === 'FRAME') && host.contentDocument) {{
              const fr = host.getBoundingClientRect();
              const hWin = (host.ownerDocument && host.ownerDocument.defaultView) || window;
              const st = hWin && hWin.getComputedStyle ? hWin.getComputedStyle(host) : null;
              const bl = st ? (parseFloat(st.borderLeftWidth || '0') || 0) : 0;
              const bt = st ? (parseFloat(st.borderTopWidth || '0') || 0) : 0;
              searchText(host.contentDocument, needle, offsetX + fr.left + bl, offsetY + fr.top + bt, depth + 1, acc);
            }}
          }}
        }} catch (_) {{}}
      }};
      if (raw.startsWith('snap-ref:')) {{
        const parts = raw.split(':');
        if (parts.length !== 5) return {{ stale: true, reason: 'malformed_ref' }};
        const [, refPageKey, refGen, refIdStr, refGuard] = parts;
        const refId = Number(refIdStr);
        const snap = globalThis.__fingerboxSnap;
        if (!snap || !snap.nodes || !Number.isInteger(refId) || refId <= 0) return {{ stale: true, reason: 'snapshot_missing' }};
        if (snap.pageKey !== refPageKey || snap.currentPageKey() !== refPageKey) return {{ stale: true, reason: 'page_or_snapshot_changed' }};
        const genNodes = (String(snap.gen) === refGen) ? snap.nodes : (snap.history instanceof Map ? snap.history.get(refGen) : null);
        if (!genNodes) return {{ stale: true, reason: 'page_or_snapshot_changed' }};
        const entry = genNodes.get(refId);
        const el = entry && entry.el;
        if (!el || !el.isConnected) return {{ stale: true, reason: 'node_detached' }};
        if (snap.guard(el) !== refGuard) return {{ stale: true, reason: 'node_changed' }};
        const offs = snap.resolveOffsets ? snap.resolveOffsets(el) : {{ offsetX: 0, offsetY: 0 }};
        return {{ el, offsetX: offs.offsetX || 0, offsetY: offs.offsetY || 0, fromRef: true }};
      }}
      if (raw.startsWith('text=')) {{
        let needle = raw.slice(5).trim();
        if (needle.length >= 2 && ((needle.startsWith('"') && needle.endsWith('"')) || (needle.startsWith("'") && needle.endsWith("'")))) {{
          needle = needle.slice(1, -1).trim();
        }}
        needle = needle.toLowerCase();
        if (!needle) return null;
        const matches = [];
        searchText(document, needle, 0, 0, 0, matches);
        if (!matches.length) return null;
        matches.sort((a, b) => (b.visTier - a.visTier) || (b.exact - a.exact) || (a.len - b.len) || (b.interactive - a.interactive) || (b.order - a.order));
        const best = matches[0];
        return {{ el: best.el, offsetX: best.offsetX, offsetY: best.offsetY }};
      }}
      if (raw.includes(' >>> ')) {{
        const parts = raw.split(' >>> ').map((s) => s.trim()).filter(Boolean);
        let root = document, win = window, offsetX = 0, offsetY = 0, el = null;
        for (let i = 0; i < parts.length; i++) {{
          if (!root || !root.querySelector) return null;
          el = root.querySelector(parts[i]);
          if (!el) return null;
          if (i < parts.length - 1) {{
            if (el.shadowRoot) {{
              root = el.shadowRoot;
            }} else if ((el.tagName === 'IFRAME' || el.tagName === 'FRAME') && el.contentDocument) {{
              const fr = el.getBoundingClientRect();
              const st = (win || window).getComputedStyle(el);
              offsetX += fr.left + (parseFloat(st.borderLeftWidth || '0') || 0);
              offsetY += fr.top + (parseFloat(st.borderTopWidth || '0') || 0);
              root = el.contentDocument;
              win = el.contentWindow || win;
            }} else return null;
          }}
        }}
        return el ? {{ el, offsetX, offsetY }} : null;
      }}
      const allDirect = Array.from(document.querySelectorAll(raw));
      if (allDirect.length === 1) return {{ el: allDirect[0], offsetX: 0, offsetY: 0 }};
      if (allDirect.length > 1) {{
        const vis = allDirect.filter(isVisibleNode);
        const unocc = vis.filter(isUnoccluded);
        if (unocc.length) {{
          const openDialogs = Array.from(document.querySelectorAll('dialog[open], [role="dialog"], [aria-modal="true"]')).filter(isVisibleNode);
          if (openDialogs.length) {{
            const rankOf = (n) => {{ for (let i = openDialogs.length - 1; i >= 0; i--) {{ if (openDialogs[i].contains(n)) return i; }} return -1; }};
            unocc.sort((a, b) => rankOf(b) - rankOf(a));
          }}
          return {{ el: unocc[0], offsetX: 0, offsetY: 0 }};
        }}
        return {{ el: vis.length ? vis[0] : allDirect[0], offsetX: 0, offsetY: 0 }};
      }}
      return null;
    }})()"##
    )
}

fn build_locate_selector_js(
    selector: &str,
    jitter: bool,
    check_occlusion: bool,
    check_disabled: bool,
    check_readonly: bool,
) -> String {
    let resolver = build_resolve_target_iife(selector);
    let re_resolve = selector.contains(" >>> ") || selector.starts_with("snap-ref:");
    format!(
        r##"(() => {{
  const resolved = {resolver};
  if (resolved && resolved.stale) return {{ stale: true, reason: resolved.reason || 'stale' }};
  if (!resolved || !resolved.el) return null;
  const el = resolved.el;
  const tag = el.tagName.toLowerCase();
  const type = (el.getAttribute('type') || '').toLowerCase();
  if ({check_disabled}) {{
    if ((el.matches && el.matches(':disabled')) || (el.closest && el.closest('[aria-disabled="true"],[inert]'))) return {{ disabled: true }};
  }}
  if ({check_readonly} && tag !== 'select') {{
    if (el.readOnly || (el.getAttribute && el.getAttribute('aria-readonly') === 'true')) return {{ readonly: true }};
  }}
  el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  const finalResolved = {re_resolve} ? {resolver} : resolved;
  if (finalResolved && finalResolved.stale) return {{ stale: true, reason: finalResolved.reason || 'stale' }};
  const ox = (finalResolved && finalResolved.offsetX) || 0;
  const oy = (finalResolved && finalResolved.offsetY) || 0;
  const r = el.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return {{ hidden: true }};
  if (typeof el.checkVisibility === 'function' && !el.checkVisibility({{ checkOpacity: true, checkVisibilityCSS: true }})) return {{ hidden: true }};
  const doc = el.ownerDocument || document;
  const docWin = doc.defaultView || window;
  const rootHit = (el.getRootNode && el.getRootNode().elementFromPoint) ? el.getRootNode() : doc;
  const isHit = (tx, ty) => {{
    if (tx < 0 || ty < 0 || tx >= (docWin.innerWidth || 1280) || ty >= (docWin.innerHeight || 800)) return false;
    let curTarget = el, curRoot = rootHit, guard = 0;
    while (curRoot && guard++ < 10) {{
      const hit = curRoot.elementFromPoint ? curRoot.elementFromPoint(tx, ty) : null;
      if (!hit) return false;
      const ok = hit === curTarget || curTarget.contains(hit) || hit.contains(curTarget)
        || (curTarget === el && el.labels && Array.from(el.labels).some((lb) => lb === hit || lb.contains(hit)));
      if (!ok) return false;
      if (curRoot === doc) break;
      if (curRoot.host) {{
        curTarget = curRoot.host;
        curRoot = (curTarget.getRootNode && curTarget.getRootNode().elementFromPoint) ? curTarget.getRootNode() : doc;
      }} else break;
    }}
    return true;
  }};
  let localCx = r.left + r.width / 2;
  let localCy = r.top + r.height / 2;
  let hitVerified = false;
  if ({jitter} && r.width > 4 && r.height > 4) {{
    const gauss = () => {{
      let u = 0, v = 0;
      while (u === 0) u = Math.random();
      while (v === 0) v = Math.random();
      return Math.sqrt(-2.0 * Math.log(u)) * Math.cos(2.0 * Math.PI * v);
    }};
    const padX = Math.max(1.5, Math.min(r.width * 0.16, r.width * 0.4));
    const padY = Math.max(1.5, Math.min(r.height * 0.18, r.height * 0.4));
    for (let attempt = 0; attempt < 4; attempt++) {{
      const tx = Math.max(r.left + padX, Math.min(r.right - padX, r.left + r.width * 0.5 + gauss() * r.width * 0.14));
      const ty = Math.max(r.top + padY, Math.min(r.bottom - padY, r.top + r.height * 0.5 + gauss() * r.height * 0.14));
      if (isHit(tx, ty)) {{ localCx = tx; localCy = ty; hitVerified = true; break; }}
    }}
  }}
  if ({check_occlusion} && !hitVerified) {{
    if (isHit(localCx, localCy)) {{
      hitVerified = true;
    }} else if (r.width >= 8 && r.height >= 8) {{
      const probes = [
        [r.left + r.width * 0.25, r.top + r.height * 0.5],
        [r.left + r.width * 0.75, r.top + r.height * 0.5],
        [r.left + r.width * 0.5, r.top + r.height * 0.75],
        [r.left + r.width * 0.5, r.top + r.height * 0.25],
      ];
      for (const [px, py] of probes) {{
        if (isHit(px, py)) {{ localCx = px; localCy = py; hitVerified = true; break; }}
      }}
    }}
    if (!hitVerified) return {{ occluded: true }};
  }}
  return {{
    x: Math.round(localCx + ox),
    y: Math.round(localCy + oy),
    w: Math.round(r.width),
    h: Math.round(r.height),
    tag,
    type,
  }};
}})()"##
    )
}

fn validate_located(val: &Value, display_sel: &str) -> io::Result<(i64, i64)> {
    if val.is_null() {
        return Err(io::Error::other(format!(
            "ELEMENT_NOT_FOUND: 未找到匹配元素 {display_sel}"
        )));
    }
    if val["stale"].as_bool() == Some(true) {
        return Err(io::Error::other(format!(
            "STALE_ELEMENT_REF: 页面已变化或元素引用已失效 ({display_sel})，请重新调用 snapshot_page"
        )));
    }
    if val["hidden"].as_bool() == Some(true) {
        return Err(io::Error::other(format!(
            "ELEMENT_HIDDEN: 目标元素不可见 ({display_sel})"
        )));
    }
    if val["disabled"].as_bool() == Some(true) {
        return Err(io::Error::other(format!(
            "ELEMENT_DISABLED: 目标元素已禁用 ({display_sel})"
        )));
    }
    if val["readonly"].as_bool() == Some(true) {
        return Err(io::Error::other(format!(
            "NOT_EDITABLE: 目标元素为只读状态 ({display_sel})"
        )));
    }
    if val["occluded"].as_bool() == Some(true) {
        return Err(io::Error::other(format!(
            "ELEMENT_OCCLUDED: 目标元素被遮挡 ({display_sel})，请先关闭弹窗或滚动页面"
        )));
    }
    let (Some(x), Some(y)) = (val["x"].as_i64(), val["y"].as_i64()) else {
        return Err(io::Error::other(format!(
            "ELEMENT_NOT_FOUND: 无法解析元素坐标 ({display_sel})"
        )));
    };
    Ok((x, y))
}

fn eval_isolated_on_target(
    http_endpoint: &str,
    target_id: Option<&str>,
    script: &str,
    timeout: Duration,
) -> io::Result<(String, String, Value)> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = session.create_isolated_world(ISOLATED_WORLD_NAME, timeout)?;
    let res = session.eval_in_context(ctx_id, script, timeout)?;
    Ok((tid, page_url, res.pointer("/result/value").cloned().unwrap_or(Value::Null)))
}

fn pseudo_jitter(seed: u64, span: u64) -> u64 {
    if span == 0 {
        return 0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    (nanos.wrapping_mul(6364136223846793005).wrapping_add(seed)) % span
}

// ==================== High-Level Primitives ====================

pub fn snapshot_page_ex(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    max_elements: usize,
    scope: &str,
    include_text: bool,
    text_offset: usize,
) -> io::Result<Value> {
    let cap = max_elements.clamp(10, 240);
    let viewport_only = scope.eq_ignore_ascii_case("viewport");
    let script = SNAPSHOT_JS_TEMPLATE
        .replace("__MAX_ELEMENTS__", &cap.to_string())
        .replace("__VIEWPORT_ONLY__", if viewport_only { "true" } else { "false" })
        .replace("__INCLUDE_TEXT__", if include_text { "true" } else { "false" })
        .replace("__TEXT_OFFSET__", &text_offset.to_string());
    let (tid, _url, mut val) =
        eval_isolated_on_target(http_endpoint, target_id, &script, Duration::from_secs(8))?;

    // Cross-origin OOPIF iframe piercing via CDP Accessibility + DOM.getBoxModel (ported from Moltskin frame_controls.py)
    let opaque_hosts: Vec<String> = val
        .get("opaqueFrames")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(obj) = val.as_object_mut() {
        obj.remove("opaqueFrames");
    }
    if !opaque_hosts.is_empty() && !browser_ws.is_empty() {
        let cur_len = val["elements"].as_array().map(|a| a.len()).unwrap_or(0);
        if cur_len < cap {
            let vp_w = val["viewport"]["width"].as_f64().unwrap_or(1280.0);
            let vp_h = val["viewport"]["height"].as_f64().unwrap_or(800.0);
            if let Ok(extra) = collect_cross_origin_frame_widgets(
                browser_ws,
                &tid,
                &opaque_hosts,
                cur_len,
                cap,
                if viewport_only { Some((vp_w, vp_h)) } else { None },
            ) {
                if !extra.is_empty() {
                    if let Some(arr) = val.get_mut("elements").and_then(Value::as_array_mut) {
                        arr.extend(extra);
                        let total = arr.len();
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("elementCount".into(), json!(total));
                        }
                    }
                }
            }
        }
    }

    if let Some(elements) = val.get("elements").and_then(Value::as_array) {
        remember_snapshot(window_id, &tid, elements);
    }
    if let Some(obj) = val.as_object_mut() {
        obj.insert("targetId".into(), json!(tid));
        if viewport_only {
            obj.insert("scope".into(), json!("viewport"));
        }
        if let Some(arr) = obj.get_mut("elements").and_then(Value::as_array_mut) {
            for item in arr.iter_mut() {
                if let Some(o) = item.as_object_mut() {
                    o.remove("snapRef");
                }
            }
        }
    }
    Ok(val)
}

fn ax_role_to_tag(role: &str) -> Option<&'static str> {
    match role {
        "textbox" | "searchbox" | "checkbox" | "radio" => Some("input"),
        "button" | "tab" | "switch" => Some("button"),
        "link" => Some("a"),
        _ => None,
    }
}

fn parse_quad_8(val: &Value) -> Option<[f64; 8]> {
    let arr = val.as_array()?;
    if arr.len() < 8 {
        return None;
    }
    let mut out = [0.0; 8];
    for i in 0..8 {
        out[i] = arr[i].as_f64()?;
    }
    Some(out)
}

fn project_frame_point(outer: &[f64; 8], cw: f64, ch: f64, x: f64, y: f64) -> (f64, f64) {
    let u = x / cw.max(1.0);
    let v = y / ch.max(1.0);
    let px = outer[0] + u * (outer[2] - outer[0]) + v * (outer[6] - outer[0]);
    let py = outer[1] + u * (outer[3] - outer[1]) + v * (outer[7] - outer[1]);
    (px, py)
}

fn collect_cross_origin_frame_widgets(
    browser_ws: &str,
    target_id: &str,
    hosts: &[String],
    start_idx: usize,
    cap: usize,
    viewport_clip: Option<(f64, f64)>,
) -> io::Result<Vec<Value>> {
    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(browser_ws, timeout)?;
    let attached = session.send_on_session(
        None,
        "Target.attachToTarget",
        json!({ "targetId": target_id, "flatten": true }),
        timeout,
    )?;
    let Some(main_sid) = attached["sessionId"].as_str().map(str::to_owned) else {
        return Ok(Vec::new());
    };
    let doc = session.send_on_session(Some(&main_sid), "DOM.getDocument", json!({ "depth": 0 }), timeout)?;
    let Some(root_node_id) = doc.pointer("/root/nodeId").and_then(Value::as_i64) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    let mut next_num = start_idx + 1;
    for host_sel in hosts {
        if start_idx + out.len() >= cap {
            break;
        }
        let Ok(q) = session.send_on_session(
            Some(&main_sid),
            "DOM.querySelector",
            json!({ "nodeId": root_node_id, "selector": host_sel }),
            timeout,
        ) else {
            continue;
        };
        let node_id = q["nodeId"].as_i64().unwrap_or(0);
        if node_id == 0 {
            continue;
        }
        let Ok(desc) = session.send_on_session(
            Some(&main_sid),
            "DOM.describeNode",
            json!({ "nodeId": node_id, "depth": 0 }),
            timeout,
        ) else {
            continue;
        };
        let Some(frame_id) = desc.pointer("/node/frameId").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let Ok(owner) = session.send_on_session(
            Some(&main_sid),
            "DOM.getFrameOwner",
            json!({ "frameId": frame_id }),
            timeout,
        ) else {
            continue;
        };
        let Some(owner_backend) = owner["backendNodeId"].as_i64() else {
            continue;
        };
        let Ok(tinfo) = session.send_on_session(
            None,
            "Target.getTargetInfo",
            json!({ "targetId": frame_id }),
            timeout,
        ) else {
            continue;
        };
        let t_url = tinfo.pointer("/targetInfo/url").and_then(Value::as_str).unwrap_or("");
        if tinfo.pointer("/targetInfo/type").and_then(Value::as_str) != Some("iframe")
            || !(t_url.starts_with("http://") || t_url.starts_with("https://"))
        {
            continue;
        }
        let origin = reqwest::Url::parse(t_url)
            .ok()
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();
        let Ok(child_att) = session.send_on_session(
            None,
            "Target.attachToTarget",
            json!({ "targetId": frame_id, "flatten": true }),
            timeout,
        ) else {
            continue;
        };
        let Some(child_sid) = child_att["sessionId"].as_str().map(str::to_owned) else {
            continue;
        };
        let Ok(ftree) = session.send_on_session(Some(&child_sid), "Page.getFrameTree", json!({}), timeout) else {
            continue;
        };
        let loader_id = ftree
            .pointer("/frameTree/frame/loaderId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let Ok(outer_box_val) = session.send_on_session(
            Some(&main_sid),
            "DOM.getBoxModel",
            json!({ "backendNodeId": owner_backend }),
            timeout,
        ) else {
            continue;
        };
        let Some(outer_quad) = parse_quad_8(&outer_box_val["model"]["content"]) else {
            continue;
        };
        let Ok(child_metrics) = session.send_on_session(Some(&child_sid), "Page.getLayoutMetrics", json!({}), timeout) else {
            continue;
        };
        let cw = child_metrics
            .pointer("/cssLayoutViewport/clientWidth")
            .and_then(Value::as_f64)
            .unwrap_or(300.0);
        let ch = child_metrics
            .pointer("/cssLayoutViewport/clientHeight")
            .and_then(Value::as_f64)
            .unwrap_or(150.0);
        let Ok(ax_tree) = session.send_on_session(Some(&child_sid), "Accessibility.getFullAXTree", json!({}), timeout) else {
            continue;
        };
        let Some(nodes) = ax_tree["nodes"].as_array() else {
            continue;
        };
        for item in nodes {
            if start_idx + out.len() >= cap {
                break;
            }
            if item["ignored"].as_bool() == Some(true) {
                continue;
            }
            let role = item.pointer("/role/value").and_then(Value::as_str).unwrap_or("");
            let Some(tag) = ax_role_to_tag(role) else {
                continue;
            };
            let Some(backend_id) = item["backendDOMNodeId"].as_i64() else {
                continue;
            };
            let Ok(cbox) = session.send_on_session(
                Some(&child_sid),
                "DOM.getBoxModel",
                json!({ "backendNodeId": backend_id }),
                timeout,
            ) else {
                continue;
            };
            let Some(cquad) = parse_quad_8(&cbox["model"]["content"]) else {
                continue;
            };
            let pts = [
                project_frame_point(&outer_quad, cw, ch, cquad[0], cquad[1]),
                project_frame_point(&outer_quad, cw, ch, cquad[2], cquad[3]),
                project_frame_point(&outer_quad, cw, ch, cquad[4], cquad[5]),
                project_frame_point(&outer_quad, cw, ch, cquad[6], cquad[7]),
            ];
            let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let max_x = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
            let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
            let w = max_x - min_x;
            let h = max_y - min_y;
            if w <= 1.0 || h <= 1.0 {
                continue;
            }
            if let Some((vpw, vph)) = viewport_clip {
                if max_x <= 0.0 || min_x >= vpw || max_y <= 0.0 || min_y >= vph {
                    continue;
                }
            }
            let label = item
                .pointer("/name/value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(120)
                .collect::<String>();
            let frame_ref = format!("frame-ref:{target_id}:{frame_id}:{loader_id}:{backend_id}");
            let ref_id = format!("@{next_num}");
            next_num += 1;
            out.push(json!({
                "ref": ref_id,
                "snapRef": frame_ref,
                "selector": frame_ref,
                "tag": tag,
                "role": role,
                "label": label,
                "inIframe": true,
                "crossOrigin": true,
                "frameOrigin": origin,
                "x": ((min_x + max_x) / 2.0).round() as i64,
                "y": ((min_y + max_y) / 2.0).round() as i64,
                "w": w.round() as i64,
                "h": h.round() as i64,
            }));
        }
    }
    Ok(out)
}

fn locate_frame_ref(browser_ws: &str, target_id: &str, frame_ref: &str) -> io::Result<(i64, i64)> {
    let parts: Vec<&str> = frame_ref.split(':').collect();
    if parts.len() != 5 || parts[0] != "frame-ref" || parts[1] != target_id {
        return Err(io::Error::other("STALE_FRAME_REF: 跨源 iframe 引用已失效，请重新调用 snapshot_page"));
    }
    let frame_id = parts[2];
    let want_loader = parts[3];
    let backend_id: i64 = parts[4]
        .parse()
        .map_err(|_| io::Error::other("STALE_FRAME_REF: 无效的跨源控件编号"))?;

    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(browser_ws, timeout)?;
    let main_att = session.send_on_session(
        None,
        "Target.attachToTarget",
        json!({ "targetId": target_id, "flatten": true }),
        timeout,
    )?;
    let main_sid = main_att["sessionId"]
        .as_str()
        .ok_or_else(|| io::Error::other("STALE_FRAME_REF: 无法附加主页面会话"))?
        .to_owned();
    let owner = session.send_on_session(
        Some(&main_sid),
        "DOM.getFrameOwner",
        json!({ "frameId": frame_id }),
        timeout,
    )?;
    let owner_backend = owner["backendNodeId"]
        .as_i64()
        .ok_or_else(|| io::Error::other("STALE_FRAME_REF: 找不到跨源 iframe 容器"))?;
    let child_att = session.send_on_session(
        None,
        "Target.attachToTarget",
        json!({ "targetId": frame_id, "flatten": true }),
        timeout,
    )?;
    let child_sid = child_att["sessionId"]
        .as_str()
        .ok_or_else(|| io::Error::other("STALE_FRAME_REF: 无法附加跨源 iframe 会话"))?
        .to_owned();
    let ftree = session.send_on_session(Some(&child_sid), "Page.getFrameTree", json!({}), timeout)?;
    let cur_loader = ftree
        .pointer("/frameTree/frame/loaderId")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !want_loader.is_empty() && cur_loader != want_loader {
        return Err(io::Error::other("STALE_FRAME_REF: 跨源 iframe 已重载，请重新调用 snapshot_page"));
    }
    let _ = session.send_on_session(
        Some(&main_sid),
        "DOM.scrollIntoViewIfNeeded",
        json!({ "backendNodeId": owner_backend }),
        timeout,
    );
    let _ = session.send_on_session(
        Some(&child_sid),
        "DOM.scrollIntoViewIfNeeded",
        json!({ "backendNodeId": backend_id }),
        timeout,
    );
    let outer_box = session.send_on_session(
        Some(&main_sid),
        "DOM.getBoxModel",
        json!({ "backendNodeId": owner_backend }),
        timeout,
    )?;
    let outer_quad = parse_quad_8(&outer_box["model"]["content"])
        .ok_or_else(|| io::Error::other("STALE_FRAME_REF: 无法读取外层 iframe 区域"))?;
    let metrics = session.send_on_session(Some(&child_sid), "Page.getLayoutMetrics", json!({}), timeout)?;
    let cw = metrics
        .pointer("/cssLayoutViewport/clientWidth")
        .and_then(Value::as_f64)
        .unwrap_or(300.0);
    let ch = metrics
        .pointer("/cssLayoutViewport/clientHeight")
        .and_then(Value::as_f64)
        .unwrap_or(150.0);
    let cbox = session.send_on_session(
        Some(&child_sid),
        "DOM.getBoxModel",
        json!({ "backendNodeId": backend_id }),
        timeout,
    )?;
    let cquad = parse_quad_8(&cbox["model"]["content"])
        .ok_or_else(|| io::Error::other("STALE_FRAME_REF: 无法读取跨源控件坐标"))?;
    let cx_local = (cquad[0] + cquad[2] + cquad[4] + cquad[6]) / 4.0;
    let cy_local = (cquad[1] + cquad[3] + cquad[5] + cquad[7]) / 4.0;
    let (px, py) = project_frame_point(&outer_quad, cw, ch, cx_local, cy_local);
    Ok((px.round() as i64, py.round() as i64))
}

pub fn click_target(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    requested_mode: Option<&str>,
    dialog_mode: Option<&str>,
    prompt_text: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let before_ids: Vec<String> = cdp_client::list_pages(http_endpoint)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p["id"].as_str().map(str::to_owned))
        .collect();

    let (x, y) = if let Some(raw_sel) = selector_or_ref.map(str::trim).filter(|s| !s.is_empty()) {
        let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)?;
        if resolved_sel.starts_with("frame-ref:") {
            locate_frame_ref(browser_ws, &tid, &resolved_sel)?
        } else {
            let script = build_locate_selector_js(&resolved_sel, decision.humanized, true, true, false);
            let (_t, _u, val) =
                eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
            validate_located(&val, raw_sel)?
        }
    } else if let Some((cx, cy)) = coords {
        (cx, cy)
    } else {
        return Err(io::Error::other("请提供 selector（支持 @N / loc= / CSS）或 x/y 坐标"));
    };

    let dialogs = dispatch_click_on_ws_guarded(
        window_id,
        &tid,
        &page_ws,
        x,
        y,
        decision.humanized,
        dialog_mode,
        prompt_text.unwrap_or(""),
    )?;

    // Detect newly opened popup tabs (`target="_blank"` / `window.open`)
    thread::sleep(Duration::from_millis(160));
    let popups: Vec<Value> = cdp_client::list_pages(http_endpoint)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p["id"]
                .as_str()
                .is_some_and(|id| !before_ids.iter().any(|old| old == id))
        })
        .map(|p| {
            json!({
                "targetId": p["id"],
                "title": p["title"],
                "url": p["url"],
            })
        })
        .collect();

    let mut result = json!({
        "clicked": true,
        "targetId": tid,
        "x": x,
        "y": y,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    });
    if !dialogs.is_empty() {
        result["dialogs"] = Value::Array(dialogs);
    }
    if !popups.is_empty() {
        result["popups"] = Value::Array(popups);
    }
    Ok(result)
}

fn dispatch_click_on_ws(
    window_id: &str,
    target_id: &str,
    page_ws: &str,
    x: i64,
    y: i64,
    human: bool,
) -> io::Result<()> {
    let _ = dispatch_click_on_ws_guarded(window_id, target_id, page_ws, x, y, human, None, "")?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn dispatch_click_on_ws_guarded(
    window_id: &str,
    target_id: &str,
    page_ws: &str,
    x: i64,
    y: i64,
    human: bool,
    dialog_mode: Option<&str>,
    prompt_text: &str,
) -> io::Result<Vec<Value>> {
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(page_ws, timeout)?;
    let _ = session.send("Page.enable", json!({}), Duration::from_secs(2));
    move_cursor_on_session(
        &mut session,
        window_id,
        target_id,
        x,
        y,
        human,
        0,
        "none",
        timeout,
    )?;
    let (_, mut dialogs) = session.send_with_dialog_guard(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 }),
        dialog_mode,
        prompt_text,
        timeout,
    )?;
    if human {
        thread::sleep(Duration::from_millis(humanize::sample_click_hold_ms()));
    }
    let (_, more_dialogs) = session.send_with_dialog_guard(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 }),
        dialog_mode,
        prompt_text,
        timeout,
    )?;
    dialogs.extend(more_dialogs);
    Ok(dialogs)
}

#[allow(clippy::too_many_arguments)]
fn move_cursor_on_session(
    session: &mut CdpSession,
    window_id: &str,
    target_id: &str,
    x: i64,
    y: i64,
    human: bool,
    buttons: i64,
    button: &str,
    timeout: Duration,
) -> io::Result<()> {
    if !human {
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": buttons }),
            timeout,
        )?;
        humanize::update_cursor(window_id, target_id, x as f64, y as f64, 1280.0, 800.0);
        return Ok(());
    }
    let start = humanize::get_or_seed_cursor(window_id, target_id, 1280.0, 800.0);
    let samples = humanize::generate_mouse_trajectory(
        start,
        (x as f64, y as f64),
        36.0,
        buttons == 0,
    );
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseMoved", "x": start.0.round() as i64, "y": start.1.round() as i64, "button": button, "buttons": buttons }),
        timeout,
    )?;
    for sample in samples {
        if sample.dt_ms > 0 {
            thread::sleep(Duration::from_millis(sample.dt_ms));
        }
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": sample.x.round() as i64, "y": sample.y.round() as i64, "button": button, "buttons": buttons }),
            timeout,
        )?;
    }
    humanize::update_cursor(window_id, target_id, x as f64, y as f64, 1280.0, 800.0);
    Ok(())
}

pub fn hover_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let (x, y) = if let Some(raw_sel) = selector_or_ref.map(str::trim).filter(|s| !s.is_empty()) {
        let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)?;
        let script = build_locate_selector_js(&resolved_sel, decision.humanized, true, false, false);
        let (_t, _u, val) =
            eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
        validate_located(&val, raw_sel)?
    } else if let Some((cx, cy)) = coords {
        (cx, cy)
    } else {
        return Err(io::Error::other("请提供 selector 或 x/y 坐标"));
    };
    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    move_cursor_on_session(&mut session, window_id, &tid, x, y, decision.humanized, 0, "none", timeout)?;
    Ok(json!({ "hovered": true, "targetId": tid, "x": x, "y": y, "mode": decision.resolved_mode }))
}

pub fn drag_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    from_selector: &str,
    to_selector: &str,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let from_sel = resolve_selector_input(window_id, Some(&tid), from_selector)?;
    let to_sel = resolve_selector_input(window_id, Some(&tid), to_selector)?;
    let (_, _, from_val) = eval_isolated_on_target(
        http_endpoint,
        Some(&tid),
        &build_locate_selector_js(&from_sel, false, true, false, false),
        Duration::from_secs(6),
    )?;
    let (fx, fy) = validate_located(&from_val, from_selector)?;
    let (_, _, to_val) = eval_isolated_on_target(
        http_endpoint,
        Some(&tid),
        &build_locate_selector_js(&to_sel, false, false, false, false),
        Duration::from_secs(6),
    )?;
    let (tx, ty) = validate_located(&to_val, to_selector)?;

    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    move_cursor_on_session(&mut session, window_id, &tid, fx, fy, decision.humanized, 0, "none", timeout)?;
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mousePressed", "x": fx, "y": fy, "button": "left", "buttons": 1, "clickCount": 1 }),
        timeout,
    )?;
    thread::sleep(Duration::from_millis(60));
    let steps = if decision.humanized { 12 } else { 4 };
    for s in 1..=steps {
        let ratio = s as f64 / steps as f64;
        let px = (fx as f64 + (tx - fx) as f64 * ratio).round() as i64;
        let py = (fy as f64 + (ty - fy) as f64 * ratio).round() as i64;
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": px, "y": py, "button": "left", "buttons": 1 }),
            timeout,
        )?;
        thread::sleep(Duration::from_millis(if decision.humanized { 18 } else { 8 }));
    }
    let _ = session.send(
        "Input.dispatchMouseEvent",
        json!({ "type": "mouseReleased", "x": tx, "y": ty, "button": "left", "buttons": 0, "clickCount": 1 }),
        timeout,
    )?;
    Ok(json!({ "dragged": true, "targetId": tid, "from": [fx, fy], "to": [tx, ty] }))
}

pub fn fill_target(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    text: &str,
    clear: bool,
    submit: bool,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;

    if resolved_sel.starts_with("frame-ref:") {
        // Cross-origin iframe input: click via projected viewport coords, select-all/backspace if clear, then type!
        let (cx, cy) = locate_frame_ref(browser_ws, &tid, &resolved_sel)?;
        dispatch_click_on_ws(window_id, &tid, &page_ws, cx, cy, decision.humanized)?;
        if clear {
            let mut session = CdpSession::connect(&page_ws, Duration::from_secs(4))?;
            let modifiers = if cfg!(target_os = "macos") { 4 } else { 2 }; // Meta on macOS, Ctrl elsewhere
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "rawKeyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": modifiers }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({ "type": "keyUp", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": modifiers }),
                Duration::from_secs(3),
            );
            let _ = cdp_client::dispatch_key(http_endpoint, "Backspace");
        }
        if !text.is_empty() {
            type_text_on_ws(&page_ws, text, decision.humanized)?;
        }
        if submit {
            thread::sleep(Duration::from_millis(if decision.humanized { 90 } else { 20 }));
            cdp_client::dispatch_key(http_endpoint, "Enter")?;
        }
        return Ok(json!({
            "filled": true,
            "crossOriginFrame": true,
            "targetId": tid,
            "selector": selector_or_ref,
            "length": text.chars().count(),
            "submitted": submit,
            "mode": decision.resolved_mode,
            "modeReason": decision.reason,
        }));
    }

    let locate_js = build_locate_selector_js(&resolved_sel, decision.humanized, true, true, true);
    let (_t, _u, loc_val) =
        eval_isolated_on_target(http_endpoint, Some(&tid), &locate_js, Duration::from_secs(6))?;
    let (cx, cy) = validate_located(&loc_val, selector_or_ref)?;

    // Click natively first to focus with 100% `isTrusted: true` events (never dispatch synthetic JS `input` events).
    dispatch_click_on_ws(window_id, &tid, &page_ws, cx, cy, decision.humanized)?;

    if clear {
        let resolver = build_resolve_target_iife(&resolved_sel);
        let check_non_empty_js = format!(
            r#"(() => {{
              const r = {resolver};
              if (!r || !r.el) return false;
              const el = r.el;
              try {{ el.focus(); }} catch (_) {{}}
              if ('value' in el && typeof el.value === 'string') return el.value.length > 0;
              if (el.isContentEditable) return (el.textContent || '').length > 0;
              return false;
            }})()"#
        );
        let has_existing = eval_isolated_on_target(
            http_endpoint,
            Some(&tid),
            &check_non_empty_js,
            Duration::from_secs(4),
        )
        .ok()
        .and_then(|(_, _, v)| v.as_bool())
        .unwrap_or(false);
        if has_existing {
            let mut session = CdpSession::connect(&page_ws, Duration::from_secs(4))?;
            let modifiers = if cfg!(target_os = "macos") { 4 } else { 2 }; // Meta on macOS, Ctrl elsewhere
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "rawKeyDown",
                    "key": "a",
                    "code": "KeyA",
                    "windowsVirtualKeyCode": 65,
                    "modifiers": modifiers,
                    "commands": ["selectAll"]
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyUp",
                    "key": "a",
                    "code": "KeyA",
                    "windowsVirtualKeyCode": 65,
                    "modifiers": modifiers
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "rawKeyDown",
                    "key": "Backspace",
                    "code": "Backspace",
                    "windowsVirtualKeyCode": 8
                }),
                Duration::from_secs(3),
            );
            let _ = session.send(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyUp",
                    "key": "Backspace",
                    "code": "Backspace",
                    "windowsVirtualKeyCode": 8
                }),
                Duration::from_secs(3),
            );
        }
    }

    if !text.is_empty() {
        type_text_on_ws(&page_ws, text, decision.humanized)?;
    }
    if submit {
        thread::sleep(Duration::from_millis(if decision.humanized { 90 } else { 20 }));
        cdp_client::dispatch_key(http_endpoint, "Enter")?;
    }
    Ok(json!({
        "filled": true,
        "targetId": tid,
        "selector": selector_or_ref,
        "length": text.chars().count(),
        "submitted": submit,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    }))
}

fn type_text_on_ws(page_ws: &str, text: &str, human: bool) -> io::Result<()> {
    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(page_ws, timeout)?;
    if !human {
        let _ = session.send("Input.insertText", json!({ "text": text }), timeout)?;
        return Ok(());
    }
    let chars: Vec<char> = text.chars().collect();
    // For long articles (> 240 chars), type a biometric lead-in then chunk bursts with physical Enter for newlines
    // so long posts finish in ~3s with zero clipboard paste events.
    let lead_in = if chars.len() > 240 { 24 } else { chars.len() };
    let mut prev_ch: Option<char> = None;
    for (idx, &ch) in chars[..lead_in].iter().enumerate() {
        let cadence = humanize::sample_key_cadence(prev_ch, ch, idx);
        if idx > 0 {
            thread::sleep(Duration::from_millis(cadence.flight_ms));
        }
        if ch == '\n' {
            send_enter_on_session(&mut session, timeout)?;
        } else {
            let s = ch.to_string();
            if ch.is_ascii() && !ch.is_control() {
                let _ = session.send(
                    "Input.dispatchKeyEvent",
                    json!({ "type": "keyDown", "text": s, "unmodifiedText": s }),
                    timeout,
                )?;
                thread::sleep(Duration::from_millis(cadence.dwell_ms));
                let _ = session.send(
                    "Input.dispatchKeyEvent",
                    json!({ "type": "keyUp", "text": s }),
                    timeout,
                )?;
            } else {
                let _ = session.send("Input.insertText", json!({ "text": s }), timeout)?;
            }
        }
        prev_ch = Some(ch);
    }
    if lead_in < chars.len() {
        let rest: String = chars[lead_in..].iter().collect();
        let lines: Vec<&str> = rest.split('\n').collect();
        for (l_idx, line) in lines.iter().enumerate() {
            if l_idx > 0 {
                send_enter_on_session(&mut session, timeout)?;
                thread::sleep(Duration::from_millis(45 + pseudo_jitter(l_idx as u64, 55)));
            }
            let line_chars: Vec<char> = line.chars().collect();
            let mut pos = 0;
            while pos < line_chars.len() {
                let step = (18 + pseudo_jitter((pos + l_idx) as u64, 16) as usize)
                    .min(line_chars.len() - pos);
                let chunk: String = line_chars[pos..pos + step].iter().collect();
                let _ = session.send("Input.insertText", json!({ "text": chunk }), timeout)?;
                pos += step;
                thread::sleep(Duration::from_millis(24 + pseudo_jitter(pos as u64, 34)));
            }
        }
    }
    Ok(())
}

fn send_enter_on_session(session: &mut CdpSession, timeout: Duration) -> io::Result<()> {
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "rawKeyDown",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
            "text": "\r",
            "unmodifiedText": "\r",
        }),
        timeout,
    )?;
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({ "type": "char", "text": "\r", "unmodifiedText": "\r" }),
        timeout,
    )?;
    let _ = session.send(
        "Input.dispatchKeyEvent",
        json!({
            "type": "keyUp",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "nativeVirtualKeyCode": 13,
        }),
        timeout,
    )?;
    Ok(())
}

pub fn select_option(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    value_or_label: &str,
) -> io::Result<Value> {
    let (tid, _ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;
    let resolver = build_resolve_target_iife(&resolved_sel);
    let wanted_json = serde_json::to_string(value_or_label)?;
    let script = format!(
        r#"(() => {{
          const r = {resolver};
          if (r && r.stale) return {{ error: 'STALE_ELEMENT_REF' }};
          if (!r || !r.el) return {{ error: 'ELEMENT_NOT_FOUND' }};
          const el = r.el;
          if (el.tagName.toLowerCase() !== 'select') return {{ error: 'NOT_SELECT_ELEMENT' }};
          const wanted = {wanted_json};
          const low = wanted.toLowerCase();
          let matched = null;
          for (const opt of Array.from(el.options || [])) {{
            const txt = (opt.textContent || '').replace(/\s+/g, ' ').trim();
            if (opt.value === wanted || txt === wanted || opt.value.toLowerCase() === low || txt.toLowerCase() === low) {{
              matched = opt;
              break;
            }}
          }}
          if (!matched) return {{ error: 'OPTION_NOT_FOUND', available: Array.from(el.options || []).slice(0, 12).map(o => o.value + ':' + (o.textContent || '').trim()) }};
          el.value = matched.value;
          el.dispatchEvent(new Event('input', {{ bubbles: true, composed: true }}));
          el.dispatchEvent(new Event('change', {{ bubbles: true, composed: true }}));
          return {{ selected: true, value: matched.value, label: (matched.textContent || '').trim() }};
        }})()"#
    );
    let (_t, _u, val) =
        eval_isolated_on_target(http_endpoint, Some(&tid), &script, Duration::from_secs(6))?;
    if let Some(err) = val.get("error").and_then(Value::as_str) {
        return Err(io::Error::other(format!("select_option 失败 ({err}): {val}")));
    }
    Ok(val)
}

pub fn upload_file(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: &str,
    files: &[String],
) -> io::Result<Value> {
    if files.is_empty() {
        return Err(io::Error::other("files 不能为空"));
    }
    for path in files {
        let p = std::path::Path::new(path);
        if !p.is_absolute() || !p.is_file() {
            return Err(io::Error::other(format!("待上传文件不存在或非绝对路径: {path}")));
        }
    }
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let resolved_sel = resolve_selector_input(window_id, Some(&tid), selector_or_ref)?;
    let resolver = build_resolve_target_iife(&resolved_sel);
    let find_js = format!("(() => {{ const r = {resolver}; return (r && r.el) ? r.el : null; }})()");

    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let ctx_id = session.create_isolated_world(ISOLATED_WORLD_NAME, timeout)?;
    let eval_res = session.eval_in_context_raw(ctx_id, &find_js, false, false, timeout)?;
    let Some(object_id) = eval_res
        .pointer("/result/objectId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Err(io::Error::other(format!(
            "ELEMENT_NOT_FOUND: 未找到文件上传控件 {selector_or_ref}"
        )));
    };
    let _ = session.send(
        "DOM.setFileInputFiles",
        json!({ "objectId": object_id, "files": files }),
        timeout,
    )?;
    Ok(json!({
        "uploaded": true,
        "targetId": tid,
        "selector": selector_or_ref,
        "files": files,
    }))
}

pub fn handle_dialog(
    http_endpoint: &str,
    target_id: Option<&str>,
    accept: bool,
    prompt_text: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let mut params = json!({ "accept": accept });
    if let Some(txt) = prompt_text {
        params["promptText"] = json!(txt);
    }
    let _ = cdp_client::cdp_send(
        &page_ws,
        "Page.handleJavaScriptDialog",
        params,
        Duration::from_secs(4),
    )?;
    Ok(json!({ "handled": true, "targetId": tid, "accept": accept }))
}

pub fn wait_for_page(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    text: Option<&str>,
    state: &str,
    timeout_ms: u64,
) -> io::Result<Value> {
    let want_state = match state.trim().to_ascii_lowercase().as_str() {
        "hidden" => "hidden",
        "attached" => "attached",
        _ => "visible",
    };
    let sel_clean = selector_or_ref.map(str::trim).filter(|s| !s.is_empty());
    let text_clean = text.map(str::trim).filter(|s| !s.is_empty());
    if sel_clean.is_none() && text_clean.is_none() {
        return Err(io::Error::other("wait_for_page 需至少提供 selector 或 text"));
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(200, 60_000));
    let started = Instant::now();
    loop {
        let (tid, _ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
        let mut matched = true;
        if let Some(raw_sel) = sel_clean {
            let resolved_sel = resolve_selector_input(window_id, Some(&tid), raw_sel)
                .unwrap_or_else(|_| raw_sel.to_owned());
            let resolver = build_resolve_target_iife(&resolved_sel);
            let check_js = format!(
                r#"(() => {{
                  const r = {resolver};
                  if (!r || !r.el || r.stale) return {{ attached: false, visible: false }};
                  const el = r.el;
                  const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
                  const vis = Boolean(rect && rect.width > 1 && rect.height > 1 && (typeof el.checkVisibility !== 'function' || el.checkVisibility({{ checkOpacity: true, checkVisibilityCSS: true }})));
                  return {{ attached: true, visible: vis }};
                }})()"#
            );
            let (_, _, res) = eval_isolated_on_target(
                http_endpoint,
                Some(&tid),
                &check_js,
                Duration::from_secs(4),
            )?;
            let attached = res["attached"].as_bool().unwrap_or(false);
            let visible = res["visible"].as_bool().unwrap_or(false);
            matched = match want_state {
                "hidden" => !visible,
                "attached" => attached,
                _ => visible,
            };
        }
        if matched {
            if let Some(needle) = text_clean {
                let needle_json = serde_json::to_string(&needle.to_lowercase())?;
                let check_txt = format!(
                    "(() => ((document.body && document.body.innerText) || '').toLowerCase().includes({needle_json}))()"
                );
                let (_, _, res) = eval_isolated_on_target(
                    http_endpoint,
                    Some(&tid),
                    &check_txt,
                    Duration::from_secs(4),
                )?;
                let has_text = res.as_bool().unwrap_or(false);
                matched = if want_state == "hidden" { !has_text } else { has_text };
            }
        }
        if matched {
            return Ok(json!({
                "matched": true,
                "targetId": tid,
                "url": page_url,
                "state": want_state,
                "elapsedMs": started.elapsed().as_millis() as u64,
            }));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "WAIT_TIMEOUT: 等待页面条件超时（state={want_state}, selector={sel_clean:?}, text={text_clean:?}）"
            )));
        }
        thread::sleep(Duration::from_millis(220));
    }
}

pub fn open_or_reuse_tab(browser_ws: &str, http_endpoint: &str, url: &str) -> io::Result<Value> {
    let pages = cdp_client::list_pages(http_endpoint)?;
    let target_parsed = reqwest::Url::parse(url).ok();
    let target_host = target_parsed
        .as_ref()
        .and_then(|u| u.host_str())
        .map(str::to_ascii_lowercase);
    let target_path = target_parsed.as_ref().map(|u| u.path().to_owned());

    // Prefer exact URL match, then same origin + path prefix, then same host.
    let mut best: Option<(u8, String, String)> = None;
    for p in &pages {
        let tid = p["id"].as_str().unwrap_or("");
        let purl = p["url"].as_str().unwrap_or("");
        if tid.is_empty() {
            continue;
        }
        if purl == url {
            best = Some((3, tid.to_owned(), purl.to_owned()));
            break;
        }
        if let (Some(want_host), Ok(parsed)) = (target_host.as_deref(), reqwest::Url::parse(purl)) {
            if parsed.host_str().map(str::to_ascii_lowercase).as_deref() == Some(want_host) {
                let score = if target_path.as_deref() == Some(parsed.path()) { 2 } else { 1 };
                if best.as_ref().map_or(true, |(s, _, _)| score > *s) {
                    best = Some((score, tid.to_owned(), purl.to_owned()));
                }
            }
        }
    }

    if let Some((score, tid, existing_url)) = best {
        cdp_client::activate_tab(browser_ws, &tid)?;
        if score < 3 {
            let (_, page_ws, _) = cdp_client::resolve_page_target(http_endpoint, Some(&tid))?;
            let _ = cdp_client::cdp_send(
                &page_ws,
                "Page.navigate",
                json!({ "url": url }),
                Duration::from_secs(6),
            )?;
        }
        return Ok(json!({
            "reused": true,
            "targetId": tid,
            "previousUrl": existing_url,
            "url": url,
        }));
    }

    let created = cdp_client::new_tab(browser_ws, url)?;
    let tid = created["targetId"].as_str().unwrap_or("").to_owned();
    if !tid.is_empty() {
        let _ = cdp_client::activate_tab(browser_ws, &tid);
    }
    Ok(json!({
        "reused": false,
        "targetId": tid,
        "url": url,
    }))
}

pub fn navigate_history(
    http_endpoint: &str,
    target_id: Option<&str>,
    action: &str,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    match action.trim().to_ascii_lowercase().as_str() {
        "reload" => {
            let _ = session.send("Page.reload", json!({ "ignoreCache": false }), timeout)?;
            Ok(json!({ "action": "reload", "targetId": tid }))
        }
        "back" | "forward" => {
            let hist = session.send("Page.getNavigationHistory", json!({}), timeout)?;
            let idx = hist["currentIndex"].as_i64().unwrap_or(0);
            let entries = hist["entries"].as_array().cloned().unwrap_or_default();
            let next_idx = if action.eq_ignore_ascii_case("back") {
                idx - 1
            } else {
                idx + 1
            };
            if next_idx < 0 || (next_idx as usize) >= entries.len() {
                return Err(io::Error::other(format!("无法执行 {action}：已到达历史记录边界")));
            }
            let entry_id = entries[next_idx as usize]["id"]
                .as_i64()
                .ok_or_else(|| io::Error::other("历史记录项缺少 entryId"))?;
            let _ = session.send(
                "Page.navigateToHistoryEntry",
                json!({ "entryId": entry_id }),
                timeout,
            )?;
            Ok(json!({
                "action": action,
                "targetId": tid,
                "url": entries[next_idx as usize]["url"],
            }))
        }
        other => Err(io::Error::other(format!("不支持的历史操作: {other}（应为 back/forward/reload）"))),
    }
}

pub fn evaluate_page(
    http_endpoint: &str,
    target_id: Option<&str>,
    expression: &str,
    isolated: bool,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(8);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let res = if isolated {
        let ctx_id = session.create_isolated_world(ISOLATED_WORLD_NAME, timeout)?;
        session.eval_in_context_raw(ctx_id, expression, true, true, timeout)?
    } else {
        session.send(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true,
            }),
            timeout,
        )?
    };
    Ok(json!({
        "targetId": tid,
        "isolated": isolated,
        "result": res.pointer("/result/value").cloned().unwrap_or(Value::Null),
    }))
}

pub fn capture_network_json(
    http_endpoint: &str,
    target_id: Option<&str>,
    url_patterns: &[String],
    navigate_url: Option<&str>,
    wait_ms: u64,
    max_items: usize,
) -> io::Result<Value> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(6);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let _ = session.send("Network.enable", json!({}), timeout)?;
    if let Some(u) = navigate_url.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = session.send("Page.navigate", json!({ "url": u }), timeout)?;
    }

    let deadline = Instant::now() + Duration::from_millis(wait_ms.clamp(500, 15_000));
    let cap = max_items.clamp(1, 20);
    let mut matched_requests: Vec<(String, String, i64)> = Vec::new();
    while Instant::now() < deadline && matched_requests.len() < cap {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let slice = remaining.min(Duration::from_millis(250));
        match session.next_event(slice) {
            Ok(Some(ev)) => {
                if ev["method"].as_str() == Some("Network.responseReceived") {
                    let params = &ev["params"];
                    let resp = &params["response"];
                    let req_id = params["requestId"].as_str().unwrap_or("");
                    let rurl = resp["url"].as_str().unwrap_or("");
                    let mime = resp["mimeType"].as_str().unwrap_or("").to_ascii_lowercase();
                    let status = resp["status"].as_i64().unwrap_or(0);
                    let pattern_ok = url_patterns.is_empty()
                        || url_patterns
                            .iter()
                            .any(|pat| !pat.is_empty() && rurl.contains(pat.as_str()));
                    if !req_id.is_empty()
                        && pattern_ok
                        && (mime.contains("json") || !url_patterns.is_empty())
                    {
                        matched_requests.push((req_id.to_owned(), rurl.to_owned(), status));
                    }
                }
            }
            Ok(None) => continue,
            Err(_) => break,
        }
    }

    let mut captured = Vec::new();
    for (req_id, rurl, status) in matched_requests {
        if let Ok(body_res) = session.send(
            "Network.getResponseBody",
            json!({ "requestId": req_id }),
            Duration::from_secs(3),
        ) {
            let body_str = body_res["body"].as_str().unwrap_or("");
            let parsed_json = serde_json::from_str::<Value>(body_str).ok();
            let preview = if let Some(j) = parsed_json {
                j
            } else {
                json!(body_str.chars().take(1200).collect::<String>())
            };
            captured.push(json!({
                "url": rurl,
                "status": status,
                "body": preview,
            }));
        }
    }
    let _ = session.send("Network.disable", json!({}), Duration::from_secs(2));
    Ok(json!({
        "targetId": tid,
        "count": captured.len(),
        "responses": captured,
    }))
}

/// Click a download trigger and wait for the downloaded file to finish writing into `download_dir`
/// (ported from Moltskin-Browser `download_click_op`).
#[allow(clippy::too_many_arguments)]
pub fn download_click(
    window_id: &str,
    browser_ws: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    selector_or_ref: Option<&str>,
    coords: Option<(i64, i64)>,
    download_dir: &std::path::Path,
    requested_mode: Option<&str>,
    timeout_secs: u64,
) -> io::Result<Value> {
    std::fs::create_dir_all(download_dir)?;
    let snapshot_dir = |dir: &std::path::Path| -> HashMap<String, (u64, u128)> {
        let mut m = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if let Ok(meta) = e.metadata() {
                    if meta.is_file() {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos())
                            .unwrap_or(0);
                        m.insert(
                            e.file_name().to_string_lossy().to_string(),
                            (meta.len(), mtime),
                        );
                    }
                }
            }
        }
        m
    };

    let before = snapshot_dir(download_dir);
    let abs_dir = download_dir
        .canonicalize()
        .unwrap_or_else(|_| download_dir.to_path_buf());
    if !browser_ws.is_empty() {
        let _ = cdp_client::cdp_send(
            browser_ws,
            "Browser.setDownloadBehavior",
            json!({
                "behavior": "allow",
                "downloadPath": abs_dir.to_string_lossy(),
                "eventsEnabled": true,
            }),
            Duration::from_secs(4),
        );
    }

    let click_res = click_target(
        window_id,
        browser_ws,
        http_endpoint,
        target_id,
        selector_or_ref,
        coords,
        requested_mode,
        None,
        None,
    )?;

    let wait_secs = timeout_secs.clamp(3, 180);
    let deadline = Instant::now() + Duration::from_secs(wait_secs);
    loop {
        let mut in_progress = false;
        let mut newest: Option<(std::path::PathBuf, u64, u128)> = None;
        if let Ok(entries) = std::fs::read_dir(&abs_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".crdownload") || name.ends_with(".part") || name.ends_with(".tmp")
                {
                    in_progress = true;
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let sig = (meta.len(), mtime);
                if before.get(&name) != Some(&sig) {
                    if newest.as_ref().map_or(true, |(_, _, prev_t)| mtime > *prev_t) {
                        newest = Some((entry.path(), meta.len(), mtime));
                    }
                }
            }
        }
        if let Some((path, size, _)) = newest {
            if !in_progress {
                let fname = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                return Ok(json!({
                    "downloaded": true,
                    "targetId": click_res["targetId"],
                    "path": path.to_string_lossy(),
                    "name": fname,
                    "size": size,
                    "dir": abs_dir.to_string_lossy(),
                }));
            }
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "DOWNLOAD_TIMEOUT: 等待文件下载超时（{wait_secs}s，目录：{}）",
                abs_dir.to_string_lossy()
            )));
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// Scroll with adaptive inertial momentum wheel steps (humanized on social/high-risk pages).
pub fn scroll_target(
    window_id: &str,
    http_endpoint: &str,
    target_id: Option<&str>,
    delta_x: i64,
    delta_y: i64,
    requested_mode: Option<&str>,
) -> io::Result<Value> {
    let (tid, page_ws, page_url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let decision = resolve_input_mode(&page_url, requested_mode);
    let (cx, cy) = humanize::get_or_seed_cursor(window_id, &tid, 1280.0, 800.0);
    let timeout = Duration::from_secs(5);
    let mut session = CdpSession::connect(&page_ws, timeout)?;

    if !decision.humanized {
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": cx.round() as i64,
                "y": cy.round() as i64,
                "deltaX": delta_x,
                "deltaY": delta_y,
            }),
            timeout,
        )?;
        return Ok(json!({
            "scrolled": true,
            "targetId": tid,
            "deltaX": delta_x,
            "deltaY": delta_y,
            "steps": 1,
            "mode": decision.resolved_mode,
        }));
    }

    let steps = humanize::generate_scroll_steps(delta_x, delta_y);
    let step_count = steps.len();
    for step in steps {
        if step.dt_ms > 0 {
            thread::sleep(Duration::from_millis(step.dt_ms));
        }
        let _ = session.send(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseWheel",
                "x": cx.round() as i64,
                "y": cy.round() as i64,
                "deltaX": step.delta_x,
                "deltaY": step.delta_y,
            }),
            timeout,
        )?;
    }
    Ok(json!({
        "scrolled": true,
        "targetId": tid,
        "deltaX": delta_x,
        "deltaY": delta_y,
        "steps": step_count,
        "mode": decision.resolved_mode,
        "modeReason": decision.reason,
    }))
}

/// Capture either a viewport screenshot or a full-document long screenshot (`full_page = true`).
pub fn capture_screenshot_ex(
    http_endpoint: &str,
    target_id: Option<&str>,
    quality: u8,
    full_page: bool,
) -> io::Result<(String, Value)> {
    let (tid, page_ws, _url) = cdp_client::resolve_page_target(http_endpoint, target_id)?;
    let timeout = Duration::from_secs(12);
    let mut session = CdpSession::connect(&page_ws, timeout)?;
    let q = quality.clamp(20, 95);
    let mut params = json!({
        "format": "jpeg",
        "quality": q,
    });
    let mut width = 0i64;
    let mut height = 0i64;
    if full_page {
        if let Ok(metrics) = session.send("Page.getLayoutMetrics", json!({}), Duration::from_secs(4)) {
            let cw = metrics
                .pointer("/cssContentSize/width")
                .or_else(|| metrics.pointer("/contentSize/width"))
                .and_then(Value::as_f64)
                .unwrap_or(1280.0)
                .clamp(320.0, 2560.0);
            let ch = metrics
                .pointer("/cssContentSize/height")
                .or_else(|| metrics.pointer("/contentSize/height"))
                .and_then(Value::as_f64)
                .unwrap_or(900.0)
                .clamp(240.0, 12_000.0);
            width = cw.round() as i64;
            height = ch.round() as i64;
            params["captureBeyondViewport"] = json!(true);
            params["clip"] = json!({
                "x": 0,
                "y": 0,
                "width": cw,
                "height": ch,
                "scale": 1,
            });
        }
    }
    let res = session.send("Page.captureScreenshot", params, timeout)?;
    let data = res
        .get("data")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("页面截图失败"))?
        .to_owned();
    Ok((
        data,
        json!({
            "targetId": tid,
            "fullPage": full_page,
            "width": width,
            "height": height,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_input_mode_classifies_risk_domains_and_paths() {
        assert!(resolve_input_mode("https://x.com/compose/post", Some("auto")).humanized);
        assert!(resolve_input_mode("https://creator.xiaohongshu.com/publish", None).humanized);
        assert!(resolve_input_mode("https://sellercentral.amazon.co.uk/orders", Some("auto")).humanized);
        assert!(resolve_input_mode("https://example.org/auth/login", Some("auto")).humanized);
        assert!(!resolve_input_mode("https://docs.stripe.com/api", Some("auto")).humanized);
        assert!(!resolve_input_mode("http://127.0.0.1:3000/dashboard", Some("auto")).humanized);
        assert!(!resolve_input_mode("https://x.com/home", Some("fast")).humanized);
        assert!(resolve_input_mode("http://127.0.0.1:3000", Some("human")).humanized);
    }

    #[test]
    fn ref_cache_and_locators_resolve_and_report_stale() {
        let elements = vec![
            json!({
                "ref": "@1",
                "snapRef": "snap-ref:abcd1234:1:1:deadbeef",
                "selector": "button#publish-btn",
                "label": "发布笔记",
                "tag": "button",
                "role": "button",
            }),
            json!({
                "ref": "@2",
                "snapRef": "frame-ref:t1:f1:l1:99",
                "selector": "frame-ref:t1:f1:l1:99",
                "label": "Card number",
                "tag": "input",
                "role": "textbox",
            }),
        ];
        remember_snapshot("win_test_refs", "tab_1", &elements);
        assert_eq!(
            resolve_selector_input("win_test_refs", Some("tab_1"), "@1").unwrap(),
            "snap-ref:abcd1234:1:1:deadbeef"
        );
        assert_eq!(
            resolve_selector_input("win_test_refs", Some("tab_1"), "@2").unwrap(),
            "frame-ref:t1:f1:l1:99"
        );
        assert!(lookup_ref_hint("win_test_refs", Some("tab_1"), "@1").contains("发布笔记"));
        assert_eq!(
            resolve_selector_input("win_test_refs", Some("tab_1"), "loc=text:登录").unwrap(),
            "text=登录"
        );
        let stale_err = resolve_selector_input("win_test_refs", Some("tab_1"), "@99").unwrap_err();
        assert!(stale_err.to_string().contains("STALE_ELEMENT_REF"));
    }

    #[test]
    fn cross_origin_frame_quad_projection_maps_correctly() {
        // Outer iframe quad at (100, 200) size 400x300
        let outer = [100.0, 200.0, 500.0, 200.0, 500.0, 500.0, 100.0, 500.0];
        let (px, py) = project_frame_point(&outer, 400.0, 300.0, 200.0, 150.0);
        assert!((px - 300.0).abs() < 0.01);
        assert!((py - 350.0).abs() < 0.01);
    }
}
