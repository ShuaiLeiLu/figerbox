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

mod actions;
mod snapshot;

pub use actions::*;
pub use snapshot::*;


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


// ==================== Shared Isolated-World Helpers ====================

pub(super) fn build_resolve_target_iife(selector: &str) -> String {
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

pub(super) fn build_locate_selector_js(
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

pub(super) fn validate_located(val: &Value, display_sel: &str) -> io::Result<(i64, i64)> {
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

pub(super) fn eval_isolated_on_target(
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

pub(super) fn pseudo_jitter(seed: u64, span: u64) -> u64 {
    if span == 0 {
        return 0;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    (nanos.wrapping_mul(6364136223846793005).wrapping_add(seed)) % span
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
        let (px, py) = snapshot::project_frame_point(&outer, 400.0, 300.0, 200.0, 150.0);
        assert!((px - 300.0).abs() < 0.01);
        assert!((py - 350.0).abs() < 0.01);
    }
}
