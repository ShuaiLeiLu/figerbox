/**
 * External Fingerprint Browser Importer (Host-side Engine)
 *
 * Runs directly on the user's Windows host inside Electron main process so it can:
 * 1. Probe local fingerprint browser installations & live Local API ports
 *    (BitBrowser 54345, YunLogin 50213/55555, AdsPower 50325, MoreLogin 40000, Dolphin 3001).
 * 2. Pull full window profiles + fingerprints + proxies + cookies via official Local APIs
 *    without CORS issues even when FingerBox's own backend is hosted remotely.
 * 3. Normalize records from BitBrowser / YunLogin / AdsPower / MoreLogin / Dolphin / CSV / JSON
 *    into a unified FingerBox preview schema ready for 1:1 import.
 */

const fs = require('fs');
const path = require('path');
const os = require('os');
const net = require('net');
const http = require('http');
const https = require('https');
const crypto = require('crypto');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function cdpSendSimple(wsUrl, method, params = {}, timeoutMs = 8000) {
  return new Promise((resolve, reject) => {
    let u;
    try { u = new URL(wsUrl); } catch (e) { return reject(e); }
    const key = crypto.randomBytes(16).toString('base64');
    const socket = net.connect(Number(u.port), u.hostname);
    let settled = false;
    let upgraded = false;
    let buf = Buffer.alloc(0);
    let msgChunks = [];
    const reqId = 1;

    const finish = (err, val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try { socket.destroy(); } catch {}
      if (err) reject(err);
      else resolve(val);
    };
    const timer = setTimeout(() => finish(new Error(`CDP timeout: ${method}`)), timeoutMs);

    const sendFrame = (text) => {
      const payload = Buffer.from(text, 'utf8');
      const mask = crypto.randomBytes(4);
      let header;
      if (payload.length < 126) {
        header = Buffer.from([0x81, 0x80 | payload.length]);
      } else if (payload.length < 65536) {
        header = Buffer.alloc(4);
        header[0] = 0x81; header[1] = 0x80 | 126; header.writeUInt16BE(payload.length, 2);
      } else {
        header = Buffer.alloc(10);
        header[0] = 0x81; header[1] = 0x80 | 127; header.writeBigUInt64BE(BigInt(payload.length), 2);
      }
      const masked = Buffer.alloc(payload.length);
      for (let i = 0; i < payload.length; i++) masked[i] = payload[i] ^ mask[i & 3];
      socket.write(Buffer.concat([header, mask, masked]));
    };

    socket.on('connect', () => {
      socket.write(
        `GET ${u.pathname}${u.search} HTTP/1.1\r\nHost: ${u.host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`
      );
    });

    socket.on('data', (chunk) => {
      buf = Buffer.concat([buf, chunk]);
      if (!upgraded) {
        const idx = buf.indexOf('\r\n\r\n');
        if (idx === -1) return;
        const head = buf.slice(0, idx).toString('utf8');
        if (!head.includes(' 101 ')) return finish(new Error('CDP handshake failed'));
        upgraded = true;
        buf = buf.slice(idx + 4);
        sendFrame(JSON.stringify({ id: reqId, method, params }));
      }
      while (buf.length >= 2) {
        const b0 = buf[0], b1 = buf[1];
        const fin = (b0 & 0x80) !== 0;
        const opcode = b0 & 0x0f;
        const masked = (b1 & 0x80) !== 0;
        let len = b1 & 0x7f;
        let offset = 2;
        if (len === 126) { if (buf.length < 4) return; len = buf.readUInt16BE(2); offset = 4; }
        else if (len === 127) { if (buf.length < 10) return; len = Number(buf.readBigUInt64BE(2)); offset = 10; }
        const maskLen = masked ? 4 : 0;
        if (buf.length < offset + maskLen + len) return;
        let payload = buf.slice(offset + maskLen, offset + maskLen + len);
        if (masked) {
          const m = buf.slice(offset, offset + 4);
          const un = Buffer.alloc(len);
          for (let i = 0; i < len; i++) un[i] = payload[i] ^ m[i & 3];
          payload = un;
        }
        buf = buf.slice(offset + maskLen + len);
        if (opcode === 0x08) return finish(new Error('CDP closed'));
        if (opcode === 0x09) { socket.write(Buffer.from([0x8a, 0x80, 0, 0, 0, 0])); continue; }
        if (opcode === 0x01 || opcode === 0x00) {
          msgChunks.push(payload);
          if (fin) {
            const full = Buffer.concat(msgChunks).toString('utf8');
            msgChunks = [];
            try {
              const msg = JSON.parse(full);
              if (msg.id === reqId) {
                if (msg.error) return finish(new Error(msg.error.message || JSON.stringify(msg.error)));
                return finish(null, msg.result || {});
              }
            } catch {}
          }
        }
      }
    });
    socket.on('error', (err) => finish(err));
    socket.on('close', () => { if (!settled) finish(new Error('CDP closed early')); });
  });
}

const RUNTIME_FP_EXPR = `(() => {
  const gl = (() => {
    try {
      const c = document.createElement('canvas');
      const g = c.getContext('webgl') || c.getContext('experimental-webgl');
      if (!g) return {};
      const ext = g.getExtension('WEBGL_debug_renderer_info');
      return {
        webglVendor: ext ? g.getParameter(ext.UNMASKED_VENDOR_WEBGL) : g.getParameter(g.VENDOR),
        webglRenderer: ext ? g.getParameter(ext.UNMASKED_RENDERER_WEBGL) : g.getParameter(g.RENDERER),
      };
    } catch { return {}; }
  })();
  return {
    userAgent: navigator.userAgent || '',
    os: navigator.platform || '',
    resolution: (screen.width && screen.height) ? (screen.width + 'x' + screen.height) : '',
    devicePixelRatio: window.devicePixelRatio || 1,
    colorDepth: String(screen.colorDepth || 24),
    hardwareConcurrency: String(navigator.hardwareConcurrency || ''),
    deviceMemory: String(navigator.deviceMemory || ''),
    timeZone: (Intl.DateTimeFormat().resolvedOptions().timeZone) || '',
    languages: (navigator.languages || [navigator.language]).filter(Boolean).join(','),
    doNotTrack: navigator.doNotTrack === '1' ? '1' : '0',
    ...gl,
  };
})()`;

