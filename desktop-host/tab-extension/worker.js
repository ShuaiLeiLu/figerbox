const HOST = 'com.fingerbox.manual_tabs';
const VERSION = 1;
const MAX_URLS = 32;
const MAX_URL_BYTES = 4096;
const MAX_CLOSURES = 512;
const MAX_TEXT_BYTES = 16 * 1024;
const MAX_SELECTOR_BYTES = 512;
const MAX_SCROLL_PIXELS = 5000;
const MAX_SCROLL_POSITION = 10000;
const NAVIGATION_WAIT_MS = 2000;
const BLANK_URLS = new Set(['about:blank', 'chrome://newtab/', 'chrome://new-tab-page/']);
const SCROLL_SYNC_ACTIONS = new Set(['bind_scroll_sync', 'read_scroll_sync', 'apply_scroll_sync']);

let activePort;
let enabledTab;
let rpaTab;
let scrollSyncBinding;
let scrollSyncGeneration = 0;
let busy = false;
let blankPermissionRequested = false;

function isId(value) {
  return Number.isInteger(value) && value >= 0 && value <= 0xffff_ffff;
}

function isActive(port) {
  return activePort === port;
}

function clearScrollSync() {
  scrollSyncBinding = undefined;
  scrollSyncGeneration++;
}

function post(port, message) {
  if (!isActive(port)) return;
  try {
    port.postMessage({ version: VERSION, ...message });
  } catch {
    activePort = undefined;
    enabledTab = undefined;
    rpaTab = undefined;
    clearScrollSync();
  }
}

function result(status, completed = 0, failed = 0) {
  return { status, completed, failed };
}

function isRpaSelector(value) {
  return typeof value === 'string' && value.length > 0 && value.length <= MAX_SELECTOR_BYTES &&
    value === value.trim() && !/[\u0000-\u001f\u007f-\u009f]/u.test(value) &&
    new TextEncoder().encode(value).length <= MAX_SELECTOR_BYTES;
}

function parseRequest(message) {
  if (message.version !== VERSION) return null;
  const keys = Object.keys(message);
  if ((message.action === 'close_others' || message.action === 'close_blank') && keys.length === 3) {
    return { action: message.action };
  }
  if (message.action === 'read_active_address' && keys.length === 3) {
    return { action: message.action };
  }
  if (SCROLL_SYNC_ACTIONS.has(message.action)) {
    if (typeof message.binding !== 'string' || message.binding.length !== 32 ||
        !/^[a-f0-9]{32}$/u.test(message.binding)) return null;
    if (message.action === 'apply_scroll_sync') {
      return keys.length === 5 && Number.isInteger(message.position) &&
        message.position >= 0 && message.position <= MAX_SCROLL_POSITION
        ? { action: message.action, binding: message.binding, position: message.position }
        : null;
    }
    return keys.length === 4 ? { action: message.action, binding: message.binding } : null;
  }
  if (message.action === 'insert_text' && keys.length === 5 &&
      typeof message.text === 'string' && typeof message.clearBefore === 'boolean' &&
      (message.text.length > 0 || message.clearBefore) && message.text.length <= MAX_TEXT_BYTES &&
      !message.text.includes('\0') && new TextEncoder().encode(message.text).length <= MAX_TEXT_BYTES) {
    return { action: message.action, text: message.text, clearBefore: message.clearBefore };
  }
  if (message.action === 'check_rpa_tab' && keys.length === 4 &&
      (message.origin === null || (typeof message.origin === 'string' &&
        message.origin.length <= MAX_URL_BYTES && pageOrigin(message.origin) === message.origin))) {
    return { action: message.action, origin: message.origin };
  }
  if (message.action === 'navigate_rpa_tab' && keys.length === 4 &&
      typeof message.url === 'string' && message.url.length <= MAX_URL_BYTES &&
      pageOrigin(message.url) && new URL(message.url).href === message.url) {
    return { action: message.action, url: message.url };
  }
  if (message.action === 'scroll_rpa_tab' && keys.length === 4 &&
      Number.isInteger(message.pixels) && message.pixels !== 0 && Math.abs(message.pixels) <= MAX_SCROLL_PIXELS) {
    return { action: message.action, pixels: message.pixels };
  }
  if (message.action === 'click_rpa_element' && keys.length === 4 && isRpaSelector(message.selector)) {
    return { action: message.action, selector: message.selector };
  }
  if (message.action === 'fill_rpa_field' && keys.length === 5 && isRpaSelector(message.selector) &&
      typeof message.text === 'string' && message.text.length <= MAX_TEXT_BYTES &&
      !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/u.test(message.text) &&
      new TextEncoder().encode(message.text).length <= MAX_TEXT_BYTES) {
    return { action: message.action, selector: message.selector, text: message.text };
  }
  if (message.action !== 'open_urls' || keys.length !== 5 ||
      typeof message.openFirstInCurrent !== 'boolean' ||
      !Array.isArray(message.urls) || !message.urls.length || message.urls.length > MAX_URLS) {
    return null;
  }

  const encoder = new TextEncoder();
  const urls = [];
  for (const raw of message.urls) {
    if (typeof raw !== 'string' || raw.length > MAX_URL_BYTES) return null;
    const url = new URL(raw);
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname ||
        url.username || url.password || encoder.encode(url.href).length > MAX_URL_BYTES) {
      return null;
    }
    urls.push(url.href);
  }
  return { action: 'open_urls', urls, openFirstInCurrent: message.openFirstInCurrent };
}

