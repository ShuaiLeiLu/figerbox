/**
 * Host-side Chromium 148 Lifecycle & Proxy Auth Bridge Controller.
 *
 * Architecture split (1:1 BitBrowser model):
 * - Docker Rust Backend (http://127.0.0.1:54345):
 *   SQLite persistence, Groups/Proxies/Profiles CRUD, Fingerprint randomizer,
 *   C++ CLI arg & Preferences builder (/browser/build-args), Proxy GeoIP checks (/checkagent),
 *   Window bounds persistence, Dashboard stats, and SSE real-time push (/sse).
 * - Electron Desktop Client (this module, Windows host):
 *   ONLY performs OS/GUI operations that require the Windows desktop:
 *   local fingerprint-chromium 148 kernel spawn, local BrowserCache/<id>,
 *   loopback proxy auth bridge (HTTP Basic / SOCKS5 RFC 1929 / SSH -D),
 *   CDP window tiling/bounds/geolocation/close, and Win32 bring-to-front.
 */

const fs = require('fs');
const path = require('path');
const os = require('os');
const net = require('net');
const tls = require('tls');
const http = require('http');
const https = require('https');
const crypto = require('crypto');
const { pipeline } = require('stream/promises');
const { pathToFileURL } = require('url');
const { spawn } = require('child_process');
let screen = null;
let electronNet = null;
try {
  const electron = require('electron');
  screen = electron.screen || null;
  electronNet = electron.net || null;
} catch {
  // Pure Node test fallback
}
const { writeWorkbenchPage } = require('./workbench-page.cjs');

// Official Windows x64 C++ fingerprint-chromium releases (adryfish/fingerprint-chromium)
const KERNEL_CATALOG = require('../config/kernel-catalog.json');

const KERNEL_CATALOG_MAP = new Map(KERNEL_CATALOG.map((k) => [k.major, k]));

// ==================== HTTP Helper to Docker Rust Backend ====================

const KEEP_ALIVE_HTTP_AGENT = new http.Agent({ keepAlive: true, keepAliveMsecs: 30000, maxSockets: 16 });
const KEEP_ALIVE_HTTPS_AGENT = new https.Agent({ keepAlive: true, keepAliveMsecs: 30000, maxSockets: 16 });

function backendRequest(baseUrl, endpoint, method = 'POST', body = undefined, timeoutMs = 20000, authToken = '') {
  return new Promise((resolve, reject) => {
    const cleanBase = String(baseUrl || '').replace(/\/+$/, '');
    const cleanPath = String(endpoint || '').replace(/^\/+/, '');
    const urlObj = new URL(`${cleanBase}/${cleanPath}`);
    const payload = method === 'POST' ? JSON.stringify(body ?? {}) : null;
    const isHttps = urlObj.protocol === 'https:';
    const lib = isHttps ? https : http;
    const headers = {};
    if (payload) {
      headers['Content-Type'] = 'application/json';
      headers['Content-Length'] = Buffer.byteLength(payload);
    }
    if (authToken) {
      headers['Authorization'] = `Bearer ${authToken}`;
    }
    const req = lib.request(
      {
        hostname: urlObj.hostname,
        port: urlObj.port || (isHttps ? 443 : 80),
        path: urlObj.pathname + urlObj.search,
        method,
        timeout: timeoutMs,
        agent: isHttps ? KEEP_ALIVE_HTTPS_AGENT : KEEP_ALIVE_HTTP_AGENT,
        headers,
      },
      (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('end', () => {
          try {
            const raw = Buffer.concat(chunks).toString('utf8');
            const parsed = JSON.parse(raw);
            if (!parsed.success) {
              reject(new Error(parsed.msg || `Backend error (${endpoint})`));
            } else {
              resolve(parsed.data);
            }
          } catch (e) {
            reject(new Error(`Invalid backend response (${endpoint}): ${e.message}`));
          }
        });
      }
    );
    req.on('error', (e) => reject(e));
    req.on('timeout', () => {
      req.destroy();
      reject(new Error(`Backend request timeout (${endpoint})`));
    });
    if (payload) req.write(payload);
    req.end();
  });
}

function httpGetJson(urlStr, timeoutMs = 3000) {
  return new Promise((resolve, reject) => {
    const req = http.get(urlStr, { timeout: timeoutMs }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        try {
          resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
        } catch (e) {
          reject(e);
        }
      });
    });
    req.on('error', reject);
    req.on('timeout', () => {
      req.destroy();
      reject(new Error('HTTP GET timeout'));
    });
  });
}

function pickFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

// ==================== Minimal Pure-Node RFC 6455 CDP Client ====================

function cdpSend(wsUrl, method, params = {}, timeoutMs = 6000) {
  return new Promise((resolve, reject) => {
    const u = new URL(wsUrl);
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
      try {
        socket.destroy();
      } catch {}
      if (err) reject(err);
      else resolve(val);
    };

    const timer = setTimeout(() => finish(new Error(`CDP timeout: ${method}`)), timeoutMs);

    const sendFrame = (text) => {
      const payload = Buffer.from(text, 'utf8');
      const mask = crypto.randomBytes(4);
      let header;
      if (payload.length < 126) {
        header = Buffer.alloc(2);
        header[0] = 0x81;
        header[1] = 0x80 | payload.length;
      } else if (payload.length < 65536) {
        header = Buffer.alloc(4);
        header[0] = 0x81;
        header[1] = 0x80 | 126;
        header.writeUInt16BE(payload.length, 2);
      } else {
        header = Buffer.alloc(10);
        header[0] = 0x81;
        header[1] = 0x80 | 127;
        header.writeBigUInt64BE(BigInt(payload.length), 2);
      }
      const masked = Buffer.alloc(payload.length);
      for (let i = 0; i < payload.length; i++) {
        masked[i] = payload[i] ^ mask[i & 3];
      }
      socket.write(Buffer.concat([header, mask, masked]));
    };

    socket.on('connect', () => {
      const reqStr =
        `GET ${u.pathname}${u.search} HTTP/1.1\r\n` +
        `Host: ${u.host}\r\n` +
        `Upgrade: websocket\r\n` +
        `Connection: Upgrade\r\n` +
        `Sec-WebSocket-Key: ${key}\r\n` +
        `Sec-WebSocket-Version: 13\r\n\r\n`;
      socket.write(reqStr);
    });

    socket.on('data', (chunk) => {
      buf = Buffer.concat([buf, chunk]);
      if (!upgraded) {
        const idx = buf.indexOf('\r\n\r\n');
        if (idx === -1) return;
        const head = buf.slice(0, idx).toString('utf8');
        if (!head.includes(' 101 ')) {
          return finish(new Error(`CDP WebSocket handshake failed: ${head.split('\r\n')[0]}`));
        }
        upgraded = true;
        buf = buf.slice(idx + 4);
        sendFrame(JSON.stringify({ id: reqId, method, params }));
      }

      while (buf.length >= 2) {
        const b0 = buf[0];
        const b1 = buf[1];
        const fin = (b0 & 0x80) !== 0;
        const opcode = b0 & 0x0f;
        const masked = (b1 & 0x80) !== 0;
        let len = b1 & 0x7f;
        let offset = 2;
        if (len === 126) {
          if (buf.length < 4) return;
          len = buf.readUInt16BE(2);
          offset = 4;
        } else if (len === 127) {
          if (buf.length < 10) return;
          len = Number(buf.readBigUInt64BE(2));
          offset = 10;
        }
        const maskLen = masked ? 4 : 0;
        if (buf.length < offset + maskLen + len) return;
        let payload = buf.slice(offset + maskLen, offset + maskLen + len);
        if (masked) {
          const m = buf.slice(offset, offset + 4);
          const unmasked = Buffer.alloc(len);
          for (let i = 0; i < len; i++) unmasked[i] = payload[i] ^ m[i & 3];
          payload = unmasked;
        }
        buf = buf.slice(offset + maskLen + len);

        if (opcode === 0x08) {
          return finish(new Error('CDP socket closed'));
        }
        if (opcode === 0x09) {
          // Pong
          socket.write(Buffer.from([0x8a, 0x80, 0, 0, 0, 0]));
          continue;
        }
        if (opcode === 0x01 || opcode === 0x00) {
          msgChunks.push(payload);
          if (fin) {
            const full = Buffer.concat(msgChunks).toString('utf8');
            msgChunks = [];
            try {
              const msg = JSON.parse(full);
              if (msg.id === reqId) {
                if (msg.error) {
                  return finish(new Error(msg.error.message || JSON.stringify(msg.error)));
                }
                return finish(null, msg.result || {});
              }
            } catch {
              // ignore non-matching frames
            }
          }
        }
      }
    });

    socket.on('error', (err) => finish(err));
    socket.on('close', () => {
      if (!settled) finish(new Error('CDP connection closed before reply'));
    });
  });
}

async function waitForCdp(debugPort, timeoutMs = 25000) {
  const deadline = Date.now() + timeoutMs;
  const httpEndpoint = `http://127.0.0.1:${debugPort}`;
  while (Date.now() < deadline) {
    try {
      const ver = await httpGetJson(`${httpEndpoint}/json/version`, 1500);
      if (ver && ver.webSocketDebuggerUrl) {
        const coreVersion = String(ver.Browser || '').match(/\/(\d+)/)?.[1];
        return { httpEndpoint, wsEndpoint: ver.webSocketDebuggerUrl, coreVersion };
      }
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 60));
  }
  throw new Error('等待 Chromium CDP 调试端口就绪超时');
}

async function cdpGetFirstPage(httpEndpoint) {
  const list = await httpGetJson(`${httpEndpoint}/json/list`, 2000);
  if (!Array.isArray(list)) return null;
  return list.find((t) => t.type === 'page' && t.webSocketDebuggerUrl) || list[0] || null;
}

async function cdpGetWindowId(wsEndpoint, httpEndpoint) {
  const page = await cdpGetFirstPage(httpEndpoint);
  if (!page || !page.id) throw new Error('未找到可用标签页');
  const res = await cdpSend(wsEndpoint, 'Browser.getWindowForTarget', { targetId: page.id });
  return res.windowId;
}

async function cdpGetWindowBounds(wsEndpoint, httpEndpoint) {
  const windowId = await cdpGetWindowId(wsEndpoint, httpEndpoint);
  const res = await cdpSend(wsEndpoint, 'Browser.getWindowBounds', { windowId });
  const b = res.bounds || {};
  return {
    left: Math.round(b.left ?? 0),
    top: Math.round(b.top ?? 0),
    width: Math.round(b.width ?? 1920),
    height: Math.round(b.height ?? 1080),
  };
}

async function cdpSetWindowBounds(wsEndpoint, httpEndpoint, left, top, width, height) {
  const windowId = await cdpGetWindowId(wsEndpoint, httpEndpoint);
  await cdpSend(wsEndpoint, 'Browser.setWindowBounds', {
    windowId,
    bounds: { windowState: 'normal' },
  }).catch(() => {});
  await cdpSend(wsEndpoint, 'Browser.setWindowBounds', {
    windowId,
    bounds: { left, top, width, height, windowState: 'normal' },
  });
}

async function cdpSetGeolocation(httpEndpoint, latitude, longitude, accuracy = 100) {
  const list = await httpGetJson(`${httpEndpoint}/json/list`, 2000).catch(() => []);
  if (!Array.isArray(list)) return;
  for (const t of list) {
    if (t.type === 'page' && t.webSocketDebuggerUrl) {
      await cdpSend(t.webSocketDebuggerUrl, 'Emulation.setGeolocationOverride', {
        latitude,
        longitude,
        accuracy,
      }).catch(() => {});
    }
  }
}

// ==================== Loopback Proxy Auth Bridge Pool ====================

class LocalProxyBridgePool {
  constructor() {
    this.entries = new Map(); // key -> { localPort, server, sshProc, refs: Set<string>, proxyUrl }
  }

  _key(cfg) {
    const raw = `${cfg.proxyType}|${cfg.host}|${cfg.port}|${cfg.username || ''}|${cfg.password || ''}`;
    return crypto.createHash('md5').update(raw).digest('hex');
  }

  async acquire(browserId, cfg) {
    const ptype = (cfg.proxyType || 'noproxy').toLowerCase();
    if (ptype === 'noproxy' || !cfg.host || !cfg.port) {
      return { proxyServer: null, bridgeKey: null };
    }

    const hasAuth = Boolean(cfg.username || cfg.password);
    // Zero-hop fast path for unauthenticated HTTP/HTTPS/SOCKS5 proxies (1:1 BitBrowser)
    if (!hasAuth && (ptype === 'http' || ptype === 'https' || ptype === 'socks5')) {
      const scheme = ptype === 'socks5' ? 'socks5' : 'http';
      return { proxyServer: `${scheme}://${cfg.host}:${cfg.port}`, bridgeKey: null };
    }

    const key = this._key(cfg);
    if (this.entries.has(key)) {
      const entry = this.entries.get(key);
      entry.refs.add(browserId);
      return { proxyServer: entry.proxyUrl, bridgeKey: key };
    }

    if (ptype === 'ssh') {
      const localPort = await pickFreePort();
      const target = cfg.username ? `${cfg.username}@${cfg.host}` : cfg.host;
      const sshProc = spawn(
        'ssh',
        [
          '-N',
          '-D',
          `127.0.0.1:${localPort}`,
          '-p',
          String(cfg.port),
          '-o',
          'StrictHostKeyChecking=no',
          '-o',
          'ExitOnForwardFailure=yes',
          target,
        ],
        { windowsHide: true, stdio: 'ignore' }
      );
      const entry = {
        localPort,
        server: null,
        sshProc,
        refs: new Set([browserId]),
        proxyUrl: `socks5://127.0.0.1:${localPort}`,
      };
      this.entries.set(key, entry);
      return { proxyServer: entry.proxyUrl, bridgeKey: key };
    }

    if (ptype === 'socks5') {
      const server = net.createServer((client) => {
        this._handleSocks5Bridge(client, cfg);
      });
      const localPort = await new Promise((resolve, reject) => {
        server.on('error', reject);
        server.listen(0, '127.0.0.1', () => resolve(server.address().port));
      });
      const entry = {
        localPort,
        server,
        sshProc: null,
        refs: new Set([browserId]),
        proxyUrl: `socks5://127.0.0.1:${localPort}`,
      };
      this.entries.set(key, entry);
      return { proxyServer: entry.proxyUrl, bridgeKey: key };
    }

    // Authenticated HTTP/HTTPS proxy bridge
    const authHeader = `Proxy-Authorization: Basic ${Buffer.from(
      `${cfg.username || ''}:${cfg.password || ''}`
    ).toString('base64')}\r\n`;
    const server = net.createServer((client) => {
      this._handleHttpAuthBridge(client, cfg, authHeader);
    });
    const localPort = await new Promise((resolve, reject) => {
      server.on('error', reject);
      server.listen(0, '127.0.0.1', () => resolve(server.address().port));
    });
    const entry = {
      localPort,
      server,
      sshProc: null,
      refs: new Set([browserId]),
      proxyUrl: `http://127.0.0.1:${localPort}`,
    };
    this.entries.set(key, entry);
    return { proxyServer: entry.proxyUrl, bridgeKey: key };
  }

  _handleHttpAuthBridge(client, cfg, authHeader) {
    let headBuf = Buffer.alloc(0);
    let upstream = null;

    const cleanup = () => {
      try { client.destroy(); } catch {}
      try { upstream && upstream.destroy(); } catch {}
    };

    client.on('error', cleanup);
    const onData = (chunk) => {
      headBuf = Buffer.concat([headBuf, chunk]);
      const idx = headBuf.indexOf('\r\n\r\n');
      if (idx === -1) {
        if (headBuf.length > 65536) cleanup();
        return;
      }
      client.removeListener('data', onData);

      const headerPart = headBuf.slice(0, idx).toString('latin1');
      const restPart = headBuf.slice(idx + 4);
      const firstLineEnd = headerPart.indexOf('\r\n');
      const firstLine = firstLineEnd === -1 ? headerPart : headerPart.slice(0, firstLineEnd);
      const isConnect = /^CONNECT\s+/i.test(firstLine);
      let otherHeaders = firstLineEnd === -1 ? '' : headerPart.slice(firstLineEnd + 2);
      if (!isConnect) {
        // Force Connection: close on plain HTTP proxy requests so keep-alive reuse never skips Proxy-Authorization injection
        otherHeaders = otherHeaders
          .split('\r\n')
          .filter((l) => !/^(proxy-connection|connection)\s*:/i.test(l))
          .join('\r\n');
        otherHeaders = otherHeaders
          ? `${otherHeaders}\r\nProxy-Connection: close\r\nConnection: close`
          : `Proxy-Connection: close\r\nConnection: close`;
      }
      const injected = otherHeaders
        ? `${firstLine}\r\n${authHeader}${otherHeaders}\r\n\r\n`
        : `${firstLine}\r\n${authHeader}\r\n`;

      upstream = net.connect(Number(cfg.port), cfg.host, () => {
        upstream.write(Buffer.from(injected, 'latin1'));
        if (restPart.length > 0) upstream.write(restPart);
        client.pipe(upstream);
        upstream.pipe(client);
      });
      upstream.on('error', cleanup);
    };
    client.on('data', onData);
  }

  _handleSocks5Bridge(client, cfg) {
    let stage = 'greeting';
    let buf = Buffer.alloc(0);
    let upstream = null;
    let upStage = 'greeting';
    let upBuf = Buffer.alloc(0);
    let pendingReq = null;

    const cleanup = () => {
      try { client.destroy(); } catch {}
      try { upstream && upstream.destroy(); } catch {}
    };
    client.on('error', cleanup);

    const onClientData = (chunk) => {
      if (stage === 'tunnel') return;
      buf = Buffer.concat([buf, chunk]);
      if (stage === 'greeting') {
        if (buf.length < 2) return;
        const nmethods = buf[1];
        if (buf.length < 2 + nmethods) return;
        buf = buf.slice(2 + nmethods);
        client.write(Buffer.from([0x05, 0x00]));
        stage = 'request';
      }
      if (stage === 'request') {
        if (buf.length < 4) return;
        const atyp = buf[3];
        let need = 4;
        if (atyp === 1) need += 4 + 2;
        else if (atyp === 3) {
          if (buf.length < 5) return;
          need += 1 + buf[4] + 2;
        } else if (atyp === 4) need += 16 + 2;
        else return cleanup();

        if (buf.length < need) return;
        pendingReq = buf.slice(0, need);
        const leftover = buf.slice(need);
        buf = Buffer.alloc(0);
        stage = 'connecting';
        client.removeListener('data', onClientData);

        upstream = net.connect(Number(cfg.port), cfg.host, () => {
          try { upstream.setNoDelay(true); client.setNoDelay(true); } catch {}
          upstream.write(Buffer.from([0x05, 0x02, 0x00, 0x02]));
        });
        upstream.on('error', cleanup);
        const onUpData = (uChunk) => {
          upBuf = Buffer.concat([upBuf, uChunk]);
          if (upStage === 'greeting') {
            if (upBuf.length < 2) return;
            const method = upBuf[1];
            upBuf = upBuf.slice(2);
            if (method === 0x02) {
              const u = Buffer.from(cfg.username || '', 'utf8');
              const p = Buffer.from(cfg.password || '', 'utf8');
              upstream.write(Buffer.concat([Buffer.from([0x01, u.length]), u, Buffer.from([p.length]), p]));
              upStage = 'auth';
            } else if (method === 0x00) {
              upstream.write(pendingReq);
              upStage = 'tunnel';
              stage = 'tunnel';
              upstream.removeListener('data', onUpData);
              if (upBuf.length > 0) client.write(upBuf);
              if (leftover.length > 0) upstream.write(leftover);
              client.pipe(upstream);
              upstream.pipe(client);
            } else {
              cleanup();
            }
          }
          if (upStage === 'auth') {
            if (upBuf.length < 2) return;
            if (upBuf[1] !== 0x00) return cleanup();
            upBuf = upBuf.slice(2);
            upstream.write(pendingReq);
            upStage = 'tunnel';
            stage = 'tunnel';
            upstream.removeListener('data', onUpData);
            if (upBuf.length > 0) client.write(upBuf);
            if (leftover.length > 0) upstream.write(leftover);
            client.pipe(upstream);
            upstream.pipe(client);
          }
        };
        upstream.on('data', onUpData);
      }
    };
    client.on('data', onClientData);
  }

  release(browserId, bridgeKey) {
    if (!bridgeKey || !this.entries.has(bridgeKey)) return;
    const entry = this.entries.get(bridgeKey);
    entry.refs.delete(browserId);
    if (entry.refs.size === 0) {
      try { entry.server && entry.server.close(); } catch {}
      try { entry.sshProc && entry.sshProc.kill(); } catch {}
      this.entries.delete(bridgeKey);
    }
  }

  shutdownAll() {
    for (const [, entry] of this.entries) {
      try { entry.server && entry.server.close(); } catch {}
      try { entry.sshProc && entry.sshProc.kill(); } catch {}
    }
    this.entries.clear();
  }
}

// ==================== Exact BitBrowser Grid Calculator ====================

function calcBitBrowserGrid(n) {
  if (n <= 1) return [1, 1];
  if (n === 2) return [2, 1];
  const table = new Map();
  for (let k = 2; k <= 32; k++) {
    table.set(k * k, [k, k]);
    table.set(k * (k - 1), [k, k - 1]);
    if (k >= 3) table.set(k * (k - 2), [k, k - 2]);
  }
  for (let m = n; m <= 1024; m++) {
    if (table.has(m)) return table.get(m);
  }
  const cols = Math.ceil(Math.sqrt(n));
  const rows = Math.ceil(n / cols);
  return [cols, rows];
}

// ==================== Host Browser Manager ====================

class HostBrowserManager {
  constructor(appRoot, userDataDir, backendUrl) {
    this.appRoot = appRoot;
    this.userDataDir = userDataDir;
    this.defaultCacheDir = path.join(userDataDir, 'BrowserCache');
    this.backendUrl = backendUrl;
    this.authToken = '';
    this.proxyPool = new LocalProxyBridgePool();
    this.running = new Map(); // id -> { id, seq, pid, debugPort, ws, http, proc, bridgeKey, profileMeta, cookieSyncTimer }
    this.opening = new Map();
    this.closing = new Map();
    this.pendingCloseReports = new Map();
    this.sessionGeneration = 0;
    this.stopRequestedIds = new Set();
    this._cookieExtractLocks = new Map(); // id -> Promise<string>
    this._cookieExtractEmptyMtime = new Map(); // id -> dbMtime when extracted cookie jar was empty
    this.syncState = {
      active: false,
      paused: false,
      masterId: '',
      followerIds: [],
      clickDelayMin: 0,
      clickDelayMax: 150,
      typingDelayMs: 60,
      masterWs: null,
      pollTimer: null,
      lastMasterUrl: '',
    };
    this.downloadState = {
      downloading: false,
      downloadingMajor: '',
      downloadPercent: 0,
      downloadMessage: '',
    };
    this.kernelDownloads = new Map(); // major -> { promise, percent, message }
    this.cachedKernelPath = '';
    this.geoCache = new Map(); // proxyKey -> { geo, ts }
    this.metaCache = {
      settings: null,
      settingsTs: 0,
      extCfg: null,
      extCfgTs: 0,
      proxiesPage: null,
      proxiesTs: 0,
    };
  }

  async _getCachedMeta(key, ttlMs, fetcher) {
    const now = Date.now();
    const tsKey = `${key}Ts`;
    if (this.metaCache[key] && now - this.metaCache[tsKey] < ttlMs) {
      return this.metaCache[key];
    }
    const generation = this.sessionGeneration;
    const val = await fetcher();
    if (generation === this.sessionGeneration && val !== null && val !== undefined) {
      this.metaCache[key] = val;
      this.metaCache[tsKey] = Date.now();
    }
    return val;
  }

  setAuthToken(token) {
    if ((token || '') !== this.authToken) {
      this.metaCache = {};
      this.sessionGeneration++;
      this.pendingCloseReports.clear();
    }
    this.authToken = token || '';
  }

  setBackendUrl(url) {
    if (url && typeof url === 'string') {
      const next = url.replace(/\/+$/, '');
      if (next !== this.backendUrl) {
        this.sessionGeneration++;
        this.pendingCloseReports.clear();
      }
      this.backendUrl = next;
    }
  }

  _api(endpoint, method = 'POST', body = undefined, timeoutMs = 20000) {
    return backendRequest(this.backendUrl, endpoint, method, body, timeoutMs, this.authToken);
  }

  // ---- Kernel Discovery & Multi-Version Download ----

  _getKernelCandidateRoots() {
    const roots = [];
    const userRoot = path.join(this.userDataDir, 'chrome-bin');
    const resRoot = process.resourcesPath ? path.join(process.resourcesPath, 'runtime', 'chrome-bin') : '';
    const appRoot = path.join(this.appRoot, 'runtime', 'chrome-bin');
    if (userRoot) roots.push({ dir: userRoot, source: 'downloaded' });
    if (resRoot && resRoot !== appRoot) roots.push({ dir: resRoot, source: 'bundled' });
    if (appRoot) roots.push({ dir: appRoot, source: 'bundled' });
    return roots;
  }

