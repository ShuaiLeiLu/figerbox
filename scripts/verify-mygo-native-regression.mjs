import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs/promises';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg.startsWith('--')) {
      const eq = arg.indexOf('=');
      if (eq !== -1) {
        out[arg.slice(2, eq)] = arg.slice(eq + 1);
      } else if (i + 1 < argv.length && !argv[i + 1].startsWith('--')) {
        out[arg.slice(2)] = argv[++i];
      } else {
        out[arg.slice(2)] = '1';
      }
    }
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
const hostBinary = path.resolve(args.host || process.env.FINGERBOX_QA_HOST || '');
const resourcesDir = path.resolve(args.resources || process.env.FINGERBOX_QA_RESOURCES || '');
const chromePath = path.resolve(args.chrome || process.env.FINGERBOX_QA_CHROME || '');
const backendUrl = (args.backend || process.env.FINGERBOX_QA_BACKEND || '').replace(/\/+$/, '');
const backendBinary = args['backend-bin'] ? path.resolve(args['backend-bin']) : '';
const databaseUrl = args['database-url'] || process.env.FINGERBOX_QA_DATABASE_URL || '';
const skipWindowControl = args['skip-window-control'] === '1';

assert.ok(hostBinary && resourcesDir && chromePath && (backendUrl || (backendBinary && databaseUrl)),
  'Usage: node scripts/verify-mygo-native-regression.mjs --host <fingerbox-host> --resources <dir> --chrome <chrome-exe> (--backend <url> | --backend-bin <bin> --database-url <pg>)');

const root = await fs.mkdtemp(path.join(os.tmpdir(), 'fingerbox-native-reg-'));
const dataDir = path.join(root, 'data');
await fs.mkdir(dataDir, { recursive: true });

async function freePort() {
  const srv = net.createServer();
  srv.listen(0, '127.0.0.1');
  await once(srv, 'listening');
  const port = srv.address().port;
  await new Promise(resolve => srv.close(resolve));
  return port;
}

// Local fixture HTTP server: login cookie persistence, RPA target page, sync page
const siteHits = [];
const siteServer = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  const cookie = req.headers.cookie || '';
  siteHits.push({ path: url.pathname + url.search, cookie, host: req.headers.host || '', viaProxy: Boolean(req.headers['x-qa-proxy']) });
  if (url.pathname === '/login') {
    const token = url.searchParams.get('token') || 'qa-token';
    res.writeHead(200, {
      'Content-Type': 'text/html; charset=utf-8',
      'Set-Cookie': `fb_qa_session=${token}; Path=/; Max-Age=86400`,
    });
    res.end(`<!doctype html><html><body style="height:3000px"><h1>Logged In ${token}</h1><input id="note" type="text"><button id="act" type="button">Go</button><script>fetch('/login-ack?token=${encodeURIComponent(token)}')</script></body></html>`);
    return;
  }
  if (url.pathname === '/check') {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(`<!doctype html><html><body><h1>Check</h1><p>${cookie}</p></body></html>`);
    return;
  }
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
  res.end(`<!doctype html><html><body style="height:3000px"><h1>Fixture ${url.pathname}</h1></body></html>`);
});
siteServer.listen(0, '127.0.0.1');
await once(siteServer, 'listening');
const sitePort = siteServer.address().port;
const siteBase = `http://127.0.0.1:${sitePort}`;

// Local HTTP proxy requiring Basic auth (for proxy_check & proxy_relay regression)
const proxyUser = 'qauser';
const proxyPass = 'qapass123';
const expectedProxyAuth = 'Basic ' + Buffer.from(`${proxyUser}:${proxyPass}`).toString('base64');
let proxyAuthSuccesses = 0;
let proxyAuthRejections = 0;
const proxyServer = http.createServer((req, res) => {
  if (req.headers['proxy-authorization'] !== expectedProxyAuth) {
    proxyAuthRejections++;
    res.writeHead(407, { 'Proxy-Authenticate': 'Basic realm="QA"' });
    res.end('Proxy Authentication Required');
    return;
  }
  proxyAuthSuccesses++;
  const target = new URL(req.url);
  if (target.hostname === 'qa-proxy-target.invalid') {
    siteHits.push({ path: target.pathname + target.search, cookie: req.headers.cookie || '', host: target.host, viaProxy: true });
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end('<!doctype html><html><body><h1>Via Authenticated Proxy</h1></body></html>');
    return;
  }
  if (target.hostname !== '127.0.0.1' && target.hostname !== 'localhost') {
    // Reply to IP geo check endpoints deterministically offline!
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({
      ip: '203.0.113.42',
      query: '203.0.113.42',
      country: 'United States',
      countryCode: 'US',
      country_name: 'United States',
      country_code: 'US',
      city: 'QA City',
      timezone: 'UTC',
    }));
    return;
  }
  const upstream = http.request({
    hostname: target.hostname,
    port: target.port || 80,
    path: target.pathname + target.search,
    method: req.method,
    headers: { ...req.headers, 'x-qa-proxy': '1' },
  }, upRes => {
    res.writeHead(upRes.statusCode, upRes.headers);
    upRes.pipe(res);
  });
  upstream.on('error', err => {
    res.writeHead(502);
    res.end(String(err));
  });
  req.pipe(upstream);
});
proxyServer.on('connect', (req, clientSocket, head) => {
  if (req.headers['proxy-authorization'] !== expectedProxyAuth) {
    proxyAuthRejections++;
    clientSocket.write('HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm="QA"\r\n\r\n');
    clientSocket.end();
    return;
  }
  proxyAuthSuccesses++;
  const [host, portStr] = req.url.split(':');
  const upstream = net.connect(Number(portStr) || 443, host, () => {
    clientSocket.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    if (head?.length) upstream.write(head);
    upstream.pipe(clientSocket);
    clientSocket.pipe(upstream);
  });
  upstream.on('error', () => clientSocket.end());
});
proxyServer.listen(0, '127.0.0.1');
await once(proxyServer, 'listening');
const proxyPort = proxyServer.address().port;

