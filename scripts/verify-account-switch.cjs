const { execFileSync } = require('node:child_process');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

if (!process.versions.electron) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'fingerbox-switch-'));
  try {
    execFileSync(require('electron'), [__filename, '--user-data-dir=' + root], {
      stdio: 'inherit', windowsHide: true, timeout: 60000,
    });
  } finally {
    fs.rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
  return;
}

const { app, BrowserWindow, session } = require('electron');
const sessions = new Map();
let logins = 0;
let logouts = 0;
async function backend(req) {
  const endpoint = new URL(req.url).pathname;
  const headers = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*', 'Access-Control-Allow-Methods': 'GET,POST,OPTIONS' };
  if (req.method === 'OPTIONS') return new Response(null, { status: 204, headers });
  const token = req.headers.get('Authorization')?.slice(7);
  let data = { list: [], total: 0 };
  if (endpoint.endsWith('/auth/login')) {
    const { username } = await req.json();
    const user = { id: username, username, userType: 1, permissions: [], authorizedGroupIds: [] };
    const newToken = 'test-session-' + ++logins;
    sessions.set(newToken, user);
    data = { user, token: newToken };
  } else if (endpoint.endsWith('/auth/me')) {
    if (!sessions.has(token)) return Response.json({ success: false }, { status: 401, headers });
    data = sessions.get(token);
  } else if (endpoint.endsWith('/auth/logout')) {
    sessions.delete(token);
    logouts++;
  } else if (endpoint.endsWith('/user/list')) {
    data = [];
  }
  return Response.json({ success: true, data }, { headers });
}

async function run() {
  await app.whenReady();
  for (const scheme of ['http', 'https']) session.defaultSession.protocol.handle(scheme, backend);
  const win = new BrowserWindow({ show: false });
  const evaluate = code => win.webContents.executeJavaScript(code);
  const wait = async predicate => {
    const end = Date.now() + 10000;
    while (!(await evaluate(predicate).catch(() => false))) {
      assert.ok(Date.now() < end, 'Timed out waiting for ' + predicate + ': ' + await evaluate('document.body.innerText.slice(-320)'));
      await new Promise(resolve => setTimeout(resolve, 40));
    }
  };
  const button = label => 'document.querySelector(' + JSON.stringify('[aria-label="' + label + '"]') + ')';
  const login = async username => {
    await wait("document.querySelector('#login-password')");
    await evaluate(`for(const [id,value] of Object.entries({'login-username':${JSON.stringify(username)},'login-password':'demo-only'})){
      const input=document.getElementById(id);
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,value);
      input.dispatchEvent(new Event('input',{bubbles:true}));
    }
    document.querySelector('form').requestSubmit();`);
    await wait(button('账号菜单') + '?.textContent.includes(' + JSON.stringify(username) + ')');
  };
  const leave = async label => {
    await evaluate(button('账号菜单') + '.click()');
    const item = "Array.from(document.querySelectorAll('[role=menuitem]')).find(el=>el.textContent.includes(" + JSON.stringify(label) + '))';
    await wait(item);
    await evaluate(item + '.click()');
    await wait("document.querySelector('#login-password')");
  };
  const select = async username => {
    await wait(button('登录 ' + username));
    await evaluate(button('登录 ' + username) + '.click()');
  };
  await win.loadFile(path.resolve(__dirname, '../dist-renderer/index.html'));
  await evaluate(`localStorage.setItem('fingerbox_remember_creds', JSON.stringify({ username: 'legacy', password: 'obsolete' }));
    location.reload()`);
  await wait("document.querySelector('#login-username')?.value === 'legacy'");
  assert.equal(await evaluate("document.querySelector('#login-password').value"), '');
  assert.equal(await evaluate("localStorage.getItem('fingerbox_remember_creds')"), null);
  sessions.set('legacy-session', { id: 'legacy', username: 'legacy', userType: 1, permissions: [], authorizedGroupIds: [] });
  await evaluate(`localStorage.setItem('fingerbox_production_auth_token', 'legacy-session'); location.reload()`);
  await wait(button('账号菜单') + "?.textContent.includes('legacy')");
  await leave('切换账号');
  await select('legacy');
  await wait(button('账号菜单') + "?.textContent.includes('legacy')");
  await leave('切换账号');
  assert.equal(logins, 0);
  await login('alpha');
  await leave('切换账号');
  await login('beta');
  await leave('切换账号');
  await select('alpha');
  await wait(button('账号菜单') + "?.textContent.includes('alpha')");
  assert.equal(logins, 2);
  assert.equal(logouts, 0);
  await leave('退出登录');
  await wait(button('登录 beta'));
  assert.equal(await evaluate('Boolean(' + button('登录 alpha') + ')'), false);
  assert.equal(logouts, 1);
  await select('beta');
  await wait(button('账号菜单') + "?.textContent.includes('beta')");
  await leave('切换账号');
  assert.equal(logins, 2);
  sessions.clear();
  await select('beta');
  await wait("document.querySelector('[role=alert]')?.textContent.includes('失效')");
  assert.equal(await evaluate("document.querySelector('#login-username').value"), 'beta');
  await wait(button('登录 beta') + "?.textContent.includes('需重新登录')");
  await login('beta');
  await leave('切换账号');
  await select('beta');
  await wait(button('账号菜单') + "?.textContent.includes('beta')");
  assert.equal(logins, 3);
  console.log('PASS: legacy session migration, passwordless switch, logout isolation, expired session recovery');
}

run().then(() => app.exit(0)).catch(err => { console.error(err); app.exit(1); });
