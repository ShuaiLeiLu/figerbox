import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import vm from 'node:vm';
import test from 'node:test';

const workerSource = await fs.readFile(new URL('../desktop-host/tab-extension/worker.js', import.meta.url), 'utf8');
const csvSource = await fs.readFile(new URL('../src/components/csv.ts', import.meta.url), 'utf8');

function loadCsvHelpers() {
  const js = csvSource
    .replace(/export function /g, 'function ')
    .replace(/: string\[\]/g, '')
    .replace(/: string/g, '')
    + '\n;({ parseCsvLine, splitCsvRecords })';
  return vm.runInNewContext(js);
}

function createExtensionHarness() {
  const listeners = {
    actionClick: [],
    tabUpdated: [],
    tabRemoved: [],
    tabActivated: [],
    tabDetached: [],
  };
  let portMessages = [];
  let portMessageHandler = null;
  let portDisconnectHandler = null;
  let tabsPermGranted = false;
  let badgeText = '';
  let windowsState = [];
  let activeTabState = null;
  let pageState = {
    visibilityState: 'visible',
    href: 'https://shop.example.com/items/list?q=1#top',
    scrollHeight: 2000,
    clientHeight: 1000,
    scrollTop: 500,
    docId: 'doc-1',
    elements: new Map(),
    activeElement: null,
  };

  function makeFakeDomEnv() {
    class FakeElement {
      constructor(props = {}) {
        Object.assign(this, {
          isConnected: true,
          disabled: false,
          readOnly: false,
          value: '',
          selectionStart: 0,
          selectionEnd: 0,
          maxLength: -1,
          type: 'text',
          name: '',
          id: '',
          placeholder: '',
          title: '',
          textContent: '',
          attrs: {},
          labels: [],
          form: null,
          parentElement: null,
          hiddenByStyle: false,
          occluded: false,
          clicked: false,
          events: [],
          ...props,
        });
      }
      matches(sel) { return sel === ':disabled' && this.disabled; }
      closest(sel) {
        if (sel === 'form') return this.form;
        if (sel.includes('hidden') && (this.attrs.hidden || this.attrs['aria-hidden'] === 'true' || this.attrs['aria-disabled'] === 'true')) return this;
        return null;
      }
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); }
      getAttribute(k) { return this.attrs[k] ?? null; }
      checkVisibility() { return !this.hiddenByStyle; }
      getBoundingClientRect() { return { left: 10, top: 10, right: 200, bottom: 40 }; }
      contains(other) { return other === this; }
      click() { this.clicked = true; }
      setRangeText(text, start, end) {
        this.value = this.value.slice(0, start) + text + this.value.slice(end);
        this.selectionStart = this.selectionEnd = start + text.length;
      }
      dispatchEvent(ev) { this.events.push(ev); }
    }
    class FakeInput extends FakeElement {}
    class FakeTextArea extends FakeElement {}
    class FakeButton extends FakeElement { constructor(p) { super({ type: 'button', ...p }); } }
    class FakeAnchor extends FakeElement {}
    class FakeInputEvent { constructor(type, init) { this.type = type; Object.assign(this, init); } }

    const loc = new URL(pageState.href);
    const scrollingElement = {
      get scrollHeight() { return pageState.scrollHeight; },
      get clientHeight() { return pageState.clientHeight; },
      get scrollTop() { return pageState.scrollTop; },
    };
    const fakeDocument = {
      get visibilityState() { return pageState.visibilityState; },
      get activeElement() { return pageState.activeElement; },
      scrollingElement,
      documentElement: { clientWidth: 1280, clientHeight: 800 },
      querySelectorAll(sel) { return pageState.elements.get(sel) || []; },
      querySelector() { return null; },
      elementFromPoint() {
        if (pageState.hitOverride !== undefined) return pageState.hitOverride;
        return pageState.hitTarget ?? pageState.activeElement;
      },
    };
    const fakeWindow = {
      location: {
        get href() { return pageState.href; },
        get origin() { return new URL(pageState.href).origin; },
        get pathname() { return new URL(pageState.href).pathname; },
        assign(u) { pageState.href = u; if (activeTabState) activeTabState.url = u; },
      },
      getComputedStyle(el) {
        return el.hiddenByStyle
          ? { display: 'none', visibility: 'hidden', opacity: '0', webkitTextSecurity: 'none' }
          : { display: 'block', visibility: 'visible', opacity: '1', webkitTextSecurity: 'none' };
      },
      scrollBy({ top }) {
        const range = Math.max(0, pageState.scrollHeight - pageState.clientHeight);
        pageState.scrollTop = Math.max(0, Math.min(range, pageState.scrollTop + top));
      },
    };
    fakeWindow.top = fakeWindow;
    return {
      FakeElement, FakeInput, FakeTextArea, FakeButton, FakeAnchor, FakeInputEvent,
      globals: {
        window: fakeWindow,
        location: fakeWindow.location,
        document: fakeDocument,
        HTMLElement: FakeElement,
        HTMLInputElement: FakeInput,
        HTMLTextAreaElement: FakeTextArea,
        HTMLButtonElement: FakeButton,
        HTMLAnchorElement: FakeAnchor,
        InputEvent: FakeInputEvent,
        URL,
        TextEncoder,
        decodeURIComponent,
      },
    };
  }

  const sharedDomEnv = makeFakeDomEnv();
  const chrome = {
    action: {
      onClicked: { addListener: fn => listeners.actionClick.push(fn) },
      setBadgeText: async ({ text }) => { badgeText = text; },
    },
    runtime: {
      lastError: null,
      connectNative: () => ({
        onMessage: { addListener: fn => { portMessageHandler = fn; } },
        onDisconnect: { addListener: fn => { portDisconnectHandler = fn; } },
        postMessage: msg => portMessages.push(msg),
      }),
    },
    permissions: {
      contains: async () => tabsPermGranted,
      request: async () => { tabsPermGranted = true; return true; },
    },
    windows: {
      getLastFocused: async () => windowsState[0] || null,
      getAll: async () => windowsState,
    },
    tabs: {
      query: async (q) => {
        if (q.active && activeTabState && (!q.windowId || q.windowId === activeTabState.windowId)) return [activeTabState];
        const win = windowsState.find(w => w.id === q.windowId);
        return win ? win.tabs : [];
      },
      get: async (id) => {
        if (activeTabState && activeTabState.id === id) return activeTabState;
        for (const w of windowsState) {
          const found = w.tabs.find(t => t.id === id);
          if (found) return found;
        }
        throw new Error('tab not found');
      },
      update: async (id, { url }) => { if (activeTabState?.id === id) activeTabState.url = url; },
      create: async ({ windowId, url }) => {
        const win = windowsState.find(w => w.id === windowId);
        if (win) win.tabs.push({ id: 900 + win.tabs.length, windowId, url, active: false, incognito: false });
      },
      remove: async (id) => {
        for (const w of windowsState) w.tabs = w.tabs.filter(t => t.id !== id);
      },
    },
    scripting: {
      executeScript: async ({ func, args }) => {
        const wrapped = vm.runInNewContext(`(${func.toString()})`, sharedDomEnv.globals);
        const result = wrapped(...args);
        return [{ frameId: 0, documentId: pageState.docId, result }];
      },
    },
  };
  chrome.tabs.onUpdated = { addListener: fn => listeners.tabUpdated.push(fn) };
  chrome.tabs.onRemoved = { addListener: fn => listeners.tabRemoved.push(fn) };
  chrome.tabs.onActivated = { addListener: fn => listeners.tabActivated.push(fn) };
  chrome.tabs.onDetached = { addListener: fn => listeners.tabDetached.push(fn) };

  vm.runInNewContext(workerSource, { chrome, URL, TextEncoder, performance, setTimeout, console });

  let nextId = 0;
  async function send(payload) {
    portMessages = [];
    const id = ++nextId;
    await portMessageHandler({ version: 1, id, ...payload });
    return portMessages.find(m => m.id === id);
  }

  return {
    listeners,
    pageState,
    domEnv: sharedDomEnv,
    setWindows: w => { windowsState = w; },
    setActiveTab: t => { activeTabState = t; },
    setTabsPerm: v => { tabsPermGranted = v; },
    getBadge: () => badgeText,
    clickToolbar: tab => {
      activeTabState = tab;
      portMessages = [];
      for (const fn of listeners.actionClick) fn(tab);
      return portMessages;
    },
    send,
    disconnect: () => portDisconnectHandler?.(),
  };
}