async function captureCdpFingerprintAndCookies(browserWs, debugPort) {
  let cookies = [];
  let runtimeFp = null;

  // 1. Pull ALL cookies (including HttpOnly!) directly via Browser-level Storage.getCookies
  if (browserWs) {
    try {
      const res = await cdpSendSimple(browserWs, 'Storage.getCookies', {}, 8000);
      if (res && Array.isArray(res.cookies)) {
        cookies = res.cookies;
      }
    } catch {}
  }

  // 2. Find a page target on debugPort and evaluate runtime hardware fingerprint
  const portNum = Number(debugPort) || (browserWs ? Number(new URL(browserWs).port) : 0);
  if (portNum > 0) {
    try {
      const pages = await httpJsonRequest(`http://127.0.0.1:${portNum}/json/list`, 'GET', undefined, {}, 5000);
      let page = (Array.isArray(pages) ? pages : []).find((p) => p.type === 'page' && p.webSocketDebuggerUrl);
      if (!page && browserWs) {
        await cdpSendSimple(browserWs, 'Target.createTarget', { url: 'about:blank' }, 5000).catch(() => {});
        await sleep(500);
        const pages2 = await httpJsonRequest(`http://127.0.0.1:${portNum}/json/list`, 'GET', undefined, {}, 5000);
        page = (Array.isArray(pages2) ? pages2 : []).find((p) => p.type === 'page' && p.webSocketDebuggerUrl);
      }
      if (page && page.webSocketDebuggerUrl) {
        if (!cookies.length) {
          const nc = await cdpSendSimple(page.webSocketDebuggerUrl, 'Network.getAllCookies', {}, 6000).catch(() => null);
          if (nc && Array.isArray(nc.cookies)) cookies = nc.cookies;
        }
        const ev = await cdpSendSimple(
          page.webSocketDebuggerUrl,
          'Runtime.evaluate',
          { expression: RUNTIME_FP_EXPR, returnByValue: true },
          6000
        ).catch(() => null);
        if (ev && ev.result && ev.result.value && typeof ev.result.value === 'object') {
          runtimeFp = ev.result.value;
        }
      }
    } catch {}
  }
  return { cookies, runtimeFp };
}

const PROVIDERS = [
  {
    id: 'bitbrowser',
    name: '比特浏览器 (BitBrowser)',
    defaultUrl: 'http://127.0.0.1:54345',
    port: 54345,
    probePath: '/health',
    probeMethod: 'POST',
    hint: '打开比特浏览器客户端即可自动连接本地接口 54345',
  },
  {
    id: 'yunlogin',
    name: '云登指纹浏览器 (YunLogin)',
    defaultUrl: 'http://127.0.0.1:50213',
    port: 50213,
    probePath: '/api/v1/browser/list',
    probeMethod: 'GET',
    hint: '在云登客户端开启本地接口（常见端口 50213 或 55555）后可直接拉取',
  },
  {
    id: 'adspower',
    name: 'AdsPower',
    defaultUrl: 'http://127.0.0.1:50325',
    port: 50325,
    probePath: '/status',
    probeMethod: 'GET',
    hint: '打开 AdsPower 并开启 Local API（默认端口 50325）',
  },
  {
    id: 'morelogin',
    name: 'MoreLogin',
    defaultUrl: 'http://127.0.0.1:40000',
    port: 40000,
    probePath: '/api/env/page',
    probeMethod: 'POST',
    hint: '打开 MoreLogin 客户端并在设置中开启 Local API（默认端口 40000）',
  },
  {
    id: 'dolphin',
    name: 'Dolphin{anty}',
    defaultUrl: 'http://127.0.0.1:3001',
    port: 3001,
    probePath: '/v1.0/browser_profiles',
    probeMethod: 'GET',
    hint: '打开 Dolphin{anty} 本地 API（默认端口 3001）或填写云端 Token',
  },
];

function checkTcpPort(host, port, timeoutMs = 450) {
  return new Promise((resolve) => {
    const sock = net.connect({ host, port });
    let done = false;
    const finish = (ok) => {
      if (done) return;
      done = true;
      try { sock.destroy(); } catch {}
      resolve(ok);
    };
    const timer = setTimeout(() => finish(false), timeoutMs);
    sock.on('connect', () => { clearTimeout(timer); finish(true); });
    sock.on('error', () => { clearTimeout(timer); finish(false); });
  });
}

function httpJsonRequest(urlStr, method = 'GET', body = undefined, extraHeaders = {}, timeoutMs = 12000) {
  return new Promise((resolve, reject) => {
    let urlObj;
    try {
      urlObj = new URL(urlStr);
    } catch (e) {
      return reject(new Error(`无效的接口地址: ${urlStr}`));
    }
    const lib = urlObj.protocol === 'https:' ? https : http;
    const payload = method !== 'GET' && body !== undefined ? JSON.stringify(body) : null;
    const headers = {
      Accept: 'application/json',
      ...extraHeaders,
    };
    if (payload !== null) {
      headers['Content-Type'] = 'application/json';
      headers['Content-Length'] = Buffer.byteLength(payload);
    }
    const req = lib.request(
      {
        hostname: urlObj.hostname,
        port: urlObj.port || (urlObj.protocol === 'https:' ? 443 : 80),
        path: urlObj.pathname + urlObj.search,
        method,
        headers,
        timeout: timeoutMs,
      },
      (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('end', () => {
          const text = Buffer.concat(chunks).toString('utf8');
          if (res.statusCode >= 400) {
            return reject(new Error(`HTTP ${res.statusCode}: ${text.slice(0, 200)}`));
          }
          try {
            resolve(JSON.parse(text));
          } catch (e) {
            reject(new Error(`接口返回的不是有效 JSON: ${text.slice(0, 160)}`));
          }
        });
      }
    );
    req.on('error', (e) => reject(new Error(`连接失败 (${urlObj.host}): ${e.message}`)));
    req.on('timeout', () => {
      req.destroy();
      reject(new Error(`请求超时 (${urlObj.host})`));
    });
    if (payload !== null) req.write(payload);
    req.end();
  });
}

function detectLocalInstallations() {
  const found = [];
  const home = os.homedir();
  const appData = process.env.APPDATA || path.join(home, 'AppData', 'Roaming');
  const localAppData = process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local');

  // YunLogin
  const yunUserData = 'C:\\.YunLogin\\User Data';
  if (fs.existsSync(yunUserData)) {
    let shopCount = 0;
    try {
      shopCount = fs
        .readdirSync(yunUserData, { withFileTypes: true })
        .filter((d) => d.isDirectory() && d.name.startsWith('Shop-')).length;
    } catch {}
    found.push({
      provider: 'yunlogin',
      name: '云登指纹浏览器 (YunLogin)',
      dataPath: yunUserData,
      profileDirCount: shopCount,
      note: shopCount > 0 ? `检测到 ${shopCount} 个本地店铺缓存目录（支持通过导出文件、Local API 或控制台采集导入）` : '已安装',
    });
  }

  // BitBrowser
  const bitCache = path.join(appData, 'BitBrowser', 'BrowserCache');
  const bitRoot = path.join(appData, 'BitBrowser');
  if (fs.existsSync(bitRoot)) {
    let cacheCount = 0;
    try {
      if (fs.existsSync(bitCache)) {
        cacheCount = fs.readdirSync(bitCache, { withFileTypes: true }).filter((d) => d.isDirectory()).length;
      }
    } catch {}
    found.push({
      provider: 'bitbrowser',
      name: '比特浏览器 (BitBrowser)',
      dataPath: bitRoot,
      profileDirCount: cacheCount,
      note: '启动比特浏览器后可直接通过 Local API (54345) 一键全量导入',
    });
  }

  // AdsPower
  const adsDirs = [
    path.join(appData, 'adspower_global'),
    path.join(localAppData, 'adspower_global-updater'),
    'C:\\.ADSPOWER_GLOBAL',
  ];
  const adsHit = adsDirs.find((d) => fs.existsSync(d));
  if (adsHit) {
    found.push({
      provider: 'adspower',
      name: 'AdsPower',
      dataPath: adsHit,
      profileDirCount: 0,
      note: '支持通过 AdsPower Local API (50325) 或导出 Excel/CSV 导入',
    });
  }

  // MoreLogin / Dolphin / HubStudio
  const extraChecks = [
    { provider: 'morelogin', name: 'MoreLogin', dirs: [path.join(appData, 'MoreLogin'), path.join(localAppData, 'MoreLogin')] },
    { provider: 'dolphin', name: 'Dolphin{anty}', dirs: [path.join(appData, 'dolphin_anty'), path.join(localAppData, 'dolphin_anty')] },
    { provider: 'hubstudio', name: 'HubStudio', dirs: [path.join(appData, 'HubStudio'), path.join(localAppData, 'HubStudio')] },
  ];
  for (const item of extraChecks) {
    const hit = item.dirs.find((d) => fs.existsSync(d));
    if (hit) {
      found.push({
        provider: item.provider,
        name: item.name,
        dataPath: hit,
        profileDirCount: 0,
        note: '检测到本地目录',
      });
    }
  }
  return found;
}

