use super::*;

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

pub(super) fn project_frame_point(outer: &[f64; 8], cw: f64, ch: f64, x: f64, y: f64) -> (f64, f64) {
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

pub(super) fn locate_frame_ref(browser_ws: &str, target_id: &str, frame_ref: &str) -> io::Result<(i64, i64)> {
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