test('CSV/TSV parser preserves quoted commas, escaped quotes, and multiline remarks', () => {
  const { parseCsvLine, splitCsvRecords } = loadCsvHelpers();
  const sample = 'name,remark,url\r\n"Shop, ""A""","line 1\nline 2",https://example.com\r\n"Shop B","plain",https://example.org';
  const records = splitCsvRecords(sample);
  assert.equal(records.length, 3);
  const row1 = [...parseCsvLine(records[1], ',')];
  assert.deepEqual(row1, ['Shop, "A"', 'line 1\nline 2', 'https://example.com']);
  const tsvRow = [...parseCsvLine('Name\t"Remark\twith tab"\thttps://example.net', '\t')];
  assert.deepEqual(tsvRow, ['Name', 'Remark\twith tab', 'https://example.net']);
  assert.throws(() => splitCsvRecords('"unclosed quote'), /未闭合/);
});

test('Extension master-tab address strips query/fragment and rejects credential/token URLs', async () => {
  const h = createExtensionHarness();
  const tab = { id: 10, windowId: 1, active: true, incognito: false, status: 'complete', url: 'https://shop.example.com/items/list?token=abc#sec' };
  const init = h.clickToolbar(tab);
  assert.equal(init[0]?.type, 'ready');

  const ok = await h.send({ action: 'read_active_address' });
  assert.equal(ok.status, 'ok');
  assert.equal(ok.address, 'https://shop.example.com/items/list');

  // Credential path must be rejected
  h.pageState.href = 'https://shop.example.com/oauth/callback';
  tab.url = h.pageState.href;
  const blockedAuth = await h.send({ action: 'read_active_address' });
  assert.equal(blockedAuth.status, 'unavailable');

  // UUID token path must be rejected
  h.pageState.href = 'https://shop.example.com/share/550e8400-e29b-41d4-a716-446655440000';
  tab.url = h.pageState.href;
  const blockedUuid = await h.send({ action: 'read_active_address' });
  assert.equal(blockedUuid.status, 'unavailable');
});