async function detectExternalBrowsers() {
  const portResults = await Promise.all(
    PROVIDERS.map(async (p) => {
      let online = await checkTcpPort('127.0.0.1', p.port);
      let activeUrl = p.defaultUrl;
      // YunLogin sometimes listens on 55555
      if (!online && p.id === 'yunlogin') {
        const alt = await checkTcpPort('127.0.0.1', 55555);
        if (alt) {
          online = true;
          activeUrl = 'http://127.0.0.1:55555';
        }
      }
      return {
        ...p,
        activeUrl,
        online,
      };
    })
  );

  return {
    providers: portResults,
    installations: detectLocalInstallations(),
  };
}

// ==================== Universal Fingerprint Normalizer ====================

function inferOsFromUa(ua = '', rawOs = '') {
  const s = `${rawOs} ${ua}`.toLowerCase();
  if (s.includes('iphone') || s.includes('ipad') || s.includes('ios')) {
    return { ostype: 'IOS', osName: 'iOS', os: 'iPhone' };
  }
  if (s.includes('android')) {
    return { ostype: 'Android', osName: 'Android', os: 'Linux armv8l' };
  }
  if (s.includes('mac') || s.includes('darwin')) {
    return { ostype: 'PC', osName: 'macOS', os: 'MacIntel' };
  }
  if (s.includes('linux') && !s.includes('android')) {
    return { ostype: 'PC', osName: 'Linux', os: 'Linux x86_64' };
  }
  return { ostype: 'PC', osName: 'Windows', os: 'Win32' };
}

// Real upstream adryfish/fingerprint-chromium Windows x64 binaries
const REAL_KERNEL_CATALOG = [
  { major: '150', version: '150.0.7871.186' },
  { major: '148', version: '148.0.7778.215' },
  { major: '144', version: '144.0.7559.132' },
  { major: '142', version: '142.0.7444.175' },
  { major: '139', version: '139.0.7258.154' },
  { major: '138', version: '138.0.7204.183' },
  { major: '136', version: '136.0.7103.113' },
  { major: '135', version: '135.0.7049.95' },
  { major: '134', version: '134.0.6998.165' },
  { major: '133', version: '133.0.6943.126' },
  { major: '132', version: '132.0.6834.159' },
  { major: '130', version: '130.0.6723.116' },
  { major: '129', version: '129.0.6668.100' },
];
const REAL_KERNEL_MAP = new Map(REAL_KERNEL_CATALOG.map((k) => [k.major, k]));

function alignImportedKernel(rawCoreVersion, rawBrandVersion, rawUa) {
  const ua = String(rawUa || '').trim();
  const uaMatch = ua.match(/Chrome\/(\d{2,3})(?:\.(\d+\.\d+\.\d+))?/i);
  const cvMatch = String(rawCoreVersion || '').trim().match(/^(\d{2,3})/);
  const bvMatch = String(rawBrandVersion || '').trim().match(/^(\d{2,3})(?:\.(\d+\.\d+\.\d+))?/);
  const rawMajor = (cvMatch && cvMatch[1]) || (uaMatch && uaMatch[1]) || (bvMatch && bvMatch[1]) || '';
  if (!rawMajor) {
    return {
      coreVersion: undefined,
      brandVersion: undefined,
      userAgent: ua || undefined,
    };
  }
  let target = REAL_KERNEL_MAP.get(rawMajor);
  if (!target) {
    // Snap unavailable Chrome major (e.g. 147 -> 148, 141 -> 142) upward to the nearest real binary
    const num = Number(rawMajor);
    const asc = [...REAL_KERNEL_CATALOG].sort((a, b) => Number(a.major) - Number(b.major));
    target = asc.find((k) => Number(k.major) >= num) || REAL_KERNEL_MAP.get('148') || REAL_KERNEL_CATALOG[0];
  }
  const alignedUa = ua
    ? ua.replace(/Chrome\/\d{2,3}(?:\.\d+\.\d+\.\d+)?/i, `Chrome/${target.major}.0.0.0`)
    : undefined;
  return {
    coreVersion: target.major,
    brandVersion: target.version,
    userAgent: alignedUa,
  };
}

function normalizeResolution(raw) {
  if (!raw) return '';
  if (typeof raw === 'object') {
    const w = raw.width || raw.w;
    const h = raw.height || raw.h;
    if (w && h) return `${w}x${h}`;
  }
  const m = String(raw).match(/(\d{3,4})\s*[xX×*,_\s]\s*(\d{3,4})/);
  return m ? `${m[1]}x${m[2]}` : '';
}

function parseProxyString(str, fallbackType = 'http') {
  const out = { proxyType: 'noproxy', host: '', port: 0, proxyUserName: '', proxyPassword: '' };
  if (!str || typeof str !== 'string') return out;
  const s = str.trim();
  if (!s || /^no\s*proxy|direct|直连|无代理$/i.test(s)) return out;

  // scheme://user:pass@host:port
  const urlMatch = s.match(/^(https?|socks5h?|ssh):\/\/(?:([^:@\s]+):([^@\s]*)@)?([^:/\s]+):(\d+)/i);
  if (urlMatch) {
    let proto = urlMatch[1].toLowerCase();
    if (proto === 'socks5h') proto = 'socks5';
    return {
      proxyType: proto,
      proxyUserName: decodeURIComponent(urlMatch[2] || ''),
      proxyPassword: decodeURIComponent(urlMatch[3] || ''),
      host: urlMatch[4],
      port: Number(urlMatch[5]) || 0,
    };
  }

  // host:port:user:pass or host:port
  const parts = s.split(':');
  if (parts.length >= 2 && /^\d+$/.test(parts[1])) {
    return {
      proxyType: fallbackType || 'http',
      host: parts[0].trim(),
      port: Number(parts[1]) || 0,
      proxyUserName: (parts[2] || '').trim(),
      proxyPassword: parts.slice(3).join(':').trim(),
    };
  }
  return out;
}

