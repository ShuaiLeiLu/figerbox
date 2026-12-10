#!/usr/bin/env node
/**
 * End-to-end verification for F01 (Production-mode Desktop Bridge & Auth).
 *
 * Spins up an isolated `BIT_ENV=production` Docker backend on a free loopback port,
 * a local deterministic HTML test page, and a real Windows Electron desktop client
 * with an isolated `--user-data-dir`, then verifies:
 *   0. Production hardening & bridge boundaries (no default admin, 401 unauth, session-only bridge)
 *   1. External script open via X-API-KEY -> CDP connect -> read page title -> desktop reopen same profile -> same PID & endpoints, single window
 *   2. External script close -> desktop UI/state updated, Chromium process exited, old CDP endpoint unreachable
 *   3. Invalid API key & rotated old API key -> 401; unauthorized profile (cross-team & employee) -> 403; desktop offline -> 503
 *   4. Keep window open -> restart production backend -> desktop auto-reconnects -> script reconnects & closes original window
 *
 * Usage:
 *   node scripts/verify-f01-production.mjs [--skip-build] [--image <docker-image>] [--desktop-session] [--packaged]
 */

import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const args = process.argv.slice(2);
const packaged = args.includes('--packaged');
const sessionMode = packaged || args.includes('--desktop-session');
const skipBuild = args.includes('--skip-build');
const imageArgIdx = args.indexOf('--image');
const IMAGE = imageArgIdx >= 0 && args[imageArgIdx + 1] ? args[imageArgIdx + 1] : 'fingerbox-f01-backend:test';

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

function runDocker(dockerArgs, opts = {}) {
  return execFileSync('docker', dockerArgs, {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    stdio: opts.inherit ? 'inherit' : ['ignore', 'pipe', 'pipe'],
  });
}

async function apiCall(baseUrl, endpoint, { method = 'POST', headers = {}, body } = {}) {
  const reqHeaders = { ...headers };
  let payload;
  if (method !== 'GET' && body !== undefined) {
    reqHeaders['Content-Type'] = 'application/json';
    payload = JSON.stringify(body);
  }
  const res = await fetch(`${baseUrl}${endpoint}`, {
    method,
    headers: reqHeaders,
    body: payload,
  });
  const text = await res.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    // non-json response
  }
  return { status: res.status, json, text };
}

async function waitFor(label, fn, timeoutMs = 30000, intervalMs = 300) {
  const deadline = Date.now() + timeoutMs;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (err) {
      lastError = err;
    }
    await delay(intervalMs);
  }
  throw new Error(`Timeout waiting for ${label}${lastError ? `: ${lastError.message}` : ''}`);
}

async function cdpSend(wsUrl, method, params = {}, timeoutMs = 15000) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const id = Math.floor(Math.random() * 1e6) + 1;
    let settled = false;
    const timer = setTimeout(() => {
      if (!settled) {
        settled = true;
        try { ws.close(); } catch {}
        reject(new Error(`CDP timeout: ${method}`));
      }
    }, timeoutMs);

    const done = (err, val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try { ws.close(); } catch {}
      if (err) reject(err);
      else resolve(val);
    };

    ws.addEventListener('open', () => {
      ws.send(JSON.stringify({ id, method, params }));
    });
    ws.addEventListener('message', (ev) => {
      try {
        const msg = JSON.parse(String(ev.data));
        if (msg.id === id) {
          if (msg.error) done(new Error(msg.error.message || JSON.stringify(msg.error)));
          else done(null, msg.result || {});
        }
      } catch {
        // ignore events
      }
    });
    ws.addEventListener('error', (err) => done(new Error(`CDP WebSocket error: ${err.message || 'failed'}`)));
    ws.addEventListener('close', () => {
      if (!settled) done(new Error(`CDP WebSocket closed before reply to ${method}`));
    });
  });
}

async function cdpEval(wsUrl, expression, awaitPromise = true) {
  const res = await cdpSend(wsUrl, 'Runtime.evaluate', {
    expression,
    awaitPromise,
    returnByValue: true,
  });
  if (res.exceptionDetails) {
    throw new Error(`CDP eval exception: ${JSON.stringify(res.exceptionDetails)}`);
  }
  return res.result?.value;
}

async function getPageWs(httpEndpoint, urlPredicate) {
  const res = await fetch(`${httpEndpoint}/json/list`);
  assert.equal(res.status, 200);
  const targets = await res.json();
  const page = targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl && (!urlPredicate || urlPredicate(t)));
  return page?.webSocketDebuggerUrl || null;
}