test('Extension scroll sync maps proportional scroll across viewports and invalidates on navigation', async () => {
  const h = createExtensionHarness();
  const tab = { id: 11, windowId: 1, active: true, incognito: false, status: 'complete', url: 'https://shop.example.com/catalog' };
  h.pageState.href = tab.url;
  h.clickToolbar(tab);

  const binding = '0123456789abcdef0123456789abcdef';
  assert.equal((await h.send({ action: 'bind_scroll_sync', binding })).status, 'ok');
  h.pageState.scrollHeight = 2000;
  h.pageState.clientHeight = 1000;
  h.pageState.scrollTop = 500; // 50% -> 5000
  const read = await h.send({ action: 'read_scroll_sync', binding });
  assert.equal(read.status, 'ok');
  assert.equal(read.position, 5000);

  // Different viewport height (range = 4000): position 5000 -> scrollTop 2000
  h.pageState.scrollHeight = 4800;
  h.pageState.clientHeight = 800;
  h.pageState.scrollTop = 0;
  assert.equal((await h.send({ action: 'apply_scroll_sync', binding, position: 5000 })).status, 'ok');
  assert.equal(h.pageState.scrollTop, 2000);

  // Zero-scroll-range page returns position 0 cleanly
  h.pageState.scrollHeight = 800;
  h.pageState.clientHeight = 800;
  h.pageState.scrollTop = 0;
  assert.equal((await h.send({ action: 'read_scroll_sync', binding })).position, 0);

  // Page navigation invalidates binding
  h.listeners.tabUpdated.forEach(fn => fn(tab.id, { status: 'loading' }));
  assert.equal((await h.send({ action: 'read_scroll_sync', binding })).status, 'permission_required');
});