function normalizeProxyType(t) {
  const s = String(t || '').trim().toLowerCase();
  if (!s || s === 'noproxy' || s === 'no_proxy' || s === 'direct' || s === 'none' || s === '直连') return 'noproxy';
  if (s.includes('socks')) return 'socks5';
  if (s === 'ssh') return 'ssh';
  if (s === 'https') return 'https';
  if (s === 'http') return 'http';
  return 'http';
}

function normalizeCookieStr(c) {
  if (!c) return '';
  if (typeof c === 'string') return c.trim();
  if (Array.isArray(c) || typeof c === 'object') {
    try { return JSON.stringify(c); } catch { return ''; }
  }
  return '';
}

function normalizeBitBrowserItem(item) {
  const fp = item.browserFingerPrint || {};
  const osInfo = inferOsFromUa(fp.userAgent || '', fp.os || fp.ostype || '');
  const alignedKernel = alignImportedKernel(fp.coreVersion, fp.brandVersion, fp.userAgent);
  const res = normalizeResolution(fp.resolution) || (fp.openWidth && fp.openHeight ? `${fp.openWidth}x${fp.openHeight}` : '');
  const hasWebglMeta = Boolean(fp.webglVendor || fp.webglRenderer || fp.webGLVendor || fp.webGLRenderer);

  return {
    source: 'bitbrowser',
    sourceId: String(item.id || ''),
    name: String(item.name || item.seq || '比特导入窗口').trim(),
    groupName: String(item.groupName || '').trim(),
    platform: String(item.platform || '').trim(),
    url: String(item.url || '').trim(),
    username: String(item.userName || item.username || '').trim(),
    password: String(item.password || '').trim(),
    faSecretKey: String(item.faSecretKey || '').trim(),
    remark: String(item.remark || '').trim(),
    tags: String(item.tags || '').trim(),
    cookie: normalizeCookieStr(item.cookie),
    proxyType: normalizeProxyType(item.proxyType),
    host: String(item.host || '').trim(),
    port: Number(item.port || 0),
    proxyUserName: String(item.proxyUserName || '').trim(),
    proxyPassword: String(item.proxyPassword || '').trim(),
    fingerprint: {
      ostype: fp.ostype || osInfo.ostype,
      osName: fp.osName || osInfo.osName,
      os: fp.os || osInfo.os,
      osVersion: fp.osVersion ? String(fp.osVersion) : undefined,
      coreVersion: alignedKernel.coreVersion,
      brandVersion: alignedKernel.brandVersion,
      userAgent: alignedKernel.userAgent,
      resolution: res || undefined,
      resolutionType: res ? '1' : undefined,
      openWidth: fp.openWidth ? Number(fp.openWidth) : undefined,
      openHeight: fp.openHeight ? Number(fp.openHeight) : undefined,
      devicePixelRatio: fp.devicePixelRatio ? Number(fp.devicePixelRatio) : undefined,
      hardwareConcurrency: fp.hardwareConcurrency ? String(fp.hardwareConcurrency) : undefined,
      deviceMemory: fp.deviceMemory ? String(fp.deviceMemory) : undefined,
      timeZone: fp.timeZone || undefined,
      isIpCreateTimeZone: typeof fp.isIpCreateTimeZone === 'boolean' ? fp.isIpCreateTimeZone : !fp.timeZone,
      languages: fp.languages || undefined,
      isIpCreateLanguage: typeof fp.isIpCreateLanguage === 'boolean' ? fp.isIpCreateLanguage : !fp.languages,
      webRtc: fp.webRtc !== undefined ? String(fp.webRtc) : undefined,
      canvas: fp.canvas !== undefined ? String(fp.canvas) : undefined,
      webGL: fp.webGL !== undefined ? String(fp.webGL) : undefined,
      audioContext: fp.audioContext !== undefined ? String(fp.audioContext) : undefined,
      webglMetaMode: hasWebglMeta ? '1' : '0',
      webglVendor: fp.webglVendor || fp.webGLVendor || undefined,
      webglRenderer: fp.webglRenderer || fp.webGLRenderer || undefined,
      computerName: fp.computerName || undefined,
      macAddress: fp.macAddress || undefined,
      deviceInfoMode: fp.computerName || fp.macAddress ? '1' : '0',
      doNotTrack: fp.doNotTrack !== undefined ? String(fp.doNotTrack) : undefined,
      colorDepth: fp.colorDepth !== undefined ? String(fp.colorDepth) : undefined,
    },
  };
}

function normalizeAdsPowerItem(item) {
  const fp = item.fingerprint_config || {};
  const px = item.user_proxy_config || {};
  const osInfo = inferOsFromUa(fp.ua || '', fp.os || '');
  const alignedKernel = alignImportedKernel(fp.browser_kernel_config?.version, '', fp.ua);
  const res = normalizeResolution(fp.screen_resolution);
  const webglCfg = fp.webgl_config || {};
  const hasWebglMeta = Boolean(webglCfg.unmasked_vendor || webglCfg.unmasked_renderer);
  const lang = Array.isArray(fp.language) ? fp.language.join(',') : (fp.language || '');
  const webrtcMap = { forward: '0', proxy: '0', disabled: '2', local: '3', real: '3' };

  return {
    source: 'adspower',
    sourceId: String(item.user_id || item.serial_number || ''),
    name: String(item.name || item.serial_number || 'AdsPower导入窗口').trim(),
    groupName: String(item.group_name || '').trim(),
    platform: String(item.domain_name || '').trim(),
    url: String(item.domain_name || '').trim(),
    username: String(item.username || '').trim(),
    password: String(item.password || '').trim(),
    faSecretKey: String(item.fakey || '').trim(),
    remark: String(item.remark || '').trim(),
    tags: '',
    cookie: normalizeCookieStr(item.cookie),
    proxyType: px.proxy_soft === 'no_proxy' ? 'noproxy' : normalizeProxyType(px.proxy_type),
    host: String(px.proxy_host || '').trim(),
    port: Number(px.proxy_port || 0),
    proxyUserName: String(px.proxy_user || '').trim(),
    proxyPassword: String(px.proxy_password || '').trim(),
    fingerprint: {
      ostype: osInfo.ostype,
      osName: osInfo.osName,
      os: osInfo.os,
      coreVersion: alignedKernel.coreVersion,
      brandVersion: alignedKernel.brandVersion,
      userAgent: alignedKernel.userAgent,
      resolution: res || undefined,
      resolutionType: res ? '1' : undefined,
      hardwareConcurrency: fp.hardware_concurrency ? String(fp.hardware_concurrency) : undefined,
      deviceMemory: fp.device_memory ? String(fp.device_memory) : undefined,
      timeZone: fp.time_zone || undefined,
      isIpCreateTimeZone: fp.automatic_timezone === '1' || !fp.time_zone,
      languages: lang || undefined,
      isIpCreateLanguage: fp.language_switch === '1' || !lang,
      webRtc: webrtcMap[String(fp.webrtc || '').toLowerCase()] || '0',
      canvas: fp.canvas === '0' ? '1' : '0',
      webGL: fp.webgl_image === '0' ? '1' : '0',
      audioContext: fp.audio === '0' ? '1' : '0',
      webglMetaMode: hasWebglMeta ? '1' : '0',
      webglVendor: webglCfg.unmasked_vendor || undefined,
      webglRenderer: webglCfg.unmasked_renderer || undefined,
      macAddress: (fp.mac_address_config && fp.mac_address_config.address) || undefined,
      computerName: fp.device_name || undefined,
      deviceInfoMode: (fp.mac_address_config && fp.mac_address_config.address) || fp.device_name ? '1' : '0',
      doNotTrack: fp.do_not_track === 'true' || fp.do_not_track === '1' ? '1' : '0',
    },
  };
}

