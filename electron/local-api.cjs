/**
 * FingerBox Desktop Local API Server (1:1 BitBrowser 127.0.0.1 Local API parity).
 *
 * Mirrors BitBrowser's local desktop API design:
 * - Listens ONLY on loopback 127.0.0.1:54345 inside the Electron desktop client
 *   (exact same port as BitBrowser; never opens any alternate port).
 * - Uses the currently logged-in desktop session token automatically (no external Token
 *   required by default, identical to BitBrowser 127.0.0.1:54345).
 * - Executes desktop Chromium lifecycle commands (/browser/open, /browser/close,
 *   /browser/pids*, /windowbounds*, /checkagent) directly via HostBrowserManager.
 * - Transparently proxies data APIs (/browser/list, /browser/detail, /group/list,
 *   /proxy/list, /browser/update, etc.) to the active remote or local backend, and
 *   overlays live local Chromium running status (status, pid, ws, http).
 */

const http = require('http');
const https = require('https');

const DEFAULT_LOCAL_API_PORT = Number(process.env.FINGERBOX_LOCAL_API_PORT || 54345);

const KEEP_ALIVE_HTTP = new http.Agent({ keepAlive: true, maxSockets: 16 });
const KEEP_ALIVE_HTTPS = new https.Agent({ keepAlive: true, maxSockets: 16 });

function sendJson(res, statusCode, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Headers': 'Content-Type, Authorization, x-api-key',
    'Access-Control-Allow-Methods': 'GET, POST, PUT, DELETE, OPTIONS',
  });
  res.end(body);
}

