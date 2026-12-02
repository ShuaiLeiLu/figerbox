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
const http = require('http');
const https = require('https');
const crypto = require('crypto');
const { spawn } = require('child_process');
const { screen } = require('electron');

const KERNEL_DOWNLOAD_URL =
  'https://github.com/adryfish/fingerprint-chromium/releases/download/148.0.7778.215/ungoogled-chromium_148.0.7778.215-1.1_windows_x64.zip';

// ==================== HTTP Helper to Docker Rust Backend ====================

function backendRequest(baseUrl, endpoint, method = 'POST', body = undefined, timeoutMs = 20000, authToken = '') {
  return new Promise((resolve, reject) => {
    const urlObj = new URL(endpoint, baseUrl);
    const payload = method === 'POST' ? JSON.stringify(body ?? {}) : null;
    const lib = urlObj.protocol === 'https:' ? https : http;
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
        port: urlObj.port || (urlObj.protocol === 'https:' ? 443 : 80),
        path: urlObj.pathname + urlObj.search,
        method,
        timeout: timeoutMs,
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
        return { httpEndpoint, wsEndpoint: ver.webSocketDebuggerUrl };
      }
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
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
    width: Math.round(b.width ?? 1280),
    height: Math.round(b.height ?? 720),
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
          upstream.write(Buffer.from([0x05, 0x01, 0x02]));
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
    this.running = new Map(); // id -> { id, seq, pid, debugPort, ws, http, proc, bridgeKey }
    this.openingIds = new Set();
    this.stopRequestedIds = new Set();
    this.downloadState = {
      downloading: false,
      downloadPercent: 0,
      downloadMessage: '',
    };
    this.cachedKernelPath = '';
  }

  setAuthToken(token) {
    this.authToken = token || '';
  }

  setBackendUrl(url) {
    if (url && typeof url === 'string') {
      this.backendUrl = url.replace(/\/+$/, '');
    }
  }

  _api(endpoint, method = 'POST', body = undefined, timeoutMs = 20000) {
    return backendRequest(this.backendUrl, endpoint, method, body, timeoutMs, this.authToken);
  }

  // ---- Kernel Discovery & Download ----

  _scanChromeInDir(dir, depth = 0) {
    if (depth > 3 || !fs.existsSync(dir)) return null;
    const direct = path.join(dir, 'chrome.exe');
    if (fs.existsSync(direct)) return direct;
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return null;
    }
    // Prefer 148 first if scanning runtime/chrome-bin
    entries.sort((a, b) => {
      if (a.name === '148') return -1;
      if (b.name === '148') return 1;
      return b.name.localeCompare(a.name);
    });
    for (const e of entries) {
      if (e.isDirectory()) {
        const found = this._scanChromeInDir(path.join(dir, e.name), depth + 1);
        if (found) return found;
      }
    }
    return null;
  }

  async findChromeExecutable() {
    if (this.cachedKernelPath && fs.existsSync(this.cachedKernelPath)) {
      return this.cachedKernelPath;
    }
    try {
      const cfg = await this._api('/configs/all', 'GET');
      if (cfg && cfg.kernelPath && fs.existsSync(cfg.kernelPath)) {
        this.cachedKernelPath = cfg.kernelPath;
        return cfg.kernelPath;
      }
    } catch {
      // ignore if backend not ready yet
    }
    const candidateRoots = [
      path.join(process.resourcesPath || '', 'runtime', 'chrome-bin'),
      path.join(this.userDataDir, 'chrome-bin'),
      path.join(this.appRoot, 'runtime', 'chrome-bin'),
    ];
    for (const binRoot of candidateRoots) {
      if (!binRoot) continue;
      const found = this._scanChromeInDir(binRoot);
      if (found) {
        this.cachedKernelPath = found;
        return found;
      }
    }
    return null;
  }

  _extractVersionFromPath(exePath) {
    if (!exePath) return '';
    const m = exePath.match(/(\d{2,3}\.\d+\.\d+\.\d+)/);
    return m ? m[1] : '148';
  }

  async getKernelStatus() {
    const exe = await this.findChromeExecutable();
    return {
      ready: Boolean(exe),
      version: exe ? this._extractVersionFromPath(exe) : '',
      executablePath: exe || '',
      downloading: this.downloadState.downloading,
      downloadPercent: this.downloadState.downloadPercent,
      downloadMessage: this.downloadState.downloadMessage,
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

  async startDownloadKernel() {
    if (this.downloadState.downloading) {
      return { started: true };
    }
    this.downloadState = {
      downloading: true,
      downloadPercent: 1,
      downloadMessage: '正在连接 GitHub 下载 fingerprint-chromium 148...',
    };

    const writableBase = path.join(this.userDataDir, 'chrome-bin');
    const targetDir = path.join(writableBase, '148');
    const zipPath = path.join(writableBase, 'fingerprint-chromium-148.zip');
    fs.mkdirSync(targetDir, { recursive: true });

    const doDownload = (urlStr) =>
      new Promise((resolve, reject) => {
        https
          .get(urlStr, { headers: { 'User-Agent': 'FingerBox/1.0.0' } }, (res) => {
            if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
              res.resume();
              return doDownload(res.headers.location).then(resolve, reject);
            }
            if (res.statusCode !== 200) {
              res.resume();
              return reject(new Error(`HTTP ${res.statusCode}`));
            }
            const total = parseInt(res.headers['content-length'] || '0', 10);
            let received = 0;
            const out = fs.createWriteStream(zipPath);
            res.on('data', (chunk) => {
              received += chunk.length;
              if (total > 0) {
                const pct = Math.min(90, Math.round((received / total) * 90));
                this.downloadState.downloadPercent = pct;
                this.downloadState.downloadMessage = `正在下载内核 (${(received / 1048576).toFixed(1)} MB / ${(total / 1048576).toFixed(1)} MB)...`;
              }
            });
            res.pipe(out);
            out.on('finish', () => out.close(resolve));
            out.on('error', reject);
          })
          .on('error', reject);
      });

    (async () => {
      try {
        await doDownload(KERNEL_DOWNLOAD_URL);
        this.downloadState.downloadPercent = 92;
        this.downloadState.downloadMessage = '正在解压内核文件...';
        await new Promise((resolve, reject) => {
          const ps = spawn(
            'powershell',
            [
              '-NoProfile',
              '-Command',
              `Expand-Archive -Path '${zipPath.replace(/'/g, "''")}' -DestinationPath '${targetDir.replace(/'/g, "''")}' -Force`,
            ],
            { windowsHide: true }
          );
          ps.on('exit', (code) => (code === 0 ? resolve() : reject(new Error(`解压失败 code=${code}`))));
          ps.on('error', reject);
        });
        try { fs.unlinkSync(zipPath); } catch {}
        this.cachedKernelPath = '';
        await this.findChromeExecutable();
        this.downloadState = {
          downloading: false,
          downloadPercent: 100,
          downloadMessage: '内核就绪',
        };
      } catch (err) {
        this.downloadState = {
          downloading: false,
          downloadPercent: 0,
          downloadMessage: `下载失败: ${err.message}`,
        };
      }
    })();

    return { started: true };
  }

  // ---- Local Cache Directory ----

  async getCacheRoot() {
    try {
      const cfg = await this._api('/configs/all', 'GET');
      if (cfg && cfg.cacheDir && !cfg.cacheDir.startsWith('/')) {
        return cfg.cacheDir;
      }
    } catch {
      // fallback
    }
    return this.defaultCacheDir;
  }

  async clearCache(ids, exceptExtensions = false) {
    const cacheRoot = await this.getCacheRoot();
    const cleared = [];
    const keepSet = new Set([
      'Extensions',
      'Preferences',
      'Secure Preferences',
      'Local Extension Settings',
      'Sync Extension Settings',
      'Managed Extension Settings',
    ]);

    for (const id of ids) {
      if (this.running.has(id)) continue;
      const dir = path.join(cacheRoot, id);
      if (!fs.existsSync(dir)) continue;
      if (!exceptExtensions) {
        fs.rmSync(dir, { recursive: true, force: true });
        cleared.push(id);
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
        cleared.push(id);
      }
    }
    return cleared;
  }

  _applyPreferencesPatch(userDataDir, patch) {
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
    fs.writeFileSync(prefPath, JSON.stringify(prefs, null, 2), 'utf8');
  }

  async _notifyOpening(id, msg, type = 'info') {
    await this._api('/browser/event/opening', 'POST', { id, msg, type }).catch(
      () => {}
    );
  }

  // ---- Browser Lifecycle ----

  async openBrowser(id, extraArgs = []) {
    if (this.running.has(id)) {
      const r = this.running.get(id);
      return { id: r.id, seq: r.seq, pid: r.pid, ws: r.ws, http: r.http, driver: '' };
    }
    if (this.openingIds.has(id)) {
      throw new Error('该窗口正在打开中');
    }

    this.openingIds.add(id);
    this.stopRequestedIds.delete(id);

    try {
      const chromeExe = await this.findChromeExecutable();
      if (!chromeExe) {
        throw new Error('未找到指纹 Chromium 148 内核，请先点击顶部【内核状态】下载或指定 chrome.exe 路径');
      }

      const [profile, settings] = await Promise.all([
        this._api('/browser/detail', 'POST', { id }),
        this._api('/configs/all', 'GET'),
      ]);

      // Performance guard (matching BitBrowser jc.check())
      if (settings && settings.perfGuardEnabled) {
        const usedPct = Math.round(((os.totalmem() - os.freemem()) / os.totalmem()) * 100);
        if (usedPct > (settings.maxMemPercent || 90)) {
          throw new Error(`内存使用率过高 (${usedPct}% > ${settings.maxMemPercent}%)，已阻止启动窗口 #${profile.seq}`);
        }
      }

      await this._notifyOpening(id, '正在准备环境配置...', 'info');

      if (profile.clearCacheFilesBeforeLaunch) {
        await this.clearCache([id], true);
      }

      const cacheRoot = await this.getCacheRoot();
      const userDataDir = path.join(cacheRoot, id);
      fs.mkdirSync(userDataDir, { recursive: true });

      // Resolve proxy config (either direct on profile or bound proxy pool)
      let proxyCfg = {
        proxyType: profile.proxyType || 'noproxy',
        host: profile.host || '',
        port: profile.port || 0,
        username: profile.proxyUserName || '',
        password: profile.proxyPassword || '',
      };

      if (profile.proxyMethod === 3 && profile.proxyId) {
        const proxiesPage = await this._api('/proxy/list', 'POST', {
          page: 0,
          pageSize: 500,
        }).catch(() => null);
        const found = proxiesPage?.list?.find((p) => p.id === profile.proxyId);
        if (found) {
          proxyCfg = {
            proxyType: found.proxyType,
            host: found.host,
            port: found.port,
            username: found.proxyUserName,
            password: found.proxyPassword,
          };
        }
      }

      if (this.stopRequestedIds.has(id)) {
        throw new Error('已取消打开');
      }

      // Proxy GeoIP check (delegated to Docker Rust backend /checkagent)
      let geoResult = null;
      const hasProxy = proxyCfg.proxyType && proxyCfg.proxyType !== 'noproxy' && proxyCfg.host && proxyCfg.port > 0;
      if (hasProxy) {
        await this._notifyOpening(id, '正在检测代理连通性与 IP 归属地...', 'info');
        try {
          geoResult = await backendRequest(
            this.backendUrl,
            '/checkagent',
            'POST',
            {
              proxyType: proxyCfg.proxyType,
              host: proxyCfg.host,
              port: proxyCfg.port,
              proxyUserName: proxyCfg.username,
              proxyPassword: proxyCfg.password,
            },
            20000
          );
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
          await this._api('/browser/event/last-ip', 'POST', {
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

      if (this.stopRequestedIds.has(id)) {
        throw new Error('已取消打开');
      }

      // Acquire local loopback auth bridge if proxy requires auth / SSH
      const { proxyServer, bridgeKey } = await this.proxyPool.acquire(id, proxyCfg);
      const debugPort = await pickFreePort();

      // Call Docker Rust backend to build 1:1 C++ fingerprint-chromium CLI args & Preferences patch!
      await this._notifyOpening(id, '正在生成 C++ 引擎级指纹参数...', 'info');
      let buildRes;
      try {
        buildRes = await this._api('/browser/build-args', 'POST', {
          id,
          userDataDir,
          debugPort,
          proxyServer,
          geo: geoResult,
          extraArgs,
        });
      } catch (err) {
        this.proxyPool.release(id, bridgeKey);
        throw err;
      }

      this._applyPreferencesPatch(userDataDir, buildRes.preferencesPatch);

      await this._notifyOpening(id, '正在启动 Chromium 148 窗口...', 'info');
      const child = spawn(chromeExe, buildRes.args, {
        detached: false,
        windowsHide: false,
        stdio: 'ignore',
      });

      let endpoints;
      try {
        endpoints = await waitForCdp(debugPort, 25000);
      } catch (err) {
        try { child.kill(); } catch {}
        this.proxyPool.release(id, bridgeKey);
        throw err;
      }

      if (buildRes.geolocation) {
        await cdpSetGeolocation(
          endpoints.httpEndpoint,
          buildRes.geolocation.latitude,
          buildRes.geolocation.longitude,
          buildRes.geolocation.accuracy
        );
      }

      const info = {
        id,
        seq: profile.seq,
        pid: child.pid || 0,
        debugPort,
        ws: endpoints.wsEndpoint,
        http: endpoints.httpEndpoint,
        proc: child,
        bridgeKey,
      };
      this.running.set(id, info);

      await this._api('/browser/event/opened', 'POST', {
        id,
        seq: info.seq,
        pid: info.pid,
        ws: info.ws,
        http: info.http,
      }).catch(() => {});

      child.on('exit', () => {
        if (this.running.has(id)) {
          const r = this.running.get(id);
          this.running.delete(id);
          this.proxyPool.release(id, r.bridgeKey);
          this._api('/browser/event/closed', 'POST', {
            id,
            seq: r.seq,
            bounds: null,
          }).catch(() => {});
        }
      });

      return { id, seq: info.seq, pid: info.pid, ws: info.ws, http: info.http, driver: '' };
    } catch (err) {
      await this._notifyOpening(id, String(err.message || err), 'error');
      throw err;
    } finally {
      this.openingIds.delete(id);
      this.stopRequestedIds.delete(id);
    }
  }

  async batchOpenBrowsers(ids) {
    let intervalMs = 1500;
    try {
      const cfg = await this._api('/configs/all', 'GET');
      if (cfg && cfg.batchOpenIntervalMs) intervalMs = Math.max(200, cfg.batchOpenIntervalMs);
    } catch {}

    (async () => {
      for (let i = 0; i < ids.length; i++) {
        if (i > 0) await new Promise((r) => setTimeout(r, intervalMs));
        this.openBrowser(ids[i]).catch(() => {});
      }
    })();
    return {};
  }

  stopOpeningBrowser(id) {
    this.stopRequestedIds.add(id);
    return {};
  }

  async closeBrowser(id) {
    const info = this.running.get(id);
    if (!info) return {};

    let bounds = null;
    try {
      const b = await cdpGetWindowBounds(info.ws, info.http);
      bounds = { profileId: id, ...b };
    } catch {}

    // Remove early so exit listener doesn't duplicate the closed event without bounds
    this.running.delete(id);

    await cdpSend(info.ws, 'Browser.close', {}).catch(() => {});

    // Wait up to 3s for graceful exit, fallback taskkill
    const deadline = Date.now() + 3000;
    while (Date.now() < deadline && info.proc && info.proc.exitCode === null) {
      await new Promise((r) => setTimeout(r, 100));
    }
    if (info.proc && info.proc.exitCode === null && info.pid) {
      spawn('taskkill', ['/PID', String(info.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' });
    }

    this.proxyPool.release(id, info.bridgeKey);
    await this._api('/browser/event/closed', 'POST', {
      id,
      seq: info.seq,
      bounds,
    }).catch(() => {});

    return {};
  }

  async closeAllBrowsers() {
    const ids = Array.from(this.running.keys());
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

  async arrangeFlexable(seqlist = [], orderBy = 'asc') {
    let opened = Array.from(this.running.values());
    if (seqlist && seqlist.length > 0) {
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
      await cdpSetWindowBounds(b.ws, b.http, left, top, width, height).catch(() => {});
    }
    return { arranged: opened.length };
  }
}

module.exports = { HostBrowserManager };