function normalizeDolphinItem(item) {
  const px = item.proxy || {};
  const ua = (item.useragent && item.useragent.value) || item.userAgent || '';
  const osInfo = inferOsFromUa(ua, item.platform || '');
  const alignedKernel = alignImportedKernel('', '', ua);
  const res = normalizeResolution(item.screen && (item.screen.resolution || item.screen));
  const webgl = item.webglInfo || {};
  const hasWebgl = Boolean(webgl.vendor || webgl.renderer);
  return {
    source: 'dolphin',
    sourceId: String(item.id || ''),
    name: String(item.name || 'Dolphin导入窗口').trim(),
    groupName: '',
    platform: String(item.mainWebsite || '').trim(),
    url: '',
    username: '',
    password: '',
    faSecretKey: '',
    remark: String((item.notes && item.notes.content) || '').trim(),
    tags: Array.isArray(item.tags) ? item.tags.join(',') : '',
    cookie: normalizeCookieStr(item.cookies || item.cookie),
    proxyType: normalizeProxyType(px.type),
    host: String(px.host || '').trim(),
    port: Number(px.port || 0),
    proxyUserName: String(px.login || '').trim(),
    proxyPassword: String(px.password || '').trim(),
    fingerprint: {
      ostype: osInfo.ostype,
      osName: osInfo.osName,
      os: osInfo.os,
      coreVersion: alignedKernel.coreVersion,
      brandVersion: alignedKernel.brandVersion,
      userAgent: alignedKernel.userAgent,
      resolution: res || undefined,
      resolutionType: res ? '1' : undefined,
      hardwareConcurrency: item.cpu && item.cpu.value ? String(item.cpu.value) : undefined,
      deviceMemory: item.memory && item.memory.value ? String(item.memory.value) : undefined,
      timeZone: (item.timezone && item.timezone.value) || undefined,
      isIpCreateTimeZone: !(item.timezone && item.timezone.mode === 'manual' && item.timezone.value),
      languages: (item.locale && item.locale.value) || undefined,
      isIpCreateLanguage: !(item.locale && item.locale.mode === 'manual' && item.locale.value),
      webglMetaMode: hasWebgl ? '1' : '0',
      webglVendor: webgl.vendor || undefined,
      webglRenderer: webgl.renderer || undefined,
      computerName: (item.deviceName && item.deviceName.value) || undefined,
      macAddress: (item.macAddress && item.macAddress.value) || undefined,
      deviceInfoMode: (item.deviceName && item.deviceName.value) || (item.macAddress && item.macAddress.value) ? '1' : '0',
      doNotTrack: item.doNotTrack ? '1' : '0',
    },
  };
}