function pageOrigin(raw) {
  if (!raw) return null;
  try {
    const url = new URL(raw);
    if ((url.protocol === 'http:' || url.protocol === 'https:') &&
        url.hostname && !url.username && !url.password) return url.origin;
  } catch {
    return null;
  }
  return null;
}

async function selectedEnabledTab(port) {
  const enabled = enabledTab;
  if (!enabled) return null;
  const [tab] = await chrome.tabs.query({ active: true, windowId: enabled.windowId, windowType: 'normal' });
  if (!isActive(port) || enabledTab !== enabled || !tab || tab.id !== enabled.id ||
      tab.incognito || tab.pendingUrl || pageOrigin(tab.url) !== enabled.origin) return null;
  return { enabled, currentUrl: tab.url };
}

// This fixed function runs in the enabled tab's top-level isolated world.
function readAddressFromPage(origin, maximumBytes) {
  if (document.visibilityState !== 'visible' || window.location.origin !== origin) return null;
  const url = new URL(window.location.href);
  if (url.username || url.password || url.origin.length + url.pathname.length > maximumBytes) return null;

  // Account verification and private-share links may carry credentials in the path.
  const credentialRoutes = new Set([
    'auth', 'authenticate', 'authorization', 'authorize', 'credential', 'credentials', 'login', 'logout',
    'magiclink', 'mfa', 'oauth', 'oauth2', 'oidc', 'otp', 'passcode', 'password', 'recover', 'recovery',
    'saml', 'secret', 'session', 'sessionid', 'signin', 'signout', 'sso', 'token', 'tokens', 'totp', '2fa',
  ]);
  const tokenRoutes = new Set([
    'activate', 'activation', 'callback', 'challenge', 'confirm', 'confirmation', 'invite', 'invitation',
    'redeem', 'reset', 'share', 'sharing', 'verification', 'verify',
  ]);
  const tokenMarkers = new Set(['account', 'code', 'key', 'link', 'otp', 'secret', 'session', 'token', 'tokens']);
  const pathWords = [];
  for (const raw of url.pathname.split('/')) {
    const part = decodeURIComponent(raw);
    if (/[\\/?#%;=\u0000-\u001f\u007f]/u.test(part)) return null;
    const words = part.replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
    if (words.some(word => credentialRoutes.has(word)) || credentialRoutes.has(words.join('')) ||
        /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(part) ||
        /^[0-9a-f]{24,}$/i.test(part) ||
        /^(?=.*[a-z])(?=.*\d)[a-z\d]{22,}$/i.test(part) ||
        /^[a-z\d_-]{24,}\.[a-z\d_-]{12,}\.[a-z\d_-]{12,}$/i.test(part)) return null;
    pathWords.push(...words);
  }
  if (pathWords.some((word, index) => tokenRoutes.has(word) &&
      (tokenMarkers.has(pathWords[index - 1]) || tokenMarkers.has(pathWords[index + 1])))) return null;
  url.search = '';
  url.hash = '';
  const address = url.href;
  return new TextEncoder().encode(address).length <= maximumBytes ? address : null;
}

// The fixed operation returns only a status, with no DOM content or field values.
function operateOnVisibleControl(origin, action, selector, text, clearBefore) {
  if (document.visibilityState !== 'visible' || window.location.origin !== origin) return false;
  const selecting = action !== 'insert_text';
  const clicking = action === 'click_rpa_element';
  const matches = selecting ? document.querySelectorAll(selector) : null;
  if (matches && matches.length !== 1) return false;
  const field = matches ? matches[0] : document.activeElement;
  if (!(field instanceof HTMLElement) || !field.isConnected || field.matches(':disabled') ||
      field.closest('[hidden], [inert], [aria-hidden="true" i], [aria-disabled="true" i], [aria-readonly="true" i]')) {
    return false;
  }

  const input = field instanceof HTMLInputElement;
  let linkPath;
  if (clicking) {
    if (field instanceof HTMLAnchorElement && field.hasAttribute('href')) {
      const url = new URL(field.href);
      if (url.origin !== origin || !['https:', 'http:'].includes(url.protocol) || url.username || url.password ||
          field.hasAttribute('download') || field.hasAttribute('ping') ||
          (field.target && field.target.toLowerCase() !== '_self') ||
          (!field.target && document.querySelector('base[target]'))) return false;
      linkPath = decodeURIComponent(url.pathname);
    } else if (!(field instanceof HTMLButtonElement && field.type === 'button') &&
        !(input && ['button', 'checkbox', 'radio'].includes(field.type))) {
      return false;
    }
  } else {
    if (!(input || field instanceof HTMLTextAreaElement) || field.readOnly ||
        (input && (!['text', 'search'].includes(field.type) || /[\r\n]/u.test(text)))) return false;
    const autocomplete = field.getAttribute('autocomplete')?.trim().toLowerCase();
    const inputMode = field.inputMode?.toLowerCase();
    if ((autocomplete && !['off', 'on'].includes(autocomplete)) ||
        (inputMode && !['text', 'search'].includes(inputMode)) ||
        (field.maxLength >= 0 && field.maxLength <= 8)) return false;
  }

  const form = field.form || field.closest('form');
  if (form?.querySelector(`input[type="password" i], [autocomplete~="one-time-code" i],
        [autocomplete~="current-password" i], [autocomplete~="new-password" i],
        [autocomplete~="cc-number" i], [autocomplete~="cc-csc" i]`)) return false;

  if (field.labels?.length > 12) return false;
  const hints = [field.name, field.id, field.placeholder, field.getAttribute('aria-label'),
    form?.getAttribute('name'), form?.id];
  for (const label of field.labels ?? []) hints.push(label.textContent?.slice(0, 256));
  if (selecting) hints.push(decodeURIComponent(location.pathname), form?.getAttribute('action'), field.title);
  if (clicking) hints.push(linkPath, field.textContent?.slice(0, 256), input && field.type === 'button' && field.value);
  const label = hints.filter(Boolean).join(' ').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[_-]/g, ' ');
  if (/pass(?:word|code|phrase|wd)|credential|user\s*name|log\s*in|sign\s*in|security|verifi|authentic|payment|credit\s*card|card\s*number|billing|account|e\s*mail|\b(?:pin|otp|totp|mfa|cvv|cvc|csc|code|2fa|captcha|token|secret)\b|密码|密碼|口令|验证码|驗證碼|校验码|登录|登入|账号|帐号|帳號|账户|帳戶|用户名|信用卡|银行卡|卡号|卡號|支付/i.test(label) ||
      (selecting && /\b(?:auth|authorize|sso|oauth2?|oidc|saml|checkout|payout)\b|结账|結帳/i.test(label)) ||
      (clicking && /\b(?:submit|delete|remove|destroy|purchase|pay|transfer|logout|reset|sign\s*out)\b|提交|删除|刪除|移除|购买|購買|付款|转账|轉帳|登出|注销|註銷|重置/i.test(label))) {
    return false;
  }

  if (typeof field.checkVisibility === 'function' &&
      !field.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true, contentVisibilityAuto: true })) {
    return false;
  }
  let depth = 0;
  for (let ancestor = field; ancestor; ancestor = ancestor.parentElement) {
    if (depth++ === 64) return false;
    const style = window.getComputedStyle(ancestor);
    if (style.display === 'none' || style.visibility !== 'visible' || Number(style.opacity) === 0 ||
        ['circle', 'disc', 'square'].includes(style.webkitTextSecurity)) return false;
  }
  const rect = field.getBoundingClientRect();
  const left = Math.max(rect.left, 0);
  const top = Math.max(rect.top, 0);
  const right = Math.min(rect.right, document.documentElement.clientWidth);
  const bottom = Math.min(rect.bottom, document.documentElement.clientHeight);
  if (right <= left || bottom <= top) return false;
  const hit = document.elementFromPoint((left + right) / 2, (top + bottom) / 2);
  if (clicking) {
    if (!field.contains(hit)) return false;
    field.click();
    return true;
  }

  if (hit !== field || (!selecting && document.activeElement !== field)) return false;
  const length = field.value.length;
  const start = clearBefore ? 0 : field.selectionStart;
  const end = clearBefore ? length : field.selectionEnd;
  if (start === null || end === null ||
      (field.maxLength >= 0 && length - (end - start) + text.length > field.maxLength)) return false;
  field.setRangeText(text, start, end, 'end');
  field.dispatchEvent(new InputEvent('input', { bubbles: true, data: text, inputType: 'insertText' }));
  return true;
}