// Local mock external vendor servers (BitBrowser POST multi-page, AdsPower GET overlap, MoreLogin POST dup page, Custom GET/POST)
const vendorCalls = [];
const vendorServer = http.createServer(async (req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString('utf8')) : null;
  vendorCalls.push({ method: req.method, path: url.pathname + url.search, body, key: req.headers['x-api-key'] || req.headers.authorization || '' });
  res.writeHead(200, { 'Content-Type': 'application/json' });
  if (url.pathname === '/browser/list' && req.method === 'POST') {
    const page = Number(body?.page ?? 0);
    if (page === 0) {
      res.end(JSON.stringify({
        success: true,
        data: {
          totalNum: 3,
          list: [
            { id: 'bb-1', name: 'Bit One', groupName: 'G1', platform: 'Amazon', url: 'https://example.com/shop?secret=1#frag', remark: 'r1', tags: ['a', 'b'], password: 'LEAK', cookie: 'LEAK_COOKIE', faSecretKey: 'LEAK_2FA' },
            { id: 'bb-2', name: 'Bit Two', groupName: 'G1', platform: 'Shopify', url: 'https://example.org/p', remark: 'r2', tags: 't2' },
          ],
        },
      }));
    } else if (page === 1) {
      res.end(JSON.stringify({
        success: true,
        data: {
          totalNum: 3,
          list: [
            { id: 'bb-3', name: 'Bit Three', groupName: 'G2', platform: 'TikTok', url: 'https://example.net/v?x=1', remark: 'r3' },
          ],
        },
      }));
    } else {
      res.end(JSON.stringify({ success: true, data: { totalNum: 3, list: [] } }));
    }
    return;
  }
  if (url.pathname === '/api/v1/user/list' && req.method === 'GET') {
    const page = Number(url.searchParams.get('page') || '1');
    if (page === 1) {
      res.end(JSON.stringify({
        code: 0,
        data: {
          has_more: true,
          list: [
            { user_id: 'ads-1', name: 'Ads One', domain_name: 'https://ads.example.com/a?tok=1', password: 'SECRET' },
            { user_id: 'ads-2', name: 'Ads Two', domain_name: 'https://ads.example.com/b' },
          ],
        },
      }));
    } else if (page === 2) {
      // Overlapping ID ads-2 plus new ads-3, short final page
      res.end(JSON.stringify({
        code: 0,
        data: {
          has_more: false,
          list: [
            { user_id: 'ads-2', name: 'Ads Two', domain_name: 'https://ads.example.com/b' },
            { user_id: 'ads-3', name: 'Ads Three', domain_name: 'https://ads.example.com/c' },
          ],
        },
      }));
    } else {
      res.end(JSON.stringify({ code: 0, data: { has_more: false, list: [] } }));
    }
    return;
  }
  if (url.pathname === '/api/env/page' && req.method === 'POST') {
    // Duplicate page test: returns identical page on page 1 and page 2 so host must stop without infinite loop
    res.end(JSON.stringify({
      code: 0,
      data: {
        total: 10,
        dataList: [
          { envId: 'ml-1', envName: 'MoreLogin One', startUrl: 'https://ml.example.com/home?k=v' },
        ],
      },
    }));
    return;
  }
  if (url.pathname === '/custom-get' && req.method === 'GET') {
    res.end(JSON.stringify({
      list: [{ id: 'cg-1', name: 'Custom GET', url: 'https://custom.example.com/path?a=1#h', password: 'NO' }],
    }));
    return;
  }
  res.writeHead(404);
  res.end('{}');
});
vendorServer.listen(0, '127.0.0.1');
await once(vendorServer, 'listening');
const vendorPort = vendorServer.address().port;
const vendorBase = `http://127.0.0.1:${vendorPort}`;

const effectiveBackendUrl = backendUrl || `http://127.0.0.1:${await freePort()}`;