function normalizeGenericItem(item, source = 'generic') {
  if (!item || typeof item !== 'object') return null;
  if (item.browserFingerPrint) return { ...normalizeBitBrowserItem(item), source };
  if (item.fingerprint_config || item.user_proxy_config) return { ...normalizeAdsPowerItem(item), source };
  if (item.webglInfo && item.useragent) return { ...normalizeDolphinItem(item), source };

  const pick = (...keys) => {
    for (const k of keys) {
      if (item[k] !== undefined && item[k] !== null && String(item[k]).trim() !== '') {
        return item[k];
      }
      // Case-insensitive match
      const found = Object.keys(item).find((ik) => ik.toLowerCase() === k.toLowerCase());
      if (found && item[found] !== undefined && item[found] !== null && String(item[found]).trim() !== '') {
        return item[found];
      }
    }
    return '';
  };

  const fpObj = item.fingerprint || item.fingerPrint || item.fp || item.env || {};
  const fpick = (...keys) => {
    for (const k of keys) {
      if (fpObj && fpObj[k] !== undefined && fpObj[k] !== null && String(fpObj[k]).trim() !== '') {
        return fpObj[k];
      }
    }
    return pick(...keys);
  };

  const ua = String(fpick('userAgent', 'user_agent', 'ua', 'User-Agent', 'UA')).trim();
  const rawOs = String(fpick('osName', 'os_name', 'os', 'system', '操作系统', '系统')).trim();
  const osInfo = inferOsFromUa(ua, rawOs);
  const alignedKernel = alignImportedKernel(fpick('coreVersion', 'core_version'), fpick('brandVersion', 'brand_version'), ua);
  const res = normalizeResolution(fpick('resolution', 'screen', 'screenResolution', 'screen_resolution', '分辨率'));

  let px = {
    proxyType: normalizeProxyType(pick('proxyType', 'proxy_type', 'protocol', '代理类型', '代理协议')),
    host: String(pick('host', 'proxyHost', 'proxy_host', 'ip', '代理主机', '代理IP', '代理地址')).trim(),
    port: Number(pick('port', 'proxyPort', 'proxy_port', '代理端口', '端口')) || 0,
    proxyUserName: String(pick('proxyUserName', 'proxy_user', 'proxyUser', 'proxyUsername', '代理账号', '代理用户名')).trim(),
    proxyPassword: String(pick('proxyPassword', 'proxy_password', 'proxyPwd', 'proxyPass', '代理密码')).trim(),
  };

  if (!px.host) {
    const rawProxyStr = pick('proxy', 'proxyInfo', 'proxyString', '代理信息', '代理');
    if (typeof rawProxyStr === 'string') {
      px = parseProxyString(rawProxyStr, px.proxyType === 'noproxy' ? 'http' : px.proxyType);
    } else if (rawProxyStr && typeof rawProxyStr === 'object') {
      px = {
        proxyType: normalizeProxyType(rawProxyStr.proxyType || rawProxyStr.type || rawProxyStr.protocol),
        host: String(rawProxyStr.host || rawProxyStr.ip || rawProxyStr.proxyHost || '').trim(),
        port: Number(rawProxyStr.port || rawProxyStr.proxyPort || 0),
        proxyUserName: String(rawProxyStr.username || rawProxyStr.user || rawProxyStr.proxyUserName || '').trim(),
        proxyPassword: String(rawProxyStr.password || rawProxyStr.pwd || rawProxyStr.proxyPassword || '').trim(),
      };
    }
  }

  const webglVendor = String(fpick('webglVendor', 'webgl_vendor', 'unmaskedVendor', 'WebGL厂商', '显卡厂商')).trim();
  const webglRenderer = String(fpick('webglRenderer', 'webgl_renderer', 'unmaskedRenderer', 'WebGL显卡', '显卡型号')).trim();
  const tz = String(fpick('timeZone', 'timezone', 'time_zone', '时区')).trim();
  const lang = String(fpick('languages', 'language', 'lang', '语言')).trim();
  const cpu = String(fpick('hardwareConcurrency', 'cpu', 'cpuCores', 'CPU核数', 'CPU')).trim();
  const mem = String(fpick('deviceMemory', 'memory', 'ram', '内存')).trim();
  const mac = String(fpick('macAddress', 'mac', 'MAC地址')).trim();
  const compName = String(fpick('computerName', 'deviceName', '计算机名', '设备名称')).trim();

  return {
    source,
    sourceId: String(pick('id', 'envId', 'shopId', 'serialNumber', 'seq', '序号') || ''),
    name: String(pick('name', 'shopName', 'envName', 'windowName', 'title', '窗口名称', '店铺名称', '环境名称', '名称') || '外部导入窗口').trim(),
    groupName: String(pick('groupName', 'group_name', 'group', '分组名称', '分组')).trim(),
    platform: String(pick('platform', 'site', '平台', '账号平台')).trim(),
    url: String(pick('url', 'openUrl', 'domain', 'currentUrl', '网址', '打开网址')).trim(),
    username: String(pick('username', 'userName', 'account', '账号', '用户名')).trim(),
    password: String(pick('password', 'pwd', '密码', '登录密码')).trim(),
    faSecretKey: String(pick('faSecretKey', 'fakey', 'totpSecret', '2fa', '2FA秘钥', '2FA密钥')).trim(),
    remark: String(pick('remark', 'envRemark', 'note', 'notes', '备注')).trim(),
    tags: String(pick('tags', 'tag', '标签')).trim(),
    cookie: normalizeCookieStr(pick('cookie', 'cookies', 'Cookie', 'Cookies')),
    proxyType: px.host && px.port ? (px.proxyType === 'noproxy' ? 'http' : px.proxyType) : 'noproxy',
    host: px.host,
    port: px.port,
    proxyUserName: px.proxyUserName,
    proxyPassword: px.proxyPassword,
    fingerprint: {
      ostype: osInfo.ostype,
      osName: osInfo.osName,
      os: String(fpick('platformOs', 'osPlatform') || osInfo.os),
      coreVersion: alignedKernel.coreVersion,
      brandVersion: alignedKernel.brandVersion,
      userAgent: alignedKernel.userAgent,
      resolution: res || undefined,
      resolutionType: res ? '1' : undefined,
      devicePixelRatio: Number(fpick('devicePixelRatio', 'dpr')) || undefined,
      hardwareConcurrency: cpu || undefined,
      deviceMemory: mem || undefined,
      timeZone: tz || undefined,
      isIpCreateTimeZone: !tz,
      languages: lang || undefined,
      isIpCreateLanguage: !lang,
      webglMetaMode: webglVendor || webglRenderer ? '1' : '0',
      webglVendor: webglVendor || undefined,
      webglRenderer: webglRenderer || undefined,
      computerName: compName || undefined,
      macAddress: mac || undefined,
      deviceInfoMode: compName || mac ? '1' : '0',
      doNotTrack: String(fpick('doNotTrack', 'dnt')) === '1' ? '1' : '0',
      colorDepth: String(fpick('colorDepth') || '') || undefined,
    },
  };
}

// ==================== Local API Fetchers ====================