async function runOnEnabledTab(port, request) {
  const selection = await selectedEnabledTab(port);
  if (!selection) return result('permission_required', 0, 1);
  const { enabled } = selection;
  const reading = request.action === 'read_active_address';
  const [response] = await chrome.scripting.executeScript({
    target: { tabId: enabled.id, frameIds: [0] },
    world: 'ISOLATED',
    func: reading ? readAddressFromPage : operateOnVisibleControl,
    args: reading ? [enabled.origin, MAX_URL_BYTES] :
      [enabled.origin, request.action, null, request.text, request.clearBefore],
  });
  if (enabledTab !== enabled || !isActive(port)) return result('unavailable', 0, 1);
  if (reading && typeof response?.result === 'string') {
    return { ...result('ok', 1), address: response.result };
  }
  return !reading && response?.result === true ? result('ok', 1) : result('unavailable', 0, 1);
}

function visibleRpaPage(origin) {
  return document.visibilityState === 'visible' && location.origin === origin;
}

function navigateRpaPage(origin, url) {
  if (document.visibilityState !== 'visible' || location.origin !== origin || new URL(url).origin !== origin) {
    return false;
  }
  if (location.href !== url) location.assign(url);
  return true;
}

function scrollRpaPage(origin, pixels) {
  if (document.visibilityState !== 'visible' || location.origin !== origin) return false;
  window.scrollBy({ top: pixels, left: 0, behavior: 'instant' });
  return true;
}