function readBody(req, maxBytes = 10 * 1024 * 1024) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    req.on('data', (c) => {
      total += c.length;
      if (total > maxBytes) {
        req.destroy();
        return reject(new Error('Request body too large'));
      }
      chunks.push(c);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function parseJsonSafe(buf) {
  if (!buf || !buf.length) return {};
  try {
    return JSON.parse(buf.toString('utf8'));
  } catch {
    return {};
  }
}

class DesktopLocalApiServer {
  constructor(hostBrowser, port = DEFAULT_LOCAL_API_PORT) {
    this.hostBrowser = hostBrowser;
    this.port = port;
    this.server = null;
    this.listening = false;
    this.lastError = '';
    this.stopped = false;
    this.retryTimer = null;
  }

  getStatus() {
    return {
      port: this.port,
      listening: this.listening,
      error: this.lastError,
    };
  }

  _scheduleRetry() {
    if (this.stopped || this.listening || this.retryTimer) return;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      if (!this.stopped && !this.listening && !this.server) {
        this.start().catch(() => {});
      }
    }, 5000);
    if (this.retryTimer.unref) this.retryTimer.unref();
  }

  start() {
    this.stopped = false;
    if (this.server) return Promise.resolve(this.listening);
    return new Promise((resolve) => {
      const srv = http.createServer((req, res) => {
        this._handleRequest(req, res).catch((err) => {
          sendJson(res, 500, { success: false, msg: String(err?.message || err) });
        });
      });
      srv.on('error', (err) => {
        // Strictly stay on port 54345 (1:1 BitBrowser); never hop to another port.
        // If 54345 is temporarily occupied (e.g. original BitBrowser is open), auto-retry binding 54345.
        this.lastError = String(err?.code || err?.message || err);
        console.warn(`[LocalApi] Could not bind 127.0.0.1:${this.port}: ${err.message}`);
        this.listening = false;
        this.server = null;
        if (err && err.code === 'EADDRINUSE') {
          this._scheduleRetry();
        }
        resolve(false);
      });
      srv.listen(this.port, '127.0.0.1', () => {
        this.server = srv;
        this.listening = true;
        this.lastError = '';
        resolve(true);
      });
    });
  }

  stop() {
    this.stopped = true;
    if (this.retryTimer) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
    if (this.server) {
      try {
        this.server.close();
      } catch {}
      this.server = null;
      this.listening = false;
    }
  }

  _isLoopbackBackend() {
    try {
      const u = new URL(this.hostBrowser.backendUrl);
      return ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname) && Number(u.port || 80) === this.port;
    } catch {
      return false;
    }
  }

  _proxyToBackend(req, pathname, search, rawBody, effectiveAuthHeader) {
    return new Promise((resolve, reject) => {
      const cleanBase = String(this.hostBrowser.backendUrl || '').replace(/\/+$/, '');
      const cleanPath = String(pathname || '/').replace(/^\/+/, '');
      const targetUrl = new URL(`${cleanBase}/${cleanPath}${search || ''}`);
      const isHttps = targetUrl.protocol === 'https:';
      const lib = isHttps ? https : http;

      const headers = {
        Accept: 'application/json',
      };
      if (rawBody && rawBody.length > 0) {
        headers['Content-Type'] = req.headers['content-type'] || 'application/json';
        headers['Content-Length'] = rawBody.length;
      }
      if (effectiveAuthHeader) {
        headers['Authorization'] = effectiveAuthHeader;
      }
      if (req.headers['x-api-key']) {
        headers['x-api-key'] = req.headers['x-api-key'];
      }

      const upstream = lib.request(
        {
          hostname: targetUrl.hostname,
          port: targetUrl.port || (isHttps ? 443 : 80),
          path: targetUrl.pathname + targetUrl.search,
          method: req.method,
          timeout: 25000,
          agent: isHttps ? KEEP_ALIVE_HTTPS : KEEP_ALIVE_HTTP,
          headers,
        },
        (upRes) => {
          const chunks = [];
          upRes.on('data', (c) => chunks.push(c));
          upRes.on('end', () => {
            resolve({
              statusCode: upRes.statusCode || 200,
              headers: upRes.headers,
              body: Buffer.concat(chunks),
            });
          });
        }
      );
      upstream.on('error', reject);
      upstream.on('timeout', () => {
        upstream.destroy();
        reject(new Error('Upstream backend request timeout'));
      });
      if (rawBody && rawBody.length > 0) upstream.write(rawBody);
      upstream.end();
    });
  }

  _overlayRunningState(item) {
    if (!item || typeof item !== 'object' || !item.id) return item;
    const running = this.hostBrowser.running.get(item.id);
    if (running) {
      return {
        ...item,
        status: 1,
        pid: running.pid,
        ws: running.ws,
        http: running.http,
      };
    }
    if (this.hostBrowser.opening.has(item.id)) {
      return { ...item, status: 2 };
    }
    return { ...item, status: 0 };
  }

  async _handleRequest(req, res) {
    if (req.method === 'OPTIONS') {
      res.writeHead(204, {
        'Access-Control-Allow-Origin': '*',
        'Access-Control-Allow-Headers': 'Content-Type, Authorization, x-api-key',
        'Access-Control-Allow-Methods': 'GET, POST, PUT, DELETE, OPTIONS',
      });
      return res.end();
    }

    const urlObj = new URL(req.url || '/', `http://127.0.0.1:${this.port}`);
    const pathname = urlObj.pathname.replace(/\/+$/, '') || '/';
    const rawBody = req.method === 'GET' || req.method === 'HEAD' ? Buffer.alloc(0) : await readBody(req);
    const body = parseJsonSafe(rawBody);

    // Health endpoint (always public on localhost)
    if (pathname === '/health' || pathname === '/status') {
      return sendJson(res, 200, {
        success: true,
        data: {
          service: 'fingerbox-desktop-local-api',
          compatible: 'bitbrowser',
          port: this.port,
          loggedIn: Boolean(this.hostBrowser.authToken),
          openedCount: this.hostBrowser.running.size,
        },
      });
    }

    // Resolve auth: accept caller's Authorization / x-api-key, OR automatically reuse the
    // logged-in desktop session token (1:1 BitBrowser localhost experience: zero token config!)
    const incomingAuth = req.headers['authorization'] ? String(req.headers['authorization']) : '';
    const incomingApiKey = req.headers['x-api-key'] ? String(req.headers['x-api-key']) : '';
    const desktopToken = this.hostBrowser.authToken ? `Bearer ${this.hostBrowser.authToken}` : '';
    const effectiveAuth = incomingAuth || (incomingApiKey ? '' : desktopToken);
    if (incomingAuth && incomingApiKey) {
      return sendJson(res, 400, { success: false, msg: '请只提供一种 Local API 调用凭证' });
    }
    if (!incomingAuth && !incomingApiKey) {
      const host = req.headers.host?.toLowerCase();
      const localHosts = [`localhost:${this.port}`, `127.0.0.1:${this.port}`];
      if (!localHosts.includes(host) || (req.headers.origin && req.headers.origin !== `http://${host}`)
        || req.headers['sec-fetch-site'] === 'cross-site') {
        return sendJson(res, 403, { success: false, msg: '只有本机同源请求可复用桌面会话' });
      }
    }

    if (!effectiveAuth && !incomingApiKey) {
      return sendJson(res, 401, {
        success: false,
        msg: '智纹浏览器桌面端尚未登录，请先在桌面端登录账号后再调用本机接口',
      });
    }

    // A supplied credential must not inherit the authority of the signed-in
    // desktop. Verify its account before any local process or file operation.
    if (incomingAuth || incomingApiKey) {
      if (this._isLoopbackBackend()) {
        return sendJson(res, 502, { success: false, msg: 'Local API 端口与后端地址冲突' });
      }
      const caller = await this._proxyToBackend(
        { method: 'GET', headers: req.headers }, '/auth/me', '', null, incomingAuth
      );
      const identity = parseJsonSafe(caller.body);
      if (caller.statusCode !== 200 || !identity.success || !identity.data?.id) {
        return sendJson(res, caller.statusCode >= 500 ? 502 : 401, { success: false, msg: 'Local API 调用凭证无效' });
      }
      if (!desktopToken) {
        return sendJson(res, 401, { success: false, msg: '请先登录桌面客户端' });
      }
      const current = incomingAuth === desktopToken ? identity.data : await this.hostBrowser._api('/auth/me', 'GET');
      if (current?.id !== identity.data.id || this.hostBrowser.authToken !== desktopToken.slice(7)) {
        return sendJson(res, 403, { success: false, msg: '此凭证与当前桌面账号不匹配' });
      }
    }

    // ---- Host-side BitBrowser-compatible desktop window endpoints ----
    if (pathname === '/browser/open' && req.method === 'POST') {
      if (!body.id) return sendJson(res, 400, { success: false, msg: '缺少窗口 id' });
      const data = await this.hostBrowser.openBrowser(String(body.id), Array.isArray(body.args) ? body.args : []);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/browser/batch-open' && req.method === 'POST') {
      const ids = Array.isArray(body.ids) ? body.ids.map(String) : [];
      const data = await this.hostBrowser.batchOpenBrowsers(ids);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/browser/close' && req.method === 'POST') {
      if (!body.id) return sendJson(res, 400, { success: false, msg: '缺少窗口 id' });
      const data = await this.hostBrowser.closeBrowser(String(body.id));
      return sendJson(res, 200, { success: true, data });
    }

    if ((pathname === '/browser/close/all' || pathname === '/browser/close/byseqs') && req.method === 'POST') {
      if (pathname === '/browser/close/byseqs') {
        if (!Array.isArray(body.seqs) || body.seqs.some(seq =>
          !(typeof seq === 'number' || (typeof seq === 'string' && /^[+-]?\d+$/.test(seq.trim()))) ||
          !Number.isSafeInteger(Number(seq)))) {
          return sendJson(res, 400, { success: false, msg: '请提供有效的窗口序号数组 seqs' });
        }
        const seqSet = new Set(body.seqs.map(Number));
        const targets = Array.from(this.hostBrowser.running.values())
          .filter((r) => seqSet.has(Number(r.seq)))
          .map((r) => r.id);
        const reports = await Promise.allSettled(targets.map((id) => this.hostBrowser.closeBrowser(id)));
        const failed = reports.filter(report => report.status === 'rejected');
        const closed = reports.length - failed.length;
        if (failed.length) {
          return sendJson(res, 409, { success: false, data: { closed }, msg: `已确认关闭 ${closed} 个窗口，${failed.length} 个未确认。${String(failed[0].reason?.message || failed[0].reason)}` });
        }
        return sendJson(res, 200, { success: true, data: { closed } });
      }
      const data = await this.hostBrowser.closeAllBrowsers();
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/browser/bring-to-front' && req.method === 'POST') {
      if (!body.id) return sendJson(res, 400, { success: false, msg: '缺少窗口 id' });
      const data = await this.hostBrowser.bringToFront(String(body.id));
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/browser/pids' && req.method === 'POST') {
      const ids = Array.isArray(body.ids) ? body.ids.map(String) : [];
      const map = {};
      for (const id of ids) {
        const r = this.hostBrowser.running.get(id);
        if (r && r.pid) map[id] = r.pid;
      }
      return sendJson(res, 200, { success: true, data: map });
    }

    if (pathname === '/browser/pids/all' || pathname === '/browser/pids/alive') {
      const map = {};
      for (const [id, r] of this.hostBrowser.running.entries()) {
        if (r && r.pid) map[id] = r.pid;
      }
      return sendJson(res, 200, { success: true, data: map });
    }

    if (pathname === '/browser/opened') {
      return sendJson(res, 200, { success: true, data: this.hostBrowser.getOpenedWindows() });
    }

    if (pathname === '/windowbounds/flexable' && req.method === 'POST') {
      const data = await this.hostBrowser.arrangeFlexable(
        Array.isArray(body.seqlist) ? body.seqlist : [],
        body.orderBy || 'asc',
        Array.isArray(body.ids) ? body.ids : undefined
      );
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/windowbounds' && req.method === 'POST') {
      const data = await this.hostBrowser.arrangeCustom(body);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/cache/clear' && req.method === 'POST') {
      const data = await this.hostBrowser.clearCache(Array.isArray(body.ids) ? body.ids : [], false);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/cache/clear/exceptExtensions' && req.method === 'POST') {
      const data = await this.hostBrowser.clearCache(Array.isArray(body.ids) ? body.ids : [], true);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/cookies/clear' && req.method === 'POST') {
      const data = await this.hostBrowser.clearCookies(Array.isArray(body.ids) ? body.ids : []);
      return sendJson(res, 200, { success: true, data });
    }

    if (pathname === '/checkagent' && req.method === 'POST') {
      const data = await this.hostBrowser.checkProxyHost(body);
      return sendJson(res, 200, { success: true, data });
    }

    // ---- Transparent proxy to active backend (remote or local) ----
    if (this._isLoopbackBackend()) {
      return sendJson(res, 502, { success: false, msg: 'Local API 端口与后端地址冲突' });
    }

    const up = await this._proxyToBackend(req, pathname, urlObj.search, rawBody, effectiveAuth);

    // Overlay real-time local Chromium running state onto /browser/list and /browser/detail
    if (up.statusCode === 200 && (pathname === '/browser/list' || pathname === '/browser/detail')) {
      try {
        const parsed = JSON.parse(up.body.toString('utf8'));
        if (parsed && parsed.success && parsed.data) {
          if (pathname === '/browser/list' && Array.isArray(parsed.data.list)) {
            parsed.data.list = parsed.data.list.map((it) => this._overlayRunningState(it));
            if (body && body.opened === true) {
              parsed.data.list = parsed.data.list.filter((it) => it.status === 1);
              parsed.data.totalNum = parsed.data.list.length;
            }
          } else if (pathname === '/browser/detail' && typeof parsed.data === 'object') {
            parsed.data = this._overlayRunningState(parsed.data);
            // 1:1 BitBrowser /browser/detail protocol: populate data.cookie as JSON array string
            // (live CDP Storage.getCookies when running, cached/extracted snapshot when closed)
            try {
              const cookieJson = await this.hostBrowser.resolveProfileCookiesForDetail(parsed.data);
              parsed.data.cookie = typeof cookieJson === 'string' ? cookieJson : '';
            } catch {
              if (typeof parsed.data.cookie !== 'string') parsed.data.cookie = '';
            }
          }
          return sendJson(res, 200, parsed);
        }
      } catch {}
    }

    res.writeHead(up.statusCode, {
      'Content-Type': up.headers['content-type'] || 'application/json; charset=utf-8',
      'Content-Length': up.body.length,
      'Access-Control-Allow-Origin': '*',
    });
    res.end(up.body);
  }
}

module.exports = { DesktopLocalApiServer, DEFAULT_LOCAL_API_PORT };