async function readPageTitleViaCdp(httpEndpoint, expectedTitle) {
  let launched = false;
  return waitFor(`CDP page title "${expectedTitle}"`, async () => {
    const pageWs = await getPageWs(httpEndpoint, (t) => String(t.url || '').includes('/f01-test'));
    if (!launched && !pageWs) {
      const workbench = await getPageWs(httpEndpoint, t => t.url?.startsWith('file:'));
      if (workbench) {
        const result = await cdpSend(workbench, 'Runtime.evaluate', {
          expression: "(() => { const b = document.getElementById('launch-all-btn'); if (!b || b.disabled) return false; b.click(); return true })()",
          userGesture: true, returnByValue: true,
        });
        launched = result.result?.value === true;
      }
    }
    if (!pageWs) return false;
    const title = await cdpEval(pageWs, 'document.title', false);
    if (title === expectedTitle) return title;
    return false;
  }, 20000, 300);
}

function isProcessAlive(pid) {
  if (!pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return err.code === 'EPERM';
  }
}

function countChromeMainProcessesForProfile(profileId) {
  // Count Chromium main browser processes (no --type= flag) whose command line contains the profileId
  const ps = `
    $procs = Get-CimInstance Win32_Process -Filter "Name = 'chrome.exe'" | Where-Object {
      $_.CommandLine -and $_.CommandLine.Contains('${profileId}') -and (-not $_.CommandLine.Contains('--type='))
    }
    @($procs | Select-Object -ExpandProperty ProcessId) | ConvertTo-Json -Compress
  `;
  const out = execFileSync('powershell', ['-NoProfile', '-Command', ps], { encoding: 'utf8' }).trim();
  if (!out) return [];
  const parsed = JSON.parse(out);
  return Array.isArray(parsed) ? parsed : [parsed];
}

async function startTestPageServer(expectedTitle) {
  const port = await pickFreePort();
  const server = http.createServer((req, res) => {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(`<!doctype html><html><head><title>${expectedTitle}</title></head><body><h1>${expectedTitle}</h1></body></html>`);
  });
  await new Promise((resolve) => server.listen(port, '127.0.0.1', resolve));
  return { server, url: `http://127.0.0.1:${port}/f01-test` };
}

function buildPackagedDesktop(userDataDir) {
  const project = path.join(userDataDir, 'build-project');
  fs.mkdirSync(project);
  for (const item of ['build', 'config', 'electron', 'package.json']) {
    fs.cpSync(path.join(REPO_ROOT, item), path.join(project, item), { recursive: true });
  }
  fs.cpSync(path.join(userDataDir, 'renderer'), path.join(project, 'dist-renderer'), { recursive: true });
  const electronDist = path.join(REPO_ROOT, 'node_modules/electron/dist');
  const version = JSON.parse(fs.readFileSync(path.join(REPO_ROOT,'node_modules/electron/package.json'),'utf8')).version;
  execFileSync(process.execPath, [path.join(REPO_ROOT, 'node_modules/electron-builder/cli.js'),
    '--projectDir', project, '--config', path.join(project,'build/electron-online.cjs'),
    '--win', 'nsis','--x64','--publish','never', '--config.npmRebuild=false', '--config.electronVersion=' + version,
    '--config.electronDist=' + electronDist], {cwd:project, stdio:'inherit'});
  const pkg = JSON.parse(fs.readFileSync(path.join(project,'package.json'),'utf8'));
  const installer = path.join(project, 'release/online', `FingerBox-Online-${pkg.version}-x64.exe`);
  const sevenZip = path.join(process.env.ProgramFiles, '7-Zip/7z.exe');
  const extract = path.join(userDataDir, 'extracted');
  execFileSync(sevenZip,['x','-y','-bso0','-o'+extract,installer,'$PLUGINSDIR/app-64.7z']);
  execFileSync(sevenZip,['x','-y','-bso0','-o'+extract,path.join(extract,'$PLUGINSDIR/app-64.7z')]);
  assert.equal(fs.existsSync(path.join(extract,'resources/runtime/chrome-bin')),false);
  fs.cpSync(path.join(REPO_ROOT,'runtime/chrome-bin/148'),path.join(userDataDir,'chrome-bin/148'),{recursive:true});
  return path.join(extract, '智纹浏览器.exe');
}

async function launchElectronDesktop({ backendUrl, userDataDir, cdpPort }) {
  const electronExe = packaged ? buildPackagedDesktop(userDataDir) :
    path.join(REPO_ROOT, 'node_modules', 'electron', 'dist', 'electron.exe');
  assert.ok(fs.existsSync(electronExe), `Electron binary not found at ${electronExe}`);

  const localApiPort = await pickFreePort();
  const child = spawn(
    electronExe,
    [...(packaged ? [] : ['.']), `--user-data-dir=${userDataDir}`, `--remote-debugging-port=${cdpPort}`],
    {
      cwd: REPO_ROOT,
      env: { ...process.env, BIT_BACKEND_URL: backendUrl,
        VITE_DEV_SERVER_URL: pathToFileURL(path.join(userDataDir, 'renderer/index.html')).href,
        FINGERBOX_LOCAL_API_PORT: String(localApiPort) },
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: false,
    }
  );

  const logs = [];
  child.stdout?.on('data', (d) => logs.push(d.toString('utf8')));
  child.stderr?.on('data', (d) => logs.push(d.toString('utf8')));

  const cdpHttp = `http://127.0.0.1:${cdpPort}`;
  const pageWs = await waitFor('Electron renderer CDP target', async () => {
    const ws = await getPageWs(cdpHttp, (t) => String(t.url || '').includes('index.html'));
    return ws || false;
  }, 25000, 300);

  return { child, cdpHttp, pageWs, logs, localApiUrl: `http://127.0.0.1:${localApiPort}` };
}