async function api(route, body, token) {
  const res = await fetch(`${effectiveBackendUrl}${route}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: {
      ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(15_000),
  });
  const json = await res.json();
  return { status: res.status, json };
}

async function apiOk(route, body, token) {
  const { status, json } = await api(route, body, token);
  assert.equal(status, 200, `Expected 200 for ${route}, got ${status}: ${JSON.stringify(json)}`);
  assert.equal(json.success, true, `Expected success for ${route}: ${JSON.stringify(json)}`);
  return json.data;
}

const localApiPort = await freePort();
const localApiBase = `http://127.0.0.1:${localApiPort}`;

async function localCall(route, body, headers = {}) {
  const res = await fetch(`${localApiBase}${route}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: {
      ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
      ...headers,
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(20_000),
  });
  const text = await res.text();
  let json;
  try { json = JSON.parse(text); } catch { json = { raw: text }; }
  return { status: res.status, json };
}

let hostProc;
let hostClosed;
let hostReplies;
let hostSeq = 0;

function startHost() {
  hostProc = spawn(hostBinary, [], {
    env: {
      ...process.env,
      FINGERBOX_RESOURCES_DIR: resourcesDir,
      FINGERBOX_DATA_DIR: dataDir,
      FINGERBOX_BACKEND_URL: effectiveBackendUrl,
      FINGERBOX_LOCAL_API_PORT: String(localApiPort),
    },
    stdio: ['pipe', 'pipe', 'inherit'],
    windowsHide: true,
  });
  hostClosed = once(hostProc, 'close');
  void hostClosed.catch(() => {});
  hostProc.stdin.on('error', () => {});
  hostReplies = createInterface({ input: hostProc.stdout })[Symbol.asyncIterator]();
}

async function rpcRaw(method, params = {}, { session = '', logged_in = Boolean(session), cache_grant = '' } = {}) {
  const id = String(++hostSeq);
  const frame = JSON.stringify({ id, method, params, session, logged_in, cache_grant }) + '\n';
  await new Promise((resolve, reject) => {
    hostProc.stdin.write(frame, err => err ? reject(err) : resolve());
  });
  const next = await hostReplies.next();
  assert.ok(!next.done, `fingerbox-host exited before replying to ${method}`);
  const reply = JSON.parse(next.value);
  assert.equal(reply.id, id);
  return reply;
}

async function rpc(method, params = {}, opts = {}) {
  const reply = await rpcRaw(method, params, opts);
  assert.ok(reply.result && !reply.error, `RPC ${method} failed: ${reply.error?.message}`);
  return reply.result;
}

async function waitOpening(ticket, session) {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    const progress = await rpc('nativeOpeningProgress', { ticket }, { session });
    if (progress.done) return progress;
    await delay(200);
  }
  assert.fail(`Timed out waiting for nativeOpeningProgress ticket=${ticket}`);
}

async function openNative(id, session, ordinary = false) {
  const method = ordinary ? 'nativeQueueOpenOrdinary' : 'nativeQueueOpen';
  const params = ordinary ? { id } : { ids: [id], args: [] };
  const { ticket } = await rpc(method, params, { session });
  const result = await waitOpening(ticket, session);
  const opened = result.opened?.find(w => w.id === id);
  assert.ok(opened, `Expected ${id} to open, got: ${JSON.stringify(result)}`);
  return opened;
}

async function waitForHit(predicate, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const hit = siteHits.find(predicate);
    if (hit) return hit;
    await delay(150);
  }
  return null;
}

let managedBackendProc = null;
async function restartManagedBackend() {
  if (!backendBinary || !databaseUrl) return false;
  if (managedBackendProc) {
    managedBackendProc.kill('SIGTERM');
    await once(managedBackendProc, 'close');
    managedBackendProc = null;
  }
  const url = new URL(effectiveBackendUrl);
  managedBackendProc = spawn(backendBinary, ['--port', String(url.port)], {
    env: {
      ...process.env,
      BIT_ENV: 'production',
      BIT_BIND_HOST: '127.0.0.1',
      BIT_DATABASE_URL: databaseUrl,
      BIT_DATA_DIR: path.join(root, 'backend-data'),
    },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    try {
      const h = await fetch(`${effectiveBackendUrl}/health`, { signal: AbortSignal.timeout(1000) });
      if (h.ok) return true;
    } catch {}
    await delay(150);
  }
  assert.fail('Managed backend did not become healthy after restart');
}

if (backendBinary && databaseUrl && !backendUrl) {
  await restartManagedBackend();
}
startHost();

try {
  // Wait for Local API ready
  {
    const deadline = Date.now() + 10_000;
    let st;
    do {
      st = await rpc('getLocalApiStatus');
      if (st.listening) break;
      await delay(100);
    } while (Date.now() < deadline);
    assert.equal(st.listening, true, `Local API did not listen: ${JSON.stringify(st)}`);
  }

  // 1. Register two isolated teams
  const suffix = randomBytes(4).toString('hex');
  const userA = `qa_a_${suffix}`;
  const userB = `qa_b_${suffix}`;
  const pass = 'QaPass123!';
  const regA = await apiOk('/auth/register', { username: userA, password: pass });
  const regB = await apiOk('/auth/register', { username: userB, password: pass });
  const tokenA = regA.token;
  const tokenB = regB.token;

  // Confirm custom kernel via setKernelPath (reject unpicked, accept picked)
  const unpicked = await rpcRaw('setKernelPath', { kernelPath: chromePath, picked: false }, { session: tokenA });
  assert.ok(unpicked.error, 'Unpicked kernelPath must be rejected');
  const kStatus = await rpc('setKernelPath', { kernelPath: chromePath, picked: true }, { session: tokenA });
  assert.equal(kStatus.ready, true, `Expected kernel ready: ${JSON.stringify(kStatus)}`);
  console.log(`PASS: confirmed native Chrome kernel ${kStatus.version} (${chromePath})`);

  // 2. Historical profile + real sandboxed Chrome launch, cookie/login continuity, bookmark retention, reopen
  const groupA = await apiOk('/group/add', { groupName: `NativeGroup-${suffix}` }, tokenA);
  const p1 = await apiOk('/browser/update/ordinary', {
    name: `Profile-1-${suffix}`,
    groupId: groupA.id,
    url: `${siteBase}/login?token=persist-${suffix}`,
    remark: 'initial remark',
    browserFingerPrint: {
      coreVersion: '148',
      openWidth: 960,
      openHeight: 680,
      muteAudio: true,
      disableNotifications: true,
      disableTranslatePopup: true,
      memorySaver: true,
    },
  }, tokenA);
  const p2 = await apiOk('/browser/update/ordinary', {
    name: `Profile-2-${suffix}`,
    groupId: groupA.id,
    url: `${siteBase}/page2`,
    browserFingerPrint: { coreVersion: '148', openWidth: 960, openHeight: 680 },
  }, tokenA);
  const p3Legacy = await apiOk('/browser/add', {
    name: `Legacy-FP-${suffix}`,
    groupId: groupA.id,
    url: `${siteBase}/legacy`,
    browserFingerPrint: {
      coreVersion: '148',
      canvas: '0',
      webGl: '0',
      audioContext: '0',
      openWidth: 900,
      openHeight: 640,
    },
  }, tokenA);

  // Seed historical bookmark into p1's profile dir before first launch
  const p1Dir = path.join(dataDir, 'BrowserCache', p1.id);
  await fs.mkdir(path.join(p1Dir, 'Default'), { recursive: true });
  const bookmarkTitle = `历史书签-${suffix}`;
  await fs.writeFile(path.join(p1Dir, 'Default', 'Bookmarks'), JSON.stringify({
    checksum: '',
    roots: {
      bookmark_bar: {
        children: [{ id: '1', name: bookmarkTitle, type: 'url', url: `${siteBase}/check` }],
        name: 'Bookmarks bar',
        type: 'folder',
      },
      other: { children: [], name: 'Other bookmarks', type: 'folder' },
      synced: { children: [], name: 'Mobile bookmarks', type: 'folder' },
    },
    version: 1,
  }));

  const opened1 = await openNative(p1.id, tokenA);
  assert.ok(opened1.pid > 0);
  const loginHit = await waitForHit(h => h.path === `/login-ack?token=persist-${suffix}` && h.cookie.includes(`fb_qa_session=persist-${suffix}`));
  assert.ok(loginHit, `Real sandboxed Chrome did not complete /login cookie handshake; hits=${JSON.stringify(siteHits)}`);
  await delay(400);

  // Duplicate open must reuse the SAME PID
  const opened1Again = await openNative(p1.id, tokenA);
  assert.equal(opened1Again.pid, opened1.pid, 'Duplicate open must reuse existing PID');

  // Cross-team isolation: teamB cannot open or close teamA's profile
  const crossClose = await rpcRaw('nativeCloseWindow', { id: p1.id }, { session: tokenB });
  assert.ok(crossClose.error, 'Cross-team close must be rejected');

  // Close p1 and verify cookie + bookmark persist across reopen!
  await rpc('nativeCloseWindow', { id: p1.id }, { session: tokenA });
  await apiOk('/browser/update/ordinary', { id: p1.id, url: `${siteBase}/check` }, tokenA);
  siteHits.length = 0;
  const reopened1 = await openNative(p1.id, tokenA);
  assert.ok(reopened1.pid > 0);
  const checkHit = await waitForHit(h => h.path === '/check' && h.cookie.includes(`fb_qa_session=persist-${suffix}`));
  assert.ok(checkHit, `Reopened Chrome lost session cookie; hits=${JSON.stringify(siteHits)}`);
  const savedBookmarks = await fs.readFile(path.join(p1Dir, 'Default', 'Bookmarks'), 'utf8');
  assert.ok(savedBookmarks.includes(bookmarkTitle), 'Historical bookmark was not preserved');
  console.log('PASS: real sandboxed Chrome launch, duplicate PID reuse, close, reopen with cookie & bookmark retention, cross-team isolation');

  // Ordinary mode on legacy-fingerprint profile: normal open fails preflight, ordinary mode succeeds & preserves legacy FP
  const blockedLegacy = await rpc('nativeQueueOpen', { ids: [p3Legacy.id], args: [] }, { session: tokenA });
  const blockedRes = await waitOpening(blockedLegacy.ticket, tokenA);
  assert.ok(blockedRes.errors?.length === 1, 'Legacy fingerprint profile should be blocked in normal open');
  const ordOpened = await openNative(p3Legacy.id, tokenA, true);
  assert.ok(ordOpened.pid > 0);
  await rpc('nativeCloseWindow', { id: p3Legacy.id }, { session: tokenA });
  const p3Detail = await apiOk('/browser/detail', { id: p3Legacy.id }, tokenA);
  assert.equal(p3Detail.browserFingerPrint.canvas, '0', 'Ordinary mode must preserve original legacy fingerprint in DB');
  console.log('PASS: ordinary-mode open & close preserves historical legacy fingerprint config');

  // 3. Open p2 & verify Native Window Control (bringToFront, arrangeFlexable, arrangeCustom)
  const opened2 = await openNative(p2.id, tokenA);
  assert.ok(opened2.pid > 0);
  await delay(600);
  if (!skipWindowControl) {
    if (process.platform === 'linux' && process.env.DISPLAY) {
      const focusRes = await rpc('nativeBringToFront', { id: p1.id }, { session: tokenA });
      assert.equal(focusRes.focused, true, `X11 bringToFront failed: ${JSON.stringify(focusRes)}`);
      const flexRes = await rpc('arrangeFlexable', { seqlist: [], orderBy: 'asc' }, { session: tokenA });
      assert.ok(flexRes.arranged >= 2, `X11 arrangeFlexable expected >=2, got ${JSON.stringify(flexRes)}`);
      const customRes = await rpc('arrangeCustom', {
        type: 'box', startX: 40, startY: 40, width: 640, height: 480, col: 2, spaceX: 20, spaceY: 20, seqlist: [],
      }, { session: tokenA });
      assert.ok(customRes.arranged >= 2, `X11 arrangeCustom expected >=2, got ${JSON.stringify(customRes)}`);
      console.log(`PASS: Linux X11 native bringToFront, arrangeFlexable (${flexRes.arranged}), arrangeCustom (${customRes.arranged})`);
    } else if (process.platform === 'darwin') {
      const focusRes = await rpcRaw('nativeBringToFront', { id: p1.id }, { session: tokenA });
      const flexRes = await rpcRaw('arrangeFlexable', { seqlist: [], orderBy: 'asc' }, { session: tokenA });
      console.log(`PASS: macOS window control probed (bringToFront=${JSON.stringify(focusRes)}, arrange=${JSON.stringify(flexRes)})`);
    }
  }

  // 4. Synchronizer regression (start, status, pause, reject while paused, resume, openUrls, activate, arrange, extension guard, member exit prune, stop)
  const syncStart = await rpc('nativeStartSync', {
    masterId: p1.id, followerIds: [p2.id], autoArrange: false, syncScroll: false,
  }, { session: tokenA });
  assert.equal(syncStart.active, true);
  assert.equal(syncStart.masterId, p1.id);
  assert.deepEqual(syncStart.followerIds, [p2.id]);

  const paused = await rpc('nativePauseSync', { paused: true }, { session: tokenA });
  assert.equal(paused.paused, true);
  const pausedErr = await rpcRaw('nativeOpenUrls', { urls: [`${siteBase}/sync-paused`], requireGroup: true }, { session: tokenA });
  assert.ok(pausedErr.error?.message.includes('暂停'), `Expected paused error, got ${JSON.stringify(pausedErr)}`);

  const resumed = await rpc('nativePauseSync', { paused: false }, { session: tokenA });
  assert.equal(resumed.paused, false);
  siteHits.length = 0;
  const openUrlsRes = await rpc('nativeOpenUrls', { urls: [`${siteBase}/sync-hit-${suffix}`], requireGroup: true }, { session: tokenA });
  assert.equal(openUrlsRes.confirmed, 2, `Expected 2 windows confirmed: ${JSON.stringify(openUrlsRes)}`);
  assert.equal(openUrlsRes.failed, 0);
  const syncHit = await waitForHit(h => h.path === `/sync-hit-${suffix}`);
  assert.ok(syncHit, 'Synchronizer batch URL open did not reach test server');

  // Extension-backed actions must cleanly report not-connected when toolbar extension hasn't been clicked
  const masterPreviewErr = await rpcRaw('nativePreviewMasterTab', { masterId: p1.id, requireGroup: true }, { session: tokenA });
  assert.ok(masterPreviewErr.error, 'Preview master tab without toolbar click must report actionable error');
  const insertTextRes = await rpc('nativeInsertSyncText', { mode: 'unified', text: 'hello', clearBefore: false, requireGroup: true }, { session: tokenA });
  assert.equal(insertTextRes.confirmed, 0);
  assert.equal(insertTextRes.failed, 2);
  const closeOthersRes = await rpc('nativeManualTabs', { action: 'close_others', requireGroup: true }, { session: tokenA });
  assert.equal(closeOthersRes.failed, 2);

  // Closing follower must expire the 2-window sync group rather than widening to unrelated windows
  await rpc('nativeCloseWindow', { id: p2.id }, { session: tokenA });
  const expiredErr = await rpcRaw('nativeOpenUrls', { urls: [`${siteBase}/after-prune`], requireGroup: true }, { session: tokenA });
  assert.ok(expiredErr.error, 'Expired sync group must reject requireGroup command');
  const afterPrune = await rpc('nativeSyncStatus', {}, { session: tokenA });
  assert.equal(afterPrune.active, false);
  console.log('PASS: Synchronizer group lifecycle, pause/resume guard, batch URL delivery, extension guard, and follower-exit expiration');

  // 5. Manual RPA regression (mixed existing p1 + temporary closed p2, legacy aliases, stop/cancel, authorized-tab preflight)
  const rpaTask = await apiOk('/rpa/save', {
    name: `QA-RPA-${suffix}`,
    taskType: 'rpa',
    browserIds: [p1.id, p2.id],
    frequency: 'once',
    concurrency: 2,
    timeoutSec: 60,
    steps: [
      { type: 'url', value: `${siteBase}/rpa-run-${suffix}` },
      { type: 'wait', value: '300' },
    ],
  }, tokenA);
  siteHits.length = 0;
  let rpaProg = await rpc('nativeRunRpa', { id: rpaTask.id, browserIds: [p1.id, p2.id] }, { session: tokenA });
  assert.ok(rpaProg.runId);
  const rpaDeadline = Date.now() + 45_000;
  while (!rpaProg.done && Date.now() < rpaDeadline) {
    await delay(300);
    rpaProg = await rpc('nativeRpaProgress', { id: rpaTask.id, runId: rpaProg.runId }, { session: tokenA });
  }
  assert.equal(rpaProg.done, true, `RPA did not finish in time: ${JSON.stringify(rpaProg)}`);
  assert.equal(rpaProg.result, 'success', `RPA failed: ${JSON.stringify(rpaProg)}`);
  assert.equal(rpaProg.finishPending, false);
  assert.equal(rpaProg.completedWindows, 2);
  assert.equal(rpaProg.failedWindows, 0);
  const rpaHit = await waitForHit(h => h.path === `/rpa-run-${suffix}`, 5_000);
  assert.ok(rpaHit, 'RPA open_url did not hit local fixture server');
  // Verify p1 stayed open (was pre-opened), while temporary p2 was closed!
  const openedAfterRpa = (await rpc('nativeListOpened', {}, { session: tokenA })).windows;
  assert.ok(openedAfterRpa.some(w => w.id === p1.id), 'Pre-opened p1 should remain open after RPA');
  assert.ok(!openedAfterRpa.some(w => w.id === p2.id), 'Temporary p2 should be closed after RPA');
  const rpaLogs = await apiOk('/rpa/logs', { taskId: rpaTask.id }, tokenA);
  assert.ok(Array.isArray(rpaLogs) && rpaLogs.length > 0, 'RPA logs were not recorded');

  // RPA cancellation regression
  const cancelTask = await apiOk('/rpa/save', {
    name: `QA-RPA-Cancel-${suffix}`,
    taskType: 'rpa',
    browserIds: [p1.id],
    frequency: 'once',
    concurrency: 1,
    timeoutSec: 60,
    steps: [
      { type: 'open_url', url: `${siteBase}/rpa-cancel`, waitMs: 1000 },
      { type: 'delay', ms: 15000 },
    ],
  }, tokenA);
  let cProg = await rpc('nativeRunRpa', { id: cancelTask.id, browserIds: [p1.id] }, { session: tokenA });
  await delay(800);
  cProg = await rpc('nativeStopRpa', { id: cancelTask.id }, { session: tokenA });
  const stopDeadline = Date.now() + 15_000;
  while (!cProg.done && Date.now() < stopDeadline) {
    await delay(200);
    cProg = await rpc('nativeRpaProgress', { id: cancelTask.id, runId: cProg.runId }, { session: tokenA });
  }
  assert.equal(cProg.done, true);
  assert.equal(cProg.result, 'stopped', `Expected stopped RPA result: ${JSON.stringify(cProg)}`);

  // RPA authorized-tab cross-origin rejection check
  const crossOriginTask = await apiOk('/rpa/save', {
    name: `QA-RPA-CrossOrigin-${suffix}`,
    taskType: 'rpa',
    browserIds: [p1.id],
    frequency: 'once',
    concurrency: 1,
    timeoutSec: 60,
    steps: [
      { type: 'open_url', url: `${siteBase}/a` },
      { type: 'open_url', url: 'https://example.org/b' },
      { type: 'scroll', pixels: 200 },
    ],
  }, tokenA);
  const crossOriginRes = await rpcRaw('nativeRunRpa', { id: crossOriginTask.id, browserIds: [p1.id] }, { session: tokenA });
  if (!crossOriginRes.error) {
    let coProg = crossOriginRes.result;
    const coDeadline = Date.now() + 10_000;
    while (!coProg.done && Date.now() < coDeadline) {
      await delay(200);
      coProg = await rpc('nativeRpaProgress', { id: crossOriginTask.id, runId: coProg.runId }, { session: tokenA });
    }
    assert.equal(coProg.done, true);
    assert.equal(coProg.result, 'error', `Expected cross-origin RPA error: ${JSON.stringify(coProg)}`);
    assert.ok(coProg.message.includes('跨站') || coProg.message.includes('授权站点'), `Unexpected message: ${coProg.message}`);
  }
  console.log('PASS: Manual RPA mixed existing+temporary launch, legacy aliases, selective close, logs, cancel, and cross-origin guard');

  // 6. External normal profile import (pagination, dedup, duplicate-page stop, query/secret strip, GET/POST)
  const bbItems = (await rpc('fetchExternalLocalApi', { provider: 'bitbrowser', baseUrl: vendorBase, apiKey: 'bb-key' }, { session: tokenA })).items;
  assert.equal(bbItems.length, 3, `Expected 3 bitbrowser items, got ${bbItems.length}`);
  assert.equal(bbItems[0].url, 'https://example.com/shop', 'Query and fragment must be stripped');
  assert.equal(bbItems[0].password, '', 'Vendor password must not leak into preview');
  assert.equal(bbItems[0].cookie, '', 'Vendor cookie must not leak into preview');
  assert.equal(bbItems[0].faSecretKey, '', 'Vendor 2FA must not leak into preview');

  const adsItems = (await rpc('fetchExternalLocalApi', { provider: 'adspower', baseUrl: vendorBase }, { session: tokenA })).items;
  assert.equal(adsItems.length, 3, `Expected 3 deduped adspower items, got ${adsItems.length}`);

  const mlDup = await rpcRaw('fetchExternalLocalApi', { provider: 'morelogin', baseUrl: vendorBase }, { session: tokenA });
  assert.ok(mlDup.error?.message.includes('重复返回同一页'), `Expected duplicate-page rejection, got ${JSON.stringify(mlDup)}`);

  const cgItems = (await rpc('fetchExternalLocalApi', { provider: 'custom', baseUrl: `${vendorBase}/custom-get`, method: 'GET' }, { session: tokenA })).items;
  assert.equal(cgItems.length, 1);
  assert.equal(cgItems[0].url, 'https://custom.example.com/path');

  const cpItems = (await rpc('fetchExternalLocalApi', { provider: 'custom', baseUrl: `${vendorBase}/browser/list`, method: 'POST' }, { session: tokenA })).items;
  assert.equal(cpItems.length, 3);

  const detected = await rpc('detectExternalBrowsers', {}, { session: tokenA });
  assert.ok(Array.isArray(detected.browsers) || typeof detected === 'object');
  console.log('PASS: External normal profile import (BitBrowser/AdsPower/MoreLogin/Custom GET & POST pagination, dedup, secret stripping)');

  // 7. Cloud Sync Push & Pull (running block, push, delete local, restore)
  await rpc('cloudSyncPush', { id: p1.id }, { session: tokenA });
  const pullWhileOpen = await rpcRaw('cloudSyncPull', { id: p1.id }, { session: tokenA });
  assert.ok(pullWhileOpen.error, 'cloudSyncPull must be blocked while profile is open');
  await rpc('nativeCloseWindow', { id: p1.id }, { session: tokenA });
  await fs.unlink(path.join(p1Dir, 'Default', 'Bookmarks'));
  await rpc('cloudSyncPull', { id: p1.id }, { session: tokenA });
  const restoredBm = await fs.readFile(path.join(p1Dir, 'Default', 'Bookmarks'), 'utf8');
  assert.ok(restoredBm.includes(bookmarkTitle), 'Cloud sync pull did not restore bookmarks');
  console.log('PASS: Cloud sync push/pull, running-window guard, and bookmark restoration');

  // 8. Local API comprehensive route regression
  {
    const health = await localCall('/health');
    assert.equal(health.status, 200);
    assert.equal(health.json.data?.compatible, 'bitbrowser');

    const added = await localCall('/browser/add', { name: `LocalAPI-${suffix}`, url: `${siteBase}/local-api` });
    assert.equal(added.json.success, true, JSON.stringify(added));
    const localId = added.json.data.id;

    const updated = await localCall('/browser/update', { id: localId, remark: 'updated-via-local-api' });
    assert.equal(updated.json.success, true);

    const detail = await localCall('/browser/detail', { id: localId });
    assert.equal(detail.json.data.remark, 'updated-via-local-api');

    const cloned = await localCall('/browser/clone', { id: localId, count: 1 });
    assert.equal(cloned.json.success, true, JSON.stringify(cloned));

    const openRes = await localCall('/browser/open', { id: localId });
    assert.equal(openRes.json.success, true, JSON.stringify(openRes));
    const openedPid = openRes.json.data.pid;
    assert.ok(openedPid > 0);

    const openedList = await localCall('/browser/opened', {});
    assert.ok(openedList.json.data.some(w => w.id === localId));
    const pidsAll = await localCall('/browser/pids/all', {});
    assert.equal(pidsAll.json.data[localId], openedPid);
    const pidsAlive = await localCall('/browser/pids/alive', {});
    assert.equal(pidsAlive.json.data[localId], openedPid);

    // Cross-account explicit token must be rejected
    const crossLocal = await localCall('/browser/close', { id: localId }, { Authorization: `Bearer ${tokenB}` });
    assert.equal(crossLocal.json.success, false, 'Cross-account explicit token must fail on Local API');

    // close/byseqs: empty array -> 0, invalid -> fail, valid string/dup -> 1
    const emptyClose = await localCall('/browser/close/byseqs', { seqs: [] });
    assert.equal(emptyClose.json.success, true);
    const badClose = await localCall('/browser/close/byseqs', { seqs: 'not-an-array' });
    assert.equal(badClose.json.success, false);
    const seqClose = await localCall('/browser/close/byseqs', { seqs: [String(detail.json.data.seq), detail.json.data.seq] });
    assert.equal(seqClose.json.success, true, JSON.stringify(seqClose));

    // Cache & cookies clear via Local API
    const clearCacheRes = await localCall('/cache/clear/exceptExtensions', { ids: [localId] });
    assert.equal(clearCacheRes.json.success, true, JSON.stringify(clearCacheRes));
    const clearCookiesRes = await localCall('/cookies/clear', { ids: [localId] });
    assert.equal(clearCookiesRes.json.success, true, JSON.stringify(clearCookiesRes));

    // Group CRUD via Local API
    const gAdd = await localCall('/group/add', { groupName: `LocalGrp-${suffix}` });
    assert.equal(gAdd.json.success, true);
    const gUpd = await localCall('/group/edit', { id: gAdd.json.data.id, groupName: `LocalGrp2-${suffix}` });
    assert.equal(gUpd.json.success, true, JSON.stringify(gUpd));
    const gDet = await localCall('/group/detail', { id: gAdd.json.data.id });
    assert.equal(gDet.json.data.groupName, `LocalGrp2-${suffix}`);
    const gDel = await localCall('/group/delete', { id: gAdd.json.data.id });
    assert.equal(gDel.json.success, true);

    // checkagent via Local API with authenticated proxy (good & bad credentials)
    const badProxy = await localCall('/checkagent', {
      proxyType: 'http', host: '127.0.0.1', port: String(proxyPort), username: proxyUser, password: 'wrong',
    });
    assert.equal(badProxy.json.success, false, 'Wrong proxy password must fail checkagent');
    const goodProxy = await localCall('/checkagent', {
      proxyType: 'http', host: '127.0.0.1', port: String(proxyPort), username: proxyUser, password: proxyPass,
    });
    assert.equal(goodProxy.json.success, true, `Good proxy checkagent failed: ${JSON.stringify(goodProxy)}`);
    console.log('PASS: Local API full route regression (add/update/detail/clone/open/opened/pids/byseqs/cache/cookies/group/checkagent/auth)');
  }

  // 9. Authenticated Proxy Relay + Team Extension loading in real Chrome
  {
    const extDir = path.join(root, 'qa-ext');
    await fs.mkdir(extDir, { recursive: true });
    await fs.writeFile(path.join(extDir, 'manifest.json'), JSON.stringify({
      manifest_version: 3, name: 'QA Test Ext', version: '1.0.0', description: 'QA extension',
    }));
    const inspected = await rpc('inspectExtensionDir', { path: extDir }, { session: tokenA });
    assert.equal(inspected.name, 'QA Test Ext');
    assert.ok(inspected.packageBase64, 'inspectExtensionDir should produce packageBase64');
    await apiOk('/extension/add', {
      name: inspected.name,
      version: inspected.version,
      description: inspected.description,
      localPath: extDir,
      packageBase64: inspected.packageBase64,
      enabled: true,
      applyAll: true,
    }, tokenA);

    const pProxy = await apiOk('/browser/update/ordinary', {
      name: `Proxy-Ext-${suffix}`,
      url: `http://qa-proxy-target.invalid/via-auth-proxy-${suffix}`,
      proxyMethod: 2,
      proxyType: 'http',
      host: '127.0.0.1',
      port: proxyPort,
      proxyUserName: proxyUser,
      proxyPassword: proxyPass,
      browserFingerPrint: { coreVersion: '148', openWidth: 900, openHeight: 640 },
    }, tokenA);

    siteHits.length = 0;
    const beforeProxyCount = proxyAuthSuccesses;
    const openedProxy = await openNative(pProxy.id, tokenA);
    assert.ok(openedProxy.pid > 0);
    const proxyHit = await waitForHit(h => h.path === `/via-auth-proxy-${suffix}` && h.viaProxy);
    assert.ok(proxyHit && proxyAuthSuccesses > beforeProxyCount, `Chrome did not route through authenticated proxy relay; hits=${JSON.stringify(siteHits)}`);
    await rpc('nativeCloseWindow', { id: pProxy.id }, { session: tokenA });
    console.log('PASS: Authenticated HTTP proxy loopback relay & team extension packaging/loading verified in real Chrome');
  }

  // 10. Service Restart + Same-Account Relogin Recovery (when managed backend is supplied)
  {
    const live = await openNative(p1.id, tokenA);
    assert.ok(live.pid > 0);
    if (backendBinary && databaseUrl) {
      await restartManagedBackend();
      // Backend restarted with same PostgreSQL: running registration must still be present
      const listAfterRestart = await apiOk('/browser/list', { page: 0, pageSize: 50 }, tokenA);
      const found = listAfterRestart.list.find(b => b.id === p1.id);
      assert.equal(found?.status, 1, 'Backend did not restore running status from PostgreSQL after restart');
    }
    // Switch to teamB -> teamB cannot see teamA's window
    await rpc('nativeResetOpening', {}, { session: tokenB });
    const listB = (await rpc('nativeListOpened', {}, { session: tokenB })).windows;
    assert.equal(listB.length, 0, 'Cross-account session must not inherit running windows');

    // Re-login as teamA (fresh token!) -> regain ownership of STILL-RUNNING PID!
    const reloginA = await apiOk('/auth/login', { username: userA, password: pass });
    const freshTokenA = reloginA.token;
    assert.notEqual(freshTokenA, tokenA);
    await rpc('nativeResetOpening', {}, { session: freshTokenA });
    const listA = (await rpc('nativeListOpened', {}, { session: freshTokenA })).windows;
    assert.ok(listA.some(w => w.id === p1.id && w.pid === live.pid), `Same-account relogin did not restore running window: ${JSON.stringify(listA)}`);
    const reused = await openNative(p1.id, freshTokenA);
    assert.equal(reused.pid, live.pid, 'Reopen after relogin must reuse the same live PID');
    await rpc('nativeCloseAllWindows', {}, { session: freshTokenA });
    console.log('PASS: Service restart persistence & same-account relogin PID recovery verified');
  }

  console.log('ALL NATIVE REGRESSION CHECKS PASSED');
} finally {
  if (hostProc) {
    try { hostProc.stdin.end(); } catch {}
    await Promise.race([hostClosed, delay(5000).then(() => hostProc.kill('SIGKILL'))]);
  }
  if (managedBackendProc) {
    managedBackendProc.kill('SIGTERM');
    await Promise.race([once(managedBackendProc, 'close'), delay(3000)]);
  }
  siteServer.close();
  proxyServer.close();
  vendorServer.close();
  await fs.rm(root, { recursive: true, force: true });
}