async function fetchExternalLocalApi(opts = {}) {
  const provider = String(opts.provider || 'bitbrowser').toLowerCase();
  const baseUrl = String(opts.baseUrl || '').trim().replace(/\/+$/, '');
  const apiKey = String(opts.apiKey || '').trim();
  const maxCount = Math.max(1, Math.min(500, Number(opts.maxCount) || 200));

  if (!baseUrl) throw new Error('请先输入第三方浏览器的本地 API 地址');

  const rawItems = [];

  if (provider === 'bitbrowser') {
    const headers = apiKey ? { 'x-api-key': apiKey } : {};
    let page = 0;
    const pageSize = 100;
    while (rawItems.length < maxCount) {
      const res = await httpJsonRequest(`${baseUrl}/browser/list`, 'POST', { page, pageSize }, headers);
      if (res && res.success === false) {
        throw new Error(res.msg || '比特浏览器接口返回错误');
      }
      const list = (res && res.data && res.data.list) || [];
      rawItems.push(...list);
      if (list.length < pageSize) break;
      page++;
    }
    const sliced = rawItems.slice(0, maxCount);
    // Enrich missing cookie / credentials from /browser/detail when available (up to 50 items to stay fast)
    for (let i = 0; i < Math.min(sliced.length, 50); i++) {
      const it = sliced[i];
      if (it && it.id && (!it.cookie || !it.browserFingerPrint)) {
        try {
          const detail = await httpJsonRequest(`${baseUrl}/browser/detail`, 'POST', { id: it.id }, headers, 4000);
          if (detail && detail.success && detail.data) {
            sliced[i] = { ...it, ...detail.data };
          }
        } catch {
          // ignore if detail endpoint unavailable
        }
      }
    }
    return sliced.map(normalizeBitBrowserItem);
  }

  if (provider === 'adspower') {
    const headers = apiKey ? { Authorization: `Bearer ${apiKey}` } : {};
    let page = 1;
    const pageSize = 100;
    while (rawItems.length < maxCount) {
      const q = new URLSearchParams({ page: String(page), page_size: String(pageSize) });
      if (apiKey) q.set('api_key', apiKey);
      const res = await httpJsonRequest(`${baseUrl}/api/v1/user/list?${q.toString()}`, 'GET', undefined, headers);
      if (res && res.code !== 0 && res.code !== undefined) {
        throw new Error(res.msg || 'AdsPower 接口返回错误');
      }
      const list = (res && res.data && res.data.list) || [];
      rawItems.push(...list);
      if (list.length < pageSize) break;
      page++;
    }
    return rawItems.slice(0, maxCount).map(normalizeAdsPowerItem);
  }

  if (provider === 'morelogin') {
    const headers = apiKey ? { Authorization: `Bearer ${apiKey}`, 'X-Api-Key': apiKey } : {};
    const res = await httpJsonRequest(`${baseUrl}/api/env/page`, 'POST', { pageNo: 1, pageSize: Math.min(100, maxCount) }, headers);
    const list = (res && res.data && (res.data.dataList || res.data.list)) || [];
    return list.slice(0, maxCount).map((it) => normalizeGenericItem(it, 'morelogin')).filter(Boolean);
  }

  if (provider === 'dolphin') {
    const headers = apiKey ? { Authorization: `Bearer ${apiKey}` } : {};
    const res = await httpJsonRequest(`${baseUrl}/v1.0/browser_profiles?limit=${Math.min(100, maxCount)}`, 'GET', undefined, headers);
    const list = (res && res.data) || (Array.isArray(res) ? res : []);
    return list.slice(0, maxCount).map(normalizeDolphinItem);
  }

  if (provider === 'yunlogin') {
    const headers = apiKey ? { Authorization: apiKey.startsWith('Bearer ') ? apiKey : `Bearer ${apiKey}` } : {};

    // 1. Official YunLogin API: POST /api/v2/userapi/user/shopseriallist
    const serialRes = await httpJsonRequest(
      `${baseUrl}/api/v2/userapi/user/shopseriallist`,
      'POST',
      { groupId: '', accountName: '' },
      headers,
      15000
    );
    if (serialRes && serialRes.code !== 0) {
      throw new Error(serialRes.msg || `云登接口返回错误 (code=${serialRes.code})`);
    }
    const serialList = ((serialRes && serialRes.data && serialRes.data.list) || []).slice(0, maxCount);
    if (!serialList.length) return [];

    // 2. Official YunLogin API: POST /api/v2/userapi/selfproxy/list (paginated, max 20/page) -> map deviceid -> proxy
    const selfProxyMap = new Map();
    try {
      for (let pg = 1; pg <= 10; pg++) {
        if (pg > 1) await sleep(1050);
        const pxRes = await httpJsonRequest(
          `${baseUrl}/api/v2/userapi/selfproxy/list`,
          'POST',
          { page: pg, pageSize: 20 },
          headers,
          10000
        );
        const plist = (pxRes && pxRes.data && pxRes.data.list) || [];
        for (const p of plist) {
          if (p && p.deviceid) selfProxyMap.set(String(p.deviceid), p);
        }
        const total = Number((pxRes && pxRes.data && pxRes.data.total) || 0);
        if (plist.length < 20 || selfProxyMap.size >= total) break;
      }
    } catch {
      // Non-fatal if user has no self-owned proxies
    }

    // 3. Official YunLogin API: POST /api/v2/userapi/user/shopdetaillist (max 5 IDs per call, 1 req/sec rate limit)
    const detailMap = new Map();
    const shopIds = serialList.map((s) => s.shopId).filter(Boolean);
    for (let i = 0; i < shopIds.length; i += 5) {
      if (i > 0) await sleep(1100);
      const batch = shopIds.slice(i, i + 5);
      try {
        const dRes = await httpJsonRequest(
          `${baseUrl}/api/v2/userapi/user/shopdetaillist`,
          'POST',
          { browserid: batch },
          headers,
          12000
        );
        const browsers = (dRes && dRes.data && dRes.data.browser) || [];
        for (const b of browsers) {
          if (b && b.browserid) detailMap.set(String(b.browserid), b);
        }
      } catch {
        // Fallback to serial item if a detail chunk fails
      }
    }

    // Map YunLogin proxytype codes: 1/3=socks5, 4/6=http, 5/7=https
    const mapYunProxyType = (code, fallbackType) => {
      const n = Number(code);
      if (n === 1 || n === 3) return 'socks5';
      if (n === 5 || n === 7) return 'https';
      if (n === 4 || n === 6) return 'http';
      return normalizeProxyType(fallbackType);
    };

    const results = [];
    for (const s of serialList) {
      const d = detailMap.get(String(s.shopId)) || {};
      const accountsObj = d.accounts || {};
      const accList = Array.isArray(d.accountsv2) ? d.accountsv2 : [];
      const primaryAcc = accList[0] || {};
      const openUrls = Array.isArray(accountsObj.openurls) ? accountsObj.openurls.filter(Boolean) : [];
      const labels = Array.isArray(d.label) ? d.label.map((l) => l && l.name).filter(Boolean).join(',') : '';

      // Resolve bound proxy via selfproxy deviceid === proxy.uuid
      let px = { proxyType: 'noproxy', host: '', port: 0, proxyUserName: '', proxyPassword: '' };
      const dpx = d.proxy || {};
      const sp = dpx.uuid ? selfProxyMap.get(String(dpx.uuid)) : null;
      if (sp && sp.proxyaddr) {
        const proto = mapYunProxyType(sp.proxytype, dpx.type);
        px = parseProxyString(String(sp.proxyaddr), proto);
        px.proxyType = proto;
      }

      const extraNotes = [d.notes, primaryAcc.remark].filter(Boolean).join(' | ');
      results.push({
        source: 'yunlogin',
        sourceId: String(s.shopId || d.browserid || ''),
        name: String(d.name || s.accountName || `云登环境 #${s.serial || ''}`).trim(),
        groupName: String(accountsObj.groupName || '').trim(),
        platform: String(primaryAcc.platformName || '').trim(),
        url: String(primaryAcc.url || openUrls[0] || '').trim(),
        username: String(primaryAcc.user || '').trim(),
        password: '',
        faSecretKey: '',
        remark: extraNotes || (dpx.PublicIP ? `云登原出口IP: ${dpx.PublicIP}` : '云登导入'),
        tags: labels,
        cookie: '',
        proxyType: px.host && px.port ? px.proxyType : 'noproxy',
        host: px.host,
        port: px.port,
        proxyUserName: px.proxyUserName,
        proxyPassword: px.proxyPassword,
        fingerprint: {
          ostype: 'PC',
          osName: 'Windows',
          os: 'Win32',
        },
      });
    }
    return results;
  }

  // Custom HTTP JSON endpoint
  const headers = apiKey ? { Authorization: `Bearer ${apiKey}`, 'x-api-key': apiKey } : {};
  const method = String(opts.method || 'GET').toUpperCase();
  const res = await httpJsonRequest(baseUrl, method, method === 'POST' ? { page: 0, pageSize: maxCount } : undefined, headers);
  const list = Array.isArray(res)
    ? res
    : (res && res.data && (res.data.list || res.data.dataList || (Array.isArray(res.data) ? res.data : []))) ||
      (res && res.list) ||
      [];
  if (!Array.isArray(list)) throw new Error('自定义接口未返回窗口数组');
  return list.slice(0, maxCount).map((it) => normalizeGenericItem(it, 'custom')).filter(Boolean);
}

/**
 * Deep-capture 100% real runtime hardware fingerprint + ALL Cookies (including HttpOnly!)
 * by connecting to the source browser's official Local API + CDP debugging port.
 * Automatically closes any window that was temporarily opened for capture.
 */