async function loginInElectronDesktop(pageWs, username, password) {
  await waitFor('Electron login form ready', async () => {
    return cdpEval(
      pageWs,
      `Boolean(document.querySelector('form') && document.querySelectorAll('input').length >= 2)`
    );
  }, 15000, 250);

  await cdpEval(
    pageWs,
    `(async () => {
      const setNativeValue = (el, val) => {
        const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
        setter.call(el, val);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      };
      const form = document.querySelector('form');
      const userInput = form.querySelector('#login-username');
      const passInput = form.querySelector('input[type="password"]');
      if (!userInput || !passInput) throw new Error('Login inputs not found');
      setNativeValue(userInput, ${JSON.stringify(username)});
      setNativeValue(passInput, ${JSON.stringify(password)});
      await new Promise(r => setTimeout(r, 150));
      form.querySelector('button[type="submit"]').click();
      return true;
    })()`
  );

  await waitFor('Electron main window logged in', async () => {
    return cdpEval(
      pageWs,
      `Boolean(localStorage.getItem('fingerbox_production_auth_token')) && !document.querySelector('input[type="password"]')`
    );
  }, 20000, 300);
}

async function closeElectronDesktop(desktop) {
  if (!desktop?.child) return;
  if (desktop.child.exitCode === null) {
    try {
      await cdpEval(desktop.pageWs, `window.bitElectron?.close?.(); true`, false);
    } catch {
      // fallback to kill
    }
    const deadline = Date.now() + 8000;
    while (Date.now() < deadline && desktop.child.exitCode === null) {
      await delay(150);
    }
    if (desktop.child.exitCode === null) {
      try {
        execFileSync('taskkill', ['/PID', String(desktop.child.pid), '/T', '/F'], { stdio: 'ignore' });
      } catch {
        desktop.child.kill();
      }
    }
  }
}