async function runTopPage(port, enabled, func, args, documentId) {
  if (!isActive(port) || enabledTab !== enabled) return null;
  const [response] = await chrome.scripting.executeScript({
    target: documentId ? { tabId: enabled.id, documentIds: [documentId] } : { tabId: enabled.id, frameIds: [0] },
    world: 'ISOLATED',
    func,
    args,
  });
  return isActive(port) && enabledTab === enabled && response?.frameId === 0 ? response : null;
}

async function runRpaPage(port, enabled, func, args = []) {
  const response = await runTopPage(port, enabled, func, [enabled.origin, ...args]);
  return response?.result === true;
}

function syncPageScroll(url, action, position, maximum) {
  if (window.top !== window || document.visibilityState !== 'visible' || location.href !== url) return null;
  if (action === 'bind_scroll_sync') return true;
  const root = document.scrollingElement;
  if (!root) return null;
  const range = Math.max(0, root.scrollHeight - root.clientHeight);
  const offset = root.scrollTop;
  const current = Math.max(0, Math.min(offset, range));

  if (action === 'read_scroll_sync') return range ? Math.round(current / range * maximum) : 0;
  if (action !== 'apply_scroll_sync') return null;
  const top = Math.round(range * position / maximum);
  window.scrollBy({ top: top - offset, left: 0, behavior: 'instant' });
  return true;
}

async function runScrollSync(port, request) {
  const binding = request.action === 'bind_scroll_sync';
  if (binding) clearScrollSync();
  const generation = scrollSyncGeneration;
  const selection = await selectedEnabledTab(port);
  if (!selection || scrollSyncGeneration !== generation) return result('permission_required', 0, 1);
  const { enabled, currentUrl } = selection;
  const previous = scrollSyncBinding;
  if (!binding && (!previous || previous.enabled !== enabled || previous.url !== currentUrl ||
      previous.nonce !== request.binding)) return result('permission_required', 0, 1);

  const response = await runTopPage(port, enabled, syncPageScroll,
    [currentUrl, request.action, request.position ?? 0, MAX_SCROLL_POSITION], previous?.documentId);
  if (!response || scrollSyncGeneration !== generation ||
      typeof response.documentId !== 'string' || !response.documentId ||
      (previous && response.documentId !== previous.documentId)) return result('unavailable', 0, 1);

  if (request.action === 'read_scroll_sync') {
    const position = response.result;
    return Number.isInteger(position) && position >= 0 && position <= MAX_SCROLL_POSITION
      ? { ...result('ok', 1), position }
      : result('unavailable', 0, 1);
  }
  if (response.result !== true) return result('unavailable', 0, 1);
  if (binding) {
    scrollSyncBinding = { enabled, nonce: request.binding, url: currentUrl, documentId: response.documentId };
  }
  return result('ok', 1);
}