test('Extension text insert & RPA steps protect sensitive fields and enforce single visible match', async () => {
  const h = createExtensionHarness();
  const env = h.domEnv;
  const tab = { id: 12, windowId: 1, active: true, incognito: false, status: 'complete', url: 'https://shop.example.com/editor' };
  h.pageState.href = tab.url;
  h.clickToolbar(tab);

  // Ordinary visible text input accepts Chinese text with clearBefore
  const noteInput = new env.FakeInput({ id: 'note', name: 'note', value: 'old' });
  h.pageState.activeElement = noteInput;
  h.pageState.hitTarget = noteInput;
  const ins = await h.send({ action: 'insert_text', text: '你好世界', clearBefore: true });
  assert.equal(ins.status, 'ok');
  assert.equal(noteInput.value, '你好世界');

  // Sensitive password/OTP/payment fields MUST be rejected
  const pwdField = new env.FakeInput({ id: 'user_password', name: 'password', type: 'text' });
  h.pageState.activeElement = pwdField;
  h.pageState.hitTarget = pwdField;
  assert.equal((await h.send({ action: 'insert_text', text: 'secret', clearBefore: false })).status, 'unavailable');
  assert.equal(pwdField.value, '');

  const otpField = new env.FakeInput({ id: 'verify', placeholder: '请输入验证码', maxLength: 6 });
  h.pageState.activeElement = otpField;
  h.pageState.hitTarget = otpField;
  assert.equal((await h.send({ action: 'insert_text', text: '123456', clearBefore: false })).status, 'unavailable');

  // RPA flow: check_rpa_tab -> fill_rpa_field -> click_rpa_element -> reject multi-match & sensitive click -> same-origin check
  assert.equal((await h.send({ action: 'check_rpa_tab', origin: 'https://shop.example.com' })).status, 'ok');
  const rpaInput = new env.FakeInput({ id: 'title', name: 'title', value: 'init' });
  const rpaBtn = new env.FakeButton({ id: 'expand', textContent: '展开详情' });
  const dangerBtn = new env.FakeButton({ id: 'del', textContent: '删除并提交' });
  h.pageState.elements.set('#title', [rpaInput]);
  h.pageState.elements.set('#expand', [rpaBtn]);
  h.pageState.elements.set('#del', [dangerBtn]);
  h.pageState.elements.set('.multi', [rpaBtn, rpaInput]);

  h.pageState.hitTarget = rpaInput;
  assert.equal((await h.send({ action: 'fill_rpa_field', selector: '#title', text: '测试标题' })).status, 'ok');
  assert.equal(rpaInput.value, '测试标题');

  h.pageState.hitTarget = rpaBtn;
  assert.equal((await h.send({ action: 'click_rpa_element', selector: '#expand' })).status, 'ok');
  assert.equal(rpaBtn.clicked, true);

  h.pageState.hitTarget = dangerBtn;
  assert.equal((await h.send({ action: 'click_rpa_element', selector: '#del' })).status, 'unavailable');
  assert.equal(dangerBtn.clicked, false);

  assert.equal((await h.send({ action: 'click_rpa_element', selector: '.multi' })).status, 'unavailable');
  assert.equal((await h.send({ action: 'navigate_rpa_tab', url: 'https://evil.example.org/p' })).status, 'permission_required');
});

test('Extension close_others & close_blank preserve active tab and request tabs permission', async () => {
  const h = createExtensionHarness();
  const t1 = { id: 1, windowId: 1, active: true, incognito: false, url: 'https://shop.example.com/a' };
  const t2 = { id: 2, windowId: 1, active: false, incognito: false, url: 'about:blank' };
  const t3 = { id: 3, windowId: 1, active: false, incognito: false, url: 'https://shop.example.com/b' };
  h.setWindows([{ id: 1, incognito: false, tabs: [t1, t2, t3] }]);
  h.clickToolbar(t1);

  // close_blank without tabs permission returns permission_required and sets badge '!'
  const needPerm = await h.send({ action: 'close_blank' });
  assert.equal(needPerm.status, 'permission_required');
  assert.equal(h.getBadge(), '!');

  // Re-clicking toolbar grants permission, then close_blank closes only t2
  h.clickToolbar(t1);
  await new Promise(r => setImmediate(r));
  const closedBlank = await h.send({ action: 'close_blank' });
  assert.equal(closedBlank.status, 'ok');
  assert.equal(closedBlank.completed, 1);

  // close_others closes t3 while keeping active t1
  const closedOthers = await h.send({ action: 'close_others' });
  assert.equal(closedOthers.status, 'ok');
  assert.equal(closedOthers.completed, 1);
});