async function main() {
  const runId = Date.now();
  const containerName = `fingerbox-f01-prod-${runId}`;
  const volumeName = `fingerbox-f01-data-${runId}`;
  const postgres = `fingerbox-f01-postgres-${runId}`;
  const network = `fingerbox-f01-net-${runId}`;
  const userDataDir = path.join(os.tmpdir(), `fingerbox-f01-desktop-${runId}`);
  const expectedTitle = `FingerBox F01 Test Page ${runId}`;

  let backendPort;
  let testServer;
  let desktop = null;
  const results = {};

  try {
    if (!skipBuild) {
      console.log(`[setup] Building Docker image ${IMAGE} from ./backend ...`);
      runDocker(['build', '--tag', IMAGE, './backend'], { inherit: true });
    }

    backendPort = await pickFreePort();
    const backendUrl = `http://127.0.0.1:${backendPort}`;
    execFileSync(process.execPath, ['node_modules/vite/bin/vite.js', 'build', '--mode', 'release',
      '--outDir', path.join(userDataDir, 'renderer')], {
      cwd: REPO_ROOT, env: { ...process.env, BIT_BACKEND_URL: backendUrl }, stdio: 'inherit',
    });
    runDocker(['network', 'create', network]);
    runDocker(['run', '-d', '--name', postgres, '--network', network, '--network-alias', 'db',
      '-e', 'POSTGRES_DB=fingerbox', '-e', 'POSTGRES_USER=fingerbox', '-e', 'POSTGRES_PASSWORD=ci-only',
      'postgres:16-alpine']);
    await waitFor('isolated PostgreSQL ready', () => {
      runDocker(['exec', postgres, 'pg_isready', '-h', '127.0.0.1', '-U', 'fingerbox', '-d', 'fingerbox']);
      return true;
    });
    testServer = await startTestPageServer(expectedTitle);
    console.log(`[setup] Test page: ${testServer.url}`);

    console.log(`[setup] Starting isolated BIT_ENV=production container ${containerName} on ${backendUrl} ...`);
    runDocker([
      'run', '-d',
      '--name', containerName,
      '--network', network,
      '-e', 'BIT_DATABASE_URL=postgresql://fingerbox:ci-only@db:5432/fingerbox?sslmode=disable',
      '-e', 'BIT_ENV=production',
      '-e', 'BIT_BIND_HOST=0.0.0.0',
      '-e', 'BIT_BACKEND_PORT=54545',
      '-e', 'BIT_DATA_DIR=/data',
      '-e', 'TZ=Asia/Shanghai',
      '-p', `127.0.0.1:${backendPort}:54545`,
      '-v', `${volumeName}:/data`,
      IMAGE,
    ]);

    await waitFor('production backend /health', async () => {
      const r = await apiCall(backendUrl, '/health', { method: 'GET' });
      return r.status === 200 && r.json?.success && r.json?.data?.service === 'bitbrowser-lite-rust';
    }, 20000, 300);

    // ------------------------------------------------------------------
    // Check 0: Production baseline & desktop bridge auth boundary
    // ------------------------------------------------------------------
    const defaultAdminLogin = await apiCall(backendUrl, '/auth/login', {
      body: { username: 'admin', password: 'admin123' },
    });
    assert.equal(defaultAdminLogin.json?.success, false, 'Default admin must not exist in production');

    const unauthConfigs = await apiCall(backendUrl, '/configs/all', { method: 'GET' });
    assert.equal(unauthConfigs.status, 401, 'Unauthenticated /configs/all must return 401');

    // Register Owner A (Team A) and Owner B (Team B)
    const ownerACreds = { username: `f01_owner_a_${runId % 100000}`, password: 'Password123!', name: 'Owner A' };
    const ownerBCreds = { username: `f01_owner_b_${runId % 100000}`, password: 'Password123!', name: 'Owner B' };

    const regA = await apiCall(backendUrl, '/auth/register', { body: ownerACreds });
    assert.equal(regA.status, 200);
    assert.equal(regA.json?.success, true, `Register A failed: ${regA.text}`);
    const sessionA = regA.json.data.token;

    const regB = await apiCall(backendUrl, '/auth/register', { body: ownerBCreds });
    assert.equal(regB.status, 200);
    assert.equal(regB.json?.success, true, `Register B failed: ${regB.text}`);
    const sessionB = regB.json.data.token;

    // Create an employee in Team A (no access to Owner A's private profile)
    const empCreds = { username: `f01_emp_a_${runId % 100000}`, password: 'Password123!', name: 'Employee A' };
    const rolesA = await apiCall(backendUrl, '/role/list', {
      headers: { Authorization: `Bearer ${sessionA}` },
      body: {},
    });
    const memberRole = (rolesA.json?.data || []).find((r) => r.roleName === '普通运营');
    assert.ok(memberRole, 'Member role not found');
    const empAdd = await apiCall(backendUrl, '/user/add', {
      headers: { Authorization: `Bearer ${sessionA}` },
      body: { ...empCreds, userType: 4, roleId: memberRole.id, authorizedGroupIds: [] },
    });
    assert.equal(empAdd.json?.success, true, `Add employee failed: ${empAdd.text}`);
    const empLogin = await apiCall(backendUrl, '/auth/login', {
      body: { username: empCreds.username, password: empCreds.password },
    });
    assert.equal(empLogin.json?.success, true);
    const sessionEmp = empLogin.json.data.token;

    // Enable per-owner API keys for Owner A and Owner B
    const extA0 = await apiCall(backendUrl, '/configs/extended', {
      method: 'GET',
      headers: { Authorization: `Bearer ${sessionA}` },
    });
    assert.equal(extA0.json?.success, true);
    assert.equal(extA0.json.data.localApiAuthEnabled, false, 'API key auth must default to disabled');
    const keyA1 = extA0.json.data.localApiToken;
    if (sessionMode) assert.equal(keyA1, '', 'Production sessions must not receive a service API key');
    else assert.ok(keyA1 && keyA1.length === 32, 'Owner A should receive a 32-char API key');
    const ownerAuth = sessionMode ? { Authorization: 'Bearer ' + sessionA } : { 'X-API-KEY': keyA1 };
    const keyHeader = { 'X-API-KEY': keyA1 || 'disabled-service-key' };

    const saveA = await apiCall(backendUrl, '/configs/extended/save', {
      headers: { Authorization: `Bearer ${sessionA}` },
      body: { localApiAuthEnabled: true },
    });
    assert.equal(saveA.json?.success, true);
    assert.equal(saveA.json.data.localApiAuthEnabled, !sessionMode);

    const extB0 = await apiCall(backendUrl, '/configs/extended', {
      method: 'GET',
      headers: { Authorization: `Bearer ${sessionB}` },
    });
    const keyB = extB0.json.data.localApiToken;
    if (sessionMode) assert.equal(keyB, '');
    else assert.ok(keyB && keyB !== keyA1, 'Owner B must have an isolated API key');
    await apiCall(backendUrl, '/configs/extended/save', {
      headers: { Authorization: `Bearer ${sessionB}` },
      body: { localApiAuthEnabled: true },
    });

    // Verify Employee cannot view or reset Owner A's API key
    const extEmp = await apiCall(backendUrl, '/configs/extended', {
      method: 'GET',
      headers: { Authorization: `Bearer ${sessionEmp}` },
    });
    assert.equal(extEmp.json.data.localApiToken, '', 'Employee must not see owner API key');
    const resetEmp = await apiCall(backendUrl, '/configs/api-token/reset', {
      headers: { Authorization: `Bearer ${sessionEmp}` },
      body: {},
    });
    if (sessionMode) assert.equal(resetEmp.json?.success, false);
    else assert.equal(resetEmp.status, 403, 'Employee resetting API token must return 403');

    // Verify API key cannot connect to /internal/desktop/commands or reset itself
    const bridgeWithKey = await apiCall(backendUrl, '/internal/desktop/commands', {
      headers: keyHeader,
      body: { windows: [] },
    });
    assert.equal(bridgeWithKey.status, sessionMode ? 404 : 401, 'Production must not expose the desktop command stream');
    const resetWithKey = await apiCall(backendUrl, '/configs/api-token/reset', {
      headers: keyHeader,
      body: {},
    });
    assert.equal(resetWithKey.status, sessionMode ? 401 : 403, 'API key must not be able to reset itself');

    // Create test profiles for Team A and Team B
    const profARes = await apiCall(backendUrl, '/browser/add', {
      headers: { Authorization: `Bearer ${sessionA}` },
      body: {
        name: 'F01-Test-A',
        url: testServer.url,
        proxyMethod: 2,
        proxyType: 'noproxy',
      },
    });
    assert.equal(profARes.json?.success, true, `Create profile A failed: ${profARes.text}`);
    const profileA = profARes.json.data;

    const profBRes = await apiCall(backendUrl, '/browser/add', {
      headers: { Authorization: `Bearer ${sessionB}` },
      body: {
        name: 'F01-Test-B',
        url: testServer.url,
        proxyMethod: 2,
        proxyType: 'noproxy',
      },
    });
    assert.equal(profBRes.json?.success, true);
    const profileB = profBRes.json.data;

    if (sessionMode) {
      const headers = { Authorization: `Bearer ${sessionB}` };
      const opening = await apiCall(backendUrl, '/browser/event/opening', { headers, body: { id: profileB.id, msg: 'QA opening fixture' } });
      assert.equal(opening.json?.success, true);
      const deleting = await apiCall(backendUrl, '/browser/delete', { headers, body: { id: profileB.id } });
      assert.equal(deleting.json?.success, false, 'An opening profile must survive a concurrent delete');
      const cancelled = await apiCall(backendUrl, '/browser/event/opening', { headers, body: { id: profileB.id, type: 'error', msg: 'QA cancellation' } });
      assert.equal(cancelled.json?.success, true);
    }

    // Before desktop launches: /browser/open must return 503
    const offlineBefore = await apiCall(backendUrl, '/browser/open', {
      headers: ownerAuth,
      body: { id: profileA.id },
    });
    assert.equal(offlineBefore.status, 503, `Expected 503 when desktop offline, got ${offlineBefore.status}`);

    results.check0_production_boundaries = {
      defaultAdminBlocked: true,
      unauthConfigsStatus: unauthConfigs.status,
      bridgeWithApiKeyStatus: bridgeWithKey.status,
      employeeResetStatus: resetEmp.status,
      apiKeySelfResetStatus: resetWithKey.status,
      offlineBeforeLaunchStatus: offlineBefore.status,
    };
    console.log('[pass] Check 0: Production baseline & boundaries verified');

    // ------------------------------------------------------------------
    // Launch real Windows Electron desktop client & log in as Owner A
    // ------------------------------------------------------------------
    const electronCdpPort = await pickFreePort();
    console.log(`[desktop] Launching real Electron desktop against ${backendUrl} (CDP ${electronCdpPort}) ...`);
    desktop = await launchElectronDesktop({ backendUrl, userDataDir, cdpPort: electronCdpPort });
    await loginInElectronDesktop(desktop.pageWs, ownerACreds.username, ownerACreds.password);
    console.log('[desktop] Logged in as Owner A in Electron UI');

    // Wait until desktop bridge connects to production backend (calling /browser/open won't 503)
    // First wait for desktop UI to show our profile row
    await waitFor('Desktop UI displays F01-Test-A', async () => {
      return cdpEval(desktop.pageWs, `document.body.innerText.includes('F01-Test-A')`);
    }, 15000, 300);

    // ------------------------------------------------------------------
    // Check 1: External script opens window, connects CDP, reads title,
    //          then desktop opens same profile -> same PID & endpoints, single window
    // ------------------------------------------------------------------
    const lifecycleUrl = sessionMode ? desktop.localApiUrl : backendUrl;
    if (sessionMode) {
      const localPids = (headers) => apiCall(lifecycleUrl, '/browser/pids/all', { headers, body: {} });
      assert.equal((await localPids({})).status, 200, 'Local script can use the signed-in desktop session');
      assert.equal((await localPids(keyHeader)).status, 401, 'An explicitly invalid key must be rejected locally');
      assert.equal((await localPids({ Authorization: 'Bearer ' + sessionB })).status, 403, 'A different team cannot use this desktop');
      assert.equal((await localPids({ Origin: 'https://example.invalid' })).status, 403, 'A web origin cannot inherit the local desktop session');
    }
    const openByScript = await waitFor('Script /browser/open succeeds once bridge connected', async () => {
      const r = await apiCall(lifecycleUrl, '/browser/open', {
        headers: ownerAuth,
        body: { id: profileA.id },
      });
      if (r.status === 503) return false;
      assert.equal(r.status, 200, `Expected 200 from /browser/open, got ${r.status}: ${r.text}`);
      assert.equal(r.json?.success, true, `open failed: ${r.text}`);
      return r.json.data;
    }, 30000, 500);

    assert.ok(openByScript.pid > 0, 'PID must be > 0');
    assert.ok(String(openByScript.http).startsWith('http://127.0.0.1:'), `Unexpected http: ${openByScript.http}`);
    assert.ok(String(openByScript.ws).startsWith('ws://127.0.0.1:'), `Unexpected ws: ${openByScript.ws}`);

    const cdpTitle1 = await readPageTitleViaCdp(openByScript.http, expectedTitle);
    assert.equal(cdpTitle1, expectedTitle);

    // Verify desktop UI reflects running state
    await waitFor('Desktop UI shows running/close state for F01-Test-A', async () => {
      const opened = await cdpEval(desktop.pageWs, `window.bitElectron.syncOpenedWindows()`);
      const hasCloseBtn = await cdpEval(
        desktop.pageWs,
        `Array.from(document.querySelectorAll('button')).some(b => b.closest('tr') && b.textContent.trim() === '关闭')`
      );
      return Array.isArray(opened) && opened.some((w) => w.id === profileA.id) && hasCloseBtn;
    }, 15000, 300);

    // Open the SAME profile from the real desktop client
    const openByDesktop = await cdpEval(
      desktop.pageWs,
      `window.bitElectron.openBrowser(${JSON.stringify(profileA.id)})`
    );
    assert.equal(openByDesktop.pid, openByScript.pid, 'Desktop open must return the exact same PID');
    assert.equal(openByDesktop.http, openByScript.http, 'Desktop open must return the exact same HTTP endpoint');
    assert.equal(openByDesktop.ws, openByScript.ws, 'Desktop open must return the exact same WS endpoint');

    const chromePids = countChromeMainProcessesForProfile(profileA.id);
    assert.equal(chromePids.length, 1, `Expected 1 Chromium main process, found ${JSON.stringify(chromePids)}`);
    assert.equal(chromePids[0], openByScript.pid, 'OS Chromium main PID must match returned PID');
    if (sessionMode) {
      const attempt = await apiCall(backendUrl, '/browser/delete', {
        headers: ownerAuth, body: { id: profileA.id },
      });
      assert.equal(attempt.json?.success, false, 'A remote service must not delete a running desktop profile without confirmation');
      assert.equal(isProcessAlive(openByScript.pid), true);
    }

    results.check1_open_cdp_dedup = {
      profileId: profileA.id,
      scriptOpen: { pid: openByScript.pid, http: openByScript.http, ws: openByScript.ws },
      desktopOpen: { pid: openByDesktop.pid, http: openByDesktop.http, ws: openByDesktop.ws },
      pageTitle: cdpTitle1,
      osChromeMainPids: chromePids,
    };
    console.log('[pass] Check 1: Script open, CDP title, and desktop dedup verified');

    // ------------------------------------------------------------------
    // Check 2: External script closes window -> desktop state updates,
    //          OS process exits, old CDP endpoint becomes unreachable
    // ------------------------------------------------------------------
    const closeByScript = await apiCall(lifecycleUrl, '/browser/close', {
      headers: ownerAuth,
      body: { id: profileA.id },
    });
    assert.equal(closeByScript.status, 200, `Close failed: ${closeByScript.status} ${closeByScript.text}`);
    assert.equal(closeByScript.json?.success, true);

    await waitFor('Chromium process exited', async () => !isProcessAlive(openByScript.pid), 10000, 200);

    await waitFor('Desktop UI & backend state updated to closed', async () => {
      const desktopOpened = await cdpEval(desktop.pageWs, `window.bitElectron.syncOpenedWindows()`);
      const backendOpened = await apiCall(backendUrl, '/browser/opened/ids', {
        headers: ownerAuth,
        body: {},
      });
      const hasCloseBtn = await cdpEval(
        desktop.pageWs,
        `Array.from(document.querySelectorAll('button')).some(b => b.textContent && b.textContent.trim() === '关闭')`
      );
      return desktopOpened.length === 0 && (backendOpened.json?.data || []).length === 0 && !hasCloseBtn;
    }, 15000, 300);

    let oldCdpFailed = false;
    try {
      await fetch(`${openByScript.http}/json/version`, { signal: AbortSignal.timeout(2000) });
    } catch {
      oldCdpFailed = true;
    }
    assert.equal(oldCdpFailed, true, 'Old CDP endpoint must be unreachable after close');

    results.check2_close_cleanup = {
      closeStatus: closeByScript.status,
      processExited: !isProcessAlive(openByScript.pid),
      oldCdpUnreachable: oldCdpFailed,
      remainingChromePids: countChromeMainProcessesForProfile(profileA.id),
    };
    console.log('[pass] Check 2: Script close, desktop status update, process exit & CDP invalidation verified');

    // ------------------------------------------------------------------
    // Check 3: 401 invalid key & rotated old key, 403 unauthorized profile,
    //          503 desktop offline (plus account isolation)
    // ------------------------------------------------------------------
    // The shared service and the per-machine listener have separate authentication contracts.
    const invalidKeyRes = await apiCall(backendUrl, '/browser/open', {
      headers: { 'X-API-KEY': 'invalid_key_00000000000000000000' },
      body: { id: profileA.id },
    });
    assert.equal(invalidKeyRes.status, 401, `Invalid key expected 401, got ${invalidKeyRes.status}`);

    // Rotate Owner A's API key
    const resetRes = await apiCall(backendUrl, '/configs/api-token/reset', {
      headers: { Authorization: `Bearer ${sessionA}` },
      body: {},
    });
    assert.equal(resetRes.status, 200);
    assert.equal(resetRes.json?.success, !sessionMode);
    const keyA2 = resetRes.json.data?.localApiToken;
    if (!sessionMode) assert.ok(keyA2 && keyA2 !== keyA1, 'Rotated key must differ from old key');
    const activeAuth = sessionMode ? ownerAuth : { 'X-API-KEY': keyA2 };

    const oldKeyRes = await apiCall(backendUrl, '/browser/open', {
      headers: keyHeader,
      body: { id: profileA.id },
    });
    assert.equal(oldKeyRes.status, 401, `Rotated old key expected 401, got ${oldKeyRes.status}`);

    // Cross-team unauthorized access (Owner A -> Team B's profile)
    const crossTeamOpen = await apiCall(backendUrl, '/browser/open', {
      headers: activeAuth,
      body: { id: profileB.id },
    });
    assert.equal(crossTeamOpen.status, 403, `Cross-team open expected 403, got ${crossTeamOpen.status}`);

    const crossTeamClose = await apiCall(backendUrl, '/browser/close', {
      headers: activeAuth,
      body: { id: profileB.id },
    });
    assert.equal(crossTeamClose.status, 403, `Cross-team close expected 403, got ${crossTeamClose.status}`);

    // Intra-team unauthorized employee access (Employee A -> Owner A's unshared profile)
    const empOpen = await apiCall(backendUrl, '/browser/open', {
      headers: { Authorization: `Bearer ${sessionEmp}` },
      body: { id: profileA.id },
    });
    assert.equal(empOpen.status, 403, `Unauthorized employee open expected 403, got ${empOpen.status}`);

    // Account isolation on desktop bridge: Owner A's desktop is online, Owner B's desktop is offline -> 503
    const ownerBOffline = await apiCall(backendUrl, '/browser/open', {
      headers: sessionMode ? { Authorization: 'Bearer ' + sessionB } : { 'X-API-KEY': keyB },
      body: { id: profileB.id },
    });
    assert.equal(ownerBOffline.status, 503, `Owner B with offline desktop expected 503, got ${ownerBOffline.status}`);

    // ------------------------------------------------------------------
    // Check 4: Keep window open -> restart production backend ->
    //          desktop reconnects -> script still connects & closes original window
    // ------------------------------------------------------------------
    const openForRestart = await apiCall(lifecycleUrl, '/browser/open', {
      headers: activeAuth,
      body: { id: profileA.id },
    });
    assert.equal(openForRestart.status, 200, `Open with rotated new key failed: ${openForRestart.status} ${openForRestart.text}`);
    assert.equal(openForRestart.json?.success, true);
    const beforeRestart = openForRestart.json.data;
    const titleBeforeRestart = await readPageTitleViaCdp(beforeRestart.http, expectedTitle);
    assert.equal(titleBeforeRestart, expectedTitle);

    console.log(`[restart] Restarting isolated production container ${containerName} while PID ${beforeRestart.pid} stays open ...`);
    const restartStart = Date.now();
    runDocker(['restart', containerName]);

    await waitFor('restarted backend /health', async () => {
      const r = await apiCall(backendUrl, '/health', { method: 'GET' });
      return r.status === 200 && r.json?.success;
    }, 20000, 300);

    // Wait for desktop bridge to reconnect and resync opened windows
    const syncedList = await waitFor('desktop reconnect and resync opened list', async () => {
      const r = await apiCall(lifecycleUrl, sessionMode ? '/browser/opened' : '/browser/opened/list', {
        method: 'GET',
        headers: activeAuth,
      });
      if (r.status !== 200 || !r.json?.success) return false;
      const found = (r.json.data || []).find((w) => w.id === profileA.id);
      return found || false;
    }, 25000, 300);
    const reconnectMs = Date.now() - restartStart;

    assert.equal(syncedList.pid, beforeRestart.pid, 'Reconnected window PID must match original');
    assert.equal(syncedList.http, beforeRestart.http, 'Reconnected HTTP endpoint must match original');
    assert.equal(syncedList.ws, beforeRestart.ws, 'Reconnected WS endpoint must match original');

    // Script calls /browser/open again after restart -> must reuse the exact same window
    const openAfterRestart = await apiCall(lifecycleUrl, '/browser/open', {
      headers: activeAuth,
      body: { id: profileA.id },
    });
    assert.equal(openAfterRestart.status, 200);
    assert.equal(openAfterRestart.json.data.pid, beforeRestart.pid);
    assert.equal(openAfterRestart.json.data.http, beforeRestart.http);
    assert.equal(openAfterRestart.json.data.ws, beforeRestart.ws);

    const titleAfterRestart = await readPageTitleViaCdp(openAfterRestart.json.data.http, expectedTitle);
    assert.equal(titleAfterRestart, expectedTitle);

    // Script closes the original window after restart
    const closeAfterRestart = await apiCall(lifecycleUrl, '/browser/close', {
      headers: activeAuth,
      body: { id: profileA.id },
    });
    assert.equal(closeAfterRestart.status, 200);
    assert.equal(closeAfterRestart.json?.success, true);

    await waitFor('original Chromium process exited after restart-close', async () => !isProcessAlive(beforeRestart.pid), 10000, 200);
    let cdpDeadAfterRestartClose = false;
    try {
      await fetch(`${beforeRestart.http}/json/version`, { signal: AbortSignal.timeout(2000) });
    } catch {
      cdpDeadAfterRestartClose = true;
    }
    assert.equal(cdpDeadAfterRestartClose, true);

    results.check4_backend_restart_reconnect = {
      beforeRestart: { pid: beforeRestart.pid, http: beforeRestart.http, ws: beforeRestart.ws },
      afterRestartSynced: { pid: syncedList.pid, http: syncedList.http, ws: syncedList.ws },
      afterRestartReopenPid: openAfterRestart.json.data.pid,
      reconnectMs,
      titleAfterRestart,
      closeAfterRestartStatus: closeAfterRestart.status,
      processExited: !isProcessAlive(beforeRestart.pid),
      cdpDeadAfterClose: cdpDeadAfterRestartClose,
    };
    console.log(`[pass] Check 4: Backend restart & desktop reconnect verified (${reconnectMs}ms)`);

    // Finish Check 3: Close Owner A's desktop and verify Owner A gets 503 when desktop goes offline
    await closeElectronDesktop(desktop);
    desktop = null;

    const ownerAOfflineAfterClose = await waitFor('Owner A returns 503 after desktop exits', async () => {
      const r = await apiCall(backendUrl, '/browser/open', {
        headers: activeAuth,
        body: { id: profileA.id },
      });
      return r.status === 503 ? r : false;
    }, 10000, 300);

    if (sessionMode) {
      const removed = await apiCall(backendUrl, '/browser/delete', {
        headers: ownerAuth, body: { id: profileA.id },
      });
      assert.equal(removed.json?.success, true, 'Confirmed closed profile can be deleted');
    }
    results.check3_auth_and_offline = {
      invalidKeyStatus: invalidKeyRes.status,
      ...(sessionMode ? { serviceKeysDisabled: true } : { rotatedOldKeyStatus: oldKeyRes.status, rotatedNewKeyWorked: true }),
      crossTeamOpenStatus: crossTeamOpen.status,
      crossTeamCloseStatus: crossTeamClose.status,
      unauthorizedEmployeeOpenStatus: empOpen.status,
      ownerBOfflineWhileOwnerAOnlineStatus: ownerBOffline.status,
      ownerAOfflineAfterDesktopExitStatus: ownerAOfflineAfterClose.status,
    };
    console.log('[pass] Check 3: auth, isolation and offline desktop verified for ' + (sessionMode ? 'production sessions' : 'owner keys'));

    console.log('\n=== F01 PRODUCTION E2E SUMMARY ===');
    console.log(JSON.stringify(results, null, 2));
  } finally {
    if (desktop) {
      await closeElectronDesktop(desktop).catch(() => {});
    }
    if (testServer?.server) {
      await new Promise((r) => testServer.server.close(r)).catch(() => {});
    }
    try { runDocker(['rm', '-f', containerName]); } catch {}
    try { runDocker(['rm', '-f', '-v', postgres]); } catch {}
    try { runDocker(['network', 'rm', network]); } catch {}
    try { runDocker(['volume', 'rm', '-f', volumeName]); } catch {}
    try { fs.rmSync(userDataDir, { recursive: true, force: true }); } catch {}
  }
}

main().catch((err) => {
  console.error('[FAIL]', err);
  process.exit(1);
});