async function waitForRpaNavigation(port, enabled, oldUrl, requestedUrl) {
  const deadline = performance.now() + NAVIGATION_WAIT_MS;
  let started = oldUrl === requestedUrl;
  while (isActive(port) && enabledTab === enabled && performance.now() < deadline) {
    const tab = await chrome.tabs.get(enabled.id);
    if (!isActive(port) || enabledTab !== enabled || !tab.active || tab.incognito ||
        tab.windowId !== enabled.windowId || pageOrigin(tab.url) !== enabled.origin ||
        (tab.pendingUrl && pageOrigin(tab.pendingUrl) !== enabled.origin)) return false;
    started ||= Boolean(tab.pendingUrl) || tab.status === 'loading' || tab.url !== oldUrl;
    if (started && !tab.pendingUrl && tab.status === 'complete') {
      return runRpaPage(port, enabled, visibleRpaPage);
    }
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  return false;
}

async function runRpaCommand(port, request) {
  const checking = request.action === 'check_rpa_tab';
  if (checking) rpaTab = undefined;
  const selection = await selectedEnabledTab(port);
  if (!selection) return result('permission_required', 0, 1);
  const { enabled, currentUrl } = selection;
  if (checking) {
    if (request.origin !== null && request.origin !== enabled.origin) return result('permission_required', 0, 1);
    if (!await runRpaPage(port, enabled, visibleRpaPage)) return result('unavailable', 0, 1);
    rpaTab = enabled;
    return result('ok', 1);
  }
  if (rpaTab !== enabled) return result('permission_required', 0, 1);

  if (request.action === 'navigate_rpa_tab') {
    if (pageOrigin(request.url) !== enabled.origin) return result('permission_required', 0, 1);
    if (!await runRpaPage(port, enabled, navigateRpaPage, [request.url])) return result('unavailable', 0, 1);
    const confirmed = await waitForRpaNavigation(port, enabled, currentUrl, request.url);
    return confirmed ? result('ok', 1) : result('unavailable', 0, 1);
  }
  if (request.action === 'scroll_rpa_tab') {
    const applied = await runRpaPage(port, enabled, scrollRpaPage, [request.pixels]);
    return applied ? result('ok', 1) : result('unavailable', 0, 1);
  }
  if (request.action === 'click_rpa_element' || request.action === 'fill_rpa_field') {
    const applied = await runRpaPage(port, enabled, operateOnVisibleControl,
      [request.action, request.selector, request.text ?? '', true]);
    return applied ? result('ok', 1) : result('unavailable', 0, 1);
  }
  return result('invalid_request');
}

async function openUrls(port, { urls, openFirstInCurrent }) {
  const window = await chrome.windows.getLastFocused({ windowTypes: ['normal'] });
  if (!window || window.incognito || !isId(window.id)) return result('unavailable', 0, urls.length);

  let completed = 0;
  for (const [index, url] of urls.entries()) {
    if (!isActive(port)) break;
    try {
      if (index === 0 && openFirstInCurrent) {
        const [tab] = await chrome.tabs.query({ active: true, windowId: window.id });
        if (!isActive(port) || !tab || !isId(tab.id) || tab.incognito) continue;
        await chrome.tabs.update(tab.id, { url });
      } else {
        await chrome.tabs.create({ windowId: window.id, url });
      }
      completed++;
    } catch {
      // Return counts without exposing Chromium's tab details or error text.
    }
  }
  return result('ok', completed, urls.length - completed);
}

function isBlank(tab) {
  return BLANK_URLS.has(tab.url) && (!tab.pendingUrl || BLANK_URLS.has(tab.pendingUrl));
}

async function closeTabs(port, blankOnly) {
  if (blankOnly && !await chrome.permissions.contains({ permissions: ['tabs'] })) {
    blankPermissionRequested = true;
    void chrome.action.setBadgeText({ text: '!' });
    return result('permission_required');
  }
  const windows = await chrome.windows.getAll({ populate: true, windowTypes: ['normal'] });
  const targets = [];
  for (const window of windows) {
    if (window.incognito || !isId(window.id) || !window.tabs?.length) continue;
    const tabs = window.tabs;
    const keepActive = !blankOnly || tabs.every(isBlank);
    const keep = keepActive ? (tabs.find(tab => tab.active) || tabs[0]) : null;
    for (const tab of tabs) {
      if (tab === keep || tab.incognito || !isId(tab.id) || (blankOnly && !isBlank(tab))) continue;
      if (targets.length === MAX_CLOSURES) return result('limit');
      targets.push({ windowId: window.id, tabId: tab.id });
    }
  }

  let completed = 0;
  for (const { windowId, tabId } of targets) {
    if (!isActive(port)) break;
    try {
      const tabs = blankOnly ? await chrome.tabs.query({ windowId }) : null;
      const tab = tabs ? tabs.find(item => item.id === tabId) : await chrome.tabs.get(tabId);
      if (!isActive(port) || !tab || tab.windowId !== windowId || tab.incognito) continue;
      if (tabs ? tabs.length <= 1 || !isBlank(tab) : tab.active) continue;
      await chrome.tabs.remove(tabId);
      completed++;
    } catch {
      // Tabs closed by the user during this request are counted as unconfirmed.
    }
  }
  return result('ok', completed, targets.length - completed);
}

async function execute(port, message) {
  let request;
  try {
    request = parseRequest(message);
  } catch {
    return result('invalid_request');
  }
  if (!request) return result('invalid_request');
  if (busy) return result('busy');

  busy = true;
  try {
    if (request.action === 'open_urls') return await openUrls(port, request);
    if (request.action === 'close_others' || request.action === 'close_blank') {
      return await closeTabs(port, request.action === 'close_blank');
    }
    if (request.action === 'read_active_address' || request.action === 'insert_text') {
      return await runOnEnabledTab(port, request);
    }
    if (SCROLL_SYNC_ACTIONS.has(request.action)) return await runScrollSync(port, request);
    return await runRpaCommand(port, request);
  } catch {
    const activeOnly = !['open_urls', 'close_others', 'close_blank'].includes(request.action);
    return result('unavailable', 0, activeOnly ? 1 : (request.urls?.length ?? 0));
  } finally {
    busy = false;
  }
}

// The extension becomes available only when the user clicks its browser action.
chrome.action.onClicked.addListener((tab) => {
  const origin = pageOrigin(tab?.url);
  rpaTab = undefined;
  clearScrollSync();
  enabledTab = origin && tab.active && !tab.incognito && isId(tab.id) && isId(tab.windowId)
    ? { id: tab.id, windowId: tab.windowId, origin }
    : undefined;
  if (blankPermissionRequested) {
    chrome.permissions.request({ permissions: ['tabs'] }).then(granted => {
      if (granted) {
        blankPermissionRequested = false;
        void chrome.action.setBadgeText({ text: '' });
      }
    }).catch(() => {});
  }
  if (activePort) return;
  const port = chrome.runtime.connectNative(HOST);
  activePort = port;
  let lastRequest = 0;
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (isActive(port)) {
      activePort = undefined;
      enabledTab = undefined;
      rpaTab = undefined;
      clearScrollSync();
    }
  });
  port.onMessage.addListener(async (message) => {
    if (!isActive(port) || !isId(message?.id) || message.id <= lastRequest) return;
    const id = message.id;
    lastRequest = id;
    const outcome = await execute(port, message);
    post(port, { id, ...outcome });
  });
  post(port, { type: 'ready' });
});

chrome.tabs.onUpdated.addListener((id, change) => {
  if (enabledTab?.id !== id) return;
  if (change.url || change.status === 'loading' || change.discarded) clearScrollSync();
  if (change.url && pageOrigin(change.url) !== enabledTab.origin) enabledTab = undefined;
});

chrome.tabs.onRemoved.addListener((id) => {
  if (enabledTab?.id === id) {
    clearScrollSync();
    enabledTab = undefined;
  }
});

chrome.tabs.onActivated.addListener(({ tabId, windowId }) => {
  if (enabledTab?.windowId === windowId && enabledTab.id !== tabId) {
    clearScrollSync();
    enabledTab = undefined;
  }
});

chrome.tabs.onDetached.addListener((id) => {
  if (enabledTab?.id === id) clearScrollSync();
});