async function deepCaptureExternalProfiles(opts = {}) {
  const provider = String(opts.provider || 'yunlogin').toLowerCase();
  const baseUrl = String(opts.baseUrl || '').trim().replace(/\/+$/, '');
  const apiKey = String(opts.apiKey || '').trim();
  const items = Array.isArray(opts.items) ? opts.items : [];
  if (!baseUrl || !items.length) return items;

  const updated = [];
  for (let i = 0; i < items.length; i++) {
    const item = { ...items[i], fingerprint: { ...(items[i].fingerprint || {}) } };
    const sid = item.sourceId;
    if (!sid) {
      updated.push(item);
      continue;
    }

    let browserWs = '';
    let debugPort = 0;
    let openedTemporarily = false;
    let usedHeadless = false;

    try {
      if (provider === 'yunlogin') {
        const headers = apiKey ? { Authorization: apiKey.startsWith('Bearer ') ? apiKey : `Bearer ${apiKey}` } : {};
        if (i > 0) await sleep(1100);
        const st = await httpJsonRequest(
          `${baseUrl}/api/v2/browser/status?account_id=${encodeURIComponent(sid)}`,
          'GET',
          undefined,
          headers,
          8000
        ).catch(() => null);
        if (st && st.code === 0 && st.data && st.data.status === 'Active' && st.data.ws && st.data.ws.puppeteer) {
          browserWs = st.data.ws.puppeteer;
        } else {
          await sleep(1050);
          // Use headless=1 silent background mode so zero popup windows flash on the user's screen!
          const startRes = await httpJsonRequest(
            `${baseUrl}/api/v2/browser/start?account_id=${encodeURIComponent(sid)}&headless=1`,
            'GET',
            undefined,
            headers,
            25000
          );
          if (startRes && startRes.code === 0 && startRes.data) {
            browserWs = (startRes.data.ws && startRes.data.ws.puppeteer) || '';
            debugPort = Number(startRes.data.debuggingPort || 0);
            openedTemporarily = true;
            usedHeadless = true;
            await sleep(1600);
          }
        }
      } else if (provider === 'bitbrowser') {
        const headers = apiKey ? { 'x-api-key': apiKey } : {};
        const openRes = await httpJsonRequest(`${baseUrl}/browser/open`, 'POST', { id: sid }, headers, 25000);
        if (openRes && openRes.success && openRes.data && openRes.data.ws) {
          browserWs = openRes.data.ws;
          openedTemporarily = true;
          await sleep(1500);
        }
      } else if (provider === 'adspower') {
        const headers = apiKey ? { Authorization: `Bearer ${apiKey}` } : {};
        const q = new URLSearchParams({ user_id: sid });
        if (apiKey) q.set('api_key', apiKey);
        const openRes = await httpJsonRequest(`${baseUrl}/api/v1/browser/start?${q.toString()}`, 'GET', undefined, headers, 25000);
        if (openRes && openRes.code === 0 && openRes.data && openRes.data.ws && openRes.data.ws.puppeteer) {
          browserWs = openRes.data.ws.puppeteer;
          openedTemporarily = true;
          await sleep(1500);
        }
      }

      if (browserWs || debugPort) {
        const { cookies, runtimeFp } = await captureCdpFingerprintAndCookies(browserWs, debugPort);
        if (cookies && cookies.length > 0) {
          item.cookie = JSON.stringify(cookies);
        }
        if (runtimeFp) {
          const osInfo = inferOsFromUa(runtimeFp.userAgent || '', runtimeFp.os || '');
          const rawRes = normalizeResolution(runtimeFp.resolution);
          // Headless Chromium reports synthetic 800x600 screen; ignore it so FingerBox keeps normal desktop resolution
          const res = usedHeadless && rawRes === '800x600' ? '' : rawRes;
          const cleanUa = String(runtimeFp.userAgent || '').replace(/HeadlessChrome\//g, 'Chrome/');
          const alignedKernel = alignImportedKernel('', '', cleanUa);
          item.fingerprint = {
            ...item.fingerprint,
            ostype: osInfo.ostype,
            osName: osInfo.osName,
            os: runtimeFp.os || osInfo.os,
            coreVersion: alignedKernel.coreVersion || item.fingerprint.coreVersion,
            brandVersion: alignedKernel.brandVersion || item.fingerprint.brandVersion,
            userAgent: alignedKernel.userAgent || item.fingerprint.userAgent,
            resolution: res || item.fingerprint.resolution,
            resolutionType: res ? '1' : item.fingerprint.resolutionType,
            devicePixelRatio: Number(runtimeFp.devicePixelRatio) || item.fingerprint.devicePixelRatio,
            colorDepth: runtimeFp.colorDepth || item.fingerprint.colorDepth,
            hardwareConcurrency: runtimeFp.hardwareConcurrency || item.fingerprint.hardwareConcurrency,
            deviceMemory: runtimeFp.deviceMemory || item.fingerprint.deviceMemory,
            timeZone: runtimeFp.timeZone || item.fingerprint.timeZone,
            isIpCreateTimeZone: !runtimeFp.timeZone,
            languages: runtimeFp.languages || item.fingerprint.languages,
            isIpCreateLanguage: !runtimeFp.languages,
            webglMetaMode: runtimeFp.webglVendor || runtimeFp.webglRenderer ? '1' : '0',
            webglVendor: runtimeFp.webglVendor || item.fingerprint.webglVendor,
            webglRenderer: runtimeFp.webglRenderer || item.fingerprint.webglRenderer,
            doNotTrack: runtimeFp.doNotTrack || item.fingerprint.doNotTrack,
          };
        }
      }
      // Also preserve YunLogin's plain-JSON google.services.signin_scoped_device_id when available locally
      if (provider === 'yunlogin' && sid) {
        try {
          const yunPref = path.join('C:\\.YunLogin\\User Data', `Shop-${sid}`, 'Default', 'Preferences');
          if (fs.existsSync(yunPref)) {
            const prefObj = JSON.parse(fs.readFileSync(yunPref, 'utf8'));
            const devId = prefObj?.google?.services?.signin_scoped_device_id;
            if (devId && typeof devId === 'string') {
              item.fingerprint.deviceId = devId;
            }
          }
        } catch {}
      }
    } catch {
      // Keep original metadata if capture fails for one window
    } finally {
      if (openedTemporarily) {
        try {
          if (provider === 'yunlogin') {
            await sleep(1050);
            await httpJsonRequest(`${baseUrl}/api/v2/browser/stop?account_id=${encodeURIComponent(sid)}`, 'GET', undefined, {}, 8000);
          } else if (provider === 'bitbrowser') {
            const headers = apiKey ? { 'x-api-key': apiKey } : {};
            await httpJsonRequest(`${baseUrl}/browser/close`, 'POST', { id: sid }, headers, 8000);
          } else if (provider === 'adspower') {
            await httpJsonRequest(`${baseUrl}/api/v1/browser/stop?user_id=${encodeURIComponent(sid)}`, 'GET', undefined, {}, 8000);
          }
        } catch {}
      }
    }
    updated.push(item);
  }
  return updated;
}

module.exports = {
  detectExternalBrowsers,
  fetchExternalLocalApi,
  deepCaptureExternalProfiles,
  normalizeGenericItem,
  normalizeBitBrowserItem,
  normalizeAdsPowerItem,
  normalizeDolphinItem,
};