  _scanChromeInDir(dir, depth = 0) {
    if (depth > 4 || !dir || !fs.existsSync(dir)) return null;
    const isFile = (p) => {
      try { return fs.statSync(p).isFile(); } catch { return false; }
    };
    if (process.platform === 'win32') {
      const direct = path.join(dir, 'chrome.exe');
      if (isFile(direct)) return direct;
    } else if (process.platform === 'darwin') {
      const macCandidates = [
        path.join(dir, 'Chromium.app', 'Contents', 'MacOS', 'Chromium'),
        path.join(dir, 'Google Chrome.app', 'Contents', 'MacOS', 'Google Chrome'),
        path.join(dir, 'Contents', 'MacOS', 'Chromium'),
        path.join(dir, 'Contents', 'MacOS', 'Google Chrome'),
        path.join(dir, 'Chromium'),
        path.join(dir, 'chrome'),
      ];
      for (const c of macCandidates) {
        if (isFile(c)) return c;
      }
    } else {
      const linuxCandidates = [
        path.join(dir, 'chrome'),
        path.join(dir, 'chromium'),
        path.join(dir, 'chromium-browser'),
      ];
      for (const c of linuxCandidates) {
        if (isFile(c)) return c;
      }
    }
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return null;
    }
    entries.sort((a, b) => {
      if (a.name === '148') return -1;
      if (b.name === '148') return 1;
      return b.name.localeCompare(a.name, undefined, { numeric: true });
    });
    for (const e of entries) {
      if (e.isDirectory()) {
        // Avoid recursing deep into Frameworks/Resources inside macOS .app bundles
        if (process.platform === 'darwin' && (e.name === 'Frameworks' || e.name === 'Resources' || e.name === 'Versions')) {
          continue;
        }
        const found = this._scanChromeInDir(path.join(dir, e.name), depth + 1);
        if (found) return found;
      }
    }
    return null;
  }

  _listInstalledKernelsMap() {
    const installed = new Map(); // major -> { major, version, executablePath, source, rootDir }
    for (const root of this._getKernelCandidateRoots()) {
      if (!fs.existsSync(root.dir)) continue;
      let entries;
      try {
        entries = fs.readdirSync(root.dir, { withFileTypes: true });
      } catch {
        continue;
      }
      for (const e of entries) {
        if (!e.isDirectory()) continue;
        if (e.name.startsWith('.')) continue;
        const dirPath = path.join(root.dir, e.name);
        const exe = this._scanChromeInDir(dirPath);
        if (!exe) continue;
        const verFromPath = this._extractVersionFromPath(exe);
        const majorMatch = e.name.match(/^(\d{2,3})/) || verFromPath.match(/^(\d{2,3})/);
        if (!majorMatch) continue;
        const major = majorMatch[1];
        if (!installed.has(major)) {
          const cat = KERNEL_CATALOG_MAP.get(major);
          installed.set(major, {
            major,
            version: verFromPath && verFromPath.includes('.') ? verFromPath : cat?.version || major,
            executablePath: exe,
            source: root.source,
            rootDir: dirPath,
          });
        }
      }
    }
    return installed;
  }

  _findExactInstalledKernel(major) {
    const clean = String(major || '').trim().split('.')[0];
    if (!clean || !/^\d{2,3}$/.test(clean)) return null;
    const map = this._listInstalledKernelsMap();
    return map.get(clean) || null;
  }

  async findChromeExecutable(preloadedSettings = null, preferredCoreVersion = '') {
    const prefVer = String(preferredCoreVersion || '').trim().split('.')[0];
    // 1. Multi-kernel exact routing: always prefer the exact native binary if installed locally
    if (prefVer && /^\d{2,3}$/.test(prefVer)) {
      const exact = this._findExactInstalledKernel(prefVer);
      if (exact && exact.executablePath) return exact.executablePath;
    }
    if (this.cachedKernelPath && fs.existsSync(this.cachedKernelPath)) {
      return this.cachedKernelPath;
    }
    try {
      const cfg = preloadedSettings || (await this._api('/configs/all', 'GET'));
      if (cfg && cfg.kernelPath && fs.existsSync(cfg.kernelPath)) {
        this.cachedKernelPath = cfg.kernelPath;
        return cfg.kernelPath;
      }
    } catch {
      // ignore if backend not ready yet
    }
    const installed = this._listInstalledKernelsMap();
    if (installed.has('148')) {
      this.cachedKernelPath = installed.get('148').executablePath;
      return this.cachedKernelPath;
    }
    const sortedMajors = Array.from(installed.keys()).sort((a, b) => Number(b) - Number(a));
    if (sortedMajors.length > 0) {
      this.cachedKernelPath = installed.get(sortedMajors[0]).executablePath;
      return this.cachedKernelPath;
    }
    return null;
  }

  _extractVersionFromPath(exePath) {
    if (!exePath) return '';
    const m = exePath.match(/(\d{2,3}\.\d+\.\d+\.\d+)/);
    if (m) return m[1];
    const parts = String(exePath).split(/[\\/]/);
    for (let i = parts.length - 1; i >= 0; i--) {
      if (/^\d{2,3}$/.test(parts[i])) {
        const cat = KERNEL_CATALOG_MAP.get(parts[i]);
        return cat ? cat.version : parts[i];
      }
    }
    return '148';
  }

  async getKernelStatus() {
    const exe = await this.findChromeExecutable();
    const installed = this._listInstalledKernelsMap();
    const seen = new Set();
    const kernels = [];

    for (const item of KERNEL_CATALOG) {
      seen.add(item.major);
      const inst = installed.get(item.major);
      const activeDl = this.kernelDownloads.get(item.major);
      kernels.push({
        major: item.major,
        version: inst?.version || item.version,
        sizeMb: item.sizeMb,
        downloadable: true,
        installed: Boolean(inst),
        executablePath: inst?.executablePath || '',
        source: inst?.source || '',
        downloading: Boolean(activeDl),
        downloadPercent: activeDl ? activeDl.percent : 0,
        downloadMessage: activeDl ? activeDl.message : '',
      });
    }

    // Include any manually placed/custom installed kernel versions outside catalog (e.g. 147/141)
    for (const [major, inst] of installed.entries()) {
      if (seen.has(major)) continue;
      kernels.push({
        major,
        version: inst.version,
        sizeMb: 0,
        downloadable: false,
        installed: true,
        executablePath: inst.executablePath,
        source: inst.source,
        downloading: false,
        downloadPercent: 0,
        downloadMessage: '',
      });
    }
    kernels.sort((a, b) => Number(b.major) - Number(a.major));

    const installedVersions = kernels.filter((k) => k.installed).map((k) => k.major);
    return {
      ready: Boolean(exe),
      version: exe ? this._extractVersionFromPath(exe) : '',
      executablePath: exe || '',
      downloading: this.downloadState.downloading || this.kernelDownloads.size > 0,
      downloadingMajor: this.downloadState.downloadingMajor || '',
      downloadPercent: this.downloadState.downloadPercent,
      downloadMessage: this.downloadState.downloadMessage,
      installedCount: installedVersions.length,
      installedVersions,
      kernels,
    };
  }

  async setKernelPath(p) {
    if (!p || !fs.existsSync(p)) {
      throw new Error(`指定的内核文件不存在: ${p}`);
    }
    this.cachedKernelPath = p;
    await this._api('/configs/save', 'POST', { kernelPath: p });
    return this.getKernelStatus();
  }

  _downloadFileToPath(urlStr, destPath, onProgress) {
    const saveResponse = async (res) => {
      if (res.statusCode !== 200) {
        res.resume();
        throw new Error(`HTTP ${res.statusCode}`);
      }
      const total = Number(res.headers['content-length']) || 0;
      let received = 0;
      res.on('data', (chunk) => {
        received += chunk.length;
        if (onProgress) onProgress(received, total);
      });
      await pipeline(res, fs.createWriteStream(destPath));
      if (total && received !== total) throw new Error('内核下载中断，请重新下载');
      return { received, total };
    };
    // Prefer Electron net.request so Windows system proxy (Clash/V2Ray/WinINET) works automatically
    if (electronNet && typeof electronNet.request === 'function') {
      return new Promise((resolve, reject) => {
        const req = electronNet.request({ url: urlStr, redirect: 'follow' });
        req.setHeader('User-Agent', 'FingerBox/1.0.0');
        req.on('response', (res) => {
          saveResponse(res).then(resolve, reject);
        });
        req.on('error', reject);
        req.end();
      });
    }

    // Pure Node fallback with redirect following
    const doNodeGet = (u, redirects = 0) =>
      new Promise((resolve, reject) => {
        if (redirects > 10) return reject(new Error('下载重定向次数过多'));
        const lib = u.startsWith('http://') ? http : https;
        lib
          .get(u, { headers: { 'User-Agent': 'FingerBox/1.0.0' } }, (res) => {
            if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
              res.resume();
              return doNodeGet(new URL(res.headers.location, u).href, redirects + 1).then(resolve, reject);
            }
            saveResponse(res).then(resolve, reject);
          })
          .on('error', reject);
      });
    return doNodeGet(urlStr);
  }

  _resolveKernelDownloadSpec(entry) {
    const base = `https://github.com/adryfish/fingerprint-chromium/releases/download/${entry.version}`;
    if (process.platform === 'linux') {
      return {
        url: `${base}/ungoogled-chromium-${entry.version}-1-x86_64_linux.tar.xz`,
        ext: '.tar.xz',
      };
    }
    if (process.platform === 'darwin') {
      const macSupported = new Set(['148', '142', '139', '138', '136', '135', '134', '133', '132', '130', '129']);
      if (!macSupported.has(entry.major)) {
        throw new Error(`上游指纹内核仓库暂未发布 Chrome ${entry.major} 的 macOS 版本，请使用 Chrome 148 或 142`);
      }
      return {
        url: `${base}/ungoogled-chromium_${entry.version}-1.1_macos.dmg`,
        ext: '.dmg',
      };
    }
    return {
      url: entry.url,
      ext: '.zip',
    };
  }

  async _extractZipFast(archivePath, targetDir) {
    fs.mkdirSync(targetDir, { recursive: true });
    if (archivePath.endsWith('.tar.xz')) {
      await new Promise((resolve, reject) => {
        const proc = spawn('tar', ['-xJf', archivePath, '-C', targetDir], { stdio: 'ignore' });
        proc.on('error', reject);
        proc.on('exit', (code) => (code === 0 ? resolve() : reject(new Error(`tar -xJf exit=${code}`))));
      });
      return;
    }
    if (archivePath.endsWith('.dmg') && process.platform === 'darwin') {
      const mountPoint = path.join(os.tmpdir(), `fb_dmg_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`);
      fs.mkdirSync(mountPoint, { recursive: true });
      try {
        await new Promise((resolve, reject) => {
          const p = spawn('hdiutil', ['attach', archivePath, '-nobrowse', '-readonly', '-mountpoint', mountPoint], { stdio: 'ignore' });
          p.on('error', reject);
          p.on('exit', (c) => (c === 0 ? resolve() : reject(new Error(`hdiutil attach exit=${c}`))));
        });
        const appEntry = fs.readdirSync(mountPoint).find((n) => n.endsWith('.app'));
        if (!appEntry) throw new Error('DMG 中未找到 .app 浏览器包');
        await new Promise((resolve, reject) => {
          const p = spawn('ditto', [path.join(mountPoint, appEntry), path.join(targetDir, appEntry)], { stdio: 'ignore' });
          p.on('error', reject);
          p.on('exit', (c) => (c === 0 ? resolve() : reject(new Error(`ditto exit=${c}`))));
        });
      } finally {
        await new Promise((resolve) => {
          const p = spawn('hdiutil', ['detach', mountPoint, '-force'], { stdio: 'ignore' });
          p.on('exit', () => resolve());
          p.on('error', () => resolve());
        });
        try { fs.rmSync(mountPoint, { recursive: true, force: true }); } catch {}
      }
      return;
    }
    // Windows 10/11 built-in bsdtar extracts 180MB Chromium zip in ~3-5s (10x faster than PowerShell Expand-Archive)
    const tryTar = () =>
      new Promise((resolve, reject) => {
        const proc = spawn('tar', ['-xf', archivePath, '-C', targetDir], { windowsHide: true, stdio: 'ignore' });
        proc.on('error', reject);
        proc.on('exit', (code) => (code === 0 ? resolve() : reject(new Error(`tar exit=${code}`))));
      });
    try {
      await tryTar();
      return;
    } catch {
      if (process.platform !== 'win32') throw new Error('解压内核压缩包失败');
      // Fallback to PowerShell Expand-Archive
      await new Promise((resolve, reject) => {
        const ps = spawn(
          'powershell',
          [
            '-NoProfile',
            '-Command',
            `Expand-Archive -Path '${archivePath.replace(/'/g, "''")}' -DestinationPath '${targetDir.replace(/'/g, "''")}' -Force`,
          ],
          { windowsHide: true }
        );
        ps.on('exit', (code) => (code === 0 ? resolve() : reject(new Error(`解压失败 code=${code}`))));
        ps.on('error', reject);
      });
    }
  }

  async ensureKernelVersion(majorOrVersion = '148', onProgress = null) {
    const cleanMajor = String(majorOrVersion || '148').trim().split('.')[0];
    const existing = this._findExactInstalledKernel(cleanMajor);
    if (existing && existing.executablePath) {
      return existing.executablePath;
    }

    const entry = KERNEL_CATALOG_MAP.get(cleanMajor);
    if (!entry) {
      throw new Error(`指纹内核仓库暂未发布 Chrome ${cleanMajor} 的独立安装包`);
    }

    // Deduplicate concurrent downloads of the same major version
    const inflight = this.kernelDownloads.get(cleanMajor);
    if (inflight) {
      if (onProgress) inflight.listeners.add(onProgress);
      return inflight.promise;
    }

    const state = {
      percent: 1,
      message: `正在连接 GitHub 下载 Chrome ${entry.major} (${entry.version})...`,
      listeners: new Set(onProgress ? [onProgress] : []),
      promise: null,
    };

    const emitProgress = (percent, message) => {
      state.percent = percent;
      state.message = message;
      this.downloadState = {
        downloading: true,
        downloadingMajor: entry.major,
        downloadPercent: percent,
        downloadMessage: message,
      };
      for (const fn of state.listeners) {
        try { fn(percent, message); } catch {}
      }
    };

    const dlSpec = this._resolveKernelDownloadSpec(entry);
    const writableBase = path.join(this.userDataDir, 'chrome-bin');
    const targetDir = path.join(writableBase, entry.major);
    const stagingDir = path.join(writableBase, `.staging_${entry.major}_${Date.now()}`);
    const zipPath = path.join(writableBase, `fingerprint-chromium-${entry.major}${dlSpec.ext}`);
    fs.mkdirSync(writableBase, { recursive: true });
    emitProgress(1, state.message);

    state.promise = (async () => {
      try {
        let lastReportTs = 0;
        await this._downloadFileToPath(dlSpec.url, zipPath, (received, total) => {
          const now = Date.now();
          if (now - lastReportTs < 220 && received < total) return;
          lastReportTs = now;
          const denom = total > 0 ? total : entry.sizeMb * 1048576;
          const pct = Math.min(88, Math.max(2, Math.round((received / denom) * 88)));
          const msg = `正在下载 Chrome ${entry.major} 真实内核 (${(received / 1048576).toFixed(1)} MB / ${(denom / 1048576).toFixed(1)} MB)...`;
          emitProgress(pct, msg);
        });

        const expected = entry.sha256?.[process.platform];
        if (expected) {
          const hash = crypto.createHash('sha256');
          for await (const chunk of fs.createReadStream(zipPath)) hash.update(chunk);
          if (hash.digest('hex') !== expected) {
            throw new Error('内核安装包 SHA-256 校验失败，请重新下载');
          }
        }
        emitProgress(91, `正在解压 Chrome ${entry.major} 内核文件...`);
        await this._extractZipFast(zipPath, stagingDir);
        try { fs.unlinkSync(zipPath); } catch {}

        const stagedExe = this._scanChromeInDir(stagingDir);
        if (!stagedExe) {
          throw new Error(`解压后未找到 Chrome ${entry.major} 的 chrome.exe`);
        }

        if (fs.existsSync(targetDir)) {
          fs.rmSync(targetDir, { recursive: true, force: true });
        }
        fs.renameSync(stagingDir, targetDir);
        const finalExe = this._scanChromeInDir(targetDir);
        if (!finalExe) {
          throw new Error(`Chrome ${entry.major} 内核安装校验失败`);
        }

        emitProgress(100, `Chrome ${entry.major} 内核已就绪`);
        this.kernelDownloads.delete(cleanMajor);
        if (this.kernelDownloads.size === 0) {
          this.downloadState = {
            downloading: false,
            downloadingMajor: '',
            downloadPercent: 100,
            downloadMessage: `Chrome ${entry.major} 内核就绪`,
          };
        }
        return finalExe;
      } catch (err) {
        try { if (fs.existsSync(zipPath)) fs.unlinkSync(zipPath); } catch {}
        try { if (fs.existsSync(stagingDir)) fs.rmSync(stagingDir, { recursive: true, force: true }); } catch {}
        this.kernelDownloads.delete(cleanMajor);
        if (this.kernelDownloads.size === 0) {
          this.downloadState = {
            downloading: false,
            downloadingMajor: '',
            downloadPercent: 0,
            downloadMessage: `Chrome ${entry.major} 下载失败: ${err.message}`,
          };
        }
        throw err;
      }
    })();

    this.kernelDownloads.set(cleanMajor, state);
    return state.promise;
  }

  async startDownloadKernel(majorOrVersion = '148') {
    const cleanMajor = String(majorOrVersion || '148').trim().split('.')[0];
    if (!KERNEL_CATALOG_MAP.has(cleanMajor)) {
      throw new Error(`不支持自动下载 Chrome ${cleanMajor}，请选择官方指纹内核列表中的版本`);
    }
    this.ensureKernelVersion(cleanMajor).catch(() => {});
    return { started: true, major: cleanMajor };
  }

  async deleteKernelVersion(majorOrVersion) {
    const cleanMajor = String(majorOrVersion || '').trim().split('.')[0];
    if (!cleanMajor || !/^\d{2,3}$/.test(cleanMajor)) {
      throw new Error('无效的内核版本号');
    }
    const targetDir = path.join(this.userDataDir, 'chrome-bin', cleanMajor);
    if (!fs.existsSync(targetDir)) {
      throw new Error(`Chrome ${cleanMajor} 为内置内核或尚未下载，无法删除`);
    }
    // Prevent deleting a kernel currently in use by running windows
    for (const info of this.running.values()) {
      if (String(info.coreVersion || '').split('.')[0] === cleanMajor) {
        throw new Error(`窗口 #${info.seq} 正在使用 Chrome ${cleanMajor}，请先关闭该窗口后再删除`);
      }
    }
    fs.rmSync(targetDir, { recursive: true, force: true });
    if (this.cachedKernelPath && this.cachedKernelPath.startsWith(targetDir)) {
      this.cachedKernelPath = '';
    }
    return this.getKernelStatus();
  }

  // ---- Local Cache Directory ----

  async getCacheRoot(preloadedSettings = null) {
    try {
      const cfg = preloadedSettings || (await this._api('/configs/all', 'GET'));
      if (cfg && cfg.cacheDir && !cfg.cacheDir.startsWith('/')) {
        return cfg.cacheDir;
      }
    } catch {
      // fallback
    }
    return this.defaultCacheDir;
  }

  async clearCache(ids, exceptExtensions = false, openingId) {
    const cacheRoot = await this._cacheCleanupRoot();
    const selected = this._cacheCleanupTargets(cacheRoot, ids, exceptExtensions ? ['Default'] : [], !exceptExtensions, openingId);
    const cleared = [];
    const keepSet = new Set([
      'Extensions',
      'Preferences',
      'Secure Preferences',
      'Local Extension Settings',
      'Sync Extension Settings',
      'Managed Extension Settings',
    ]);

    for (const { id, dir } of selected) {
      if (!fs.existsSync(dir)) continue;
      if (!exceptExtensions) {
        fs.rmSync(dir, { recursive: true, force: true });
        fs.rmSync(path.join(this.userDataDir, 'LocalCookies', id + '.json'), { force: true });
      } else {
        for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
          if (e.name !== 'Default') {
            fs.rmSync(path.join(dir, e.name), { recursive: true, force: true });
          }
        }
        const defDir = path.join(dir, 'Default');
        if (fs.existsSync(defDir)) {
          for (const e of fs.readdirSync(defDir, { withFileTypes: true })) {
            if (!keepSet.has(e.name)) {
              fs.rmSync(path.join(defDir, e.name), { recursive: true, force: true });
            }
          }
        }
      }
      cleared.push(id);
    }
    return cleared;
  }

  async clearCookies(ids, openingId) {
    const cacheRoot = await this._cacheCleanupRoot();
    const selected = this._cacheCleanupTargets(cacheRoot, ids, ['Default', path.join('Default', 'Network')], true, openingId);
    const cleared = [];
    for (const { id, dir } of selected) {
      const defDir = path.join(dir, 'Default');
      const cookieTargets = [
        path.join(defDir, 'Network', 'Cookies'),
        path.join(defDir, 'Network', 'Cookies-journal'),
        path.join(defDir, 'Cookies'),
        path.join(defDir, 'Cookies-journal'),
        path.join(dir, '.fingerbox_cookie_hash'),
        path.join(this.userDataDir, 'LocalCookies', id + '.json'),
      ];
      for (const target of cookieTargets) {
        fs.rmSync(target, { force: true });
      }
      cleared.push(id);
    }
    return cleared;
  }

  async _cacheCleanupRoot() {
    const session = this.authToken;
    const server = this.backendUrl;
    const settings = await this._api('/configs/all', 'GET');
    if (!settings || typeof settings !== 'object') throw new Error('无法确认本机缓存目录');
    const root = await this.getCacheRoot(settings);
    if (session !== this.authToken || server !== this.backendUrl) throw new Error('会话已切换，缓存清理已停止');
    if (!path.isAbsolute(root)) throw new Error('缓存目录必须是绝对路径');
    return root;
  }

  _cacheCleanupTargets(root, ids, subdirectories, touchesSnapshots, openingId) {
    if (!Array.isArray(ids) || ids.some(id => typeof id !== 'string' || !id || /[^a-zA-Z0-9_-]/.test(id))) {
      throw new Error('无效的窗口 ID');
    }
    const checkDirectory = dir => {
      const stat = fs.lstatSync(dir, { throwIfNoEntry: false });
      if (stat && (!stat.isDirectory() || stat.isSymbolicLink())) throw new Error('窗口缓存目录无效');
    };
    checkDirectory(root);
    if (touchesSnapshots) checkDirectory(path.join(this.userDataDir, 'LocalCookies'));
    const selected = [];
    for (const id of new Set(ids)) {
      if (this.running.has(id) || this.closing.has(id) || (this.opening.has(id) && id !== openingId)) continue;
      const dir = path.join(root, id);
      checkDirectory(dir);
      for (const subdirectory of subdirectories) checkDirectory(path.join(dir, subdirectory));
      selected.push({ id, dir });
    }
    return selected;
  }

  clearAllLocalCache() {
    return this._clearInactiveCache(Infinity);
  }

  async autoCleanOldCache(days) {
    if (!Number.isSafeInteger(days) || days < 1) return { cleared: 0 };
    return this._clearInactiveCache(Date.now() - days * 86400000);
  }

  async _clearInactiveCache(cutoff) {
    const session = this.authToken;
    const server = this.backendUrl;
    const user = await this._api('/auth/me', 'GET');
    if (user?.userType !== 1 && !(Array.isArray(user?.permissions) && user.permissions.includes('browser:clear:cache'))) {
      throw new Error('当前账号没有清理窗口缓存的权限');
    }
    // A failed settings lookup must not redirect deletion to the default root.
    const root = await this._cacheCleanupRoot();
    const info = fs.lstatSync(root, { throwIfNoEntry: false });
    if (!info) return { cleared: 0 };
    if (!info.isDirectory() || info.isSymbolicLink()) throw new Error('缓存根目录无效');

    // The default root is also shared by accounts using the same OS login.
    const sharedFolder = path.relative(this.defaultCacheDir, root) !== '';
    const authorized = new Set();
    const seen = new Set();
    let expectedTotal;
    const pageSize = 100;
    for (let page = 0; ; page++) {
      const result = await this._api('/browser/list', 'POST', { page, pageSize, forCacheCleanup: true });
      if (!Array.isArray(result?.list) || !Number.isSafeInteger(result.totalNum) || result.totalNum < 0) {
        throw new Error('无法确认允许清理的窗口');
      }
      expectedTotal ??= result.totalNum;
      if (result.totalNum !== expectedTotal || result.list.length !== Math.min(pageSize, expectedTotal - seen.size)) {
        throw new Error('窗口清单不完整或已变更，请重新检测');
      }
      for (const profile of result.list) {
        if (!profile || typeof profile.id !== 'string' || !profile.id || seen.has(profile.id)) {
          throw new Error('窗口清单不完整或已变更，请重新检测');
        }
        seen.add(profile.id);
        if (profile.status === 0) authorized.add(profile.id);
      }
      if (seen.size === expectedTotal) break;
    }
    if (session !== this.authToken || server !== this.backendUrl) throw new Error('会话已切换，缓存清理已停止');
    const current = fs.lstatSync(root);
    if (!current.isDirectory() || current.dev !== info.dev || current.ino !== info.ino) {
      throw new Error('缓存目录已变更，请重试');
    }
    let cleared = 0;
    for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
      const id = entry.name;
      if (!entry.isDirectory() || this.running.has(id) || this.opening.has(id) || this.closing.has(id)) continue;
      const dir = path.join(root, id);
      if (!authorized.has(id)) continue;
      if (sharedFolder && (
          !fs.lstatSync(path.join(dir, 'Default'), { throwIfNoEntry: false })?.isDirectory() ||
          !fs.lstatSync(path.join(dir, 'Local State'), { throwIfNoEntry: false })?.isFile())) continue;
      const stat = fs.lstatSync(dir, { throwIfNoEntry: false });
      if (stat?.isDirectory() && stat.mtimeMs < cutoff) {
        fs.rmSync(dir, { recursive: true });
        cleared++;
      }
    }
    return { cleared };
  }

  _getLocalDeviceId(profileId, fp = {}) {
    const fromFp = String(fp.deviceId || fp.signinScopedDeviceId || '').trim();
    if (fromFp) return fromFp;
    if (!profileId) return '';
    try {
      const safeId = String(profileId).replace(/[^a-zA-Z0-9_-]/g, '');
      const f = path.join(this.userDataDir, 'LocalDeviceIds', `${safeId}.txt`);
      if (fs.existsSync(f)) return fs.readFileSync(f, 'utf8').trim();
    } catch {}
    return '';
  }

  _applyPreferencesPatch(userDataDir, patch, profile = null) {
    const defDir = path.join(userDataDir, 'Default');
    fs.mkdirSync(defDir, { recursive: true });
    const prefPath = path.join(defDir, 'Preferences');
    let prefs = {};
    if (fs.existsSync(prefPath)) {
      try {
        prefs = JSON.parse(fs.readFileSync(prefPath, 'utf8'));
      } catch {
        prefs = {};
      }
    }
    if (patch && typeof patch === 'object') {
      for (const [k, v] of Object.entries(patch)) {
        if (k === 'profile' && v && v.default_content_setting_values) {
          prefs.profile = prefs.profile || {};
          prefs.profile.default_content_setting_values = {
            ...(prefs.profile.default_content_setting_values || {}),
            ...v.default_content_setting_values,
          };
        } else {
          prefs[k] = v;
        }
      }
    }
    // Sync Google signin_scoped_device_id & native Do Not Track preference
    if (profile) {
      const fp = profile.browserFingerPrint || {};
      const deviceId = this._getLocalDeviceId(profile.id, fp);
      if (deviceId) {
        prefs.google = prefs.google || {};
        prefs.google.services = prefs.google.services || {};
        prefs.google.services.signin_scoped_device_id = deviceId;
      }
      if (fp.doNotTrack === '1') {
        prefs.enable_do_not_track = true;
      } else if (fp.doNotTrack === '2' || fp.doNotTrack === '0') {
        prefs.enable_do_not_track = false;
      }
    }
    fs.writeFileSync(prefPath, JSON.stringify(prefs, null, 2), 'utf8');
  }

  async _notifyOpening(id, msg, type = 'info') {
    await this._api('/browser/event/opening', 'POST', { id, msg, type }).catch(
      () => {}
    );
  }

  // ---- Browser Lifecycle ----

  _openResult({ id, seq, pid, ws, http, coreVersion, driver }) {
    return { id, seq, pid, ws, http, coreVersion, driver };
  }

  async openBrowser(id, extraArgs = []) {
    const closing = this.closing.get(id);
    if (closing) await closing;
    const opening = this.opening.get(id);
    if (opening) return opening;
    const running = this.running.get(id);
    if (running) return this._openResult(running);
    this.stopRequestedIds.delete(id);

    const task = this._openBrowser(id, extraArgs).finally(() => {
      this.opening.delete(id);
      this.stopRequestedIds.delete(id);
    });
    this.opening.set(id, task);
    return task;
  }

  async _openBrowser(id, extraArgs) {
    let bridgeKey;
    let child;
    let autoFillScript = '';
    try {
      this._notifyOpening(id, '正在准备环境配置...', 'info');

      // Phase 1: Single parallel batch for profile detail + short-TTL cached settings/extended/proxy pool
      const [profile, settings, extCfg, proxiesPage] = await Promise.all([
        this._api('/browser/detail', 'POST', { id }),
        this._getCachedMeta('settings', 30000, () => this._api('/configs/all', 'GET')),
        this._getCachedMeta('extCfg', 30000, () => this._api('/configs/extended', 'GET').catch(() => null)),
        this._getCachedMeta('proxiesPage', 15000, () =>
          this._api('/proxy/list', 'POST', { page: 0, pageSize: 500 }).catch(() => null)
        ),
      ]);

      // Performance guard (matching BitBrowser jc.check())
      if (settings && settings.perfGuardEnabled) {
        const usedPct = Math.round(((os.totalmem() - os.freemem()) / os.totalmem()) * 100);
        if (usedPct > (settings.maxMemPercent || 90)) {
          throw new Error(`内存使用率过高 (${usedPct}% > ${settings.maxMemPercent}%)，已阻止启动窗口 #${profile.seq}`);
        }
      }

      if (profile.clearCacheFilesBeforeLaunch) {
        await this.clearCache([id], true, id);
      }

      const cacheRoot = await this.getCacheRoot(settings);
      const userDataDir = path.join(cacheRoot, id);
      fs.mkdirSync(userDataDir, { recursive: true });

      const effectiveVer = this._resolveEffectiveCoreVersion(profile);
      // Guard against Chromium User Data major-version downgrade crashes:
      // Chromium SQLite/LevelDB schemas (History, Web Data, Cookies, Local State) cannot be downgraded
      // (e.g. launching a Chrome 148 cache directory with Chrome 144 causes an immediate blank-window crash).
      try {
        let highestCachedMajor = 0;
        const lastVerFile = path.join(userDataDir, 'Last Version');
        if (fs.existsSync(lastVerFile)) {
          const lv = fs.readFileSync(lastVerFile, 'utf8').trim();
          const m = lv.match(/^(\d{2,3})\./);
          if (m) highestCachedMajor = Math.max(highestCachedMajor, Number(m[1]));
        }
        const lastBrowserFile = path.join(userDataDir, 'Last Browser');
        if (fs.existsSync(lastBrowserFile)) {
          const lb = fs.readFileSync(lastBrowserFile, 'utf8').replace(/\0/g, '').trim();
          const lbVer = this._extractVersionFromPath(lb);
          const lbMajor = Number(String(lbVer || '').split('.')[0] || 0);
          if (lbMajor >= 100) highestCachedMajor = Math.max(highestCachedMajor, lbMajor);
        }
        const reqMajor = Number(effectiveVer.major || 0);
        if (highestCachedMajor >= 100 && reqMajor > 0 && reqMajor < highestCachedMajor) {
          const targetMajor = String(highestCachedMajor);
          const cat = KERNEL_CATALOG_MAP.get(targetMajor);
          effectiveVer.major = targetMajor;
          effectiveVer.full = cat?.version || `${targetMajor}.0.0.0`;
        }
      } catch {}

      let chromeExe = null;
      const exactInstalled = this._findExactInstalledKernel(effectiveVer.major);
      if (exactInstalled && exactInstalled.executablePath) {
        chromeExe = exactInstalled.executablePath;
      } else if (KERNEL_CATALOG_MAP.has(effectiveVer.major)) {
        // Real multi-kernel on-demand auto-download: never fake a downloadable kernel version!
        this._notifyOpening(id, `本地未安装 Chrome ${effectiveVer.major}，正在自动下载真实内核...`, 'info');
        chromeExe = await this.ensureKernelVersion(effectiveVer.major, (_pct, msg) => {
          this._notifyOpening(id, msg, 'info');
        });
      } else {
        chromeExe = await this.findChromeExecutable(settings, effectiveVer.major);
      }
      if (!chromeExe) {
        throw new Error('未找到指纹 Chromium 内核，请先点击顶部【内核状态】下载或指定 chrome.exe 路径');
      }
      const realBinaryVer = this._extractVersionFromPath(chromeExe);
      const realBinaryMajor = String(realBinaryVer || '').split('.')[0];
      if (realBinaryMajor && /^\d{2,3}$/.test(realBinaryMajor)) {
        if (realBinaryMajor === effectiveVer.major) {
          if (realBinaryVer.includes('.')) {
            effectiveVer.full = realBinaryVer;
          }
        } else {
          // Never spoof an unavailable Chrome major (e.g. 147/141) on top of a different real binary:
          // align effectiveVer to the actual binary so C++ fingerprint flags, UA, Sec-CH-UA and TLS/V8 stay 100% native.
          const realCat = KERNEL_CATALOG_MAP.get(realBinaryMajor);
          effectiveVer.major = realBinaryMajor;
          effectiveVer.full = realBinaryVer.includes('.')
            ? realBinaryVer
            : realCat?.version || `${realBinaryMajor}.0.0.0`;
        }
      }

      // Resolve proxy config (either direct on profile or bound proxy pool)
      let proxyCfg = {
        proxyType: profile.proxyType || 'noproxy',
        host: profile.host || '',
        port: profile.port || 0,
        username: profile.proxyUserName || '',
        password: profile.proxyPassword || '',
      };
      let poolProxy = null;

      if (profile.proxyMethod === 3 && profile.proxyId) {
        poolProxy = proxiesPage?.list?.find((p) => p.id === profile.proxyId) || null;
        if (poolProxy) {
          proxyCfg = {
            proxyType: poolProxy.proxyType,
            host: poolProxy.host,
            port: poolProxy.port,
            username: poolProxy.proxyUserName,
            password: poolProxy.proxyPassword,
          };
        }
      }

      if (this.stopRequestedIds.has(id)) {
        throw new Error('已取消打开');
      }

      // Phase 2: Fast GeoIP resolution (0ms cache/pool hit when IP-change guards are off; parallel 3-node race when live check is needed)
      let geoResult = null;
      const hasProxy = proxyCfg.proxyType && proxyCfg.proxyType !== 'noproxy' && proxyCfg.host && proxyCfg.port > 0;
      if (hasProxy) {
        const geoKey = `${proxyCfg.proxyType}|${proxyCfg.host}|${proxyCfg.port}|${proxyCfg.username}`;
        const strictLiveCheck = Boolean(profile.stopWhileIpChange || profile.stopWhileCountryChange);
        const cached = this.geoCache.get(geoKey);
        const cacheFresh = cached && Date.now() - cached.ts < 10 * 60 * 1000;

        if (!strictLiveCheck && cacheFresh) {
          geoResult = cached.geo;
        } else if (!strictLiveCheck && poolProxy && poolProxy.lastIp && poolProxy.countryCode) {
          geoResult = {
            ip: poolProxy.lastIp,
            countryName: poolProxy.countryName || poolProxy.countryCode,
            countryCode: poolProxy.countryCode,
            city: poolProxy.city || '',
            timeZone: poolProxy.timeZone || 'America/Los_Angeles',
            latitude: Number(poolProxy.latitude || 0),
            longitude: Number(poolProxy.longitude || 0),
            languages: poolProxy.languages || this._countryToLang(poolProxy.countryCode),
            latencyMs: Number(poolProxy.latencyMs || 0),
          };
          this.geoCache.set(geoKey, { geo: geoResult, ts: Date.now() });
          // Refresh GeoIP silently in the background without delaying window launch
          this.checkProxyHost({
            proxyType: proxyCfg.proxyType,
            host: proxyCfg.host,
            port: proxyCfg.port,
            proxyUserName: proxyCfg.username,
            proxyPassword: proxyCfg.password,
          })
            .then((fresh) => {
              if (fresh && fresh.ip) {
                this._api('/browser/event/last-ip', 'POST', {
                  id,
                  ip: fresh.ip,
                  countryName: fresh.countryName || '',
                  countryCode: fresh.countryCode || '',
                }).catch(() => {});
              }
            })
            .catch(() => {});
        } else {
          this._notifyOpening(id, '正在检测代理连通性与 IP 归属地...', 'info');
          try {
            geoResult = await this.checkProxyHost({
              proxyType: proxyCfg.proxyType,
              host: proxyCfg.host,
              port: proxyCfg.port,
              proxyUserName: proxyCfg.username,
              proxyPassword: proxyCfg.password,
            });
            if (profile.stopWhileIpChange && profile.lastIp && geoResult.ip && profile.lastIp !== geoResult.ip) {
              throw new Error(`IP 已发生变化 (${profile.lastIp} -> ${geoResult.ip})，已按配置禁止打开`);
            }
            if (
              profile.stopWhileCountryChange &&
              profile.lastCountryCode &&
              geoResult.countryCode &&
              profile.lastCountryCode !== geoResult.countryCode
            ) {
              throw new Error(
                `国家/地区已发生变化 (${profile.lastCountryCode} -> ${geoResult.countryCode})，已按配置禁止打开`
              );
            }
            this._api('/browser/event/last-ip', 'POST', {
              id,
              ip: geoResult.ip || '',
              countryName: geoResult.countryName || '',
              countryCode: geoResult.countryCode || '',
            }).catch(() => {});
          } catch (err) {
            if (profile.stopWhileNetError || String(err.message).includes('禁止打开')) {
              throw err;
            }
          }
        }
      }

      if (this.stopRequestedIds.has(id)) {
        throw new Error('已取消打开');
      }

      // Phase 3: Acquire local proxy bridge + debug port (local <2ms), then run build-args & extension sync in parallel!
      this._notifyOpening(id, '正在生成 C++ 引擎级指纹参数...', 'info');
      const [proxyBridge, debugPort] = await Promise.all([
        this.proxyPool.acquire(id, proxyCfg),
        pickFreePort(),
      ]);
      bridgeKey = proxyBridge.bridgeKey;

      const [buildRes, extResult] = await Promise.all([
        this._api('/browser/build-args', 'POST', {
          id,
          userDataDir,
          debugPort,
          proxyServer: proxyBridge.proxyServer,
          geo: geoResult,
          extraArgs,
        }),
        this._prepareExtensionsForProfile(profile).catch(() => ({ paths: [], pinIds: [], unpinIds: [] })),
      ]);

      // 1:1 BitBrowser: Merge team extensions + AutoFill helper + global bookmarks
      try {
        const extPaths = [...(extResult.paths || [])];

        // Pre-launch cookie / history cleanup policies
        const fpObj = profile.browserFingerPrint || {};
        if (fpObj.clearCookiesBeforeLaunch) {
          await this.clearCookies([id], id).catch(() => {});
        }
        if (fpObj.clearHistoriesBeforeLaunch) {
          const histFile = path.join(userDataDir, 'Default', 'History');
          try { if (fs.existsSync(histFile)) fs.rmSync(histFile, { force: true }); } catch {}
        }

        // Built-in AutoFill Helper runs as an MV3 extension in Chrome's ISOLATED world (1:1 YunLogin Env/content.js),
        // keeping the page MAIN world 100% untouched (zero CDP addScriptToEvaluateOnNewDocument / prototype tampering).
        const autoFillExtDir = this._prepareAutoFillExtension(profile, extCfg?.autoFillCredentials || []);
        if (autoFillExtDir) {
          extPaths.push(autoFillExtDir);
        }
        autoFillScript = '';

        // Global Chrome Bookmarks injection (merge or replace)
        if (extCfg && Array.isArray(extCfg.bookmarks) && extCfg.bookmarks.length > 0) {
          this._injectBookmarks(userDataDir, extCfg.bookmarks, extCfg.bookmarksMode || 'merge');
        }

        if (extPaths.length > 0) {
          const argsArr = buildRes.args || [];
          const existIdx = argsArr.findIndex((a) => String(a).trim().startsWith('--load-extension='));
          let merged = extPaths.join(',');
          if (existIdx >= 0) {
            const existing = String(argsArr[existIdx]).replace('--load-extension=', '').trim();
            argsArr.splice(existIdx, 1);
            if (existing) merged = `${merged},${existing}`;
          }
          argsArr.push(`--load-extension=${merged}`);
          buildRes.args = argsArr;
        }
        if ((extResult.pinIds || []).length > 0 || (extResult.unpinIds || []).length > 0) {
          buildRes.preferencesPatch = buildRes.preferencesPatch || {};
          buildRes.preferencesPatch.extensions = buildRes.preferencesPatch.extensions || {};
          if (extResult.pinIds.length > 0) {
            buildRes.preferencesPatch.extensions.pinned_extensions = extResult.pinIds;
          }
        }
      } catch {
        // Non-fatal if extension merge temporarily fails
      }

      this._applyPreferencesPatch(userDataDir, buildRes.preferencesPatch, profile);

      // Determine native C++ capability alignment to minimize JS hook surface (1:1 BitBrowser stealth)
      const isNativeKernelMatch = realBinaryMajor === effectiveVer.major;
      const fpObjForFlags = profile.browserFingerPrint || {};
      const resMatchForFlags = String(fpObjForFlags.resolution || '').match(/(\d{3,4})\s*[xX×*]\s*(\d{3,4})/);
      const nativeScreenW = resMatchForFlags ? Number(resMatchForFlags[1]) : 0;
      const nativeScreenH = resMatchForFlags ? Number(resMatchForFlags[2]) : 0;
      const hasNativeScreen = nativeScreenW >= 320 && nativeScreenH >= 240;
      const isMobileProfile =
        String(fpObjForFlags.ostype || '').toLowerCase() === 'android' ||
        String(fpObjForFlags.ostype || '').toLowerCase() === 'ios';

      // Build aligned UA / Client-Hints.
      // On matched native C++ fingerprint-chromium kernels (e.g. Chrome 148/144/150/142), ALL fingerprinting
      // (Canvas, WebGL/GPU params, Audio, Font, ClientRects, Screen, DPR, CPU, DeviceMemory, UA, Sec-CH-UA,
      // Timezone, Language, WebRTC) is handled natively in C++ with ZERO MAIN-world JS prototype injection
      // (matching YunLogin's zero-JS-pollution architecture so Google BotGuard sees a completely clean Chromium).
      const uaOverride = this._buildUserAgentOverride(profile, effectiveVer);
      const fpRuntimeOpts = {
        isNativeKernelMatch,
        hasNativeScreen,
        exitIp: (geoResult && geoResult.ip) || profile.lastIp || '',
      };
      const fingerprintScript = isNativeKernelMatch
        ? ''
        : this._buildFingerprintSpoofScript(profile, uaOverride, fpRuntimeOpts);
      const workerFingerprintScript = isNativeKernelMatch
        ? ''
        : this._buildWorkerFingerprintSpoofScript(profile, uaOverride, fpRuntimeOpts);

      // Generate FingerBox Startup Security Workbench Page (IP / Proxy / Account / 2FA / Live Fingerprint)
      const localCookieRaw = this.getLocalProfileCookie(id) || (profile.cookie ? String(profile.cookie).trim() : '');
      const localCookieCount = localCookieRaw ? this._parseCookiesForCdp(localCookieRaw, profile.url || profile.platform || '').length : 0;
      const workbenchPath = writeWorkbenchPage(this.userDataDir, profile, {
        geoResult,
        proxyCfg,
        coreVersion: realBinaryMajor || effectiveVer.major || '148',
        localCookieCount,
      });
      const workbenchUrl = pathToFileURL(workbenchPath).href;

      // Align CLI flags with profile's exact Chrome version, native C++ screen/DPR, TLS & UA
      // Strip --disable-blink-features=AutomationControlled & --disable-infobars so Chrome never shows
      // the unsupported-flag warning bar (we don't pass --enable-automation, so navigator.webdriver is already false!)
      // Also strip legacy <-loopback> from --proxy-bypass-list (which forced localhost OAuth callbacks into remote proxies!)
      // while preserving any custom bypass domains configured in System Settings.
      const customBypassRules = [];
      let flagArgs = (buildRes.args || []).filter((a) => {
        const s = String(a).trim();
        if (!s.startsWith('--')) return false;
        if (s === '--disable-blink-features=AutomationControlled' || s === '--disable-infobars') return false;
        if (s.startsWith('--proxy-bypass-list=')) {
          const rawRules = s.slice('--proxy-bypass-list='.length).split(/[;,\s]+/);
          for (const rule of rawRules) {
            const trimmed = rule.trim();
            if (!trimmed || trimmed.toLowerCase() === '<-loopback>') continue;
            if (!customBypassRules.includes(trimmed)) customBypassRules.push(trimmed);
          }
          return false;
        }
        return true;
      });
      if (flagArgs.some((a) => String(a).startsWith('--proxy-server='))) {
        const mergedBypass = ['localhost', '127.0.0.1', '[::1]', '*.localhost'];
        for (const r of customBypassRules) {
          if (!mergedBypass.includes(r)) mergedBypass.push(r);
        }
        flagArgs.push(`--proxy-bypass-list=${mergedBypass.join(';')}`);
      }
      if (effectiveVer.full) {
        flagArgs = flagArgs.filter((a) => !String(a).startsWith('--fingerprint-brand-version='));
        flagArgs.push(`--fingerprint-brand-version=${effectiveVer.full}`);
      }
      if (hasNativeScreen) {
        flagArgs = flagArgs.filter(
          (a) =>
            !String(a).startsWith('--fingerprint-screen-width=') &&
            !String(a).startsWith('--fingerprint-screen-height=')
        );
        flagArgs.push(`--fingerprint-screen-width=${nativeScreenW}`);
        flagArgs.push(`--fingerprint-screen-height=${nativeScreenH}`);
      }
      const dprNum = Number(fpObjForFlags.devicePixelRatio || 0);
      if (Number.isFinite(dprNum) && dprNum > 0) {
        flagArgs = flagArgs.filter((a) => !String(a).startsWith('--fingerprint-device-scale-factor='));
        flagArgs.push(`--fingerprint-device-scale-factor=${dprNum}`);
      }
      // Strip ;q=0.x weights from --accept-lang= so Chromium's navigator.languages is ["en-US","en"] instead of ["en-US","en;q=0.9"]
      flagArgs = flagArgs.map((a) => {
        const s = String(a);
        if (!s.startsWith('--accept-lang=')) return a;
        const cleaned = s
          .slice('--accept-lang='.length)
          .split(',')
          .map((part) => part.split(';')[0].trim())
          .filter(Boolean)
          .join(',');
        return cleaned ? `--accept-lang=${cleaned}` : a;
      });
      // Only pass --user-agent= when running a non-native fallback kernel or a mobile/custom non-standard UA;
      // on native C++ fingerprint-chromium desktop kernels, --fingerprint-platform + --fingerprint-brand-version
      // natively synthesize coherent User-Agent + Sec-CH-UA headers without any --user-agent override artifacts.
      const isStandardDesktopChromeUa =
        /^Mozilla\/5\.0 \((?:Windows NT 10\.0; Win64; x64|Macintosh; Intel Mac OS X [^)]+|X11; Linux x86_64)\) AppleWebKit\/537\.36 \(KHTML, like Gecko\) Chrome\/\d{2,3}\.0\.0\.0 Safari\/537\.36$/.test(
          String(uaOverride?.userAgent || '').trim()
        );
      if (uaOverride && uaOverride.userAgent && (!isNativeKernelMatch || isMobileProfile || !isStandardDesktopChromeUa)) {
        flagArgs = flagArgs.filter((a) => !String(a).startsWith('--user-agent='));
        flagArgs.push(`--user-agent=${uaOverride.userAgent}`);
      } else {
        flagArgs = flagArgs.filter((a) => !String(a).startsWith('--user-agent='));
      }
      const sslBlacklist = String(fpObjForFlags.sslDisableFeatures || '')
        .split(/[\s,;]+/)
        .map((s) => s.trim())
        .filter((s) => /^0x[0-9a-fA-F]{4}$/.test(s))
        .join(',');
      if (sslBlacklist) {
        flagArgs = flagArgs.filter((a) => !String(a).startsWith('--cipher-suite-blacklist='));
        flagArgs.push(`--cipher-suite-blacklist=${sslBlacklist}`);
      }
      buildRes.args = [...flagArgs, workbenchUrl];

      this._notifyOpening(id, `正在启动 Chromium ${realBinaryMajor || effectiveVer.major || '148'} 窗口...`, 'info');
      if (this.stopRequestedIds.has(id)) throw new Error('已取消打开');
      child = spawn(chromeExe, buildRes.args, {
        detached: false,
        windowsHide: false,
        stdio: 'ignore',
      });

      const startupError = new Promise((_, reject) => child.once('error', reject));
      const endpoints = await Promise.race([waitForCdp(debugPort), startupError]);

      // Attach lightweight CDP Controller ONLY when actually needed (never pause targets or inject MAIN-world JS on native C++ kernels!)
      const autoFillWatcher = this._startBrowserCdpController(endpoints.wsEndpoint, {
        uaOverride: isNativeKernelMatch ? null : uaOverride,
        fingerprintScript,
        workerFingerprintScript,
        autoFillScript: '',
        geolocation: buildRes.geolocation || null,
        isMobile: isMobileProfile,
      });

      // Run geolocation override & inject-once cookie sync in parallel
      const postTasks = [];
      if (buildRes.geolocation) {
        postTasks.push(
          cdpSetGeolocation(
            endpoints.httpEndpoint,
            buildRes.geolocation.latitude,
            buildRes.geolocation.longitude,
            buildRes.geolocation.accuracy
          ).catch(() => {})
        );
      }

      // Inject local-only cookies into Chromium via CDP Storage.setCookies ONLY when
      // this profile cache has not yet received this exact cookie payload (e.g. first launch
      // after import, or after user pasted/restored updated cookies).
      // Never overwrite Chromium's live Cookies DB on subsequent launches, otherwise freshly
      // logged-in sessions and rotating tokens (e.g. Google DBSC / __Secure-1PSIDTS) get wiped!
      const effectiveCookie = localCookieRaw;
      if (effectiveCookie) {
        const cookieMarkerPath = path.join(userDataDir, '.fingerbox_cookie_hash');
        const nextHash = this._cookieHash(effectiveCookie);
        let prevHash = '';
        try {
          if (fs.existsSync(cookieMarkerPath)) {
            prevHash = fs.readFileSync(cookieMarkerPath, 'utf8').trim();
          }
        } catch {}
        if (prevHash !== nextHash) {
          postTasks.push(
            this._injectCookiesViaCdp(
              endpoints.wsEndpoint,
              endpoints.httpEndpoint,
              effectiveCookie,
              profile.url || profile.platform || ''
            )
              .then((injectRes) => {
                if (injectRes && injectRes.injected > 0) {
                  try {
                    fs.writeFileSync(cookieMarkerPath, nextHash, 'utf8');
                  } catch {}
                }
              })
              .catch(() => {})
          );
        }
      }
      if (postTasks.length > 0) {
        await Promise.all(postTasks);
      }

      if (this.stopRequestedIds.has(id)) {
        try { autoFillWatcher && autoFillWatcher.close(); } catch {}
        throw new Error('已取消打开');
      }
      if (child.exitCode !== null || child.signalCode !== null) {
        try { autoFillWatcher && autoFillWatcher.close(); } catch {}
        throw new Error('Chromium 已退出');
      }
      const driver = path.join(path.dirname(chromeExe), process.platform === 'win32' ? 'chromedriver.exe' : 'chromedriver');
      const info = {
        id,
        seq: profile.seq,
        pid: child.pid || 0,
        debugPort,
        ws: endpoints.wsEndpoint,
        http: endpoints.httpEndpoint,
        coreVersion: effectiveVer.major || endpoints.coreVersion || this._extractVersionFromPath(chromeExe).split('.')[0],
        driver: fs.existsSync(driver) ? driver : '',
        proc: child,
        bridgeKey,
        autoFillWatcher,
        profileMeta: {
          id,
          seq: profile.seq,
          name: profile.name || '',
          groupName: profile.groupName || '',
          url: profile.url || '',
          platform: profile.platform || '',
          extraUrls: profile.extraUrls || [],
        },
        cookieSyncTimer: null,
        lastCookieHash: '',
      };
      // Lightweight periodic CDP cookie snapshot while window is open (mirrors BitBrowser wp() sync)
      // so even closing Chromium directly via the OS X button preserves fresh HttpOnly cookies.
      info.cookieSyncTimer = setInterval(() => {
        if (this.running.get(id) !== info || this.closing.has(id)) return;
        this.captureRunningProfileCookies(id).catch(() => {});
      }, 15000);
      if (info.cookieSyncTimer.unref) info.cookieSyncTimer.unref();
      this.running.set(id, info);

      this.pendingCloseReports.delete(id);
      info.sessionGeneration = this.sessionGeneration;
      info.registered = this._api('/browser/event/opened', 'POST', this._openResult(info)).catch(() => {});
      child.once('exit', async () => {
        if (info.cookieSyncTimer) {
          clearInterval(info.cookieSyncTimer);
          info.cookieSyncTimer = null;
        }
        try { autoFillWatcher && autoFillWatcher.close(); } catch {}
        if (this.running.get(id) === info && !this.closing.has(id)) {
          this.running.delete(id);
          this.proxyPool.release(id, info.bridgeKey);
          await this._reportClosed(id, info, null).catch(() => {});
        }
      });
      // Do not block UI button transition on remote /browser/event/opened RTT; Chromium is already live!
      return this._openResult(info);
    } catch (err) {
      if (this.running.get(id)?.proc === child) this.running.delete(id);
      if (child && child.exitCode === null) child.kill();
      this.proxyPool.release(id, bridgeKey);
      await this._notifyOpening(id, String(err.message || err), 'error');
      throw err;
    }
  }

  async batchOpenBrowsers(ids) {
    const generation = this.sessionGeneration;
    let intervalMs = 1500;
    try {
      const cfg = await this._api('/configs/all', 'GET');
      if (cfg && cfg.batchOpenIntervalMs) intervalMs = Math.max(200, cfg.batchOpenIntervalMs);
    } catch {}

    (async () => {
      for (let i = 0; i < ids.length; i++) {
        if (i > 0) await new Promise((r) => setTimeout(r, intervalMs));
        if (generation !== this.sessionGeneration) return;
        this.openBrowser(ids[i]).catch(() => {});
      }
    })();
    return {};
  }

  stopOpeningBrowser(id) {
    if (this.opening.has(id)) this.stopRequestedIds.add(id);
    return {};
  }

  async closeBrowser(id) {
    const closing = this.closing.get(id);
    if (closing) return closing;
    const opening = this.opening.get(id);
    if (opening) this.stopOpeningBrowser(id);
    const task = (async () => {
      if (opening) await opening.catch(() => {});
      return this._closeBrowser(id);
    })().finally(() => this.closing.delete(id));
    this.closing.set(id, task);
    return task;
  }

  async _closeBrowser(id) {
    const info = this.running.get(id);
    if (!info) return this._sendPendingClose(id);

    if (info.cookieSyncTimer) {
      clearInterval(info.cookieSyncTimer);
      info.cookieSyncTimer = null;
    }

    // 1:1 BitBrowser close-time cookie snapshot (Tp/Ip): capture latest HttpOnly cookies via CDP
    // BEFORE closing Chromium so /browser/detail continues serving fresh cookies after close.
    await this.captureRunningProfileCookies(id).catch(() => {});

    let bounds = null;
    try {
      const b = await cdpGetWindowBounds(info.ws, info.http);
      bounds = { profileId: id, ...b };
    } catch {}

    await cdpSend(info.ws, 'Browser.close', {}).catch(() => {});

    const isRunning = () => info.proc.exitCode === null && info.proc.signalCode === null;
    const waitForExit = () => new Promise(resolve => {
      if (!isRunning()) return resolve(true);
      const onExit = () => { clearTimeout(timer); resolve(true); };
      const timer = setTimeout(() => {
        info.proc.removeListener('exit', onExit);
        resolve(!isRunning());
      }, 3000);
      info.proc.once('exit', onExit);
    });
    if (!await waitForExit()) {
      if (process.platform === 'win32') {
        await new Promise((resolve, reject) => {
          const killer = spawn('taskkill', ['/PID', String(info.pid), '/T', '/F'], {
            windowsHide: true,
            stdio: 'ignore',
          });
          killer.once('error', reject);
          killer.once('exit', (code) => {
            if (code === 0 || !isRunning()) resolve();
            else reject(new Error('无法关闭 Chromium 进程'));
          });
        });
      } else {
        info.proc.kill('SIGKILL');
      }
      if (!await waitForExit()) throw new Error('未确认窗口进程退出，请检查窗口后重试');
    }

    this.running.delete(id);
    this.proxyPool.release(id, info.bridgeKey);
    return this._reportClosed(id, info, bounds);
  }

  async _reportClosed(id, info, bounds) {
    if (info.sessionGeneration !== this.sessionGeneration) {
      throw new Error('本机窗口已关闭，会话已切换，请在原账号刷新窗口状态');
    }
    this.pendingCloseReports.set(id, {
      registered: info.registered, body: { id, seq: info.seq, pid: info.pid, bounds }, sending: null,
    });
    return this._sendPendingClose(id);
  }

  async _sendPendingClose(id) {
    const report = this.pendingCloseReports.get(id);
    if (!report) return {};
    if (!report.sending) {
      report.sending = (async () => {
        await report.registered;
        if (this.pendingCloseReports.get(id) !== report) throw new Error('本机窗口已关闭，会话已切换或窗口已重新打开');
        try {
          await this._api('/browser/event/closed', 'POST', report.body);
        } catch (error) {
          throw new Error('本机窗口已关闭，服务端状态未确认，可重试关闭。' + (error.message || error));
        }
        if (this.pendingCloseReports.get(id) === report) this.pendingCloseReports.delete(id);
        return {};
      })().finally(() => { report.sending = null; });
    }
    return report.sending;
  }

  async closeAllBrowsers() {
    const ids = new Set([...this.running.keys(), ...this.opening.keys(), ...this.pendingCloseReports.keys()]);
    for (const id of ids) {
      await this.closeBrowser(id);
    }
    this.proxyPool.shutdownAll();
    return {};
  }

  async bringToFront(id) {
    const info = this.running.get(id);
    if (!info) throw new Error('窗口未打开');
    try {
      const page = await cdpGetFirstPage(info.http);
      if (page && page.webSocketDebuggerUrl) {
        await cdpSend(page.webSocketDebuggerUrl, 'Page.bringToFront', {});
      }
    } catch {}
    if (process.platform === 'win32' && info.pid) {
      const psScript = `
        Add-Type @"
        using System;
        using System.Runtime.InteropServices;
        public class W32 {
          [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
          [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
        }
"@
        $p = Get-Process -Id ${info.pid} -ErrorAction SilentlyContinue
        if ($p -and $p.MainWindowHandle -ne 0) {
          [W32]::ShowWindow($p.MainWindowHandle, 9) | Out-Null
          [W32]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
        }
      `;
      spawn('powershell', ['-NoProfile', '-Command', psScript], { windowsHide: true, stdio: 'ignore' });
    }
    return true;
  }

  async arrangeFlexable(seqlist = [], orderBy = 'asc', ids) {
    let opened = Array.from(this.running.values());
    if (ids) {
      opened = opened.filter((b) => ids.includes(b.id));
    } else if (seqlist && seqlist.length > 0) {
      opened = opened.filter((b) => seqlist.includes(b.seq));
    }
    if (opened.length === 0) return { arranged: 0 };
    const [cols, rows] = calcBitBrowserGrid(opened.length);
    const wa = screen.getPrimaryDisplay().workArea;
    return this.arrangeCustom({
      type: 'box',
      startX: 0,
      startY: 0,
      width: Math.floor(wa.width / cols),
      height: Math.floor(wa.height / rows),
      col: cols,
      spaceX: 0,
      spaceY: 0,
      offsetX: 50,
      offsetY: 50,
      ids,
      seqlist,
      orderBy,
    });
  }

  async arrangeCustom(req) {
    let opened = Array.from(this.running.values());
    if (req.ids && req.ids.length > 0) {
      opened = opened.filter((b) => req.ids.includes(b.id));
    } else if (req.seqlist && req.seqlist.length > 0) {
      opened = opened.filter((b) => req.seqlist.includes(b.seq));
    }
    if (opened.length === 0) return { arranged: 0 };

    if ((req.orderBy || 'asc').toLowerCase() === 'desc') {
      opened.sort((a, b) => b.seq - a.seq);
    } else {
      opened.sort((a, b) => a.seq - b.seq);
    }

    const wa = screen.getPrimaryDisplay().workArea;
    const colLimit = Math.max(1, Number(req.col) || 3);
    const width = Math.max(300, Number(req.width) || 640);
    const height = Math.max(200, Number(req.height) || 480);

    let arranged = 0;
    for (let i = 0; i < opened.length; i++) {
      const b = opened[i];
      let left;
      let top;
      if (req.type === 'diagonal') {
        left = (req.startX || 0) + wa.x + i * (req.offsetX || 50);
        top = (req.startY || 0) + wa.y + i * (req.offsetY || 50);
      } else {
        const row = Math.floor(i / colLimit);
        const col = i % colLimit;
        left = (req.startX || 0) + wa.x + col * (width + (req.spaceX || 0));
        top = (req.startY || 0) + wa.y + row * (height + (req.spaceY || 0));
      }
      const applied = await cdpSetWindowBounds(b.ws, b.http, left, top, width, height)
        .then(() => true, () => false);
      if (applied) arranged++;
    }
    return { arranged };
  }

  // ==================== Extensions Engine (1:1 BitBrowser) ====================

  _getExtensionsRoot() {
    const dir = path.join(this.userDataDir, 'Extensions');
    fs.mkdirSync(dir, { recursive: true });
    return dir;
  }

  _resolveManifestLocalized(extDir, rawVal, defaultLocale) {
    if (!rawVal || typeof rawVal !== 'string') return '';
    const m = rawVal.match(/^__MSG_(.+)__$/);
    if (!m) return rawVal;
    const key = m[1];
    const locales = ['zh_CN', defaultLocale || 'en', 'en', 'en_US'].filter(Boolean);
    for (const loc of locales) {
      const fp = path.join(extDir, '_locales', loc, 'messages.json');
      if (fs.existsSync(fp)) {
        try {
          const msgs = JSON.parse(fs.readFileSync(fp, 'utf8'));
          const entry = msgs[key] || msgs[key.toLowerCase()];
          if (entry && entry.message) return String(entry.message);
        } catch {}
      }
    }
    return rawVal;
  }

  _readManifestMeta(extDir) {
    const manifestPath = path.join(extDir, 'manifest.json');
    if (!fs.existsSync(manifestPath)) {
      throw new Error('目录中不存在manifest.json文件，请重新选择');
    }
    const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
    const defLoc = manifest.default_locale || 'en';
    const name = this._resolveManifestLocalized(extDir, manifest.name || path.basename(extDir), defLoc);
    const version = String(manifest.version || '1.0.0');
    const description = this._resolveManifestLocalized(extDir, manifest.description || '', defLoc);
    let iconData = '';
    const icons = manifest.icons || {};
    const iconSizes = Object.keys(icons).map(Number).filter((n) => !Number.isNaN(n)).sort((a, b) => b - a);
    const chosen = iconSizes.find((s) => s <= 128) || iconSizes[0];
    if (chosen && icons[String(chosen)]) {
      const iconPath = path.join(extDir, icons[String(chosen)]);
      if (fs.existsSync(iconPath)) {
        try {
          const buf = fs.readFileSync(iconPath);
          if (buf.length <= 200 * 1024) {
            const ext = path.extname(iconPath).toLowerCase();
            const mime = ext === '.svg' ? 'image/svg+xml' : ext === '.jpg' || ext === '.jpeg' ? 'image/jpeg' : 'image/png';
            iconData = `data:${mime};base64,${buf.toString('base64')}`;
          }
        } catch {}
      }
    }
    return { name, version, description, iconData };
  }

  async _zipDirToBase64(dirPath) {
    const tmpZip = path.join(os.tmpdir(), `fb_ext_${Date.now()}_${Math.random().toString(36).slice(2, 8)}.zip`);
    try {
      await new Promise((resolve, reject) => {
        const ps = spawn(
          'powershell',
          [
            '-NoProfile',
            '-Command',
            `Compress-Archive -Path '${path.join(dirPath, '*').replace(/'/g, "''")}' -DestinationPath '${tmpZip.replace(/'/g, "''")}' -Force`,
          ],
          { windowsHide: true }
        );
        ps.on('exit', (c) => (c === 0 ? resolve() : reject(new Error(`压缩扩展失败 code=${c}`))));
        ps.on('error', reject);
      });
      const buf = fs.readFileSync(tmpZip);
      if (buf.length > 24 * 1024 * 1024) {
        return ''; // Too large for DB sync; fall back to localPath
      }
      return buf.toString('base64');
    } finally {
      try { if (fs.existsSync(tmpZip)) fs.unlinkSync(tmpZip); } catch {}
    }
  }

  async _extractZipBufferToDir(zipBuf, destDir) {
    const tmpZip = path.join(os.tmpdir(), `fb_unzip_${Date.now()}_${Math.random().toString(36).slice(2, 8)}.zip`);
    fs.writeFileSync(tmpZip, zipBuf);
    fs.mkdirSync(destDir, { recursive: true });
    try {
      await new Promise((resolve, reject) => {
        const ps = spawn(
          'powershell',
          [
            '-NoProfile',
            '-Command',
            `Expand-Archive -Path '${tmpZip.replace(/'/g, "''")}' -DestinationPath '${destDir.replace(/'/g, "''")}' -Force`,
          ],
          { windowsHide: true }
        );
        ps.on('exit', (c) => (c === 0 ? resolve() : reject(new Error(`解压扩展失败 code=${c}`))));
        ps.on('error', reject);
      });
    } finally {
      try { if (fs.existsSync(tmpZip)) fs.unlinkSync(tmpZip); } catch {}
    }
  }

  async inspectLocalExtensionDir(dirPath) {
    if (!dirPath || !fs.existsSync(dirPath)) {
      throw new Error('请选择有效的扩展目录文件夹');
    }
    const meta = this._readManifestMeta(dirPath);
    const packageBase64 = await this._zipDirToBase64(dirPath).catch(() => '');
    return {
      ...meta,
      sourceType: 'local',
      localPath: dirPath,
      chromeExtId: '',
      packageBase64,
    };
  }

  _stripCrxHeader(buf) {
    if (buf.length < 16 || buf.subarray(0, 4).toString('ascii') !== 'Cr24') {
      throw new Error('Invalid CRX header (not Cr24)');
    }
    const ver = buf.readUInt32LE(4);
    if (ver === 2) {
      const pubLen = buf.readUInt32LE(8);
      const sigLen = buf.readUInt32LE(12);
      return buf.subarray(16 + pubLen + sigLen);
    }
    if (ver === 3) {
      const hdrLen = buf.readUInt32LE(8);
      return buf.subarray(12 + hdrLen);
    }
    throw new Error(`Unsupported CRX version: ${ver}`);
  }

  async fetchChromeStoreExtension(storeUrl) {
    const m = String(storeUrl || '').match(/([a-p]{32})/i);
    if (!m) {
      throw new Error('检测失败，请输入Chrome应用商店扩展程序详情页面对应的URL');
    }
    const chromeExtId = m[1].toLowerCase();
    const crxUrl = `https://clients2.google.com/service/update2/crx?response=redirect&prodversion=148.0.7778.215&acceptformat=crx2,crx3&x=id%3D${chromeExtId}%26uc`;
    const downloadBuf = (url, redirects = 0) =>
      new Promise((resolve, reject) => {
        if (redirects > 5) return reject(new Error('下载重定向过多'));
        const lib = url.startsWith('https') ? https : http;
        lib
          .get(url, { timeout: 25000, headers: { 'User-Agent': 'Mozilla/5.0 Chrome/148.0.0.0' } }, (res) => {
            if ([301, 302, 303, 307, 308].includes(res.statusCode) && res.headers.location) {
              res.resume();
              return resolve(downloadBuf(res.headers.location, redirects + 1));
            }
            if (res.statusCode !== 200) {
              res.resume();
              return reject(new Error(`获取扩展失败 (HTTP ${res.statusCode})，请确保本地网络可访问 Chrome 应用商店`));
            }
            const chunks = [];
            res.on('data', (c) => chunks.push(c));
            res.on('end', () => resolve(Buffer.concat(chunks)));
            res.on('error', reject);
          })
          .on('error', (err) => reject(new Error(`检测失败，请确保本地网络开启了全局代理模式 (${err.message})`)));
      });

    const crxBuf = await downloadBuf(crxUrl);
    const zipBuf = this._stripCrxHeader(crxBuf);
    const destDir = path.join(this._getExtensionsRoot(), `store_${chromeExtId}`);
    if (fs.existsSync(destDir)) fs.rmSync(destDir, { recursive: true, force: true });
    await this._extractZipBufferToDir(zipBuf, destDir);
    const meta = this._readManifestMeta(destDir);
    return {
      ...meta,
      sourceType: 'store',
      storeUrl: String(storeUrl).trim(),
      chromeExtId,
      localPath: destDir,
      packageBase64: zipBuf.length <= 24 * 1024 * 1024 ? zipBuf.toString('base64') : '',
    };
  }

  async _prepareExtensionsForProfile(profile) {
    const list = await this._api('/extension/for-profile', 'POST', {
      profileId: profile.id,
      groupId: profile.groupId || '',
    });
    if (!Array.isArray(list) || list.length === 0) {
      return { paths: [], pinIds: [], unpinIds: [] };
    }
    const extRoot = this._getExtensionsRoot();
    const paths = [];
    const pinIds = [];
    const unpinIds = [];
    for (const ext of list) {
      let targetDir = '';
      if (ext.localPath && fs.existsSync(path.join(ext.localPath, 'manifest.json'))) {
        targetDir = ext.localPath;
      } else {
        const cachedDir = path.join(extRoot, ext.id);
        if (fs.existsSync(path.join(cachedDir, 'manifest.json'))) {
          targetDir = cachedDir;
        } else if (ext.hasPackage) {
          try {
            const pkg = await this._api('/extension/package', 'POST', { id: ext.id });
            if (pkg && pkg.packageBase64) {
              const zipBuf = Buffer.from(pkg.packageBase64, 'base64');
              await this._extractZipBufferToDir(zipBuf, cachedDir);
              if (fs.existsSync(path.join(cachedDir, 'manifest.json'))) {
                targetDir = cachedDir;
              }
            }
          } catch {}
        }
      }
      if (targetDir) {
        paths.push(targetDir);
        if (ext.chromeExtId) {
          if (ext.pinMode === 1) pinIds.push(ext.chromeExtId);
          if (ext.pinMode === 2) unpinIds.push(ext.chromeExtId);
        }
      }
    }
    return { paths, pinIds, unpinIds };
  }

  _cookieHash(rawCookie) {
    return crypto.createHash('sha256').update(String(rawCookie || '').trim(), 'utf8').digest('hex');
  }

  _parseCookiesForCdp(rawCookie, fallbackUrl = '') {
    const str = String(rawCookie || '').trim();
    if (!str) return [];
    let defaultDomain = '';
    if (fallbackUrl) {
      try {
        const u = new URL(fallbackUrl.startsWith('http') ? fallbackUrl : `https://${fallbackUrl}`);
        defaultDomain = u.hostname;
      } catch {}
    }

    const normSameSite = (v) => {
      const s = String(v || '').toLowerCase();
      if (s === 'strict') return 'Strict';
      if (s === 'none' || s === 'no_restriction') return 'None';
      if (s === 'lax') return 'Lax';
      return undefined;
    };

    const normPriority = (v) => {
      const s = String(v || '').toLowerCase();
      if (s === 'low') return 'Low';
      if (s === 'medium') return 'Medium';
      if (s === 'high') return 'High';
      return undefined;
    };

    const normSourceScheme = (v) => {
      const s = String(v || '').toLowerCase();
      if (s === 'secure') return 'Secure';
      if (s === 'nonsecure' || s === 'non_secure') return 'NonSecure';
      if (s === 'unset') return 'Unset';
      return undefined;
    };

    // 1. JSON array or object (BitBrowser / AdsPower / YunLogin / EditThisCookie / Cookie-Editor)
    if (str.startsWith('[') || str.startsWith('{')) {
      try {
        const parsed = JSON.parse(str);
        const arr = Array.isArray(parsed) ? parsed : Array.isArray(parsed.cookies) ? parsed.cookies : [parsed];
        const out = [];
        for (const c of arr) {
          if (!c || !c.name) continue;
          const name = String(c.name);
          let domain = String(c.domain || c.host || defaultDomain || '').trim();
          const isHostPrefix = name.startsWith('__Host-');
          const isSecurePrefix = name.startsWith('__Secure-');
          if (isHostPrefix && domain.startsWith('.')) {
            domain = domain.replace(/^\.+/, '');
          }
          const isHostOnly = Boolean(c.hostOnly) || isHostPrefix || (domain && !domain.startsWith('.'));
          const cookiePath = isHostPrefix ? '/' : String(c.path || '/');
          const ss = normSameSite(c.sameSite);
          const secure = Boolean(c.secure) || isHostPrefix || isSecurePrefix || ss === 'None';
          const scheme = secure ? 'https' : 'http';
          const hostForUrl = domain ? domain.replace(/^\.+/, '') : '';
          const url = c.url ? String(c.url) : hostForUrl ? `${scheme}://${hostForUrl}${cookiePath}` : undefined;
          if (!domain && !url) continue;

          const item = {
            name,
            value: String(c.value ?? ''),
            path: cookiePath,
            secure,
            httpOnly: Boolean(c.httpOnly),
          };
          // For host-only / __Host- cookies, CDP requires either url (without domain) or exact host without leading dot
          if (isHostOnly && url) {
            item.url = url;
          } else if (domain) {
            item.domain = domain;
          } else if (url) {
            item.url = url;
          }
          if (ss) item.sameSite = ss;
          const exp = Number(c.expirationDate ?? c.expires ?? c.expiry ?? 0);
          if (exp > 0 && Number.isFinite(exp)) item.expires = exp;
          const prio = normPriority(c.priority);
          if (prio) item.priority = prio;
          const srcScheme = normSourceScheme(c.sourceScheme);
          if (srcScheme) item.sourceScheme = srcScheme;
          const srcPort = Number(c.sourcePort);
          if (Number.isInteger(srcPort) && srcPort > 0 && srcPort <= 65535) {
            item.sourcePort = srcPort;
          }
          if (typeof c.sameParty === 'boolean') {
            item.sameParty = c.sameParty;
          }
          if (c.partitionKey && (typeof c.partitionKey === 'string' || typeof c.partitionKey === 'object')) {
            item.partitionKey = c.partitionKey;
          }
          out.push(item);
        }
        return out;
      } catch {
        // fall through
      }
    }

    // 2. Netscape cookies.txt format (tab-separated 7 columns)
    if (str.includes('\t')) {
      const out = [];
      for (const line of str.split(/\r?\n/)) {
        const t = line.trim();
        if (!t || t.startsWith('#')) continue;
        const parts = t.split('\t');
        if (parts.length >= 7) {
          const item = {
            domain: parts[0],
            path: parts[2] || '/',
            secure: parts[3].toUpperCase() === 'TRUE',
            name: parts[5],
            value: parts[6],
          };
          const exp = Number(parts[4]);
          if (exp > 0) item.expires = exp;
          out.push(item);
        }
      }
      if (out.length) return out;
    }

    // 3. Raw HTTP Cookie header string: k1=v1; k2=v2
    if (defaultDomain) {
      const out = [];
      for (const pair of str.split(';')) {
        const eq = pair.indexOf('=');
        if (eq <= 0) continue;
        const name = pair.slice(0, eq).trim();
        const value = pair.slice(eq + 1).trim();
        if (name) {
          out.push({ name, value, domain: defaultDomain, path: '/' });
        }
      }
      return out;
    }
    return [];
  }

  async _injectCookiesViaCdp(browserWs, httpEndpoint, rawCookie, fallbackUrl = '') {
    const cookies = this._parseCookiesForCdp(rawCookie, fallbackUrl);
    if (!cookies.length) return { injected: 0 };
    try {
      await cdpSend(browserWs, 'Storage.setCookies', { cookies }, 6000);
      return { injected: cookies.length };
    } catch {
      const page = await cdpGetFirstPage(httpEndpoint).catch(() => null);
      if (page && page.webSocketDebuggerUrl) {
        try {
          await cdpSend(page.webSocketDebuggerUrl, 'Network.setCookies', { cookies }, 6000);
          return { injected: cookies.length };
        } catch {
          // Fall back to per-cookie injection so one malformed entry doesn't drop the rest
          let okCount = 0;
          for (const c of cookies) {
            try {
              const res = await cdpSend(page.webSocketDebuggerUrl, 'Network.setCookie', c, 2000);
              if (res && res.success !== false) okCount++;
            } catch {}
          }
          return { injected: okCount };
        }
      }
      return { injected: 0 };
    }
  }

  _buildAutoFillScript(profile, globalCreds = []) {
    const rules = [];
    const rawProfileUrls = String(profile.url || '')
      .split(/[\r\n,]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (profile.platform && !rawProfileUrls.includes(profile.platform.trim())) {
      rawProfileUrls.push(profile.platform.trim());
    }
    if (profile.username || profile.password || profile.faSecretKey) {
      const targetUrls = rawProfileUrls.length ? rawProfileUrls : ['accounts.google.com'];
      for (const u of targetUrls) {
        rules.push({
          url: u,
          username: profile.username || '',
          password: profile.password || '',
          faSecretKey: profile.faSecretKey || '',
        });
      }
      if (/@gmail\.com$/i.test(profile.username || '') || /gmail|google/i.test(profile.platform || '')) {
        rules.push({
          url: 'https://accounts.google.com/',
          username: profile.username || '',
          password: profile.password || '',
          faSecretKey: profile.faSecretKey || '',
        });
      }
    }
    for (const c of globalCreds || []) {
      if (c && c.url && (c.username || c.password)) {
        rules.push({
          url: c.url,
          username: c.username || '',
          password: c.password || '',
          faSecretKey: c.faSecretKey || '',
        });
      }
    }
    if (rules.length === 0) return '';

    return `
      (function() {
        const protoOk = location.protocol === 'http:' || location.protocol === 'https:';
        if (!protoOk) return;
        const rules = ${JSON.stringify(rules)};
        const host = location.hostname.toLowerCase();
        const href = location.href.toLowerCase();
        const rootDomain = (h) => {
          const parts = String(h || '').toLowerCase().split('.').filter(Boolean);
          return parts.length >= 2 ? parts.slice(-2).join('.') : parts.join('.');
        };
        const curRoot = rootDomain(host);
        const match = rules.find((r) => {
          const raw = String(r.url || '').trim();
          if (!raw) return false;
          try {
            const u = new URL(/^https?:\\/\\//i.test(raw) ? raw : 'https://' + raw);
            const rh = u.hostname.toLowerCase();
            if (!rh.includes('.')) return false;
            return host === rh || host.endsWith('.' + rh) || rh.endsWith('.' + host) || (curRoot && curRoot === rootDomain(rh));
          } catch {
            return href.includes(raw.toLowerCase());
          }
        });
        if (!match) return;

        const extractBase32 = (input) => {
          let raw = String(input || '').trim();
          if (!raw) return '';
          if (/^otpauth:\\/\\//i.test(raw)) {
            try {
              const s = new URL(raw).searchParams.get('secret');
              if (s) raw = s;
            } catch {}
          }
          return raw.toUpperCase().replace(/[^A-Z2-7]/g, '');
        };
        const base32ToBytes = (input) => {
          const alpha = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
          const cleaned = extractBase32(input);
          let bits = 0, val = 0;
          const out = [];
          for (const ch of cleaned) {
            const idx = alpha.indexOf(ch);
            if (idx < 0) continue;
            val = (val << 5) | idx;
            bits += 5;
            if (bits >= 8) { out.push((val >>> (bits - 8)) & 0xff); bits -= 8; }
          }
          return new Uint8Array(out);
        };
        const sha1 = (bytes) => {
          const len = bytes.length, bitLen = len * 8;
          const padded = new Uint8Array(Math.ceil((len + 9) / 64) * 64);
          padded.set(bytes);
          padded[len] = 0x80;
          const dv = new DataView(padded.buffer);
          dv.setUint32(padded.length - 8, Math.floor(bitLen / 0x100000000), false);
          dv.setUint32(padded.length - 4, bitLen >>> 0, false);
          let h0 = 0x67452301, h1 = 0xefcdab89, h2 = 0x98badcfe, h3 = 0x10325476, h4 = 0xc3d2e1f0;
          const w = new Int32Array(80);
          const rol = (v, n) => ((v << n) | (v >>> (32 - n))) | 0;
          for (let i = 0; i < padded.length; i += 64) {
            for (let t = 0; t < 16; t++) w[t] = dv.getInt32(i + t * 4, false);
            for (let t = 16; t < 80; t++) w[t] = rol(w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16], 1);
            let a = h0, b = h1, c = h2, d = h3, e = h4;
            for (let t = 0; t < 80; t++) {
              let f, k;
              if (t < 20) { f = (b & c) | ((~b) & d); k = 0x5a827999; }
              else if (t < 40) { f = b ^ c ^ d; k = 0x6ed9eba1; }
              else if (t < 60) { f = (b & c) | (b & d) | (c & d); k = 0x8f1bbcdc; }
              else { f = b ^ c ^ d; k = 0xca62c1d6; }
              const tmp = (rol(a, 5) + f + e + k + w[t]) | 0;
              e = d; d = c; c = rol(b, 30); b = a; a = tmp;
            }
            h0 = (h0 + a) | 0; h1 = (h1 + b) | 0; h2 = (h2 + c) | 0; h3 = (h3 + d) | 0; h4 = (h4 + e) | 0;
          }
          const out = new Uint8Array(20);
          const odv = new DataView(out.buffer);
          odv.setInt32(0, h0, false); odv.setInt32(4, h1, false); odv.setInt32(8, h2, false);
          odv.setInt32(12, h3, false); odv.setInt32(16, h4, false);
          return out;
        };
        const computeTotp = (secret) => {
          const kb = base32ToBytes(secret);
          if (!kb.length) return '';
          const counter = Math.floor(Math.floor(Date.now() / 1000) / 30);
          const msg = new Uint8Array(8);
          const dv = new DataView(msg.buffer);
          dv.setUint32(0, Math.floor(counter / 0x100000000), false);
          dv.setUint32(4, counter >>> 0, false);
          const k = kb.length > 64 ? sha1(kb) : kb;
          const ipad = new Uint8Array(64 + 8), opad = new Uint8Array(84);
          for (let i = 0; i < 64; i++) { const b = i < k.length ? k[i] : 0; ipad[i] = b ^ 0x36; opad[i] = b ^ 0x5c; }
          ipad.set(msg, 64); opad.set(sha1(ipad), 64);
          const sig = sha1(opad);
          const off = sig[19] & 0x0f;
          const code = (((sig[off] & 0x7f) << 24) | ((sig[off + 1] & 0xff) << 16) | ((sig[off + 2] & 0xff) << 8) | (sig[off + 3] & 0xff)) % 1000000;
          return String(code).padStart(6, '0');
        };

        const isVisible = (el) => {
          if (!el || el.disabled || el.readOnly) return false;
          if (el.getAttribute('aria-hidden') === 'true' || el.type === 'hidden') return false;
          const st = getComputedStyle(el);
          if (st.display === 'none' || st.visibility === 'hidden' || st.opacity === '0') return false;
          const r = el.getBoundingClientRect();
          return r.width > 10 && r.height > 10;
        };

        const filledSet = new WeakSet();
        const setVal = (el, val) => {
          if (!el || !val || filledSet.has(el) || el.value) return false;
          filledSet.add(el);
          try { el.focus(); } catch {}
          const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
          if (proto && proto.set) proto.set.call(el, val); else el.value = val;
          el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
          el.dispatchEvent(new Event('change', { bubbles: true, composed: true }));
          return true;
        };

        const findVisible = (selector) => {
          const all = document.querySelectorAll(selector);
          for (const el of all) {
            if (isVisible(el)) return el;
          }
          return null;
        };

        const fill = () => {
          if (match.password) {
            const pwd = findVisible('input[type="password"], input[name="Passwd"], input[autocomplete="current-password"]');
            if (pwd) setVal(pwd, match.password);
          }
          if (match.faSecretKey) {
            const otp = findVisible('input#totpPin, input[name="totpPin"], input[autocomplete="one-time-code"], input[name*="totp" i], input[name*="2fa" i], input[aria-label*="code" i][type="tel"], input[aria-label*="验证码"]');
            if (otp) {
              const code = computeTotp(match.faSecretKey);
              if (code) setVal(otp, code);
            }
          }
          if (match.username) {
            const user = findVisible('input#identifierId, input[type="email"], input[name="identifier"], input[autocomplete="username"], input[name*="user" i], input[name*="email" i], input[name*="login" i]');
            if (user) setVal(user, match.username);
          }
        };

        const mount = () => {
          const root = document.documentElement || document.body;
          if (!root) return;
          fill();
          let debounceTimer = null;
          const scheduleFill = () => {
            if (debounceTimer) clearTimeout(debounceTimer);
            debounceTimer = setTimeout(fill, 160);
          };
          const obs = new MutationObserver(scheduleFill);
          obs.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['style', 'class', 'aria-hidden', 'type'] });
          window.addEventListener('hashchange', scheduleFill);
          window.addEventListener('popstate', scheduleFill);
          let ticks = 0;
          const iv = setInterval(() => {
            fill();
            if (++ticks > 150) clearInterval(iv);
          }, 700);
        };

        if (document.readyState === 'loading') {
          document.addEventListener('DOMContentLoaded', mount, { once: true });
        } else {
          mount();
        }
      })();
    `;
  }

  _resolveEffectiveCoreVersion(profile) {
    const fp = (profile && profile.browserFingerPrint) || {};
    const ua = String(fp.userAgent || '');
    const uaMatch = ua.match(/Chrome\/(\d{2,3})(?:\.(\d+\.\d+\.\d+))?/i);
    const bvMatch = String(fp.brandVersion || '').match(/^(\d{2,3})(?:\.(\d+\.\d+\.\d+))?/);
    const cvRaw = String(fp.coreVersion || '').trim();
    const cvMatch = cvRaw.match(/^(\d{2,3})/);

    // Prefer explicit profile coreVersion first (user choice), then UA major, then brandVersion
    let major = '';
    let full = '';
    if (cvMatch && cvMatch[1]) {
      major = cvMatch[1];
    } else if (uaMatch && uaMatch[1]) {
      major = uaMatch[1];
    } else if (bvMatch && bvMatch[1]) {
      major = bvMatch[1];
    } else {
      major = '148';
    }

    if (bvMatch && bvMatch[1] === major && bvMatch[2] && bvMatch[2] !== '0.0.0') {
      full = `${bvMatch[1]}.${bvMatch[2]}`;
    } else if (uaMatch && uaMatch[1] === major && uaMatch[2] && uaMatch[2] !== '0.0.0') {
      full = `${uaMatch[1]}.${uaMatch[2]}`;
    }
    if (!full) {
      const cat = KERNEL_CATALOG_MAP.get(major);
      if (cat && cat.version) {
        full = cat.version;
      } else {
        const knownFull = {
          '147': '147.0.7727.56',
          '146': '146.0.7680.153',
          '145': '145.0.7632.116',
          '143': '143.0.7499.169',
          '141': '141.0.7390.123',
          '140': '140.0.7339.127',
        };
        full = knownFull[major] || `${major}.0.0.0`;
      }
    }
    return { major, full };
  }

  _buildUserAgentOverride(profile, effectiveVer) {
    const fp = (profile && profile.browserFingerPrint) || {};
    const ver = effectiveVer || this._resolveEffectiveCoreVersion(profile);
    const osNameLower = String(fp.osName || 'Windows').toLowerCase();
    const isMac = osNameLower.includes('mac');
    const isLinux = osNameLower.includes('linux');
    const platform = isMac ? 'MacIntel' : isLinux ? 'Linux x86_64' : 'Win32';
    const chPlatform = isMac ? 'macOS' : isLinux ? 'Linux' : 'Windows';
    const platformVersion = String(fp.platformVersion || (isMac ? '14.5.0' : isLinux ? '6.6.0' : '14.0.0')).trim();
    const architecture = String(fp.architecture || (isMac ? 'arm' : 'x86')).trim();
    const bitness = String(fp.bitness || 64);

    let userAgent = String(fp.userAgent || '').trim();
    if (!userAgent) {
      userAgent = isMac
        ? `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${ver.major}.0.0.0 Safari/537.36`
        : isLinux
        ? `Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${ver.major}.0.0.0 Safari/537.36`
        : `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${ver.major}.0.0.0 Safari/537.36`;
    } else if (ver.major && /Chrome\/\d{2,3}(?:\.\d+\.\d+\.\d+)?/i.test(userAgent)) {
      // Keep UA Chrome major strictly locked to the resolved real Chromium binary version
      userAgent = userAgent.replace(/Chrome\/\d{2,3}(?:\.\d+\.\d+\.\d+)?/i, `Chrome/${ver.major}.0.0.0`);
    }

    const notABrand = Number(ver.major) % 2 === 0 ? 'Not)A;Brand' : 'Not.A/Brand';
    const notABrandVer = Number(ver.major) % 2 === 0 ? '99' : '8';
    const userAgentMetadata = {
      brands: [
        { brand: 'Google Chrome', version: String(ver.major) },
        { brand: notABrand, version: notABrandVer },
        { brand: 'Chromium', version: String(ver.major) },
      ],
      fullVersionList: [
        { brand: 'Google Chrome', version: String(ver.full) },
        { brand: notABrand, version: `${notABrandVer}.0.0.0` },
        { brand: 'Chromium', version: String(ver.full) },
      ],
      platform: chPlatform,
      platformVersion,
      architecture,
      model: '',
      mobile: String(fp.ostype || '').toLowerCase() === 'android' || String(fp.ostype || '').toLowerCase() === 'ios',
      bitness,
      wow64: false,
    };

    const payload = { userAgent, platform, userAgentMetadata };
    if (fp.languages && !fp.isIpCreateLanguage) {
      payload.acceptLanguage = String(fp.languages).trim();
    }
    return payload;
  }

  _buildGpuProfile(webglVendor, webglRenderer) {
    const v = String(webglVendor || '').trim();
    const r = String(webglRenderer || '').trim();
    const combined = `${v} ${r}`.toLowerCase();
    if (!v && !r) return null;

    // Extract clean GPU model description from ANGLE(...) string when present
    let description = r;
    const angleMatch = r.match(/ANGLE\s*\([^,]+,\s*([^,)]+)/i);
    if (angleMatch && angleMatch[1]) {
      description = angleMatch[1].replace(/\s+Direct3D\d+.*$/i, '').replace(/\s+OpenGL.*$/i, '').trim();
    }

    if (combined.includes('nvidia') || combined.includes('geforce') || combined.includes('rtx') || combined.includes('gtx')) {
      let architecture = 'ampere';
      if (/rtx\s*50\d\d/i.test(combined)) architecture = 'blackwell';
      else if (/rtx\s*40\d\d/i.test(combined)) architecture = 'ada-lovelace';
      else if (/rtx\s*30\d\d/i.test(combined)) architecture = 'ampere';
      else if (/rtx\s*20\d\d|gtx\s*16\d\d/i.test(combined)) architecture = 'turing';
      else if (/gtx\s*10\d\d/i.test(combined)) architecture = 'pascal';
      return {
        webgpu: { vendor: 'nvidia', architecture, device: '', description },
        blockedExts: ['WEBGL_compressed_texture_pvrtc', 'WEBGL_compressed_texture_etc', 'WEBGL_compressed_texture_etc1'],
        blockedExtPrefixes: ['AMD_', 'INTEL_', 'APPLE_'],
        params: {
          3379: 16384,   // MAX_TEXTURE_SIZE (ANGLE D3D11)
          34024: 16384,  // MAX_RENDERBUFFER_SIZE
          34076: 16384,  // MAX_CUBE_MAP_TEXTURE_SIZE
          3386: [32767, 32767], // MAX_VIEWPORT_DIMS
          34921: 16,     // MAX_VERTEX_ATTRIBS
          36347: 4096,   // MAX_VERTEX_UNIFORM_VECTORS
          36349: 1024,   // MAX_FRAGMENT_UNIFORM_VECTORS
          36348: 30,     // MAX_VARYING_VECTORS
          34930: 16,     // MAX_TEXTURE_IMAGE_UNITS
          35660: 16,     // MAX_VERTEX_TEXTURE_IMAGE_UNITS
          35661: 32,     // MAX_COMBINED_TEXTURE_IMAGE_UNITS
          33902: [1, 1], // ALIASED_LINE_WIDTH_RANGE
          33901: [1, 1024], // ALIASED_POINT_SIZE_RANGE
          36183: 8,      // MAX_SAMPLES (WebGL2)
          32883: 2048,   // MAX_3D_TEXTURE_SIZE
          35071: 2048,   // MAX_ARRAY_TEXTURE_LAYERS
          36063: 8,      // MAX_COLOR_ATTACHMENTS
          34852: 8,      // MAX_DRAW_BUFFERS
        },
      };
    }

    if (combined.includes('amd') || combined.includes('radeon') || combined.includes('ati')) {
      let architecture = 'rdna-2';
      if (/rx\s*7\d\d\d/i.test(combined)) architecture = 'rdna-3';
      else if (/rx\s*6\d\d\d/i.test(combined)) architecture = 'rdna-2';
      else if (/rx\s*5\d\d\d/i.test(combined)) architecture = 'rdna-1';
      return {
        webgpu: { vendor: 'amd', architecture, device: '', description },
        blockedExts: ['WEBGL_compressed_texture_pvrtc', 'WEBGL_compressed_texture_etc', 'WEBGL_compressed_texture_etc1'],
        blockedExtPrefixes: ['NV_', 'INTEL_', 'APPLE_'],
        params: {
          3379: 16384,
          34024: 16384,
          34076: 16384,
          3386: [16384, 16384],
          34921: 16,
          36347: 4096,
          36349: 1024,
          36348: 30,
          34930: 16,
          35660: 16,
          35661: 32,
          33902: [1, 1],
          33901: [1, 1024],
          36183: 8,
          32883: 2048,
          35071: 2048,
          36063: 8,
          34852: 8,
        },
      };
    }

    if (combined.includes('apple') || combined.includes('metal')) {
      return {
        webgpu: { vendor: 'apple', architecture: 'metal-3', device: '', description },
        blockedExts: ['EXT_disjoint_timer_query', 'EXT_disjoint_timer_query_webgl2', 'WEBGL_compressed_texture_s3tc_srgb'],
        blockedExtPrefixes: ['NV_', 'AMD_', 'INTEL_'],
        params: {
          3379: 16384,
          34024: 16384,
          34076: 16384,
          3386: [16384, 16384],
          34921: 16,
          36347: 1024,
          36349: 1024,
          36348: 31,
          34930: 16,
          35660: 16,
          35661: 32,
          33902: [1, 1],
          33901: [1, 511],
          36183: 4,
          32883: 2048,
          35071: 2048,
          36063: 8,
          34852: 8,
        },
      };
    }

    // Default Intel UHD / Iris / Mesa
    let architecture = 'gen-12lp';
    if (/arc/i.test(combined)) architecture = 'xe-hpg';
    else if (/uhd\s*6\d\d|hd\s*6\d\d|hd\s*5\d\d/i.test(combined)) architecture = 'gen-9';
    return {
      webgpu: { vendor: 'intel', architecture, device: '', description },
      blockedExts: ['WEBGL_compressed_texture_pvrtc', 'WEBGL_compressed_texture_etc', 'WEBGL_compressed_texture_etc1'],
      blockedExtPrefixes: ['NV_', 'AMD_', 'APPLE_'],
      params: {
        3379: 16384,
        34024: 16384,
        34076: 16384,
        3386: [16384, 16384],
        34921: 16,
        36347: 4096,
        36349: 1024,
        36348: 30,
        34930: 16,
        35660: 16,
        35661: 32,
        33902: [1, 1],
        33901: [1, 1024],
        36183: 4,
        32883: 2048,
        35071: 2048,
        36063: 8,
        34852: 8,
      },
    };
  }

  _buildFingerprintConfig(profile, uaOverride = null, runtimeOpts = {}) {
    const fp = (profile && profile.browserFingerPrint) || {};
    const webglVendor = String(fp.webglVendor || '').trim();
    const webglRenderer = String(fp.webglRenderer || '').trim();
    const gpuProfile = this._buildGpuProfile(webglVendor, webglRenderer);
    const deviceMemory = Number(fp.deviceMemory || 0);
    const hardwareConcurrency = Number(fp.hardwareConcurrency || 0);
    const dpr = Number(fp.devicePixelRatio || 0);
    const colorDepth = Number(fp.colorDepth || 24);
    const seed = Number(fp.seed || 0) || 123456789;
    let screenW = 0;
    let screenH = 0;
    const resMatch = String(fp.resolution || '').match(/(\d{3,4})\s*[xX×*]\s*(\d{3,4})/);
    if (resMatch) {
      screenW = Number(resMatch[1]);
      screenH = Number(resMatch[2]);
    }
    const isNativeKernelMatch = Boolean(runtimeOpts.isNativeKernelMatch);
    const hasNativeScreen = Boolean(runtimeOpts.hasNativeScreen);
    // Only hook userAgentData in JS when running a legacy fallback kernel; real native kernels serve Sec-CH-UA / userAgentData in C++!
    const uaMeta = !isNativeKernelMatch && uaOverride && uaOverride.userAgentMetadata ? uaOverride.userAgentMetadata : null;
    const portWhitelist = String(fp.portScanWhitelist || '')
      .split(/[\s,;]+/)
      .map((s) => Number(s.trim()))
      .filter((n) => Number.isInteger(n) && n > 0 && n <= 65535);
    const isMobile =
      String(fp.ostype || '').toLowerCase() === 'android' ||
      String(fp.ostype || '').toLowerCase() === 'ios';
    return {
      seed,
      webglVendor,
      webglRenderer,
      gpuProfile,
      deviceMemory: Number.isFinite(deviceMemory) && deviceMemory > 0 ? deviceMemory : 0,
      // Native C++ --fingerprint-hardware-concurrency already aligns both Main Thread and Workers
      hardwareConcurrency: 0,
      hasNativeScreen,
      screenW: hasNativeScreen ? 0 : screenW,
      screenH: hasNativeScreen ? 0 : screenH,
      dpr: Number.isFinite(dpr) && dpr > 0 && dpr !== 1 ? dpr : 0,
      colorDepth: Number.isFinite(colorDepth) && colorDepth > 0 && colorDepth !== 24 ? colorDepth : 0,
      uaMeta,
      isMobile,
      maxTouchPoints: isMobile ? 5 : 0,
      mediaDeviceMode: String(fp.mediaDevice ?? '0'),
      speechVoicesMode: String(fp.speechVoices ?? '0'),
      fontType: String(fp.fontType ?? '0'),
      positionMode: String(fp.position ?? '1'),
      disableNotifications: Boolean(fp.disableNotifications),
      webRTCMode: String(fp.webRTC ?? '3'),
      exitIp: String(runtimeOpts.exitIp || '').trim(),
      portScanProtect: fp.portScanProtect !== false,
      portWhitelist,
      doNotTrack: String(fp.doNotTrack ?? '0'),
    };
  }

  _buildWorkerFingerprintSpoofScript(profile, uaOverride = null, runtimeOpts = {}) {
    const cfg = this._buildFingerprintConfig(profile, uaOverride, runtimeOpts);
    return `
      (function() {
        const CFG = ${JSON.stringify({
          seed: cfg.seed,
          webglVendor: cfg.webglVendor,
          webglRenderer: cfg.webglRenderer,
          gpuProfile: cfg.gpuProfile,
          deviceMemory: cfg.deviceMemory,
          uaMeta: cfg.uaMeta,
          portScanProtect: cfg.portScanProtect,
          portWhitelist: cfg.portWhitelist,
        })};

        const makeRng = (seedVal) => {
          let a = (seedVal >>> 0) || 1;
          return () => {
            a |= 0;
            a = (a + 0x6d2b79f5) | 0;
            let t = Math.imul(a ^ (a >>> 15), 1 | a);
            t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
          };
        };

        const nativeStrings = new WeakMap();
        const origToString = Function.prototype.toString;
        const markNative = (fn, name) => {
          nativeStrings.set(fn, 'function ' + name + '() { [native code] }');
          return fn;
        };
        const patchedToString = function toString() {
          if (typeof this !== 'function') throw new TypeError("Function.prototype.toString requires that 'this' be a Function");
          if (nativeStrings.has(this)) return nativeStrings.get(this);
          return origToString.call(this);
        };
        nativeStrings.set(patchedToString, 'function toString() { [native code] }');
        try {
          Object.defineProperty(Function.prototype, 'toString', { value: patchedToString, writable: true, configurable: true });
        } catch {}

        const defineGetter = (obj, prop, val) => {
          try {
            const getter = markNative(function() { return val; }, 'get ' + prop);
            Object.defineProperty(obj, prop, { get: getter, configurable: true, enumerable: true });
          } catch {}
        };

        // 1. Worker WebGL Vendor, Renderer, Parameter Table & Extension Alignment (OffscreenCanvas WebGL1/WebGL2)
        if (CFG.webglVendor || CFG.webglRenderer || CFG.gpuProfile) {
          const gpParams = (CFG.gpuProfile && CFG.gpuProfile.params) || {};
          const blockedExts = new Set((CFG.gpuProfile && CFG.gpuProfile.blockedExts) || []);
          const blockedPrefixes = (CFG.gpuProfile && CFG.gpuProfile.blockedExtPrefixes) || [];
          const isExtBlocked = (name) => {
            const s = String(name || '');
            if (!s) return false;
            if (blockedExts.has(s)) return true;
            for (let i = 0; i < blockedPrefixes.length; i++) {
              if (s.startsWith(blockedPrefixes[i])) return true;
            }
            return false;
          };
          const patchWebGL = (Ctor) => {
            if (!Ctor || !Ctor.prototype) return;
            if (Ctor.prototype.getParameter) {
              const origGetParam = Ctor.prototype.getParameter;
              const wrapped = markNative(function getParameter(pname) {
                if (pname === 37445 && CFG.webglVendor) return CFG.webglVendor;
                if (pname === 37446 && CFG.webglRenderer) return CFG.webglRenderer;
                if (pname in gpParams) {
                  const v = gpParams[pname];
                  if (Array.isArray(v)) {
                    return pname === 3386 ? new Int32Array(v) : new Float32Array(v);
                  }
                  return v;
                }
                return origGetParam.apply(this, arguments);
              }, 'getParameter');
              try {
                Object.defineProperty(Ctor.prototype, 'getParameter', { value: wrapped, writable: true, configurable: true });
              } catch {}
            }
            if (Ctor.prototype.getSupportedExtensions && (blockedExts.size > 0 || blockedPrefixes.length > 0)) {
              const origGetExts = Ctor.prototype.getSupportedExtensions;
              const wrappedExts = markNative(function getSupportedExtensions() {
                const list = origGetExts.apply(this, arguments);
                return Array.isArray(list) ? list.filter((e) => !isExtBlocked(e)) : list;
              }, 'getSupportedExtensions');
              try {
                Object.defineProperty(Ctor.prototype, 'getSupportedExtensions', { value: wrappedExts, writable: true, configurable: true });
              } catch {}
            }
            if (Ctor.prototype.getExtension && (blockedExts.size > 0 || blockedPrefixes.length > 0)) {
              const origGetExt = Ctor.prototype.getExtension;
              const wrappedExt = markNative(function getExtension(name) {
                if (isExtBlocked(name)) return null;
                return origGetExt.apply(this, arguments);
              }, 'getExtension');
              try {
                Object.defineProperty(Ctor.prototype, 'getExtension', { value: wrappedExt, writable: true, configurable: true });
              } catch {}
            }
          };
          patchWebGL(self.WebGLRenderingContext);
          patchWebGL(self.WebGL2RenderingContext);
        }

        // 2. Worker WebGPU Adapter Alignment (wraps WorkerNavigator.prototype.gpu getter so [SecureContext] GPU is patched on first access!)
        if (CFG.gpuProfile && CFG.gpuProfile.webgpu) {
          const wg = CFG.gpuProfile.webgpu;
          const patchedGpuProtos = new WeakSet();
          const patchGpuProto = (proto) => {
            if (!proto || patchedGpuProtos.has(proto) || typeof proto.requestAdapter !== 'function') return;
            patchedGpuProtos.add(proto);
            const origReq = proto.requestAdapter;
            const wrappedReq = markNative(async function requestAdapter(options) {
              const adapter = await origReq.apply(this, arguments);
              if (!adapter) return adapter;
              const fakeInfo = Object.create(self.GPUAdapterInfo ? GPUAdapterInfo.prototype : Object.prototype);
              defineGetter(fakeInfo, 'vendor', wg.vendor || '');
              defineGetter(fakeInfo, 'architecture', wg.architecture || '');
              defineGetter(fakeInfo, 'device', wg.device || '');
              defineGetter(fakeInfo, 'description', wg.description || '');
              defineGetter(fakeInfo, 'subgroupMinSize', 32);
              defineGetter(fakeInfo, 'subgroupMaxSize', 32);
              defineGetter(fakeInfo, 'isFallbackAdapter', false);
              try {
                defineGetter(adapter, 'info', fakeInfo);
                if (typeof adapter.requestAdapterInfo === 'function') {
                  Object.defineProperty(adapter, 'requestAdapterInfo', {
                    value: markNative(async function requestAdapterInfo() { return fakeInfo; }, 'requestAdapterInfo'),
                    configurable: true,
                  });
                }
              } catch {}
              return adapter;
            }, 'requestAdapter');
            try {
              Object.defineProperty(proto, 'requestAdapter', { value: wrappedReq, writable: true, configurable: true });
            } catch {}
          };
          if (self.GPU && GPU.prototype) patchGpuProto(GPU.prototype);
          const navP = (self.WorkerNavigator && WorkerNavigator.prototype) || (self.navigator && Object.getPrototypeOf(self.navigator));
          if (navP) {
            const gpuDesc = Object.getOwnPropertyDescriptor(navP, 'gpu');
            if (gpuDesc && gpuDesc.get) {
              const origGpuGet = gpuDesc.get;
              try {
                Object.defineProperty(navP, 'gpu', {
                  get: markNative(function() {
                    const g = origGpuGet.call(this);
                    if (g) patchGpuProto(Object.getPrototypeOf(g));
                    return g;
                  }, 'get gpu'),
                  configurable: true,
                  enumerable: true,
                });
              } catch {}
            }
          }
        }

        // 3. Worker StorageQuota Parity (wraps WorkerNavigator.prototype.storage getter so [SecureContext] StorageManager is patched on first access!)
        {
          const rng = makeRng(CFG.seed ^ 0x6c8e9cf5);
          const tiersGb = [128, 256, 256, 512, 512, 1024, 2048];
          const chosenGb = tiersGb[Math.floor(rng() * tiersGb.length)];
          const jitterMb = Math.floor(rng() * 4096) - 2048;
          const seededQuota = Math.max(10737418240, Math.round((chosenGb * 0.6 * 1024 + jitterMb) * 1048576));
          const patchedSmProtos = new WeakSet();
          const patchSmProto = (proto) => {
            if (!proto || patchedSmProtos.has(proto) || typeof proto.estimate !== 'function') return;
            patchedSmProtos.add(proto);
            const origEst = proto.estimate;
            const wrappedEst = markNative(async function estimate() {
              const real = await origEst.apply(this, arguments);
              const usage = (real && Number(real.usage)) || 0;
              const quota = Math.max(seededQuota, usage + 1073741824);
              return Object.assign({}, real, { quota, usage });
            }, 'estimate');
            try {
              Object.defineProperty(proto, 'estimate', { value: wrappedEst, writable: true, configurable: true });
            } catch {}
          };
          if (self.StorageManager && StorageManager.prototype) patchSmProto(StorageManager.prototype);
          const navP = (self.WorkerNavigator && WorkerNavigator.prototype) || (self.navigator && Object.getPrototypeOf(self.navigator));
          if (navP) {
            const stDesc = Object.getOwnPropertyDescriptor(navP, 'storage');
            if (stDesc && stDesc.get) {
              const origStGet = stDesc.get;
              try {
                Object.defineProperty(navP, 'storage', {
                  get: markNative(function() {
                    const st = origStGet.call(this);
                    if (st) patchSmProto(Object.getPrototypeOf(st));
                    return st;
                  }, 'get storage'),
                  configurable: true,
                  enumerable: true,
                });
              } catch {}
            }
          }
        }

        // 4. WorkerNavigator deviceMemory & legacy userAgentData parity
        const navProto = (self.WorkerNavigator && WorkerNavigator.prototype) || (self.navigator && Object.getPrototypeOf(self.navigator));
        if (navProto) {
          if (CFG.deviceMemory > 0) defineGetter(navProto, 'deviceMemory', CFG.deviceMemory);
          if (CFG.uaMeta && self.navigator && self.navigator.userAgentData) {
            const m = CFG.uaMeta;
            const fullVer = (m.fullVersionList && m.fullVersionList[0] && m.fullVersionList[0].version) || '';
            const fakeUad = {
              brands: m.brands || [],
              mobile: Boolean(m.mobile),
              platform: m.platform || 'Windows',
              toJSON: markNative(function toJSON() {
                return { brands: m.brands || [], mobile: Boolean(m.mobile), platform: m.platform || 'Windows' };
              }, 'toJSON'),
              getHighEntropyValues: markNative(async function getHighEntropyValues(hints) {
                const base = {
                  brands: m.brands || [],
                  mobile: Boolean(m.mobile),
                  platform: m.platform || 'Windows',
                };
                const map = {
                  architecture: m.architecture || 'x86',
                  bitness: m.bitness || '64',
                  fullVersionList: m.fullVersionList || [],
                  model: m.model || '',
                  platformVersion: m.platformVersion || '14.0.0',
                  uaFullVersion: fullVer,
                  wow64: Boolean(m.wow64),
                };
                for (const h of Array.isArray(hints) ? hints : []) {
                  if (h in map) base[h] = map[h];
                }
                return base;
              }, 'getHighEntropyValues'),
            };
            defineGetter(navProto, 'userAgentData', fakeUad);
          }
        }

        // 5. Worker Port Scan Protection (lazy self.location check so paused Worker init never touches uninitialized WorkerLocation!)
        if (CFG.portScanProtect) {
          const isLoopbackHost = (h) => {
            const s = String(h || '').toLowerCase().replace(/^\\[|\\]$/g, '');
            if (!s) return false;
            return (
              s === 'localhost' ||
              s.endsWith('.localhost') ||
              s === '0.0.0.0' ||
              s === '::1' ||
              s === '::' ||
              s === '0:0:0:0:0:0:0:1' ||
              /^127\\.\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}$/.test(s)
            );
          };
          const allowPorts = new Set(Array.isArray(CFG.portWhitelist) ? CFG.portWhitelist : []);
          const isBlockedTarget = (rawUrl) => {
            if (!rawUrl) return false;
            try {
              const locHref = self.location && self.location.href ? String(self.location.href) : '';
              if (!locHref) return false;
              const locUrl = new URL(locHref);
              const originHost = locUrl.protocol === 'blob:' && locUrl.pathname ? new URL(locUrl.pathname).hostname : locUrl.hostname;
              if (!originHost || isLoopbackHost(originHost)) return false;
              const u = new URL(String(rawUrl), locHref);
              if (!/^(https?|wss?):$/i.test(u.protocol)) return false;
              if (!isLoopbackHost(u.hostname)) return false;
              const port = u.port ? Number(u.port) : (u.protocol === 'https:' || u.protocol === 'wss:' ? 443 : 80);
              return !allowPorts.has(port);
            } catch {
              return false;
            }
          };
          if (typeof self.fetch === 'function') {
            const origFetch = self.fetch.bind(self);
            const wrappedFetch = markNative(function fetch(input, init) {
              const url = typeof input === 'string' ? input : (input && input.url);
              if (isBlockedTarget(url)) return Promise.reject(new TypeError('Failed to fetch'));
              return origFetch(input, init);
            }, 'fetch');
            try { Object.defineProperty(self, 'fetch', { value: wrappedFetch, writable: true, configurable: true }); } catch {}
          }
          if (self.XMLHttpRequest && XMLHttpRequest.prototype && XMLHttpRequest.prototype.open) {
            const origOpen = XMLHttpRequest.prototype.open;
            const wrappedOpen = markNative(function open(method, url) {
              if (isBlockedTarget(url)) throw new DOMException('Access to local network resource is blocked.', 'SecurityError');
              return origOpen.apply(this, arguments);
            }, 'open');
            try { Object.defineProperty(XMLHttpRequest.prototype, 'open', { value: wrappedOpen, writable: true, configurable: true }); } catch {}
          }
          if (typeof self.WebSocket === 'function') {
            const OrigWS = self.WebSocket;
            const WrappedWS = markNative(function WebSocket(url, protocols) {
              if (isBlockedTarget(url)) throw new DOMException("Failed to construct 'WebSocket': The URL is blocked.", 'SecurityError');
              return protocols !== undefined ? new OrigWS(url, protocols) : new OrigWS(url);
            }, 'WebSocket');
            WrappedWS.prototype = OrigWS.prototype;
            WrappedWS.CONNECTING = OrigWS.CONNECTING;
            WrappedWS.OPEN = OrigWS.OPEN;
            WrappedWS.CLOSING = OrigWS.CLOSING;
            WrappedWS.CLOSED = OrigWS.CLOSED;
            try { Object.defineProperty(self, 'WebSocket', { value: WrappedWS, writable: true, configurable: true }); } catch {}
          }
          if (typeof self.importScripts === 'function') {
            const origImport = self.importScripts.bind(self);
            const wrappedImport = markNative(function importScripts() {
              for (let i = 0; i < arguments.length; i++) {
                if (isBlockedTarget(arguments[i])) throw new DOMException('Blocked local script import.', 'NetworkError');
              }
              return origImport.apply(self, arguments);
            }, 'importScripts');
            try { Object.defineProperty(self, 'importScripts', { value: wrappedImport, writable: true, configurable: true }); } catch {}
          }
        }
      })();
    `;
  }

  _buildFingerprintSpoofScript(profile, uaOverride = null, runtimeOpts = {}) {
    const cfg = this._buildFingerprintConfig(profile, uaOverride, runtimeOpts);

    return `
      (function() {
        try {
          const h = String(location.hostname || '').toLowerCase();
          if (h === 'accounts.google.com' || h.endsWith('.accounts.google.com') || h === 'challenges.cloudflare.com') {
            return;
          }
        } catch {}
        const CFG = ${JSON.stringify(cfg)};

        // Deterministic PRNG (Mulberry32) seeded per window — zero global properties leaked on window!
        const makeRng = (seedVal) => {
          let a = (seedVal >>> 0) || 1;
          return () => {
            a |= 0;
            a = (a + 0x6d2b79f5) | 0;
            let t = Math.imul(a ^ (a >>> 15), 1 | a);
            t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
          };
        };
        const hex64 = (rng) => {
          let s = '';
          const chars = '0123456789abcdef';
          for (let i = 0; i < 64; i++) s += chars[Math.floor(rng() * 16)];
          return s;
        };

        const patchedRealms = new WeakSet();
        const nativeStrings = new WeakMap();
        const markNative = (fn, name) => {
          nativeStrings.set(fn, 'function ' + name + '() { [native code] }');
          return fn;
        };

        const isLoopbackHost = (h) => {
          const s = String(h || '').toLowerCase().replace(/^\\[|\\]$/g, '');
          if (!s) return false;
          return (
            s === 'localhost' ||
            s.endsWith('.localhost') ||
            s === '0.0.0.0' ||
            s === '::1' ||
            s === '::' ||
            s === '0:0:0:0:0:0:0:1' ||
            /^127\\.\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}$/.test(s)
          );
        };

        const blockedExts = new Set((CFG.gpuProfile && CFG.gpuProfile.blockedExts) || []);
        const blockedExtPrefixes = (CFG.gpuProfile && CFG.gpuProfile.blockedExtPrefixes) || [];
        const isExtBlocked = (name) => {
          const s = String(name || '');
          if (!s) return false;
          if (blockedExts.has(s)) return true;
          for (let i = 0; i < blockedExtPrefixes.length; i++) {
            if (s.startsWith(blockedExtPrefixes[i])) return true;
          }
          return false;
        };

        // Determine top-level origin once so about:blank / srcdoc child iframes inherit remote port-scan protection
        const rootOriginHost = (() => {
          try {
            if (location.protocol === 'http:' || location.protocol === 'https:') return location.hostname;
          } catch {}
          return '';
        })();
        const rootBaseHref = (() => {
          try { return location.href; } catch { return ''; }
        })();

        // Apply all patches to a Window realm (main window + any synchronously created about:blank/srcdoc iframe or popup)
        const applyToRealm = (win) => {
          if (!win) return;
          try {
            if (patchedRealms.has(win)) return;
            // Verify same-origin access before marking
            void win.Object;
            patchedRealms.add(win);
          } catch {
            return;
          }

          const WObj = win.Object;
          const WFn = win.Function;
          const WTypeError = win.TypeError;
          const WDOMException = win.DOMException;

          // Preserve native Function.prototype.toString appearance on this realm
          if (WFn && WFn.prototype && WFn.prototype.toString) {
            const origToString = WFn.prototype.toString;
            const patchedToString = function toString() {
              if (typeof this !== 'function') {
                throw new WTypeError("Function.prototype.toString requires that 'this' be a Function");
              }
              if (nativeStrings.has(this)) return nativeStrings.get(this);
              return origToString.call(this);
            };
            nativeStrings.set(patchedToString, 'function toString() { [native code] }');
            try {
              WObj.defineProperty(WFn.prototype, 'toString', { value: patchedToString, writable: true, configurable: true });
            } catch {}
          }

          const defineGetter = (obj, prop, val) => {
            try {
              const getter = markNative(function() { return val; }, 'get ' + prop);
              WObj.defineProperty(obj, prop, { get: getter, configurable: true, enumerable: true });
            } catch {}
          };

          // 1. WebGL Vendor, Renderer, Parameter Table & Extension Alignment (WebGL1 + WebGL2)
          if (CFG.webglVendor || CFG.webglRenderer || CFG.gpuProfile) {
            const gpParams = (CFG.gpuProfile && CFG.gpuProfile.params) || {};
            const patchWebGL = (Ctor) => {
              if (!Ctor || !Ctor.prototype) return;
              if (Ctor.prototype.getParameter) {
                const origGetParam = Ctor.prototype.getParameter;
                const wrapped = markNative(function getParameter(pname) {
                  if (pname === 37445 && CFG.webglVendor) return CFG.webglVendor;
                  if (pname === 37446 && CFG.webglRenderer) return CFG.webglRenderer;
                  if (pname in gpParams) {
                    const v = gpParams[pname];
                    if (Array.isArray(v)) {
                      return pname === 3386 ? new win.Int32Array(v) : new win.Float32Array(v);
                    }
                    return v;
                  }
                  return origGetParam.apply(this, arguments);
                }, 'getParameter');
                try {
                  WObj.defineProperty(Ctor.prototype, 'getParameter', { value: wrapped, writable: true, configurable: true });
                } catch {}
              }
              if (Ctor.prototype.getSupportedExtensions && (blockedExts.size > 0 || blockedExtPrefixes.length > 0)) {
                const origGetExts = Ctor.prototype.getSupportedExtensions;
                const wrappedExts = markNative(function getSupportedExtensions() {
                  const list = origGetExts.apply(this, arguments);
                  return Array.isArray(list) ? list.filter((e) => !isExtBlocked(e)) : list;
                }, 'getSupportedExtensions');
                try {
                  WObj.defineProperty(Ctor.prototype, 'getSupportedExtensions', { value: wrappedExts, writable: true, configurable: true });
                } catch {}
              }
              if (Ctor.prototype.getExtension && (blockedExts.size > 0 || blockedExtPrefixes.length > 0)) {
                const origGetExt = Ctor.prototype.getExtension;
                const wrappedExt = markNative(function getExtension(name) {
                  if (isExtBlocked(name)) return null;
                  return origGetExt.apply(this, arguments);
                }, 'getExtension');
                try {
                  WObj.defineProperty(Ctor.prototype, 'getExtension', { value: wrappedExt, writable: true, configurable: true });
                } catch {}
              }
            };
            patchWebGL(win.WebGLRenderingContext);
            patchWebGL(win.WebGL2RenderingContext);
          }

          // 2. WebGPU Adapter Alignment (eliminates WebGPU vs WebGL hardware cross-check mismatch!)
          if (CFG.gpuProfile && CFG.gpuProfile.webgpu && win.GPU && win.GPU.prototype && win.GPU.prototype.requestAdapter) {
            const wg = CFG.gpuProfile.webgpu;
            const origReq = win.GPU.prototype.requestAdapter;
            const wrappedReq = markNative(async function requestAdapter(options) {
              const adapter = await origReq.apply(this, arguments);
              if (!adapter) return adapter;
              const fakeInfo = WObj.create(win.GPUAdapterInfo ? win.GPUAdapterInfo.prototype : WObj.prototype);
              defineGetter(fakeInfo, 'vendor', wg.vendor || '');
              defineGetter(fakeInfo, 'architecture', wg.architecture || '');
              defineGetter(fakeInfo, 'device', wg.device || '');
              defineGetter(fakeInfo, 'description', wg.description || '');
              defineGetter(fakeInfo, 'subgroupMinSize', 32);
              defineGetter(fakeInfo, 'subgroupMaxSize', 32);
              defineGetter(fakeInfo, 'isFallbackAdapter', false);
              try {
                defineGetter(adapter, 'info', fakeInfo);
                if (typeof adapter.requestAdapterInfo === 'function') {
                  WObj.defineProperty(adapter, 'requestAdapterInfo', {
                    value: markNative(async function requestAdapterInfo() { return fakeInfo; }, 'requestAdapterInfo'),
                    configurable: true,
                  });
                }
              } catch {}
              return adapter;
            }, 'requestAdapter');
            try {
              WObj.defineProperty(win.GPU.prototype, 'requestAdapter', { value: wrappedReq, writable: true, configurable: true });
            } catch {}
          }

          // 3. Screen Fallback (ONLY when native C++ --fingerprint-screen-width/height not active, plus non-default DPR/colorDepth)
          if (!CFG.hasNativeScreen && CFG.screenW > 0 && CFG.screenH > 0 && win.Screen && win.Screen.prototype) {
            defineGetter(win.Screen.prototype, 'width', CFG.screenW);
            defineGetter(win.Screen.prototype, 'height', CFG.screenH);
            defineGetter(win.Screen.prototype, 'availWidth', CFG.screenW);
            defineGetter(win.Screen.prototype, 'availHeight', Math.max(200, CFG.screenH - 40));
          }
          if (CFG.colorDepth > 0 && win.Screen && win.Screen.prototype) {
            defineGetter(win.Screen.prototype, 'colorDepth', CFG.colorDepth);
            defineGetter(win.Screen.prototype, 'pixelDepth', CFG.colorDepth);
          }
          if (CFG.dpr > 0) {
            defineGetter(win, 'devicePixelRatio', CFG.dpr);
          }

          // 4. Navigator: deviceMemory, maxTouchPoints, doNotTrack, Battery & legacy userAgentData
          if (win.Navigator && win.Navigator.prototype) {
            const NavP = win.Navigator.prototype;
            if (CFG.deviceMemory > 0) {
              defineGetter(NavP, 'deviceMemory', CFG.deviceMemory);
            }
            if (CFG.isMobile) {
              defineGetter(NavP, 'maxTouchPoints', CFG.maxTouchPoints || 5);
            }
            if (CFG.doNotTrack === '1') {
              defineGetter(NavP, 'doNotTrack', '1');
            } else if (CFG.doNotTrack === '2') {
              defineGetter(NavP, 'doNotTrack', '0');
            }
            if (CFG.uaMeta && win.navigator && win.navigator.userAgentData) {
              const m = CFG.uaMeta;
              const fullVer = (m.fullVersionList && m.fullVersionList[0] && m.fullVersionList[0].version) || '';
              const fakeUad = {
                brands: m.brands || [],
                mobile: Boolean(m.mobile),
                platform: m.platform || 'Windows',
                toJSON: markNative(function toJSON() {
                  return { brands: m.brands || [], mobile: Boolean(m.mobile), platform: m.platform || 'Windows' };
                }, 'toJSON'),
                getHighEntropyValues: markNative(async function getHighEntropyValues(hints) {
                  const base = {
                    brands: m.brands || [],
                    mobile: Boolean(m.mobile),
                    platform: m.platform || 'Windows',
                  };
                  const map = {
                    architecture: m.architecture || 'x86',
                    bitness: m.bitness || '64',
                    fullVersionList: m.fullVersionList || [],
                    model: m.model || '',
                    platformVersion: m.platformVersion || '14.0.0',
                    uaFullVersion: fullVer,
                    wow64: Boolean(m.wow64),
                  };
                  for (const h of Array.isArray(hints) ? hints : []) {
                    if (h in map) base[h] = map[h];
                  }
                  return base;
                }, 'getHighEntropyValues'),
              };
              defineGetter(NavP, 'userAgentData', fakeUad);
            }

            // Battery isolation (matches BitBrowser: 100% plugged-in desktop on PC, seeded realistic level on Mobile)
            if (typeof NavP.getBattery === 'function') {
              const bRng = makeRng(CFG.seed ^ 0x2f6e2b1);
              const charging = CFG.isMobile ? bRng() > 0.65 : true;
              const level = CFG.isMobile ? Math.round((0.28 + bRng() * 0.68) * 100) / 100 : 1.0;
              const chargingTime = charging ? (level >= 1 ? 0 : Math.floor(600 + bRng() * 3600)) : Infinity;
              const dischargingTime = charging ? Infinity : Math.floor(3600 + bRng() * 18000);
              const fakeBattery = WObj.create(win.BatteryManager ? win.BatteryManager.prototype : win.EventTarget.prototype);
              defineGetter(fakeBattery, 'charging', charging);
              defineGetter(fakeBattery, 'chargingTime', chargingTime);
              defineGetter(fakeBattery, 'dischargingTime', dischargingTime);
              defineGetter(fakeBattery, 'level', level);
              defineGetter(fakeBattery, 'onchargingchange', null);
              defineGetter(fakeBattery, 'onchargingtimechange', null);
              defineGetter(fakeBattery, 'ondischargingtimechange', null);
              defineGetter(fakeBattery, 'onlevelchange', null);
              const wrappedGetBattery = markNative(async function getBattery() {
                return fakeBattery;
              }, 'getBattery');
              try {
                WObj.defineProperty(NavP, 'getBattery', { value: wrappedGetBattery, writable: true, configurable: true });
              } catch {}
            }
          }

          // 5. StorageQuota Isolation (prevents exact host SSD capacity cross-window correlation)
          if (win.StorageManager && win.StorageManager.prototype && win.StorageManager.prototype.estimate) {
            const rng = makeRng(CFG.seed ^ 0x6c8e9cf5);
            const tiersGb = [128, 256, 256, 512, 512, 1024, 2048];
            const chosenGb = tiersGb[Math.floor(rng() * tiersGb.length)];
            const jitterMb = Math.floor(rng() * 4096) - 2048;
            const seededQuota = Math.max(10737418240, Math.round((chosenGb * 0.6 * 1024 + jitterMb) * 1048576));
            const origEst = win.StorageManager.prototype.estimate;
            const wrappedEst = markNative(async function estimate() {
              const real = await origEst.apply(this, arguments);
              const usage = (real && Number(real.usage)) || 0;
              const quota = Math.max(seededQuota, usage + 1073741824);
              return WObj.assign({}, real, { quota, usage });
            }, 'estimate');
            try {
              WObj.defineProperty(win.StorageManager.prototype, 'estimate', { value: wrappedEst, writable: true, configurable: true });
            } catch {}
          }

          // 6. Permissions.query Alignment
          if (win.Permissions && win.Permissions.prototype && win.Permissions.prototype.query) {
            const origQuery = win.Permissions.prototype.query;
            const wrappedQuery = markNative(async function query(desc) {
              const res = await origQuery.apply(this, arguments);
              const name = desc && desc.name;
              let overrideState = '';
              if (name === 'geolocation') {
                if (CFG.positionMode === '1') overrideState = 'granted';
                else if (CFG.positionMode === '2') overrideState = 'denied';
              } else if (name === 'notifications' && CFG.disableNotifications) {
                overrideState = 'denied';
              }
              if (overrideState && res) {
                try { defineGetter(res, 'state', overrideState); } catch {}
              }
              return res;
            }, 'query');
            try {
              WObj.defineProperty(win.Permissions.prototype, 'query', { value: wrappedQuery, writable: true, configurable: true });
            } catch {}
          }

          // 7. Local Font Access API Guard
          if (CFG.fontType !== '1' && typeof win.queryLocalFonts === 'function') {
            const wrappedFonts = markNative(async function queryLocalFonts() {
              throw new WDOMException('Permission denied.', 'NotAllowedError');
            }, 'queryLocalFonts');
            try {
              WObj.defineProperty(win, 'queryLocalFonts', { value: wrappedFonts, writable: true, configurable: true });
            } catch {}
          }

          // 8. WebRTC Full 3-Mode Guard
          if (CFG.webRTCMode === '2') {
            try {
              WObj.defineProperty(win, 'RTCPeerConnection', { value: undefined, configurable: true });
              WObj.defineProperty(win, 'webkitRTCPeerConnection', { value: undefined, configurable: true });
              WObj.defineProperty(win, 'mozRTCPeerConnection', { value: undefined, configurable: true });
            } catch {}
          } else if (CFG.webRTCMode === '0' && CFG.exitIp && typeof win.RTCPeerConnection === 'function') {
            const ipRng = makeRng(CFG.seed ^ 0x4a7b2c1d);
            const fakeLanIp = '192.168.' + (1 + Math.floor(ipRng() * 250)) + '.' + (10 + Math.floor(ipRng() * 235));
            const publicIp = CFG.exitIp;
            const isPrivateIp = (ip) => /^(10\\.|192\\.168\\.|172\\.(1[6-9]|2\\d|3[01])\\.|127\\.|169\\.254\\.)/.test(ip);
            const rewriteSdp = (sdp) => {
              if (!sdp || typeof sdp !== 'string') return sdp;
              return sdp.replace(/\\b(?:\\d{1,3}\\.){3}\\d{1,3}\\b/g, (ip) => {
                if (ip === '0.0.0.0') return ip;
                return isPrivateIp(ip) ? fakeLanIp : publicIp;
              });
            };
            const patchDesc = (desc) => {
              if (!desc || !desc.sdp) return desc;
              return { type: desc.type, sdp: rewriteSdp(desc.sdp) };
            };
            const OrigRTC = win.RTCPeerConnection;
            const WRTCICECand = win.RTCIceCandidate;
            const patchCandidateEvent = (ev) => {
              if (!ev || !ev.candidate || !ev.candidate.candidate) return ev;
              const rewritten = rewriteSdp(ev.candidate.candidate);
              if (rewritten === ev.candidate.candidate) return ev;
              const newCand = new WRTCICECand({
                candidate: rewritten,
                sdpMid: ev.candidate.sdpMid,
                sdpMLineIndex: ev.candidate.sdpMLineIndex,
                usernameFragment: ev.candidate.usernameFragment,
              });
              return new Proxy(ev, {
                get(target, prop) {
                  if (prop === 'candidate') return newCand;
                  const val = Reflect.get(target, prop, target);
                  return typeof val === 'function' ? val.bind(target) : val;
                },
              });
            };
            const WrappedRTC = markNative(function RTCPeerConnection(config, constraints) {
              const pc = new OrigRTC(config, constraints);
              const origAdd = pc.addEventListener.bind(pc);
              WObj.defineProperty(pc, 'addEventListener', {
                value: markNative(function addEventListener(type, listener, opts) {
                  if (type === 'icecandidate' && typeof listener === 'function') {
                    return origAdd(type, function(ev) { return listener.call(this, patchCandidateEvent(ev)); }, opts);
                  }
                  return origAdd(type, listener, opts);
                }, 'addEventListener'),
                configurable: true,
              });
              let userOnIce = null;
              WObj.defineProperty(pc, 'onicecandidate', {
                get: markNative(function() { return userOnIce; }, 'get onicecandidate'),
                set: markNative(function(fn) {
                  userOnIce = fn;
                  const desc = WObj.getOwnPropertyDescriptor(OrigRTC.prototype, 'onicecandidate');
                  if (desc && desc.set) {
                    desc.set.call(pc, typeof fn === 'function' ? function(ev) { return fn.call(this, patchCandidateEvent(ev)); } : null);
                  }
                }, 'set onicecandidate'),
                configurable: true,
              });
              for (const prop of ['localDescription', 'currentLocalDescription', 'pendingLocalDescription']) {
                const desc = WObj.getOwnPropertyDescriptor(OrigRTC.prototype, prop);
                if (desc && desc.get) {
                  WObj.defineProperty(pc, prop, {
                    get: markNative(function() { return patchDesc(desc.get.call(pc)); }, 'get ' + prop),
                    configurable: true,
                  });
                }
              }
              return pc;
            }, 'RTCPeerConnection');
            WrappedRTC.prototype = OrigRTC.prototype;
            try {
              WObj.defineProperty(win, 'RTCPeerConnection', { value: WrappedRTC, writable: true, configurable: true });
              if (win.webkitRTCPeerConnection) {
                WObj.defineProperty(win, 'webkitRTCPeerConnection', { value: WrappedRTC, writable: true, configurable: true });
              }
            } catch {}
          }

          // 9. Deterministic Seed-Based MediaDevices Isolation
          if (CFG.mediaDeviceMode !== '1' && win.MediaDevices && win.MediaDevices.prototype && win.MediaDevices.prototype.enumerateDevices) {
            const rng = makeRng(CFG.seed ^ 0x51a7b3c9);
            const audioInCount = 1 + (Math.floor(rng() * 2));
            const audioOutCount = 1 + (Math.floor(rng() * 2));
            const videoInCount = rng() > 0.25 ? 1 : 0;
            const makeDevice = (kind, deviceId, groupId) => {
              const obj = WObj.create(win.MediaDeviceInfo ? win.MediaDeviceInfo.prototype : WObj.prototype);
              defineGetter(obj, 'deviceId', deviceId);
              defineGetter(obj, 'kind', kind);
              defineGetter(obj, 'label', '');
              defineGetter(obj, 'groupId', groupId);
              WObj.defineProperty(obj, 'toJSON', {
                value: markNative(function toJSON() {
                  return { deviceId, kind, label: '', groupId };
                }, 'toJSON'),
                configurable: true,
              });
              return obj;
            };
            const seededDevices = [];
            const sharedAudioGrp = hex64(rng);
            seededDevices.push(makeDevice('audioinput', 'default', sharedAudioGrp));
            for (let i = 0; i < audioInCount; i++) {
              seededDevices.push(makeDevice('audioinput', hex64(rng), i === 0 ? sharedAudioGrp : hex64(rng)));
            }
            for (let i = 0; i < videoInCount; i++) {
              seededDevices.push(makeDevice('videoinput', hex64(rng), hex64(rng)));
            }
            seededDevices.push(makeDevice('audiooutput', 'default', sharedAudioGrp));
            for (let i = 0; i < audioOutCount; i++) {
              seededDevices.push(makeDevice('audiooutput', hex64(rng), i === 0 ? sharedAudioGrp : hex64(rng)));
            }
            const wrappedEnum = markNative(async function enumerateDevices() {
              return seededDevices.slice();
            }, 'enumerateDevices');
            try {
              WObj.defineProperty(win.MediaDevices.prototype, 'enumerateDevices', { value: wrappedEnum, writable: true, configurable: true });
            } catch {}
          }

          // 10. Deterministic Seed-Based SpeechSynthesis Voices Isolation
          if (CFG.speechVoicesMode !== '1' && win.SpeechSynthesis && win.SpeechSynthesis.prototype && win.SpeechSynthesis.prototype.getVoices) {
            const origGetVoices = win.SpeechSynthesis.prototype.getVoices;
            const wrappedGetVoices = markNative(function getVoices() {
              const real = origGetVoices.call(this);
              if (!Array.isArray(real) || real.length <= 2) return real;
              const rng = makeRng(CFG.seed ^ 0x3b9aca07);
              const primaryLang = String((win.navigator && win.navigator.language) || 'en-US').toLowerCase().split('-')[0];
              const mustKeep = [];
              const pool = [];
              for (const v of real) {
                const vl = String(v.lang || '').toLowerCase();
                if (v.default || vl.startsWith(primaryLang)) mustKeep.push(v);
                else pool.push(v);
              }
              const selected = mustKeep.slice(0, Math.max(1, Math.min(mustKeep.length, 2 + Math.floor(rng() * 3))));
              for (const v of pool) {
                if (rng() < 0.45) selected.push(v);
              }
              return selected.length ? selected : real.slice(0, 2);
            }, 'getVoices');
            try {
              WObj.defineProperty(win.SpeechSynthesis.prototype, 'getVoices', { value: wrappedGetVoices, writable: true, configurable: true });
            } catch {}
          }

          // 11. Origin-Aware Port Scan Protection (HTTP/WS/DOM + CSS url() probes)
          const effHost = (() => {
            try {
              const p = win.location && win.location.protocol;
              if (p === 'http:' || p === 'https:') return win.location.hostname;
            } catch {}
            return rootOriginHost;
          })();
          if (CFG.portScanProtect && effHost && !isLoopbackHost(effHost)) {
            const allowPorts = new Set(Array.isArray(CFG.portWhitelist) ? CFG.portWhitelist : []);
            const baseHref = (() => {
              try {
                const h = win.location && win.location.href;
                return h && /^https?:/i.test(h) ? h : rootBaseHref;
              } catch {
                return rootBaseHref;
              }
            })();
            const isBlockedTarget = (rawUrl) => {
              if (!rawUrl) return false;
              try {
                const u = new URL(String(rawUrl), baseHref || 'https://invalid.local/');
                if (!/^(https?|wss?):$/i.test(u.protocol)) return false;
                if (!isLoopbackHost(u.hostname)) return false;
                const port = u.port ? Number(u.port) : (u.protocol === 'https:' || u.protocol === 'wss:' ? 443 : 80);
                return !allowPorts.has(port);
              } catch {
                return false;
              }
            };
            const hasBlockedCssUrl = (cssVal) => {
              if (!cssVal || typeof cssVal !== 'string') return false;
              if (!/url\\s*\\(/i.test(cssVal)) return false;
              const re = /url\\s*\\(\\s*['"]?([^'"\\)]+)['"]?\\s*\\)/gi;
              let m;
              while ((m = re.exec(cssVal)) !== null) {
                if (isBlockedTarget(m[1].trim())) return true;
              }
              return false;
            };

            if (typeof win.fetch === 'function') {
              const origFetch = win.fetch.bind(win);
              const wrappedFetch = markNative(function fetch(input, init) {
                const url = typeof input === 'string' ? input : (input && input.url);
                if (isBlockedTarget(url)) {
                  return Promise.reject(new WTypeError('Failed to fetch'));
                }
                return origFetch(input, init);
              }, 'fetch');
              try { WObj.defineProperty(win, 'fetch', { value: wrappedFetch, writable: true, configurable: true }); } catch {}
            }

            if (win.XMLHttpRequest && win.XMLHttpRequest.prototype && win.XMLHttpRequest.prototype.open) {
              const origOpen = win.XMLHttpRequest.prototype.open;
              const wrappedOpen = markNative(function open(method, url) {
                if (isBlockedTarget(url)) {
                  throw new WDOMException('Access to local network resource is blocked.', 'SecurityError');
                }
                return origOpen.apply(this, arguments);
              }, 'open');
              try { WObj.defineProperty(win.XMLHttpRequest.prototype, 'open', { value: wrappedOpen, writable: true, configurable: true }); } catch {}
            }

            if (typeof win.WebSocket === 'function') {
              const OrigWS = win.WebSocket;
              const WrappedWS = markNative(function WebSocket(url, protocols) {
                if (isBlockedTarget(url)) {
                  throw new WDOMException("Failed to construct 'WebSocket': The URL is blocked.", 'SecurityError');
                }
                return protocols !== undefined ? new OrigWS(url, protocols) : new OrigWS(url);
              }, 'WebSocket');
              WrappedWS.prototype = OrigWS.prototype;
              WrappedWS.CONNECTING = OrigWS.CONNECTING;
              WrappedWS.OPEN = OrigWS.OPEN;
              WrappedWS.CLOSING = OrigWS.CLOSING;
              WrappedWS.CLOSED = OrigWS.CLOSED;
              try { WObj.defineProperty(win, 'WebSocket', { value: WrappedWS, writable: true, configurable: true }); } catch {}
            }

            if (typeof win.EventSource === 'function') {
              const OrigES = win.EventSource;
              const WrappedES = markNative(function EventSource(url, init) {
                if (isBlockedTarget(url)) {
                  throw new WDOMException("Failed to construct 'EventSource': The URL is blocked.", 'SecurityError');
                }
                return init !== undefined ? new OrigES(url, init) : new OrigES(url);
              }, 'EventSource');
              WrappedES.prototype = OrigES.prototype;
              WrappedES.CONNECTING = OrigES.CONNECTING;
              WrappedES.OPEN = OrigES.OPEN;
              WrappedES.CLOSED = OrigES.CLOSED;
              try { WObj.defineProperty(win, 'EventSource', { value: WrappedES, writable: true, configurable: true }); } catch {}
            }

            if (win.Navigator && win.Navigator.prototype && typeof win.Navigator.prototype.sendBeacon === 'function') {
              const origBeacon = win.Navigator.prototype.sendBeacon;
              const wrappedBeacon = markNative(function sendBeacon(url, data) {
                if (isBlockedTarget(url)) return false;
                return origBeacon.apply(this, arguments);
              }, 'sendBeacon');
              try { WObj.defineProperty(win.Navigator.prototype, 'sendBeacon', { value: wrappedBeacon, writable: true, configurable: true }); } catch {}
            }

            const guardUrlProp = (Ctor, prop) => {
              if (!Ctor || !Ctor.prototype) return;
              const desc = WObj.getOwnPropertyDescriptor(Ctor.prototype, prop);
              if (!desc || !desc.set || !desc.get) return;
              const wrappedSet = markNative(function(val) {
                if (isBlockedTarget(val)) return;
                return desc.set.call(this, val);
              }, 'set ' + prop);
              try {
                WObj.defineProperty(Ctor.prototype, prop, { get: desc.get, set: wrappedSet, configurable: true, enumerable: true });
              } catch {}
            };
            guardUrlProp(win.HTMLImageElement, 'src');
            guardUrlProp(win.HTMLScriptElement, 'src');
            guardUrlProp(win.HTMLLinkElement, 'href');
            guardUrlProp(win.HTMLIFrameElement, 'src');
            guardUrlProp(win.HTMLObjectElement, 'data');
            guardUrlProp(win.HTMLEmbedElement, 'src');

            if (win.Element && win.Element.prototype && win.Element.prototype.setAttribute) {
              const origSetAttr = win.Element.prototype.setAttribute;
              const wrappedSetAttr = markNative(function setAttribute(name, value) {
                const n = String(name || '').toLowerCase();
                if ((n === 'src' || n === 'href' || n === 'data') && isBlockedTarget(value)) {
                  return;
                }
                if (n === 'style' && hasBlockedCssUrl(value)) {
                  return;
                }
                return origSetAttr.apply(this, arguments);
              }, 'setAttribute');
              try {
                WObj.defineProperty(win.Element.prototype, 'setAttribute', { value: wrappedSetAttr, writable: true, configurable: true });
              } catch {}
            }

            // Guard CSS background-image / cssText / setProperty localhost url() port probes
            if (win.CSSStyleDeclaration && win.CSSStyleDeclaration.prototype) {
              const cssProto = win.CSSStyleDeclaration.prototype;
              if (typeof cssProto.setProperty === 'function') {
                const origSetProp = cssProto.setProperty;
                const wrappedSetProp = markNative(function setProperty(prop, value, priority) {
                  if (hasBlockedCssUrl(value)) return;
                  return origSetProp.apply(this, arguments);
                }, 'setProperty');
                try {
                  WObj.defineProperty(cssProto, 'setProperty', { value: wrappedSetProp, writable: true, configurable: true });
                } catch {}
              }
              const cssTextDesc = WObj.getOwnPropertyDescriptor(cssProto, 'cssText');
              if (cssTextDesc && cssTextDesc.set && cssTextDesc.get) {
                const wrappedCssTextSet = markNative(function(val) {
                  if (hasBlockedCssUrl(val)) return;
                  return cssTextDesc.set.call(this, val);
                }, 'set cssText');
                try {
                  WObj.defineProperty(cssProto, 'cssText', { get: cssTextDesc.get, set: wrappedCssTextSet, configurable: true, enumerable: true });
                } catch {}
              }
            }
            // Note: Do NOT wrap HTMLElement.prototype.style in a JS Proxy — Google BotGuard & anti-bot VMs
            // inspect CSSStyleDeclaration internal slots and immediately flag Proxy-wrapped el.style as tampered.
          }

          // 12. Same-Origin about:blank / srcdoc Iframe & Popup Realm Guard
          // Prevents CreepJS / Cloudflare / DataDome from reading clean unpatched prototypes via iframe.contentWindow!
          if (win.HTMLIFrameElement && win.HTMLIFrameElement.prototype) {
            const cwDesc = WObj.getOwnPropertyDescriptor(win.HTMLIFrameElement.prototype, 'contentWindow');
            if (cwDesc && cwDesc.get) {
              const origCwGet = cwDesc.get;
              try {
                WObj.defineProperty(win.HTMLIFrameElement.prototype, 'contentWindow', {
                  get: markNative(function() {
                    const cw = origCwGet.call(this);
                    if (cw) applyToRealm(cw);
                    return cw;
                  }, 'get contentWindow'),
                  configurable: true,
                  enumerable: true,
                });
              } catch {}
            }
            const cdDesc = WObj.getOwnPropertyDescriptor(win.HTMLIFrameElement.prototype, 'contentDocument');
            if (cdDesc && cdDesc.get) {
              const origCdGet = cdDesc.get;
              try {
                WObj.defineProperty(win.HTMLIFrameElement.prototype, 'contentDocument', {
                  get: markNative(function() {
                    const cd = origCdGet.call(this);
                    if (cd && cd.defaultView) applyToRealm(cd.defaultView);
                    return cd;
                  }, 'get contentDocument'),
                  configurable: true,
                  enumerable: true,
                });
              } catch {}
            }
          }
          if (win.HTMLObjectElement && win.HTMLObjectElement.prototype) {
            const ocwDesc = WObj.getOwnPropertyDescriptor(win.HTMLObjectElement.prototype, 'contentWindow');
            if (ocwDesc && ocwDesc.get) {
              const origOcwGet = ocwDesc.get;
              try {
                WObj.defineProperty(win.HTMLObjectElement.prototype, 'contentWindow', {
                  get: markNative(function() {
                    const cw = origOcwGet.call(this);
                    if (cw) applyToRealm(cw);
                    return cw;
                  }, 'get contentWindow'),
                  configurable: true,
                  enumerable: true,
                });
              } catch {}
            }
          }
          if (typeof win.open === 'function') {
            const origWinOpen = win.open;
            const wrappedWinOpen = markNative(function open() {
              const popup = origWinOpen.apply(this, arguments);
              if (popup) applyToRealm(popup);
              return popup;
            }, 'open');
            try {
              WObj.defineProperty(win, 'open', { value: wrappedWinOpen, writable: true, configurable: true });
            } catch {}
          }
        };

        applyToRealm(window);
      })();
    `;
  }

  _startBrowserCdpController(browserWsUrl, { uaOverride, fingerprintScript, workerFingerprintScript, autoFillScript, geolocation, isMobile } = {}) {
    if (!browserWsUrl || (!uaOverride && !fingerprintScript && !workerFingerprintScript && !autoFillScript && !geolocation && !isMobile)) return null;
    try {
      const u = new URL(browserWsUrl);
      const socket = net.connect(Number(u.port), u.hostname);
      const key = crypto.randomBytes(16).toString('base64');
      let upgraded = false;
      let buf = Buffer.alloc(0);
      let msgChunks = [];
      let seq = 1;
      const attached = new Set();

      const sendFrame = (text) => {
        if (socket.destroyed) return;
        const payload = Buffer.from(text, 'utf8');
        const mask = crypto.randomBytes(4);
        let header;
        if (payload.length < 126) {
          header = Buffer.alloc(2);
          header[0] = 0x81;
          header[1] = 0x80 | payload.length;
        } else if (payload.length < 65536) {
          header = Buffer.alloc(4);
          header[0] = 0x81;
          header[1] = 0x80 | 126;
          header.writeUInt16BE(payload.length, 2);
        } else {
          header = Buffer.alloc(10);
          header[0] = 0x81;
          header[1] = 0x80 | 127;
          header.writeBigUInt64BE(BigInt(payload.length), 2);
        }
        const masked = Buffer.alloc(payload.length);
        for (let i = 0; i < payload.length; i++) masked[i] = payload[i] ^ mask[i & 3];
        try { socket.write(Buffer.concat([header, mask, masked])); } catch {}
      };

      const sendCdp = (method, params = {}, sessionId) => {
        const id = seq++;
        const msg = sessionId ? { id, method, params, sessionId } : { id, method, params };
        sendFrame(JSON.stringify(msg));
        return id;
      };
      const pendingResumeById = new Map(); // cdpId -> sessionId to resume once setup ack arrives

      socket.on('connect', () => {
        try { socket.setNoDelay(true); } catch {}
        socket.write(
          `GET ${u.pathname}${u.search} HTTP/1.1\r\n` +
          `Host: ${u.host}\r\n` +
          `Upgrade: websocket\r\n` +
          `Connection: Upgrade\r\n` +
          `Sec-WebSocket-Key: ${key}\r\n` +
          `Sec-WebSocket-Version: 13\r\n\r\n`
        );
      });

      socket.on('data', (chunk) => {
        buf = Buffer.concat([buf, chunk]);
        if (!upgraded) {
          const idx = buf.indexOf('\r\n\r\n');
          if (idx === -1) return;
          const head = buf.slice(0, idx).toString('utf8');
          if (!head.includes(' 101 ')) {
            try { socket.destroy(); } catch {}
            return;
          }
          upgraded = true;
          buf = buf.slice(idx + 4);
          const needsDebuggerPause = Boolean(uaOverride || fingerprintScript || workerFingerprintScript || autoFillScript);
          // Only pause new targets on start when legacy JS/UA injection is actually required;
          // on native C++ kernels, stay passive (waitForDebuggerOnStart: false) so Google BotGuard sees zero debugger pauses.
          sendCdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: needsDebuggerPause, flatten: true });
        }

        while (buf.length >= 2) {
          const b0 = buf[0];
          const b1 = buf[1];
          const fin = (b0 & 0x80) !== 0;
          const opcode = b0 & 0x0f;
          const masked = (b1 & 0x80) !== 0;
          let len = b1 & 0x7f;
          let offset = 2;
          if (len === 126) {
            if (buf.length < 4) return;
            len = buf.readUInt16BE(2);
            offset = 4;
          } else if (len === 127) {
            if (buf.length < 10) return;
            len = Number(buf.readBigUInt64BE(2));
            offset = 10;
          }
          const maskLen = masked ? 4 : 0;
          if (buf.length < offset + maskLen + len) return;
          let payload = buf.slice(offset + maskLen, offset + maskLen + len);
          if (masked) {
            const m = buf.slice(offset, offset + 4);
            const unmasked = Buffer.alloc(len);
            for (let i = 0; i < len; i++) unmasked[i] = payload[i] ^ m[i & 3];
            payload = unmasked;
          }
          buf = buf.slice(offset + maskLen + len);

          if (opcode === 0x08) {
            try { socket.destroy(); } catch {}
            return;
          }
          if (opcode === 0x09) {
            try { socket.write(Buffer.from([0x8a, 0x80, 0, 0, 0, 0])); } catch {}
            continue;
          }
          if (opcode === 0x01 || opcode === 0x00) {
            msgChunks.push(payload);
            if (fin) {
              const full = Buffer.concat(msgChunks).toString('utf8');
              msgChunks = [];
              try {
                const m = JSON.parse(full);
                if (m.id && pendingResumeById.has(m.id)) {
                  const resumeSid = pendingResumeById.get(m.id);
                  pendingResumeById.delete(m.id);
                  sendCdp('Runtime.runIfWaitingForDebugger', {}, resumeSid);
                } else if (m.method === 'Target.attachedToTarget') {
                  const sid = m.params?.sessionId;
                  const ttype = m.params?.targetInfo?.type;
                  const targetUrl = String(m.params?.targetInfo?.url || '');
                  const waiting = Boolean(m.params?.waitingForDebugger);
                  const needsDebuggerPause = Boolean(uaOverride || fingerprintScript || workerFingerprintScript || autoFillScript);
                  const isSensitiveAuthTarget = /^https:\/\/(?:accounts\.google\.com|challenges\.cloudflare\.com)\//i.test(targetUrl);
                  if (sid && !attached.has(sid)) {
                    attached.add(sid);
                    let lastSetupId = 0;
                    if (ttype === 'page' || (needsDebuggerPause && ttype === 'iframe')) {
                      if (needsDebuggerPause && !isSensitiveAuthTarget) {
                        lastSetupId = sendCdp('Page.enable', {}, sid);
                      }
                      if (uaOverride) {
                        lastSetupId = sendCdp('Emulation.setUserAgentOverride', uaOverride, sid);
                      }
                      if (isMobile && !isSensitiveAuthTarget) {
                        lastSetupId = sendCdp('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, sid);
                      }
                      if (!isSensitiveAuthTarget && geolocation && Number.isFinite(Number(geolocation.latitude)) && Number.isFinite(Number(geolocation.longitude))) {
                        lastSetupId = sendCdp(
                          'Emulation.setGeolocationOverride',
                          {
                            latitude: Number(geolocation.latitude),
                            longitude: Number(geolocation.longitude),
                            accuracy: Number(geolocation.accuracy || 100),
                          },
                          sid
                        );
                      }
                      if (fingerprintScript && !isSensitiveAuthTarget) {
                        lastSetupId = sendCdp('Page.addScriptToEvaluateOnNewDocument', { source: fingerprintScript }, sid);
                      }
                      if (autoFillScript && !isSensitiveAuthTarget) {
                        lastSetupId = sendCdp('Page.addScriptToEvaluateOnNewDocument', { source: autoFillScript }, sid);
                      }
                      if (needsDebuggerPause && !waiting && /^file:/i.test(targetUrl) && fingerprintScript) {
                        sendCdp('Runtime.evaluate', { expression: fingerprintScript }, sid);
                        sendCdp('Runtime.evaluate', { expression: 'window.__fbRefreshLiveFingerprint && window.__fbRefreshLiveFingerprint();' }, sid);
                      }
                      if (needsDebuggerPause) {
                        lastSetupId = sendCdp('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, sid);
                      }
                    } else if (needsDebuggerPause && (ttype === 'worker' || ttype === 'service_worker' || ttype === 'shared_worker')) {
                      if (uaOverride) {
                        lastSetupId = sendCdp('Emulation.setUserAgentOverride', uaOverride, sid);
                      }
                      // Queue workerFingerprintScript on the paused worker session, then let runIfWaitingForDebugger
                      // release the pause without deadlocking on Runtime.evaluate waiting for the worker thread!
                      if (workerFingerprintScript) {
                        sendCdp('Runtime.evaluate', { expression: workerFingerprintScript }, sid);
                      }
                    }
                    if (waiting) {
                      if (lastSetupId > 0) {
                        pendingResumeById.set(lastSetupId, sid);
                      } else {
                        sendCdp('Runtime.runIfWaitingForDebugger', {}, sid);
                      }
                    } else {
                      // Chromium 148+ Target.setAutoAttach can stall newly created window.open() popups
                      // on about:blank even when waitForDebuggerOnStart=false and waitingForDebugger=false.
                      // Always issue Runtime.runIfWaitingForDebugger (a safe no-op if not paused) so popups navigate normally.
                      sendCdp('Runtime.runIfWaitingForDebugger', {}, sid);
                    }
                  } else if (sid) {
                    sendCdp('Runtime.runIfWaitingForDebugger', {}, sid);
                  }
                }
              } catch {}
            }
          }
        }
      });

      socket.on('error', () => {});
      return {
        close: () => {
          try { socket.destroy(); } catch {}
        },
      };
    } catch {
      return null;
    }
  }

  _prepareAutoFillExtension(profile, globalCreds = []) {
    const contentJs = this._buildAutoFillScript(profile, globalCreds);
    if (!contentJs) return '';
    const extDir = path.join(this.userDataDir, 'AutoFillExt', profile.id);
    fs.mkdirSync(extDir, { recursive: true });
    fs.writeFileSync(
      path.join(extDir, 'manifest.json'),
      JSON.stringify(
        {
          manifest_version: 3,
          name: 'FingerBox AutoFill Helper',
          version: '1.1.0',
          content_scripts: [
            {
              matches: ['http://*/*', 'https://*/*'],
              js: ['content.js'],
              run_at: 'document_idle',
              all_frames: true,
            },
          ],
        },
        null,
        2
      )
    );
    fs.writeFileSync(path.join(extDir, 'content.js'), contentJs, 'utf8');
    return extDir;
  }

  _injectBookmarks(userDataDir, bookmarks, mode = 'merge') {
    try {
      const defDir = path.join(userDataDir, 'Default');
      fs.mkdirSync(defDir, { recursive: true });
      const bmPath = path.join(defDir, 'Bookmarks');
      let existing = {
        roots: {
          bookmark_bar: { children: [], name: 'Bookmarks bar', type: 'folder' },
          other: { children: [], name: 'Other bookmarks', type: 'folder' },
          synced: { children: [], name: 'Mobile bookmarks', type: 'folder' },
        },
        version: 1,
      };
      if (mode === 'merge' && fs.existsSync(bmPath)) {
        try {
          existing = JSON.parse(fs.readFileSync(bmPath, 'utf8'));
        } catch {}
      }
      if (!existing.roots) existing.roots = {};
      if (!existing.roots.bookmark_bar) {
        existing.roots.bookmark_bar = { children: [], name: 'Bookmarks bar', type: 'folder' };
      }
      const bar = existing.roots.bookmark_bar.children || [];
      const seen = new Set(bar.map((c) => c.url));
      let nextId = bar.length + 10;
      for (const bm of bookmarks) {
        if (!bm.url || seen.has(bm.url)) continue;
        bar.push({
          id: String(nextId++),
          name: bm.title || bm.url,
          type: 'url',
          url: bm.url,
        });
        seen.add(bm.url);
      }
      existing.roots.bookmark_bar.children = bar;
      fs.writeFileSync(bmPath, JSON.stringify(existing, null, 2), 'utf8');
    } catch {}
  }

  // ==================== 1-to-N Window Synchronizer Engine (1:1 BitBrowser) ====================

  getOpenedWindows() {
    return Array.from(this.running.values()).map((r) => ({
      id: r.id,
      seq: r.seq,
      pid: r.pid,
      http: r.http,
      ws: r.ws,
    }));
  }

  getSyncStatus() {
    return {
      active: this.syncState.active,
      paused: this.syncState.paused,
      masterId: this.syncState.masterId,
      followerIds: [...this.syncState.followerIds],
      clickDelayMin: this.syncState.clickDelayMin,
      clickDelayMax: this.syncState.clickDelayMax,
      typingDelayMs: this.syncState.typingDelayMs,
    };
  }

  async _cdpEvalOnBrowser(browserId, expression) {
    const info = this.running.get(browserId);
    if (!info) return null;
    const page = await cdpGetFirstPage(info.http).catch(() => null);
    if (!page || !page.webSocketDebuggerUrl) return null;
    return cdpSend(page.webSocketDebuggerUrl, 'Runtime.evaluate', {
      expression,
      awaitPromise: false,
      returnByValue: true,
    }).catch(() => null);
  }

  async _cdpDispatchMouse(browserId, type, x, y, button = 'left', clickCount = 1) {
    const info = this.running.get(browserId);
    if (!info) return;
    const page = await cdpGetFirstPage(info.http).catch(() => null);
    if (!page || !page.webSocketDebuggerUrl) return;
    await cdpSend(page.webSocketDebuggerUrl, 'Input.dispatchMouseEvent', {
      type,
      x: Math.round(x),
      y: Math.round(y),
      button,
      clickCount,
    }).catch(() => {});
  }

  async startSync({ masterId, followerIds, clickDelayMin = 0, clickDelayMax = 150, typingDelayMs = 60, autoArrange = false }) {
    if (!masterId || !this.running.has(masterId)) {
      throw new Error('请先选择已打开的主控窗口');
    }
    const validFollowers = (followerIds || []).filter((id) => id !== masterId && this.running.has(id));
    if (validFollowers.length === 0) {
      throw new Error('请至少选择 2 个已打开窗口进行同步');
    }
    this.stopSync();

    this.syncState = {
      active: true,
      paused: false,
      masterId,
      followerIds: validFollowers,
      clickDelayMin: Math.max(0, Number(clickDelayMin) || 0),
      clickDelayMax: Math.max(0, Number(clickDelayMax) || 0),
      typingDelayMs: Math.max(0, Number(typingDelayMs) || 60),
      masterWs: null,
      pollTimer: null,
      lastMasterUrl: '',
    };

    if (autoArrange) {
      const seqs = [masterId, ...validFollowers]
        .map((id) => this.running.get(id)?.seq)
        .filter(Boolean);
      await this.arrangeFlexable(seqs, 'asc').catch(() => {});
    }

    // Install lightweight event capture hook inside Master window & poll event queue every 120ms
    const installHook = async () => {
      await this._cdpEvalOnBrowser(
        masterId,
        `(() => {
          if (window.__fbSyncHooked) return true;
          window.__fbSyncHooked = true;
          window.__fbSyncQ = [];
          document.addEventListener('click', (e) => {
            window.__fbSyncQ.push({ t: 'click', x: e.clientX, y: e.clientY });
          }, true);
          document.addEventListener('wheel', (e) => {
            window.__fbSyncQ.push({ t: 'wheel', dx: e.deltaX, dy: e.deltaY });
          }, { capture: true, passive: true });
          document.addEventListener('input', (e) => {
            const el = e.target;
            if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA')) {
              window.__fbSyncQ.push({ t: 'input', val: el.value, name: el.name || '', id: el.id || '', type: el.type || '' });
            }
          }, true);
          return true;
        })()`
      );
    };
    await installHook();

    this.syncState.pollTimer = setInterval(async () => {
      if (!this.syncState.active || this.syncState.paused) return;
      if (!this.running.has(this.syncState.masterId)) {
        this.stopSync();
        return;
      }
      try {
        await installHook();
        const res = await this._cdpEvalOnBrowser(
          this.syncState.masterId,
          `(() => { const q = window.__fbSyncQ || []; window.__fbSyncQ = []; return { url: location.href, events: q }; })()`
        );
        const val = res && res.result && res.result.value;
        if (!val) return;
        const events = Array.isArray(val.events) ? val.events : [];
        if (events.length === 0) return;

        for (const fid of this.syncState.followerIds) {
          if (!this.running.has(fid)) continue;
          const minD = this.syncState.clickDelayMin;
          const maxD = Math.max(minD, this.syncState.clickDelayMax);
          const delay = maxD > 0 ? minD + Math.floor(Math.random() * (maxD - minD + 1)) : 0;
          setTimeout(async () => {
            for (const ev of events) {
              if (ev.t === 'click') {
                await this._cdpDispatchMouse(fid, 'mousePressed', ev.x, ev.y, 'left', 1);
                await this._cdpDispatchMouse(fid, 'mouseReleased', ev.x, ev.y, 'left', 1);
              } else if (ev.t === 'wheel') {
                await this._cdpEvalOnBrowser(fid, `window.scrollBy(${Number(ev.dx) || 0}, ${Number(ev.dy) || 0})`);
              } else if (ev.t === 'input') {
                await this._cdpEvalOnBrowser(
                  fid,
                  `(() => {
                    let el = document.activeElement;
                    if (!el || (el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA')) {
                      el = ${ev.id ? `document.getElementById(${JSON.stringify(ev.id)})` : 'null'} ||
                           ${ev.name ? `document.querySelector('[name=' + JSON.stringify(${JSON.stringify(ev.name)}) + ']')` : 'null'} ||
                           document.querySelector('input:not([type=hidden]),textarea');
                    }
                    if (el) {
                      el.value = ${JSON.stringify(ev.val || '')};
                      el.dispatchEvent(new Event('input', { bubbles: true }));
                    }
                  })()`
                );
              }
            }
          }, delay);
        }
      } catch {}
    }, 120);

    return this.getSyncStatus();
  }

  stopSync() {
    if (this.syncState.pollTimer) {
      clearInterval(this.syncState.pollTimer);
      this.syncState.pollTimer = null;
    }
    this.syncState.active = false;
    this.syncState.paused = false;
    return this.getSyncStatus();
  }

  togglePauseSync(paused) {
    if (this.syncState.active) {
      this.syncState.paused = Boolean(paused);
    }
    return this.getSyncStatus();
  }

  async syncInputText({ mode = 'unified', text = '', lines = [], clearBefore = false }) {
    const targets = this.syncState.active
      ? [this.syncState.masterId, ...this.syncState.followerIds]
      : Array.from(this.running.keys());
    if (targets.length === 0) throw new Error('没有已打开的窗口');

    let count = 0;
    for (let i = 0; i < targets.length; i++) {
      const id = targets[i];
      if (!this.running.has(id)) continue;
      let val = text;
      if (mode === 'diff' && Array.isArray(lines) && lines.length > 0) {
        val = lines[i % lines.length];
      }
      await this._cdpEvalOnBrowser(
        id,
        `(() => {
          const el = (document.activeElement && (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'TEXTAREA' || document.activeElement.isContentEditable))
            ? document.activeElement
            : document.querySelector('input:not([type=hidden]),textarea');
          if (!el) return false;
          el.focus();
          const nextVal = ${clearBefore ? '""' : '(el.value || "")'} + ${JSON.stringify(val)};
          if ('value' in el) {
            el.value = nextVal;
          } else {
            el.textContent = nextVal;
          }
          el.dispatchEvent(new Event('input', { bubbles: true }));
          el.dispatchEvent(new Event('change', { bubbles: true }));
          return true;
        })()`
      );
      count++;
    }
    return { count };
  }

  async syncTabsAction({ action, urls = [], openFirstInCurrent = false }) {
    const targets = this.syncState.active
      ? [this.syncState.masterId, ...this.syncState.followerIds]
      : Array.from(this.running.keys());
    if (targets.length === 0) throw new Error('没有已打开的窗口');

    if (action === 'sync_from_master') {
      const masterId = this.syncState.masterId || targets[0];
      const mInfo = this.running.get(masterId);
      const mPage = mInfo ? await cdpGetFirstPage(mInfo.http).catch(() => null) : null;
      const masterUrl = mPage && mPage.url ? mPage.url : '';
      if (!masterUrl) throw new Error('未能获取主控窗口当前网址');
      for (const fid of targets) {
        if (fid === masterId) continue;
        const fInfo = this.running.get(fid);
        const fPage = fInfo ? await cdpGetFirstPage(fInfo.http).catch(() => null) : null;
        if (fPage && fPage.webSocketDebuggerUrl) {
          await cdpSend(fPage.webSocketDebuggerUrl, 'Page.navigate', { url: masterUrl }).catch(() => {});
        }
      }
      return { syncedUrl: masterUrl };
    }

    if (action === 'open_urls') {
      const cleanUrls = (urls || [])
        .map((u) => String(u).trim())
        .filter(Boolean)
        .map((u) => (u.startsWith('http://') || u.startsWith('https://') ? u : `https://${u}`));
      if (!cleanUrls.length) throw new Error('请先输入 URL');
      for (const tid of targets) {
        const info = this.running.get(tid);
        if (!info) continue;
        for (let i = 0; i < cleanUrls.length; i++) {
          const u = cleanUrls[i];
          if (i === 0 && openFirstInCurrent) {
            const p = await cdpGetFirstPage(info.http).catch(() => null);
            if (p && p.webSocketDebuggerUrl) {
              await cdpSend(p.webSocketDebuggerUrl, 'Page.navigate', { url: u }).catch(() => {});
            }
          } else {
            await cdpSend(info.ws, 'Target.createTarget', { url: u }).catch(() => {});
          }
        }
      }
      return { opened: cleanUrls.length };
    }

    if (action === 'close_others' || action === 'close_blank') {
      for (const tid of targets) {
        const info = this.running.get(tid);
        if (!info) continue;
        const listRes = await new Promise((resolve) => {
          http
            .get(`${info.http}/json/list`, (res) => {
              const chunks = [];
              res.on('data', (c) => chunks.push(c));
              res.on('end', () => {
                try { resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))); } catch { resolve([]); }
              });
            })
            .on('error', () => resolve([]));
        });
        const pages = (listRes || []).filter((t) => t.type === 'page');
        for (let i = 0; i < pages.length; i++) {
          const p = pages[i];
          const shouldClose =
            (action === 'close_others' && i > 0) ||
            (action === 'close_blank' && (p.url === 'about:blank' || p.url === 'chrome://newtab/'));
          if (shouldClose && pages.length > 1) {
            await cdpSend(info.ws, 'Target.closeTarget', { targetId: p.id }).catch(() => {});
          }
        }
      }
      return { ok: true };
    }

    if (action === 'activate_all') {
      for (const tid of targets) {
        await this.bringToFront(tid).catch(() => {});
      }
      return { ok: true };
    }

    return { ok: true };
  }

  // ==================== Step 10: RPA Automation & Cookie Robot ====================

  async runRpaTask(task) {
    if (!task || !task.id) throw new Error('无效的 RPA 任务');
    const browserIds = Array.isArray(task.browserIds) ? task.browserIds.filter(Boolean) : [];
    if (!browserIds.length) throw new Error('该任务未绑定任何浏览器窗口');

    this._rpaAbort = this._rpaAbort || new Set();
    this._rpaAbort.delete(task.id);

    const concurrency = Math.max(1, Math.min(10, Number(task.concurrency) || 2));
    const timeoutSec = Math.max(10, Number(task.timeoutSec) || 120);
    const steps = Array.isArray(task.steps) ? task.steps : [];

    await this._api('/rpa/status', 'POST', { id: task.id, status: 'running', touch_run: true }).catch(() => {});

    const logStep = (browserId, status, content) =>
      this._api('/rpa/log/add', 'POST', {
        taskId: task.id,
        browserId: browserId || '',
        browserSeq: 0,
        status,
        content,
      }).catch(() => {});

    const runOne = async (bid) => {
      if (this._rpaAbort.has(task.id)) return;
      const started = Date.now();
      let openedByRpa = false;
      try {
        let info = this.running.get(bid);
        if (!info) {
          await logStep(bid, 'info', '正在启动浏览器窗口...');
          info = await this.openBrowser(bid, []);
          openedByRpa = true;
          await new Promise((r) => setTimeout(r, 1500));
        }

        const page = await cdpGetFirstPage(info.http);
        if (!page || !page.webSocketDebuggerUrl) {
          throw new Error('无法连接窗口 CDP 调试页面');
        }
        const ws = page.webSocketDebuggerUrl;

        for (let idx = 0; idx < steps.length; idx++) {
          if (this._rpaAbort.has(task.id)) {
            await logStep(bid, 'stopped', '任务被手动停止');
            break;
          }
          if ((Date.now() - started) / 1000 > timeoutSec) {
            throw new Error(`执行超时 (${timeoutSec}s)`);
          }
          const st = steps[idx] || {};
          const typ = String(st.type || 'open_url');
          if (typ === 'open_url' || typ === 'url') {
            const rawUrl = String(st.url || st.value || '').trim();
            if (rawUrl) {
              const targetUrl = rawUrl.startsWith('http://') || rawUrl.startsWith('https://') ? rawUrl : `https://${rawUrl}`;
              await cdpSend(ws, 'Page.navigate', { url: targetUrl });
              await logStep(bid, 'info', `步骤 ${idx + 1}: 访问 ${targetUrl}`);
              const waitMs = Math.max(1000, Number(st.waitMs) || (task.taskType === 'cookie_robot' ? 3500 : 2000));
              await new Promise((r) => setTimeout(r, waitMs));
            }
          } else if (typ === 'delay' || typ === 'wait') {
            const ms = Math.max(200, Number(st.ms || st.value) || 2000);
            await logStep(bid, 'info', `步骤 ${idx + 1}: 等待 ${ms}ms`);
            await new Promise((r) => setTimeout(r, ms));
          } else if (typ === 'scroll') {
            const px = Number(st.pixels || st.value) || 600;
            await cdpSend(ws, 'Runtime.evaluate', {
              expression: `window.scrollBy({ top: ${px}, behavior: 'smooth' })`,
            });
            await logStep(bid, 'info', `步骤 ${idx + 1}: 滚动页面 ${px}px`);
            await new Promise((r) => setTimeout(r, 800));
          } else if (typ === 'click' && st.selector) {
            const sel = JSON.stringify(String(st.selector));
            await cdpSend(ws, 'Runtime.evaluate', {
              expression: `(() => { const el = document.querySelector(${sel}); if (el) el.click(); return !!el; })()`,
            });
            await logStep(bid, 'info', `步骤 ${idx + 1}: 点击元素 ${st.selector}`);
            await new Promise((r) => setTimeout(r, 600));
          } else if (typ === 'input' && st.selector) {
            const sel = JSON.stringify(String(st.selector));
            const val = JSON.stringify(String(st.text || st.value || ''));
            await cdpSend(ws, 'Runtime.evaluate', {
              expression: `(() => { const el = document.querySelector(${sel}); if (el) { el.focus(); el.value = ${val}; el.dispatchEvent(new Event('input', { bubbles: true })); } return !!el; })()`,
            });
            await logStep(bid, 'info', `步骤 ${idx + 1}: 填写元素 ${st.selector}`);
            await new Promise((r) => setTimeout(r, 500));
          } else if (typ === 'eval' && st.script) {
            await cdpSend(ws, 'Runtime.evaluate', { expression: String(st.script) });
            await logStep(bid, 'info', `步骤 ${idx + 1}: 执行自定义脚本`);
          }
        }

        if (!this._rpaAbort.has(task.id)) {
          await logStep(bid, 'success', `执行完成 (耗时 ${((Date.now() - started) / 1000).toFixed(1)}s)`);
        }
      } catch (err) {
        await logStep(bid, 'error', `执行失败: ${String(err.message || err)}`);
      } finally {
        if (openedByRpa && task.autoClose !== false) {
          await this.closeBrowser(bid).catch(() => {});
        }
      }
    };

    // Run with bounded concurrency
    const queue = [...browserIds];
    const workers = Array.from({ length: Math.min(concurrency, queue.length) }, async () => {
      while (queue.length > 0 && !this._rpaAbort.has(task.id)) {
        const nextId = queue.shift();
        if (nextId) await runOne(nextId);
      }
    });
    await Promise.all(workers);

    await this._api('/rpa/status', 'POST', { id: task.id, status: 'idle', touch_run: false }).catch(() => {});
    return { taskId: task.id, total: browserIds.length };
  }

  stopRpaTask(taskId) {
    this._rpaAbort = this._rpaAbort || new Set();
    if (taskId) this._rpaAbort.add(taskId);
    return { stopped: true };
  }

  // ==================== Local-Only Cookie Storage (Never Uploaded to Server) ====================

  _localCookieDir() {
    const dir = path.join(this.userDataDir, 'LocalCookies');
    fs.mkdirSync(dir, { recursive: true });
    return dir;
  }

  _localCookieFile(id) {
    const safeId = String(id || '').replace(/[^a-zA-Z0-9_-]/g, '');
    return path.join(this._localCookieDir(), `${safeId}.json`);
  }

  _localCookieBackupFile(id) {
    const safeId = String(id || '').replace(/[^a-zA-Z0-9_-]/g, '');
    return path.join(this._localCookieDir(), `${safeId}.backup.json`);
  }

  saveLocalProfileCookie(id, cookieStr) {
    if (!id) return false;
    const fp = this._localCookieFile(id);
    const val = String(cookieStr || '').trim();
    if (!val) {
      try { if (fs.existsSync(fp)) fs.rmSync(fp, { force: true }); } catch {}
      return true;
    }
    fs.writeFileSync(fp, val, 'utf8');
    return true;
  }

  getLocalProfileCookie(id) {
    if (!id) return '';
    const fp = this._localCookieFile(id);
    try {
      if (fs.existsSync(fp)) return fs.readFileSync(fp, 'utf8');
    } catch {}
    return '';
  }

  backupLocalProfileCookie(id, cookieStr) {
    if (!id) throw new Error('缺少窗口 ID');
    const val = String(cookieStr || '').trim() || this.getLocalProfileCookie(id);
    const createdTime = new Date().toISOString().replace('T', ' ').slice(0, 19);
    const payload = { id, cookiesJson: val, createdTime };
    fs.writeFileSync(this._localCookieBackupFile(id), JSON.stringify(payload), 'utf8');
    return { id, createdTime };
  }

  async restoreLocalProfileCookie(id) {
    if (!id) throw new Error('缺少窗口 ID');
    const bp = this._localCookieBackupFile(id);
    if (!fs.existsSync(bp)) throw new Error('本地暂无该窗口的 Cookie 备份');
    const parsed = JSON.parse(fs.readFileSync(bp, 'utf8'));
    if (parsed && parsed.cookiesJson) {
      this.saveLocalProfileCookie(id, parsed.cookiesJson);
      // Clear injection marker so restoring a backup forces re-injection on next launch
      try {
        const cacheRoot = await this.getCacheRoot();
        const marker = path.join(cacheRoot, id, '.fingerbox_cookie_hash');
        if (fs.existsSync(marker)) fs.rmSync(marker, { force: true });
      } catch {}
    }
    return { cookiesJson: parsed.cookiesJson || '', createdTime: parsed.createdTime || '' };
  }

  // ==================== 1:1 BitBrowser Cookie Capture & /browser/detail Alignment ====================

  _extractBaseDomain(host) {
    const clean = String(host || '')
      .trim()
      .toLowerCase()
      .replace(/^\.+/, '')
      .replace(/:\d+$/, '');
    if (!clean || /^(\d{1,3}\.){3}\d{1,3}$/.test(clean) || clean === 'localhost') return clean;
    const parts = clean.split('.').filter(Boolean);
    if (parts.length <= 2) return clean;
    const multiTlds = new Set(['com.cn', 'net.cn', 'org.cn', 'gov.cn', 'co.uk', 'org.uk', 'co.jp', 'com.hk', 'com.tw', 'com.au', 'co.kr']);
    const last2 = parts.slice(-2).join('.');
    if (multiTlds.has(last2) && parts.length >= 3) {
      return parts.slice(-3).join('.');
    }
    return last2;
  }

  _extractProfileTargetDomains(profile) {
    const exactHosts = new Set();
    const baseDomains = new Set();
    if (!profile || typeof profile !== 'object') {
      return { exactHosts, baseDomains };
    }
    const rawUrls = [];
    if (profile.url) rawUrls.push(String(profile.url));
    if (profile.platform) rawUrls.push(String(profile.platform));
    if (Array.isArray(profile.extraUrls)) {
      for (const u of profile.extraUrls) if (u) rawUrls.push(String(u));
    } else if (typeof profile.extraUrls === 'string' && profile.extraUrls.trim()) {
      for (const u of profile.extraUrls.split(/[\r\n,;]+/)) if (u.trim()) rawUrls.push(u.trim());
    }
    for (const raw of rawUrls) {
      const s = raw.trim();
      if (!s) continue;
      try {
        const u = new URL(/^https?:\/\//i.test(s) ? s : `https://${s}`);
        const host = u.hostname.toLowerCase();
        if (host && host.includes('.')) {
          exactHosts.add(host);
          const base = this._extractBaseDomain(host);
          if (base) baseDomains.add(base);
        }
      } catch {}
    }
    const metaText = `${profile.groupName || ''} ${profile.name || ''} ${profile.platform || ''} ${profile.url || ''}`.toLowerCase();
    if (/douyin|抖音/.test(metaText)) {
      baseDomains.add('douyin.com');
      exactHosts.add('live.douyin.com');
    }
    return { exactHosts, baseDomains };
  }

  _formatAndFilterCookies(rawCookies, profile = null) {
    if (!Array.isArray(rawCookies) || rawCookies.length === 0) return '';
    const nowSec = Date.now() / 1000;
    const { exactHosts, baseDomains } = this._extractProfileTargetDomains(profile);

    const normalized = [];
    for (const raw of rawCookies) {
      if (!raw || typeof raw !== 'object') continue;
      const name = String(raw.name || '').trim();
      if (!name) continue;
      const value = raw.value == null ? '' : String(raw.value);
      let domain = String(raw.domain || raw.host || '').trim();
      if (!domain && raw.url) {
        try {
          domain = new URL(String(raw.url)).hostname;
        } catch {}
      }
      const cleanDomain = domain.replace(/^\.+/, '').toLowerCase();
      if (cleanDomain === 'bithelper.bitbrowser.cn') continue;
      const rawExp = raw.expires !== undefined ? Number(raw.expires) : raw.expirationDate !== undefined ? Number(raw.expirationDate) : -1;
      if (Number.isFinite(rawExp) && rawExp > 0 && rawExp < nowSec) continue;

      // Strip Chromium-internal fields (1:1 BitBrowser Dp() schema)
      const item = {
        name,
        value,
        domain,
        path: String(raw.path || '/'),
        expires: Number.isFinite(rawExp) ? rawExp : -1,
        httpOnly: Boolean(raw.httpOnly),
        secure: Boolean(raw.secure),
      };
      if (raw.sameSite) item.sameSite = String(raw.sameSite);
      if (typeof raw.session === 'boolean') item.session = raw.session;
      normalized.push(item);
    }
    if (normalized.length === 0) return '';

    // Domain filtering: if profile has target base domain(s) (e.g. douyin.com) and matching cookies exist,
    // keep only target-domain cookies so callers concatenating all items into a Cookie header never hit HTTP 431
    // or cross-domain name collisions.
    let candidates = normalized;
    if (baseDomains.size > 0) {
      const matched = normalized.filter((c) => {
        const cd = c.domain.replace(/^\.+/, '').toLowerCase();
        if (!cd) return false;
        for (const base of baseDomains) {
          if (cd === base || cd.endsWith(`.${base}`)) return true;
        }
        return false;
      });
      if (matched.length > 0) candidates = matched;
    }

    // Score each cookie for deterministic deduplication by `name`:
    // Priority: live.douyin.com / exact profile host > .baseDomain > www.baseDomain > other subdomain
    const scoreCookie = (c) => {
      const d = c.domain.toLowerCase();
      const cd = d.replace(/^\.+/, '');
      let score = 0;
      if (cd === 'live.douyin.com') score += 500;
      else if (exactHosts.has(cd)) score += 450;
      else if (baseDomains.has(cd)) score += 350; // e.g. .douyin.com or douyin.com
      else if ([...baseDomains].some((b) => cd === `www.${b}`)) score += 250;
      else if ([...baseDomains].some((b) => cd.endsWith(`.${b}`))) score += 150;
      else score += 50;

      if (c.path === '/') score += 30;
      if (c.value.length > 0) score += 20;
      if (c.httpOnly) score += 10;
      if (c.secure) score += 5;
      return score;
    };

    const byName = new Map();
    for (const c of candidates) {
      const prev = byName.get(c.name);
      if (!prev) {
        byName.set(c.name, c);
        continue;
      }
      const scNew = scoreCookie(c);
      const scPrev = scoreCookie(prev);
      if (scNew > scPrev || (scNew === scPrev && c.expires > prev.expires)) {
        byName.set(c.name, c);
      }
    }

    const deduped = Array.from(byName.values());
    return deduped.length > 0 ? JSON.stringify(deduped) : '';
  }

  async _saveCapturedCookieSnapshot(id, serializedJson) {
    if (!id || !serializedJson) return;
    this.saveLocalProfileCookie(id, serializedJson);
    // Keep .fingerbox_cookie_hash aligned with captured snapshot so next openBrowser()
    // does NOT overwrite live Chromium cookies with our own snapshot!
    try {
      const cacheRoot = await this.getCacheRoot();
      const userDataDir = path.join(cacheRoot, id);
      if (fs.existsSync(userDataDir)) {
        fs.writeFileSync(path.join(userDataDir, '.fingerbox_cookie_hash'), this._cookieHash(serializedJson), 'utf8');
      }
    } catch {}
  }

  async _readCdpCookiesFromEndpoint(wsEndpoint, httpEndpoint) {
    if (wsEndpoint) {
      try {
        const res = await cdpSend(wsEndpoint, 'Storage.getCookies', {}, 6000);
        if (res && Array.isArray(res.cookies)) return res.cookies;
      } catch {}
    }
    if (httpEndpoint) {
      try {
        const page = await cdpGetFirstPage(httpEndpoint);
        if (page && page.webSocketDebuggerUrl) {
          const res = await cdpSend(page.webSocketDebuggerUrl, 'Network.getAllCookies', {}, 6000);
          if (res && Array.isArray(res.cookies)) return res.cookies;
        }
      } catch {}
    }
    return [];
  }

  async captureRunningProfileCookies(id, profileOverride = null) {
    const info = this.running.get(id);
    if (!info) return '';
    const rawCookies = await this._readCdpCookiesFromEndpoint(info.ws, info.http);
    const meta = profileOverride || info.profileMeta || null;
    const formatted = this._formatAndFilterCookies(rawCookies, meta);
    if (formatted) {
      const h = this._cookieHash(formatted);
      if (h !== info.lastCookieHash) {
        info.lastCookieHash = h;
        await this._saveCapturedCookieSnapshot(id, formatted);
      }
    }
    return formatted;
  }

  async _extractClosedProfileCookiesViaCdp(id, profile = null) {
    if (!id) return '';
    if (this._cookieExtractLocks.has(id)) {
      return this._cookieExtractLocks.get(id);
    }
    const task = (async () => {
      if (this.running.has(id) || this.opening.has(id) || this.closing.has(id)) return '';
      const cacheRoot = await this.getCacheRoot();
      const profDir = path.join(cacheRoot, id);
      const localStateSrc = path.join(profDir, 'Local State');
      const cookiesSrc = path.join(profDir, 'Default', 'Network', 'Cookies');
      if (!fs.existsSync(cookiesSrc) || !fs.existsSync(localStateSrc)) return '';

      const chromeExe = await this.findChromeExecutable(null, (profile && profile.browserFingerPrint && profile.browserFingerPrint.coreVersion) || '');
      if (!chromeExe || !fs.existsSync(chromeExe)) return '';

      // Copy ONLY Local State + Default/Network/Cookies into a temporary dir so the real profile is never locked or mutated
      const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fb-ck-snap-'));
      let child = null;
      try {
        fs.copyFileSync(localStateSrc, path.join(tmpDir, 'Local State'));
        const netDir = path.join(tmpDir, 'Default', 'Network');
        fs.mkdirSync(netDir, { recursive: true });
        fs.copyFileSync(cookiesSrc, path.join(netDir, 'Cookies'));
        const journalSrc = path.join(profDir, 'Default', 'Network', 'Cookies-journal');
        if (fs.existsSync(journalSrc)) {
          try {
            if (fs.statSync(journalSrc).size > 0) fs.copyFileSync(journalSrc, path.join(netDir, 'Cookies-journal'));
          } catch {}
        }

        const debugPort = await pickFreePort();
        child = spawn(
          chromeExe,
          [
            '--headless=new',
            `--user-data-dir=${tmpDir}`,
            `--remote-debugging-port=${debugPort}`,
            '--no-first-run',
            '--no-default-browser-check',
            '--disable-extensions',
            '--disable-background-networking',
            '--disable-component-update',
            '--disable-sync',
            '--no-proxy-server',
            'about:blank',
          ],
          { windowsHide: true, stdio: 'ignore' }
        );
        const startupErr = new Promise((_, rej) => child.once('error', rej));
        const endpoints = await Promise.race([waitForCdp(debugPort, 8000), startupErr]);
        const rawCookies = await this._readCdpCookiesFromEndpoint(endpoints.wsEndpoint, endpoints.httpEndpoint);
        await cdpSend(endpoints.wsEndpoint, 'Browser.close', {}, 2000).catch(() => {});

        const formatted = this._formatAndFilterCookies(rawCookies, profile);
        if (formatted) {
          await this._saveCapturedCookieSnapshot(id, formatted);
        }
        return formatted;
      } catch {
        return '';
      } finally {
        if (child && child.exitCode === null) {
          await new Promise((r) => setTimeout(r, 200));
          try { child.kill('SIGKILL'); } catch {}
        }
        try { fs.rmSync(tmpDir, { recursive: true, force: true }); } catch {}
      }
    })().finally(() => {
      this._cookieExtractLocks.delete(id);
    });
    this._cookieExtractLocks.set(id, task);
    return task;
  }

  async resolveProfileCookiesForDetail(profile) {
    const id = profile && profile.id ? String(profile.id) : '';
    if (!id) return '';

    // 1. Running window: real-time CDP Storage.getCookies (includes all HttpOnly cookies)
    if (this.running.has(id)) {
      const live = await this.captureRunningProfileCookies(id, profile).catch(() => '');
      if (live) return live;
    }

    // 2. Closed window: compare saved local snapshot mtime against Chromium Network/Cookies mtime
    const snapFile = this._localCookieFile(id);
    let snapMtime = 0;
    let snapRaw = '';
    try {
      if (fs.existsSync(snapFile)) {
        snapMtime = fs.statSync(snapFile).mtimeMs;
        snapRaw = fs.readFileSync(snapFile, 'utf8').trim();
      }
    } catch {}

    let dbMtime = 0;
    try {
      const cacheRoot = await this.getCacheRoot();
      const dbFile = path.join(cacheRoot, id, 'Default', 'Network', 'Cookies');
      if (fs.existsSync(dbFile)) {
        dbMtime = fs.statSync(dbFile).mtimeMs;
      }
    } catch {}

    const parseRawCookieList = (rawText) => {
      const s = String(rawText || '').trim();
      if (!s) return [];
      if (s.startsWith('[')) {
        try {
          const arr = JSON.parse(s);
          if (Array.isArray(arr)) return arr;
        } catch {}
      }
      return this._parseCookiesForCdp(s, profile.url || profile.platform || '');
    };

    if (snapRaw && (dbMtime === 0 || snapMtime >= dbMtime)) {
      const parsed = parseRawCookieList(snapRaw);
      const normalized = this._formatAndFilterCookies(parsed, profile);
      if (normalized) return normalized;
    }

    // 3. Offline fallback: extract directly from closed Chromium profile via headless CDP & cache snapshot
    if (
      dbMtime > 0 &&
      this._cookieExtractEmptyMtime.get(id) !== dbMtime &&
      !this.running.has(id) &&
      !this.opening.has(id) &&
      !this.closing.has(id)
    ) {
      const extracted = await this._extractClosedProfileCookiesViaCdp(id, profile);
      if (extracted) {
        this._cookieExtractEmptyMtime.delete(id);
        return extracted;
      }
      this._cookieExtractEmptyMtime.set(id, dbMtime);
    }

    // 4. Fallback to any existing local snapshot or backend cookie string
    const fallbackRaw = snapRaw || (profile.cookie ? String(profile.cookie).trim() : '');
    if (fallbackRaw) {
      const parsed = parseRawCookieList(fallbackRaw);
      const normalized = this._formatAndFilterCookies(parsed, profile);
      if (normalized) return normalized;
    }
    return '';
  }

  // ==================== Step 10: Cross-Device Profile Cloud Sync (No Cookies) ====================

  async pushProfileSync(profileId) {
    if (!profileId) throw new Error('缺少窗口 ID');
    const cacheRoot = await this.getCacheRoot();
    const defDir = path.join(cacheRoot, profileId, 'Default');
    if (!fs.existsSync(defDir)) {
      throw new Error('本地尚未产生该窗口的缓存数据');
    }
    const bundle = { files: {} };
    // Never upload Cookies to server; sync only Bookmarks & Preferences across devices
    const relPaths = [
      'Bookmarks',
      'Preferences',
    ];
    for (const rel of relPaths) {
      const full = path.join(defDir, rel);
      if (fs.existsSync(full) && fs.statSync(full).isFile()) {
        try {
          bundle.files[rel.replace(/\\/g, '/')] = fs.readFileSync(full).toString('base64');
        } catch {}
      }
    }
    const raw = Buffer.from(JSON.stringify(bundle), 'utf8').toString('base64');
    return this._api('/sync/profile/push', 'POST', { profileId, dataBase64: raw });
  }

  async pullProfileSync(profileId) {
    if (!profileId) throw new Error('缺少窗口 ID');
    if (this.running.has(profileId)) {
      throw new Error('请先关闭该窗口再从云端拉取同步数据');
    }
    const res = await this._api('/sync/profile/pull', 'POST', { profileId });
    if (!res || !res.dataBase64) {
      return { restored: 0 };
    }
    const parsed = JSON.parse(Buffer.from(res.dataBase64, 'base64').toString('utf8'));
    const files = parsed && parsed.files;
    if (!files || typeof files !== 'object' || Array.isArray(files) ||
        Object.keys(files).some(name => name !== 'Bookmarks' && name !== 'Preferences')) {
      throw new Error('同步包包含无效文件');
    }
    const entries = Object.entries(files).map(([name, encoded]) => {
      if (typeof encoded !== 'string') throw new Error('同步文件内容无效');
      const bytes = Buffer.from(encoded, 'base64');
      const doc = JSON.parse(bytes.toString('utf8'));
      if (!doc || typeof doc !== 'object' || Array.isArray(doc)) throw new Error('同步文件格式无效');
      return [name, bytes];
    });
    const cacheRoot = await this.getCacheRoot();
    const defDir = path.join(cacheRoot, profileId, 'Default');
    fs.mkdirSync(defDir, { recursive: true });
    let restored = 0;
    const staging = fs.mkdtempSync(path.join(defDir, '.sync-'));
    try {
      for (const [name, bytes] of entries) fs.writeFileSync(path.join(staging, name), bytes, { flag: 'wx' });
      for (const [name] of entries) {
        fs.renameSync(path.join(staging, name), path.join(defDir, name));
        restored++;
      }
    } finally { fs.rmSync(staging, {recursive:true, force:true}); }
    return { restored, updatedTime: res.updatedTime || '' };
  }

  // ==================== Windows Host-Side Proxy & GeoIP Checker ====================

  _countryToLang(cc) {
    const map = {
      CN: 'zh-CN', TW: 'zh-TW', HK: 'zh-HK', MO: 'zh-MO',
      US: 'en-US', GB: 'en-GB', CA: 'en-CA', AU: 'en-AU', SG: 'en-SG',
      JP: 'ja-JP', KR: 'ko-KR', DE: 'de-DE', FR: 'fr-FR', ES: 'es-ES',
      IT: 'it-IT', RU: 'ru-RU', BR: 'pt-BR', PT: 'pt-PT', NL: 'nl-NL',
      VN: 'vi-VN', TH: 'th-TH', ID: 'id-ID', MY: 'ms-MY', PH: 'en-PH',
      IN: 'en-IN', TR: 'tr-TR', PL: 'pl-PL', UA: 'uk-UA',
    };
    return map[String(cc || '').toUpperCase()] || 'en-US';
  }

  _httpRequestOverSocket(socket, host, pathStr, useTls, timeoutMs = 10000) {
    return new Promise((resolve, reject) => {
      let settled = false;
      const done = (err, val) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        try { conn && conn.destroy(); } catch {}
        try { socket && socket.destroy(); } catch {}
        if (err) reject(err);
        else resolve(val);
      };
      const timer = setTimeout(() => done(new Error('Proxy GeoIP request timeout')), timeoutMs);
      const conn = useTls ? tls.connect({ socket, servername: host, rejectUnauthorized: false }) : socket;
      const chunks = [];
      conn.on('data', (c) => chunks.push(c));
      conn.on('error', (e) => done(e));
      conn.on('end', () => {
        const raw = Buffer.concat(chunks).toString('utf8');
        const sep = raw.indexOf('\r\n\r\n');
        if (sep === -1) return done(new Error('Invalid HTTP response'));
        let body = raw.slice(sep + 4);
        const headers = raw.slice(0, sep).toLowerCase();
        if (headers.includes('transfer-encoding: chunked')) {
          let decoded = '';
          let rest = body;
          while (rest.length > 0) {
            const lineEnd = rest.indexOf('\r\n');
            if (lineEnd === -1) break;
            const len = parseInt(rest.slice(0, lineEnd).trim(), 16);
            if (!len || isNaN(len)) break;
            decoded += rest.slice(lineEnd + 2, lineEnd + 2 + len);
            rest = rest.slice(lineEnd + 2 + len + 2);
          }
          body = decoded;
        }
        try {
          done(null, JSON.parse(body.trim()));
        } catch (e) {
          done(new Error('Invalid JSON body: ' + e.message));
        }
      });
      const sendReq = () => {
        conn.write(
          `GET ${pathStr} HTTP/1.1\r\nHost: ${host}\r\nUser-Agent: FingerBox/1.0\r\nAccept: application/json\r\nConnection: close\r\n\r\n`
        );
      };
      if (useTls) conn.once('secureConnect', sendReq);
      else sendReq();
    });
  }

  _dialHttpConnectProxy(cfg, dstHost, dstPort, timeoutMs = 8000) {
    return new Promise((resolve, reject) => {
      let settled = false;
      const sock = net.connect(Number(cfg.port), cfg.host.trim());
      const fail = (err) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        try { sock.destroy(); } catch {}
        reject(err);
      };
      const timer = setTimeout(() => fail(new Error('HTTP proxy CONNECT timeout')), timeoutMs);
      let buf = Buffer.alloc(0);
      sock.on('error', fail);
      sock.on('connect', () => {
        const auth =
          cfg.username || cfg.password
            ? `Proxy-Authorization: Basic ${Buffer.from(`${cfg.username || ''}:${cfg.password || ''}`).toString('base64')}\r\n`
            : '';
        sock.write(`CONNECT ${dstHost}:${dstPort} HTTP/1.1\r\nHost: ${dstHost}:${dstPort}\r\n${auth}\r\n`);
      });
      const onData = (c) => {
        buf = Buffer.concat([buf, c]);
        const idx = buf.indexOf('\r\n\r\n');
        if (idx === -1) return;
        sock.removeListener('data', onData);
        const head = buf.slice(0, idx).toString('latin1');
        if (!/^HTTP\/1\.[01]\s+200\b/i.test(head)) {
          return fail(new Error(`HTTP proxy CONNECT rejected: ${head.split('\r\n')[0]}`));
        }
        settled = true;
        clearTimeout(timer);
        resolve(sock);
      };
      sock.on('data', onData);
    });
  }

  _dialSocks5Proxy(cfg, dstHost, dstPort, timeoutMs = 8000) {
    return new Promise((resolve, reject) => {
      let settled = false;
      const sock = net.connect(Number(cfg.port), cfg.host.trim());
      const fail = (err) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        try { sock.destroy(); } catch {}
        reject(err);
      };
      const timer = setTimeout(() => fail(new Error('SOCKS5 handshake timeout')), timeoutMs);
      const hasAuth = Boolean(cfg.username || cfg.password);
      let stage = 'greeting';
      let buf = Buffer.alloc(0);

      const sendConnect = () => {
        const hb = Buffer.from(dstHost, 'utf8');
        const req = Buffer.alloc(7 + hb.length);
        req[0] = 0x05;
        req[1] = 0x01;
        req[2] = 0x00;
        req[3] = 0x03;
        req[4] = hb.length;
        hb.copy(req, 5);
        req.writeUInt16BE(dstPort, 5 + hb.length);
        sock.write(req);
        stage = 'connect';
      };

      sock.on('error', fail);
      sock.on('connect', () => {
        sock.write(hasAuth ? Buffer.from([0x05, 0x02, 0x00, 0x02]) : Buffer.from([0x05, 0x01, 0x00]));
      });
      const onData = (c) => {
        buf = Buffer.concat([buf, c]);
        if (stage === 'greeting') {
          if (buf.length < 2) return;
          const ver = buf[0];
          const method = buf[1];
          buf = buf.slice(2);
          if (ver !== 0x05) return fail(new Error('Invalid SOCKS5 version'));
          if (method === 0x00) {
            sendConnect();
          } else if (method === 0x02) {
            const ub = Buffer.from(cfg.username || '', 'utf8');
            const pb = Buffer.from(cfg.password || '', 'utf8');
            const authBuf = Buffer.concat([Buffer.from([0x01, ub.length]), ub, Buffer.from([pb.length]), pb]);
            sock.write(authBuf);
            stage = 'auth';
          } else {
            return fail(new Error(`SOCKS5 auth method rejected (${method})`));
          }
        }
        if (stage === 'auth') {
          if (buf.length < 2) return;
          const status = buf[1];
          buf = buf.slice(2);
          if (status !== 0x00) return fail(new Error('SOCKS5 账号密码认证失败'));
          sendConnect();
        }
        if (stage === 'connect') {
          if (buf.length < 4) return;
          if (buf[0] !== 0x05 || buf[1] !== 0x00) {
            return fail(new Error(`SOCKS5 connect rejected (${buf[1]})`));
          }
          const atyp = buf[3];
          let need = 4;
          if (atyp === 1) need += 6;
          else if (atyp === 3) {
            if (buf.length < 5) return;
            need += 1 + buf[4] + 2;
          } else if (atyp === 4) need += 18;
          if (buf.length < need) return;
          sock.removeListener('data', onData);
          settled = true;
          clearTimeout(timer);
          resolve(sock);
        }
      };
      sock.on('data', onData);
    });
  }

  async _fetchGeoJsonHost(cfg, provider, timeoutMs = 4500) {
    const ptype = String(cfg.proxyType || 'noproxy').toLowerCase();
    const isDirect = !ptype || ptype === 'noproxy' || !cfg.host || !cfg.port;
    const { host, port, path: reqPath, useTls } = provider;

    if (isDirect) {
      const sock = net.connect(port, host);
      await new Promise((res, rej) => {
        const t = setTimeout(() => { sock.destroy(); rej(new Error('Direct connect timeout')); }, timeoutMs);
        sock.once('connect', () => { clearTimeout(t); res(); });
        sock.once('error', (e) => { clearTimeout(t); rej(e); });
      });
      return this._httpRequestOverSocket(sock, host, reqPath, useTls, timeoutMs);
    }

    if (ptype === 'socks5') {
      const sock = await this._dialSocks5Proxy(cfg, host, port, timeoutMs);
      return this._httpRequestOverSocket(sock, host, reqPath, useTls, timeoutMs);
    }

    // HTTP / HTTPS proxy: plain HTTP proxy request for port 80, CONNECT tunnel for port 443
    if (!useTls) {
      return new Promise((resolve, reject) => {
        const headers = { Host: host, 'User-Agent': 'FingerBox/1.0', Accept: 'application/json' };
        if (cfg.username || cfg.password) {
          headers['Proxy-Authorization'] = `Basic ${Buffer.from(
            `${cfg.username || ''}:${cfg.password || ''}`
          ).toString('base64')}`;
        }
        const req = http.request(
          {
            host: cfg.host.trim(),
            port: Number(cfg.port),
            method: 'GET',
            path: `http://${host}${reqPath}`,
            headers,
            timeout: timeoutMs,
          },
          (res) => {
            const chunks = [];
            res.on('data', (c) => chunks.push(c));
            res.on('end', () => {
              try {
                resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
              } catch (e) {
                reject(e);
              }
            });
          }
        );
        req.on('error', reject);
        req.on('timeout', () => {
          req.destroy();
          reject(new Error('HTTP proxy timeout'));
        });
        req.end();
      });
    } else {
      const sock = await this._dialHttpConnectProxy(cfg, host, port, timeoutMs);
      return this._httpRequestOverSocket(sock, host, reqPath, true, timeoutMs);
    }
  }

  async checkProxyHost(payload = {}) {
    const cfg = {
      proxyType: String(payload.proxyType || 'noproxy').toLowerCase(),
      host: String(payload.host || '').trim(),
      port: Number(payload.port || 0),
      username: String(payload.proxyUserName || payload.username || ''),
      password: String(payload.proxyPassword || payload.password || ''),
    };
    const start = Date.now();

    let sshProc = null;
    let effectiveCfg = cfg;
    if (cfg.proxyType === 'ssh' && cfg.host && cfg.port > 0) {
      const localPort = await pickFreePort();
      const target = cfg.username ? `${cfg.username}@${cfg.host}` : cfg.host;
      sshProc = spawn(
        'ssh',
        [
          '-N', '-D', `127.0.0.1:${localPort}`,
          '-p', String(cfg.port),
          '-o', 'StrictHostKeyChecking=no',
          '-o', 'BatchMode=yes',
          target,
        ],
        { windowsHide: true, stdio: 'ignore' }
      );
      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 150));
        const ok = await new Promise((res) => {
          const s = net.connect(localPort, '127.0.0.1', () => { s.destroy(); res(true); });
          s.on('error', () => res(false));
        });
        if (ok) break;
      }
      effectiveCfg = { proxyType: 'socks5', host: '127.0.0.1', port: localPort, username: '', password: '' };
    }

    const providers = [
      {
        name: 'ip-api',
        host: 'ip-api.com',
        port: 80,
        path: '/json/?fields=status,country,countryCode,city,lat,lon,timezone,query&lang=zh-CN',
        useTls: false,
        parse: (v) => {
          if (v && v.status === 'success' && v.query) {
            const cc = v.countryCode || 'US';
            return {
              ip: v.query,
              countryName: v.country || cc,
              countryCode: cc,
              city: v.city || '',
              timeZone: v.timezone || 'America/New_York',
              latitude: Number(v.lat || 0),
              longitude: Number(v.lon || 0),
              languages: this._countryToLang(cc),
              latencyMs: Date.now() - start,
            };
          }
          return null;
        },
      },
      {
        name: 'ipwho.is',
        host: 'ipwho.is',
        port: 443,
        path: '/',
        useTls: true,
        parse: (v) => {
          if (v && v.success && v.ip) {
            const cc = v.country_code || 'US';
            return {
              ip: v.ip,
              countryName: v.country || cc,
              countryCode: cc,
              city: v.city || '',
              timeZone: (v.timezone && v.timezone.id) || 'America/New_York',
              latitude: Number(v.latitude || 0),
              longitude: Number(v.longitude || 0),
              languages: this._countryToLang(cc),
              latencyMs: Date.now() - start,
            };
          }
          return null;
        },
      },
      {
        name: 'ipinfo.io',
        host: 'ipinfo.io',
        port: 443,
        path: '/json',
        useTls: true,
        parse: (v) => {
          if (v && v.ip) {
            const cc = v.country || 'US';
            const [lat, lon] = String(v.loc || '0,0').split(',').map((n) => Number(n) || 0);
            return {
              ip: v.ip,
              countryName: cc,
              countryCode: cc,
              city: v.city || '',
              timeZone: v.timezone || 'America/New_York',
              latitude: lat,
              longitude: lon,
              languages: this._countryToLang(cc),
              latencyMs: Date.now() - start,
            };
          }
          return null;
        },
      },
    ];

    try {
      // Race all 3 GeoIP providers in parallel so the fastest responder wins (9s timeout accommodates high-latency residential proxies without delaying fast proxies)
      const result = await Promise.any(
        providers.map(async (p) => {
          const json = await this._fetchGeoJsonHost(effectiveCfg, p, 9000);
          const parsed = p.parse(json);
          if (!parsed) throw new Error(`${p.name} returned empty geo`);
          return parsed;
        })
      );
      if (cfg.proxyType !== 'noproxy' && cfg.host && cfg.port > 0) {
        const geoKey = `${cfg.proxyType}|${cfg.host}|${cfg.port}|${cfg.username}`;
        this.geoCache.set(geoKey, { geo: result, ts: Date.now() });
      }
      return result;
    } catch (aggErr) {
      const msgs = aggErr && Array.isArray(aggErr.errors)
        ? aggErr.errors.map((e) => String(e && e.message ? e.message : e)).filter(Boolean)
        : [String(aggErr && aggErr.message ? aggErr.message : aggErr)];
      throw new Error(`代理连接失败: ${msgs[0] || '所有 IP 检测节点均无法连接'}`);
    } finally {
      if (sshProc) {
        try { sshProc.kill(); } catch {}
      }
    }
  }

  async checkProxyByIdHost(id) {
    const proxiesPage = await this._api('/proxy/list', 'POST', { page: 0, pageSize: 500 });
    const px = (proxiesPage && proxiesPage.list || []).find((p) => p.id === id);
    if (!px) throw new Error('代理不存在');
    try {
      const geo = await this.checkProxyHost({
        proxyType: px.proxyType,
        host: px.host,
        port: px.port,
        proxyUserName: px.proxyUserName,
        proxyPassword: px.proxyPassword,
      });
      return await this._api('/proxy/check-result', 'POST', { id, ok: true, geo });
    } catch (err) {
      await this._api('/proxy/check-result', 'POST', { id, ok: false, geo: null }).catch(() => {});
      throw err;
    }
  }
}

module.exports = { HostBrowserManager };
