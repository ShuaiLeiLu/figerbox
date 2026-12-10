import assert from 'node:assert/strict';
import { copyVerifiedKernel, verifyKernelTree } from './verified-kernel-tree.mjs';
import { createHash, randomUUID } from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import { createReadStream, createWriteStream, existsSync } from 'node:fs';
import { once } from 'node:events';
import fs from 'node:fs/promises';
import net from 'node:net';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

// Exercise the packaged shell, its bundled Web UI and the private Rust pipe together.
const root = await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(), 'fingerbox-mygo-smoke-')));
const appData = path.join(root, 'roaming');
const offline = process.argv.includes('--offline');
const legacy = process.argv.includes('--legacy');
const nativeWindows = process.argv.includes('--validate-windows');
const registeredInstall = process.argv.find(arg => arg.startsWith('--registered-install='))?.slice('--registered-install='.length);
const legacyDir = path.join(root, 'old install');
const resumeArchive = process.env.FINGERBOX_QA_KERNEL_ARCHIVE;
const verifyDownload = !offline && (Boolean(resumeArchive) || process.env.FINGERBOX_VERIFY_REAL_KERNEL === '1');
const nested = legacy ? path.join(legacyDir,'resources/runtime/chrome-bin/148/nested') : path.join(appData, 'FingerBox', 'chrome-bin', '148', 'nested');
if (registeredInstall) {
  assert.ok(path.isAbsolute(registeredInstall) && !offline && !legacy && !verifyDownload,
    'Registry discovery requires an absolute expected install path and an online package with a fresh cache');
} else if (!offline && !verifyDownload) {
  if (nativeWindows) {
    await fs.mkdir(path.dirname(nested),{recursive:true});
    assert.ok(process.env.FINGERBOX_QA_BACKEND && !legacy);
    const entry = JSON.parse(await fs.readFile('config/kernel-catalog.json','utf8')).find(e=>e.major==='148');
    const wrapper = path.basename(new URL(entry.url).pathname, '.zip');
    await copyVerifiedKernel(path.resolve('runtime/chrome-bin/148',wrapper), nested, entry);
  } else {
    await fs.mkdir(nested, {recursive:true});
    await fs.writeFile(path.join(nested, 'chrome.exe'), 'inventory fixture');
  }
}
if (verifyDownload && resumeArchive) {
  const entry = JSON.parse(await fs.readFile('config/kernel-catalog.json','utf8')).find(e=>e.major==='148');
  const digest = createHash('sha256');
  for await (const chunk of createReadStream(resumeArchive)) digest.update(chunk);
  assert.equal(digest.digest('hex'),entry.sha256.win32,'QA archive digest mismatch');
  const size=(await fs.stat(resumeArchive)).size;
  const cached = path.join(appData,'FingerBox','chrome-bin');
  await fs.mkdir(cached,{recursive:true});
  // Recreate a download interrupted just before completion; only trusted
  // release bytes are used, and activation still goes through the real host.
  await pipeline(createReadStream(resumeArchive,{end:size-262145}),
    createWriteStream(path.join(cached,`.148-${entry.sha256.win32}.part`)));
}
const listener = net.createServer();
await new Promise(resolve => listener.listen(0, '127.0.0.1', resolve));
const port = listener.address().port;
await new Promise(resolve => listener.close(resolve));
const dist = path.resolve(process.argv.slice(2).find(arg => !arg.startsWith('--')) ||
  `release/${offline ? 'mygo-offline' : 'mygo'}/windows-amd64`);
const extracted = path.join(root, 'app');
try {
  const manifest = JSON.parse(await fs.readFile(path.join(dist, 'installer.json'), 'utf8'));
  assert.equal(path.basename(manifest.file), manifest.file);
  assert.equal(manifest.platform, 'windows');
  assert.equal(manifest.architecture, 'x64');
  assert.equal(Boolean(manifest.bundledKernel), offline);
  const archive = path.join(dist, manifest.file);
  assert.equal((await fs.stat(archive)).size, manifest.bytes);
  const digest = createHash('sha256');
  for await (const part of createReadStream(archive)) digest.update(part);
  assert.equal(digest.digest('hex'), manifest.sha256);
  const installed7z = path.join(process.env.ProgramFiles, '7-Zip', '7z.exe');
  execFileSync(existsSync(installed7z) ? installed7z : '7z', ['x', '-y', '-bso0', '-bsp0', '-o' + extracted, archive]);
  const entries = await fs.readdir(extracted, { recursive: true });
  const electronFiles = new Set(['electron.exe', 'app.asar', 'default_app.asar', 'electron.asar']);
  const browserFiles = new Set(['chrome.exe', 'chrome.dll', 'chrome-bin', 'msedgewebview2.exe']);
  for (const entry of entries) {
    const name = path.basename(entry).toLowerCase();
    assert.ok(!electronFiles.has(name), `候选安装包混入 Electron 文件：${entry}`);
    if (!offline) assert.ok(!browserFiles.has(name), `在线安装包混入浏览器运行时：${entry}`);
  }
  const packedHost = path.join(extracted, 'bin', 'fingerbox-host.exe');
  assert.ok((await fs.stat(packedHost)).isFile());
  if (manifest.hostBinary) {
    const bytes = await fs.readFile(packedHost);
    assert.deepEqual(manifest.hostBinary, {file: path.basename(packedHost), bytes: bytes.length,
      sha256: createHash('sha256').update(bytes).digest('hex')});
  }
  if (process.argv.includes('--verify-built-host')) {
    const metadata = JSON.parse(execFileSync('cargo', [
      'metadata', '--locked', '--no-deps', '--format-version', '1', '--manifest-path', 'desktop-host/Cargo.toml',
    ], { encoding: 'utf8' }));
    const artifact = manifest.hostArtifact ?? 'release/fingerbox-host.exe';
    assert.match(artifact, /^(?:[a-zA-Z0-9_-]+\/)?release\/fingerbox-host\.exe$/);
    const compiledHost = path.join(metadata.target_directory, artifact);
    const [packed, compiled] = await Promise.all([fs.readFile(packedHost), fs.readFile(compiledHost)]);
    assert.ok(packed.equals(compiled), 'NSIS contains a different Rust host than the current release build');
    console.log('PASS: packaged Rust host matches the release binary byte for byte');
  }
  execFileSync(process.execPath, [
    fileURLToPath(new URL('./verify-mygo-local-api.mjs', import.meta.url)),
    packedHost, extracted, path.join(root, 'local-api'),
  ], { stdio: 'inherit', windowsHide: true, timeout: 120_000 });
  if (offline) {
    const entry = JSON.parse(await fs.readFile('config/kernel-catalog.json','utf8')).find(item=>item.major==='148');
    await verifyKernelTree(path.join(extracted,'runtime','chrome-bin','148'),entry);
    console.log('PASS: packaged kernel tree matches the pinned release digest');
  }
  if (!offline) {
    const mib = manifest.bytes / 1048576;
    console.log(`Windows 在线安装包 ${mib.toFixed(2)} MiB，PRD 建议预算 50 MiB（${mib <= 50 ? '预算内' : '超出建议预算'}）`);
  }
} catch (err) {
  await fs.rm(root, { recursive: true, force: true });
  throw err;
}
const exe = path.join(extracted, 'FingerBox Lite.exe');
const occupied = net.createServer();
await new Promise(resolve => occupied.listen(0, '127.0.0.1', resolve));
const diagnosticPort = occupied.address().port;
const diagnosticUrl = 'http://127.0.0.1:' + diagnosticPort;
const appEnv = { ...process.env, APPDATA: appData, XDG_RUNTIME_DIR: root, TEMP: root, TMP: root,
    FINGERBOX_LOCAL_API_PORT: String(diagnosticPort),
    WEBVIEW2_USER_DATA_FOLDER: path.join(root, 'webview'),
    FINGERBOX_LEGACY_INSTALL_DIR: legacy ? legacyDir : '',
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1` };
if (registeredInstall) delete appEnv.FINGERBOX_LEGACY_INSTALL_DIR;
const child = spawn(exe, [], {
  env: appEnv,
  windowsHide: true, stdio: 'inherit',
});
const exited = once(child, 'exit');
let socket;
async function connectPage(shell) {
  let target;
  const deadline = Date.now() + 30000;
  while (!target && Date.now() < deadline && shell.exitCode === null) {
    const pages = await fetch(`http://127.0.0.1:${port}/json/list`).then(r => r.json()).catch(() => []);
    target = pages.find(p => p.type === 'page' && p.url.includes('host=mygo'));
    if (!target) await delay(200);
  }
  assert.ok(target, 'packaged WebView2 did not load the embedded page');
  socket?.close();
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await once(socket, 'open');
}
try {
  await connectPage(child);
  const deadline = Date.now() + 10000;
  let serial = 0;
  async function command(method, params, timeoutMs = 10000) {
    const id = ++serial;
    const reply = new Promise((resolve, reject) => {
      const timeout = setTimeout(() => { socket.removeEventListener('message', handler); reject(new Error('WebView operation timed out')); }, timeoutMs);
      function handler(evt) {
        const msg = JSON.parse(evt.data);
        if (msg.id !== id) return;
        clearTimeout(timeout);
        socket.removeEventListener('message', handler);
        if (msg.error || msg.result?.exceptionDetails) reject(new Error(JSON.stringify(msg.error || msg.result.exceptionDetails)));
        else resolve(msg.result);
      }
      socket.addEventListener('message', handler);
    });
    socket.send(JSON.stringify({ id, method, params }));
    return reply;
  }
  async function evaluate(expression, timeoutMs = 10000) {
    const reply = await command('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, timeoutMs);
    return reply.result.value;
  }
  let ready = false;
  while (!ready && Date.now() < deadline) {
    ready = await evaluate('Boolean(window.mygo?.call && document.querySelector("input[type=password]"))');
    if (!ready) await delay(100);
  }
  assert.ok(ready, 'React login form was not ready');
  const loadedScripts = () => evaluate("performance.getEntriesByType('resource').map(e=>new URL(e.name).pathname.split('/').pop()).filter(name=>name.endsWith('.js'))");
  const loginScripts = await loadedScripts();
  assert.ok(loginScripts.some(name=>name.startsWith('index-')), 'missing renderer entry in resource timings');
  assert.ok(!loginScripts.some(name=>name.includes('Page-')), 'login loaded a workspace page');
  const getLocalStatus = () => evaluate('window.mygo.call("Shell.Invoke","getLocalApiStatus",{})');
  async function waitLocalStatus(predicate) {
    const until = Date.now() + 15000;
    do {
      const value = await getLocalStatus();
      assert.equal(value.port, diagnosticPort);
      if (predicate(value)) return;
      await delay(100);
    } while (Date.now() < until);
    assert.fail('Local API status did not reach the expected state');
  }
  await waitLocalStatus(s => !s.listening && s.error === 'EADDRINUSE');
  await new Promise(resolve => occupied.close(resolve));
  await waitLocalStatus(s => s.listening && !s.error);
  const localHealth = async () => {
    const response = await fetch(diagnosticUrl + '/health', { signal: AbortSignal.timeout(3000) });
    assert.equal(response.status, 200);
    return (await response.json()).data;
  };
  const health = await localHealth();
  assert.equal(health.loggedIn, false);
  assert.equal(health.compatible, 'bitbrowser');
  const statusResponse = await fetch(diagnosticUrl + '/status', {method:'POST'});
  assert.equal(statusResponse.status, 200);
  assert.deepEqual((await statusResponse.json()).data, health);
  assert.equal((await fetch(diagnosticUrl + '/health', {headers:{Origin:'https://example.invalid'}})).status, 403);
  assert.equal((await fetch(diagnosticUrl + '/unavailable')).status, 404);
  const embedded = await evaluate("fetch('./production.json').then(r => r.json())");
  let openAtShutdown;
  assert.equal(await evaluate('window.mygo.call("Shell.GetBackendUrl")'), embedded.backendUrl);
  assert.equal(await evaluate('window.mygo.call("Shell.SetBackendUrl", "https://example.invalid")'), embedded.backendUrl);
  const backendAddress = new URL(embedded.backendUrl);
  assert.equal(await evaluate('window.mygo.call("Shell.GetBackendPort")'),
    Number(backendAddress.port || (backendAddress.protocol === 'https:' ? 443 : 80)));
  if (process.env.FINGERBOX_QA_BACKEND) {
    const backend = new URL(process.env.FINGERBOX_QA_BACKEND);
    assert.equal(backend.hostname, '127.0.0.1', 'QA registration requires the isolated loopback backend');
    assert.equal(embedded.backendUrl, backend.href.replace(/\/$/, ''));
    const username = 'qa_' + randomUUID().replaceAll('-', '').slice(0, 16);
    const password = randomUUID().slice(0, 24);
    const reg = await fetch(new URL('/auth/register', backend), { method: 'POST',
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username, password }) });
    const registration = await reg.json();
    assert.equal(registration.success, true, registration.msg);
    const groupName = '回归分组-' + username;
    const group = await fetch(new URL('/group/add', backend), { method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + registration.data.token },
      body: JSON.stringify({ groupName }) }).then(r => r.json());
    assert.equal(group.success, true, group.msg);
    await evaluate(`(() => {
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set;
      for(const [id,value] of ${JSON.stringify([['login-username',username],['login-password',password]])}) {
        const input = document.getElementById(id);
        set.call(input, value);
        input.dispatchEvent(new Event('input', {bubbles:true}));
      }
      document.querySelector('form').requestSubmit();
      return true;
    })()`);
    const loginDeadline = Date.now() + 20000;
    let signedIn = false;
    while (!signedIn && Date.now() < loginDeadline) {
      signedIn = await evaluate(`!document.getElementById('login-password') && document.body.innerText.includes(${JSON.stringify(username)})`);
      if (!signedIn) await delay(150);
    }
    assert.ok(signedIn, 'test owner could not sign in to the packaged client');
    assert.equal((await localHealth()).loggedIn, true);
    await evaluate("Array.from(document.querySelectorAll('nav button')).find(b => b.textContent.trim() === '分组管理').click(); true");
    let groupVisible = false;
    const groupDeadline = Date.now() + 10000;
    while (!groupVisible && Date.now() < groupDeadline) {
      groupVisible = await evaluate(`Array.from(document.querySelectorAll('main td')).some(td => td.textContent === ${JSON.stringify(groupName)})`);
      if (!groupVisible) await delay(100);
    }
    assert.ok(groupVisible, 'persisted team group did not render in the packaged client');
    const groupScripts = await loadedScripts();
    assert.ok(groupScripts.some(name=>name.startsWith('GroupsPage-')));
    assert.ok(!groupScripts.some(name=>name.startsWith('SettingsPage-')));
    const oldName = 'QA profile ' + username;
    const newName = oldName + ' edited';
    const profileHeaders = { 'Content-Type': 'application/json', Authorization: 'Bearer ' + registration.data.token };
    const profile = await fetch(new URL('/browser/update', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ name: oldName, groupId: group.data.id }),
    }).then(r => r.json());
    assert.equal(profile.success, true, profile.msg);
    await evaluate("Array.from(document.querySelectorAll('nav button')).find(b => b.textContent.trim() === '浏览器窗口').click(); true");
    const editLabel = JSON.stringify('编辑窗口 ' + oldName);
    const editButton = `Array.from(document.querySelectorAll('button')).find(b => b.getAttribute('aria-label') === ${editLabel})`;
    async function waitForElement(expression) {
      const until = Date.now() + 10000;
      while (Date.now() < until) {
        if (await evaluate(`Boolean(${expression})`)) return;
        await delay(100);
      }
      assert.fail('Expected profile editor element did not appear');
    }
    await waitForElement(editButton);
    await evaluate(`${editButton}.click(); true`);
    const nameInput = 'document.querySelector(\'input[placeholder="自定义浏览器窗口名称"]\')';
    await waitForElement(nameInput);
    await evaluate(`(() => {
      const input = ${nameInput};
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, ${JSON.stringify(newName)});
      input.dispatchEvent(new Event('input', { bubbles: true }));
      input.form.requestSubmit();
      return true;
    })()`);
    await waitForElement(`Array.from(document.querySelectorAll('button')).find(b => b.getAttribute('aria-label') === ${JSON.stringify('编辑窗口 ' + newName)})`);
    const saved = await fetch(new URL('/browser/detail', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ id: profile.data.id }),
    }).then(r => r.json());
    assert.equal(saved.data.name, newName, 'editing metadata must work with local Cookie operations unavailable');
    const otherTeam = await fetch(new URL('/auth/register', backend), { method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: 'qb_' + username.slice(3), password: randomUUID().slice(0, 24) }),
    }).then(r => r.json());
    assert.equal(otherTeam.success, true, otherTeam.msg);
    const otherHeaders = { ...profileHeaders, Authorization: 'Bearer ' + otherTeam.data.token };
    const otherProfile = await fetch(new URL('/browser/update', backend), {
      method: 'POST', headers: otherHeaders, body: JSON.stringify({ name: 'Other team QA profile' }),
    }).then(r => r.json());
    assert.equal(otherProfile.success, true, otherProfile.msg);
    const ids = [profile.data.id, otherProfile.data.id];
    // Test only disposable profiles owned by the isolated QA teams.
    const userData = path.join(appData, 'FingerBox');
    if (nativeWindows) {
      const id = ids[0];
      const directory = path.join(userData, 'BrowserCache', id, 'Default');
      await fs.mkdir(directory, {recursive:true});
      const bookmark = path.join(directory, 'Bookmarks');
      const bar = {id:'1',type:'folder',name:'Bookmarks bar',children:[
        {id:'4',type:'url',name:'QA',url:'https://example.invalid/qa'}]};
      await fs.writeFile(bookmark, JSON.stringify({version:1,roots:{bookmark_bar:bar,
        other:{id:'2',name:'Other bookmarks',type:'folder',children:[]},
        synced:{id:'3',name:'Mobile bookmarks',type:'folder',children:[]}}}));
      const buttons = `Array.from(document.querySelectorAll('tr')).find(r=>r.innerText.includes(${JSON.stringify(newName)}))?.querySelectorAll('button')`;
      const action = label => `Array.from(${buttons} || []).find(b=>b.textContent.trim()===${JSON.stringify(label)})`;
      const invoke = (method, profileId) => evaluate(`window.mygo.call('Shell.Invoke',${JSON.stringify(method)},{id:${JSON.stringify(profileId)}})`, 30000);
      await assert.rejects(invoke('nativeOpenExisting',ids[1]));
      await assert.rejects(invoke('nativeCloseWindow',ids[1]), /无权操作该窗口/);
      await assert.rejects(invoke('nativeOpenExisting',id), /以普通模式打开/);
      const deniedOrdinary = await fetch(new URL('/browser/open/plan', backend), {
        method: 'POST', headers: profileHeaders,
        body: JSON.stringify({ id: ids[1], useOrdinarySettings: true }),
      });
      assert.equal(deniedOrdinary.status, 403);
      // The fixture site alone sets and checks its own disposable sign-in marker.
      const visits = [];
      const site = http.createServer((req,res) => {
        if (req.url !== '/profile') { res.writeHead(404).end(); return; }
        visits.push(req.headers.cookie === 'fixture=signed-in');
        res.writeHead(200, {'Set-Cookie':'fixture=signed-in; Path=/; HttpOnly; Max-Age=3600',
          'Cache-Control':'no-store','Content-Type':'text/html'}).end('<title>Profile fixture</title>');
      });
      await new Promise(resolve => site.listen(0,'127.0.0.1',resolve));
      const fixtureUrl = `http://127.0.0.1:${site.address().port}/profile`;
      try {
        if (process.env.FINGERBOX_QA_HISTORICAL_CHROME) {
          // Seed only this disposable profile with the previously installed kernel.
          // The site checks its own cookie on the next visit; the test does not read
          // a browser database or use a debugging connection to the profile.
          const legacyChrome = spawn(process.env.FINGERBOX_QA_HISTORICAL_CHROME, [
            '--user-data-dir=' + path.dirname(directory), '--no-first-run','--no-default-browser-check',
            '--disable-background-mode',fixtureUrl],{env:appEnv,stdio:'ignore'});
          const ended = once(legacyChrome,'exit');
          try {
            const deadline = Date.now()+20000;
            while (!visits.length && legacyChrome.exitCode === null && Date.now()<deadline) await delay(100);
            assert.deepEqual(visits,[false]);
            await assert.rejects(invoke('nativeCloseWindow',id),/其他客户端/);
            assert.equal(legacyChrome.exitCode,null);
            execFileSync('pwsh',['-NoProfile','-NonInteractive','-Command',
              `if (!(Get-Process -Id ${legacyChrome.pid}).CloseMainWindow()) { throw 'No historical fixture window' }`],
              {windowsHide:true,timeout:10000});
            const [status] = await Promise.race([ended, delay(15000,null,{ref:false}).then(()=>{throw new Error('Historical kernel did not exit');})]);
            assert.equal(status,0);
          } finally {
            if (legacyChrome.exitCode === null && legacyChrome.signalCode === null) { legacyChrome.kill(); await ended; }
          }
        }
        const historical = await fetch(new URL('/browser/update', backend), {
          method: 'POST', headers: profileHeaders, body: JSON.stringify({ ...saved.data, url: fixtureUrl }),
        }).then(r => r.json());
        assert.equal(historical.success, true, historical.msg);
        const ordinaryMenu = `Array.from(${buttons} || []).find(b=>b.title===${JSON.stringify('窗口「'+newName+'」的更多操作')})`;
        const openOrdinary = "Array.from(document.querySelectorAll('[role=menuitem]')).find(b=>b.textContent.trim()==='以普通模式打开')";
        const confirmOrdinary = "Array.from(document.querySelectorAll('[role=dialog] button')).find(b=>b.textContent.trim()==='打开')";
        for (let attempt = 0; attempt < 2; attempt++) {
          const nextVisit = visits.length;
          await waitForElement(ordinaryMenu);
          await evaluate(`${ordinaryMenu}.click();true`);
          await waitForElement(openOrdinary);
          await evaluate(`${openOrdinary}.click();true`);
          await waitForElement(confirmOrdinary);
          await evaluate(`${confirmOrdinary}.click();true`);
          await waitForElement(`${action('关闭')} || document.querySelector('[role=alert]')`);
          assert.ok(await evaluate(`Boolean(${action('关闭')})`),
            await evaluate("document.querySelector('[role=alert]')?.textContent || '历史窗口未打开'"));
          const until = Date.now() + 10000;
          while (visits.length <= nextVisit && Date.now() < until) await delay(50);
          assert.equal(visits[nextVisit], nextVisit > 0, 'ordinary open should reuse the fixture session');
          await evaluate(`${action('关闭')}.click();true`);
          await waitForElement(action('启动'));
        }
        const afterOrdinary = await fetch(new URL('/browser/detail', backend), {
          method: 'POST', headers: profileHeaders, body: JSON.stringify({ id }),
        }).then(r => r.json());
        assert.equal(afterOrdinary.data.status, 0);
        assert.deepEqual(afterOrdinary.data.browserFingerPrint, historical.data.browserFingerPrint);
        assert.equal(afterOrdinary.data.url, historical.data.url);
        assert.equal(JSON.parse(await fs.readFile(bookmark, 'utf8')).roots.bookmark_bar.children[0].url, bar.children[0].url);
        console.log('PASS: ordinary-mode opens and reopens the historical profile with its original settings and fixture login');

        const previousVisits = visits.length;
        const updated = await fetch(new URL('/browser/update',backend), {method:'POST',headers:profileHeaders,
          body:JSON.stringify({...saved.data,url:fixtureUrl,
            browserFingerPrint:{...saved.data.browserFingerPrint,canvas:'1',webGl:'1',audioContext:'1',fontType:'1',
              mediaDevice:'1',speechVoices:'1',clientRectNoiseEnabled:false}})}).then(r=>r.json());
        assert.equal(updated.success,true,updated.msg);
        for (let attempt=0; attempt<2; attempt++) {
          await waitForElement(action('启动'));
          await evaluate(`${action('启动')}.click();true`);
          await waitForElement(action('关闭'));
          const opened = await fetch(new URL('/browser/opened/list',backend), {method:'POST',headers:profileHeaders}).then(r=>r.json());
          const record = opened.data.find(w=>w.id===id);
          assert.ok(record?.pid > 0);
          assert.equal((await invoke('nativeOpenExisting',id)).pid,record.pid);
          const arrange = (method, layout) => evaluate(`window.mygo.call('Shell.Invoke',${JSON.stringify(method)},${JSON.stringify(layout)})`);
          assert.deepEqual(await arrange('arrangeFlexable',{seqlist:[-1]}), {arranged:0});
          assert.deepEqual(await arrange('arrangeFlexable',{seqlist:[record.seq]}), {arranged:1});
          assert.deepEqual(await arrange('arrangeCustom',{ids:[id],type:'diagonal',startX:10,startY:20,width:720,height:540}), {arranged:1});
          // Read the actual window of this QA Chromium PID in logical pixels.
          const measured = execFileSync('pwsh', ['-NoProfile','-NonInteractive','-Command',`
  Add-Type -TypeDefinition @'
  using System;
  using System.Runtime.InteropServices;
  public static class LayoutProbe {
    public struct Rect { public int left, top, right, bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect rect);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, out Rect rect, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  }
'@
  [void][LayoutProbe]::SetThreadDpiAwarenessContext([IntPtr]::new(-1))
  $actual = New-Object LayoutProbe+Rect
  $work = New-Object LayoutProbe+Rect
  if (![LayoutProbe]::GetWindowRect((Get-Process -Id ${record.pid}).MainWindowHandle, [ref]$actual)) { throw 'No browser window found' }
  if (![LayoutProbe]::SystemParametersInfo(48,0,[ref]$work,0)) { throw 'Work area unavailable' }
  @(($actual.left-$work.left),($actual.top-$work.top),($actual.right-$actual.left),($actual.bottom-$actual.top)) | ConvertTo-Json -Compress
  `],{encoding:'utf8',windowsHide:true,timeout:10000});
          assert.deepEqual(JSON.parse(measured),[10,20,720,540]);
          const until = Date.now()+10000;
          const visit = previousVisits + attempt;
          while(visits.length <= visit && Date.now()<until) await delay(50);
          assert.equal(visits[visit],visit>0,'fixture sign-in continuity');
          if (attempt === 0) {
            const desktopSession = await evaluate("localStorage.getItem('fingerbox_production_auth_token')");
            await evaluate(`window.mygo.call('Shell.SetAuthToken',${JSON.stringify(otherTeam.data.token)})`);
            try {
              await assert.rejects(invoke('nativeCloseWindow',id),/另一个桌面会话/);
              assert.deepEqual((await invoke('nativeCloseAllWindows','')).ids,[]);
            } finally {
              await evaluate(`window.mygo.call('Shell.SetAuthToken',${JSON.stringify(desktopSession)})`);
            }
            await evaluate(`${action('关闭')}.click();true`);
            await waitForElement(action('启动'));
          } else {
            assert.deepEqual((await invoke('nativeCloseAllWindows','')).ids,[id]);
          }
          assert.throws(()=>process.kill(record.pid,0), {code:'ESRCH'});
          assert.deepEqual(await invoke('nativeCloseWindow',id), {id, closed:true});
          assert.equal(JSON.parse(await fs.readFile(bookmark,'utf8')).roots.bookmark_bar.children[0].url,bar.children[0].url);
        }
        // Synthetic reports model two successive clients with the same PID.
        // No browser or OS process is contacted by these service calls.
        const post = async (route,body) => {
          const response = await fetch(new URL(route,backend),{method:'POST',headers:profileHeaders,body:JSON.stringify(body)});
          return {status:response.status, ...await response.json()};
        };
        const queueCall = (method, params) => evaluate(`window.mygo.call('Shell.Invoke',${JSON.stringify(method)},${JSON.stringify(params)})`,30000);
        const finish = async ticket => {
          const until = Date.now() + 45000;
          while (Date.now() < until) {
            const progress = await queueCall('nativeOpeningProgress',{ticket});
            if (progress.done) return progress;
            await delay(100);
          }
          throw new Error('Opening queue did not finish');
        };
        const config = await fetch(new URL('/configs/all',backend),{headers:profileHeaders}).then(r=>r.json());
        try {
          assert.equal((await post('/configs/save',{batchOpenIntervalMs:2000})).success,true);
          const cancelled = await queueCall('nativeQueueOpen',{ids:[ids[1],id]});
          await queueCall('nativeStopOpening',{id});
          const stopped = await finish(cancelled.ticket);
          assert.deepEqual(stopped.opened,[]);
          assert.ok(stopped.errors.some(e=>e.id===id && e.message.includes('已取消启动')));
          assert.equal((await post('/browser/detail',{id})).data.status,0);
          const completed = await queueCall('nativeQueueOpen',{ids:[ids[1],id,id]});
          const result = await finish(completed.ticket);
          assert.deepEqual(result.opened.map(w=>w.id),[id]);
          assert.deepEqual(result.errors.map(e=>e.id),[ids[1]]);
          assert.ok(result.opened[0].pid>0);
          await invoke('nativeCloseWindow',id);
          assert.throws(()=>process.kill(result.opened[0].pid,0),{code:'ESRCH'});
          const interrupted = await queueCall('nativeQueueOpen',{ids:[ids[1],id]});
          const originalSession = await evaluate("localStorage.getItem('fingerbox_production_auth_token')");
          await evaluate(`window.mygo.call('Shell.SetAuthToken',${JSON.stringify(otherTeam.data.token)})`);
          try { await assert.rejects(queueCall('nativeOpeningProgress',{ticket:interrupted.ticket})); }
          finally { await evaluate(`window.mygo.call('Shell.SetAuthToken',${JSON.stringify(originalSession)})`); }
          await delay(2100);
          assert.equal((await post('/browser/detail',{id})).data.status,0);
          console.log('PASS: native batch deduplicates IDs, continues past an unauthorized profile, cancels queued opens and stops on account change');
        } finally {
          await post('/configs/save',{batchOpenIntervalMs:config.data.batchOpenIntervalMs});
        }
        const generation = async () => {
          const plan = await post('/browser/open/plan',{id});
          assert.equal(plan.success,true,plan.msg);
          assert.match(plan.data.launchId,/^[0-9a-f-]{36}$/);
          return {id,pid:12345,launchId:plan.data.launchId};
        };
        const previous = await generation();
        const current = await generation();
        assert.notEqual(previous.launchId,current.launchId);
        assert.equal((await post('/browser/event/opened/native',previous)).success,true);
        assert.equal((await post('/browser/event/opened/native',current)).status,409);
        assert.equal((await post('/browser/event/closed',previous)).data,null);
        assert.equal((await post('/browser/event/opened/native',current)).success,true);
        assert.deepEqual((await post('/browser/event/closed',{...previous,confirmClosed:true})).data,{id,closed:false});
        await assert.rejects(invoke('nativeCloseWindow',id),/其他客户端/);
        assert.equal((await post('/browser/detail',{id})).data.status,1);
        assert.deepEqual((await post('/browser/event/closed',{...current,confirmClosed:true})).data,{id,closed:true});
        assert.deepEqual(await invoke('nativeCloseWindow',id),{id,closed:true});
        console.log('PASS: replayed close is idempotent and an old receipt cannot release a newer launch with the same PID');
      } finally { site.closeAllConnections(); await new Promise(resolve=>site.close(resolve)); }
      openAtShutdown = async () => {
        await saveCacheDir('');
        const fixtureName = 'First launch ' + username;
        await evaluate("Array.from(document.querySelectorAll('nav button')).find(b=>b.textContent.trim()==='浏览器窗口').click();true");
        const create = "Array.from(document.querySelectorAll('main button')).find(b=>b.textContent.trim()==='创建窗口')";
        await waitForElement(create);
        await evaluate(`(() => {
          const search = document.querySelector('input[placeholder="搜索名称、序号、IP 或备注"]');
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(search,${JSON.stringify(fixtureName)});
          search.dispatchEvent(new Event('input',{bubbles:true}));
          return true;
        })()`);
        await evaluate("document.querySelector('main button[aria-label=搜索]').click();true");
        const randomRequests = "performance.getEntriesByType('resource').filter(e=>e.name.includes('/browser/fingerprint/random')).length";
        const before = await evaluate(randomRequests);
        await evaluate(`${create}.click();true`);
        await waitForElement("document.querySelector('input[placeholder=自定义浏览器窗口名称]')");
        await evaluate(`(() => {
          const name = document.querySelector('input[placeholder="自定义浏览器窗口名称"]');
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(name,${JSON.stringify(fixtureName)});
          name.dispatchEvent(new Event('input',{bubbles:true}));
          return true;
        })()`);
        await evaluate("document.querySelector('input[placeholder=自定义浏览器窗口名称]').form.requestSubmit();true");
        await waitForElement("!document.querySelector('input[placeholder=自定义浏览器窗口名称]')");
        assert.equal(await evaluate(randomRequests), before, 'creating a MyGo profile must use its ordinary defaults');
        const row = `Array.from(document.querySelectorAll('main tr')).find(r=>r.innerText.includes(${JSON.stringify(fixtureName)}))`;
        const list = await fetch(new URL('/browser/list',backend),{method:'POST',headers:profileHeaders,
          body:JSON.stringify({page:0,pageSize:10,keyword:fixtureName})}).then(r=>r.json());
        const fresh = list.data.list.find(p=>p.name===fixtureName);
        assert.ok(fresh,'create form must persist the named profile');
        await waitForElement(row);
        const profileDir = path.join(userData,'BrowserCache',fresh.id);
        assert.equal(existsSync(profileDir),false);
        const sharedTestRoot = path.join(root, 'first-launch-link-target');
        const linkedRoot = path.join(root, 'first-launch-link');
        await fs.mkdir(sharedTestRoot);
        await fs.symlink(sharedTestRoot, linkedRoot, 'junction');
        await saveCacheDir(path.join(linkedRoot,'missing','cache'));
        try {
          await assert.rejects(invoke('nativeOpenExisting',fresh.id),/目录链接/);
          assert.deepEqual(await fs.readdir(sharedTestRoot),[]);
        } finally {
          await saveCacheDir('');
          await fs.unlink(linkedRoot);
        }
        const setLimits = async enabled => {
          const result = await fetch(new URL('/configs/save',backend),{method:'POST',headers:profileHeaders,
            body:JSON.stringify({perfGuardEnabled:enabled,maxMemPercent:1})}).then(r=>r.json());
          assert.equal(result.success,true,result.msg);
        };
        await setLimits(true);
        await assert.rejects(invoke('nativeOpenExisting',fresh.id),/内存使用率过高/);
        assert.equal(existsSync(profileDir),false);
        await setLimits(false);
        const btn = label => `Array.from(${row}.querySelectorAll('button')).find(b=>b.textContent.trim()===${JSON.stringify(label)})`;
        await evaluate(`${btn('启动')}.click();true`);
        await waitForElement(btn('关闭'));
        await evaluate(`${btn('关闭')}.click();true`);
        await waitForElement(btn('启动'));
        assert.ok((await fs.stat(path.join(profileDir,'Default','Preferences'))).isFile());
        await evaluate(`${btn('启动')}.click();true`);
        await waitForElement(btn('关闭'));
        await setLimits(true);
        const opened = await invoke('nativeOpenExisting',fresh.id);
        return async () => {
          assert.throws(()=>process.kill(opened.pid,0),{code:'ESRCH'});
          const detail = await fetch(new URL('/browser/detail',backend),{method:'POST',headers:profileHeaders,
            body:JSON.stringify({id:fresh.id})}).then(r=>r.json());
          assert.equal(detail.data.status,0);
          console.log('PASS: a newly created UI profile starts without a prebuilt directory, reopens, and closes with the desktop');
        };
      };
      console.log('PASS: packaged UI opens, reuses, closes and reopens a real local profile; physical window placement, site sign-in, bookmark retention and account isolation verified');
      if (process.env.FINGERBOX_QA_HISTORICAL_CHROME) console.log('PASS: first MyGo open retains fixture sign-in originally established by the historical Chromium kernel');
    }
    const cache = path.join(root, 'custom cache');
    const snapshots = path.join(userData, 'LocalCookies');
    async function saveCacheDir(cacheDir) {
      const config = await fetch(new URL('/configs/save', backend), {
        method: 'POST', headers: profileHeaders, body: JSON.stringify({ cacheDir }),
      }).then(r => r.json());
      assert.equal(config.success, true, config.msg);
    }
    assert.match(ids[0], /^[a-zA-Z0-9_-]+$/);
    const defaultMarker = path.join(userData, 'BrowserCache', ids[0], 'Default', 'Network', 'Cookies');
    await fs.mkdir(path.dirname(defaultMarker), { recursive: true });
    await fs.writeFile(defaultMarker, 'disposable fixture');
    const clearWithParams = params => evaluate(`window.mygo.call("Shell.Invoke","clearCookies",${JSON.stringify(params)})`);
    await saveCacheDir('/home/another-device/profiles');
    await assert.rejects(clearWithParams({ ids: [ids[0]] }), /重新选择/);
    const networkPath = '//127.0.0.1/unused-test-share';
    await saveCacheDir(networkPath);
    await assert.rejects(clearWithParams({ ids: [ids[0]], chosenCacheDir: networkPath }), /确认网络缓存位置/);
    assert.equal(await fs.readFile(defaultMarker, 'utf8'), 'disposable fixture');
    await saveCacheDir('');
    assert.deepEqual((await clearWithParams({ ids: [ids[0]] })).ids, [ids[0]]);
    assert.equal(existsSync(defaultMarker), false);
    const clearSelected = (selected,keep) => evaluate(`window.mygo.call("Shell.Invoke","clearCache",{ids:${JSON.stringify(selected)},exceptExtensions:${keep}})`);
    const defaultProfile = path.join(userData,'BrowserCache',ids[0]);
    await fs.writeFile(path.join(defaultProfile,'Local State'),'{"discard":true}');
    await fs.writeFile(path.join(defaultProfile,'Default','Preferences'),'keep');
    assert.deepEqual((await clearSelected([ids[0]],true)).ids,[ids[0]]);
    assert.equal(existsSync(path.join(defaultProfile,'Local State')),false);
    assert.equal(await fs.readFile(path.join(defaultProfile,'Default','Preferences'),'utf8'),'keep');
    assert.deepEqual((await clearSelected([ids[0]],false)).ids,[ids[0]]);
    assert.equal(existsSync(defaultProfile),false);
    await saveCacheDir(cache);
    await fs.mkdir(snapshots, { recursive: true });
    for (const id of ids) {
      assert.match(id, /^[a-zA-Z0-9_-]+$/);
      await fs.mkdir(path.join(cache,id,'Default','Network'), { recursive:true });
      await fs.writeFile(path.join(cache,id,'Local State'), '{}');
      await fs.writeFile(path.join(cache,id,'Default','Network','Cookies'), 'fixture');
      await fs.writeFile(path.join(cache,id,'Default','Bookmarks'), 'keep');
      await fs.writeFile(path.join(snapshots,id+'.json'), 'fixture');
      await fs.writeFile(path.join(snapshots,id+'.backup.json'), 'keep');
    }
    const selectionLabel = JSON.stringify('选择窗口 ' + newName);
    await evaluate(`Array.from(document.querySelectorAll('input[type=checkbox]')).find(e=>e.getAttribute('aria-label')===${selectionLabel}).click(); true`);
    const closeSelection = "Array.from(document.querySelectorAll('main button')).find(b=>b.textContent.trim()==='关闭')";
    await waitForElement(closeSelection);
    await evaluate(`${closeSelection}.click(); true`);
    const expectedCloseMessage = nativeWindows ? '已确认关闭 1 个窗口' : '服务端未启用轻量版普通窗口启停';
    await waitForElement(`document.body.innerText.includes(${JSON.stringify(expectedCloseMessage)})`);
    assert.equal(await evaluate("document.body.innerText.includes('已关闭选中窗口')"), false);
    const cleanButton = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='清 Cookie')";
    await waitForElement(cleanButton);
    await evaluate(`${cleanButton}.click(); true`);
    const confirmClean = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='清除')";
    await waitForElement(confirmClean);
    await evaluate(`${confirmClean}.click(); true`);
    await waitForElement("document.body.innerText.includes('已清理 1 个窗口的 Cookie')");
    assert.equal(existsSync(path.join(cache,ids[0],'Default','Network','Cookies')),false);
    assert.equal(existsSync(path.join(snapshots,ids[0]+'.json')),false);
    assert.ok(existsSync(path.join(snapshots,ids[0]+'.backup.json')));
    assert.ok(existsSync(path.join(cache,ids[0],'Default','Bookmarks')));
    const clearFromHost = selected => evaluate(`window.mygo.call("Shell.Invoke","clearCookies",{ids:${JSON.stringify(selected)}})`);
    assert.deepEqual((await clearFromHost(ids)).ids, [ids[0]]);
    assert.equal(await fs.readFile(path.join(cache,ids[1],'Default','Network','Cookies'),'utf8'),'fixture');
    assert.equal(await fs.readFile(path.join(snapshots,ids[1]+'.json'),'utf8'),'fixture');
    const networkDir = path.join(cache,ids[0],'Default','Network');
    await fs.rmdir(networkDir);
    await fs.symlink(path.join(cache,ids[1],'Default','Network'),networkDir,'junction');
    await assert.rejects(clearFromHost([ids[0]]), /目录/);
    assert.ok(existsSync(path.join(cache,ids[1],'Default','Network','Cookies')));
    await fs.unlink(networkDir);
    const profileDirectory = path.join(cache, ids[0]);
    const defaultDir = path.join(profileDirectory,'Default');
    await fs.writeFile(path.join(profileDirectory,'Local State'),'{"discard":"fixture"}');
    await fs.writeFile(path.join(snapshots,ids[0]+'.json'),'current fixture');
    for (const name of ['Extensions','Local Extension Settings','Sync Extension Settings','Managed Extension Settings']) {
      await fs.mkdir(path.join(defaultDir,name));
      await fs.writeFile(path.join(defaultDir,name,'data'),'keep');
    }
    for (const name of ['Preferences','Secure Preferences']) await fs.writeFile(path.join(defaultDir,name),'keep');
    await fs.symlink(path.join(cache,ids[1]),networkDir,'junction');
    await assert.rejects(clearSelected(ids,false),/无权/);
    assert.equal(await fs.readFile(path.join(defaultDir,'Bookmarks'),'utf8'),'keep');
    assert.deepEqual((await clearSelected([ids[0],ids[0]],true)).ids,[ids[0]]);
    assert.deepEqual((await fs.readdir(defaultDir)).sort(),['Extensions','Local Extension Settings','Managed Extension Settings','Preferences','Secure Preferences','Sync Extension Settings']);
    assert.equal(await fs.readFile(path.join(defaultDir,'Extensions','data'),'utf8'),'keep');
    assert.equal(await fs.readFile(path.join(profileDirectory,'Local State'),'utf8'),'{}');
    assert.equal(await fs.readFile(path.join(snapshots,ids[0]+'.json'),'utf8'),'current fixture');
    assert.equal(await fs.readFile(path.join(cache,ids[1],'Default','Bookmarks'),'utf8'),'keep');
    const selection = `Array.from(document.querySelectorAll('input[type=checkbox]')).find(e=>e.getAttribute('aria-label')===${selectionLabel})`;
    await evaluate(`if (!(${selection}).checked) (${selection}).click(); true`);
    const clearCacheButton = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='清缓存')";
    await waitForElement(clearCacheButton);
    await evaluate(`${clearCacheButton}.click(); true`);
    await waitForElement("document.body.innerText.includes('已清理 1 个未运行窗口的本地缓存')");
    assert.equal(existsSync(profileDirectory),false);
    assert.equal(existsSync(path.join(snapshots,ids[0]+'.json')),false);
    assert.ok(existsSync(path.join(snapshots,ids[0]+'.backup.json')));
    assert.deepEqual((await clearSelected([ids[0]],false)).ids,[]);
    await fs.mkdir(defaultDir,{recursive:true});
    await fs.writeFile(path.join(profileDirectory,'Local State'),'{}');
    console.log('PASS: selected cache cleanup from the UI, extension retention, junctions, team checks and repeat cleanup');
    const cleanOld = days => evaluate(`window.mygo.call("Shell.Invoke","autoCleanOldCache",{days:${days}})`);
    assert.equal((await cleanOld(7)).cleared, 0, 'recent directory must survive');
    const stale = new Date(Date.now() - 8 * 86_400_000);
    await fs.symlink(path.join(cache, ids[1]), path.join(profileDirectory, 'link-to-other-team'), 'junction');
    await fs.utimes(profileDirectory, stale, stale);
    assert.equal((await cleanOld(7)).cleared, 1);
    assert.equal(existsSync(profileDirectory), false);
    assert.equal(await fs.readFile(path.join(cache,ids[1],'Default','Bookmarks'),'utf8'),'keep');
    const clearInactive = () => evaluate('window.mygo.call("Shell.Invoke","clearAllLocalCache",{})');
    await fs.mkdir(profileDirectory);
    assert.equal((await clearInactive()).cleared, 0, 'unidentified custom directory must survive');
    await fs.mkdir(path.join(profileDirectory, 'Default'));
    await fs.writeFile(path.join(profileDirectory, 'Local State'), '{}');
    const markOpening = type => fetch(new URL('/browser/event/opening', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ id: ids[0], type }),
    }).then(r => r.json());
    assert.equal((await markOpening('info')).success, true);
    if (nativeWindows) {
      await assert.rejects(evaluate(`window.mygo.call('Shell.Invoke','nativeCloseWindow',{id:${JSON.stringify(ids[0])}})`),/正在启动/);
    }
    assert.deepEqual((await clearSelected([ids[0]],false)).ids,[]);
    assert.equal((await clearInactive()).cleared, 0, 'opening profiles must survive');
    assert.equal((await markOpening('error')).success, true);
    assert.equal((await clearInactive()).cleared, 1);
    assert.equal((await clearInactive()).cleared, 0);
    assert.ok(existsSync(path.join(snapshots, ids[0]+'.backup.json')));
    console.log('PASS: old and inactive caches respect modification time, profile markers, running state and team ownership');
    const deleteFromHost = selected => evaluate(`window.mygo.call("Shell.Invoke","deleteProfiles",{ids:${JSON.stringify(selected)}})`);
    const disposableName = 'Delete QA ' + username;
    const disposable = await fetch(new URL('/browser/update', backend), {
      method:'POST', headers:profileHeaders, body:JSON.stringify({name:disposableName}),
    }).then(r=>r.json());
    assert.equal(disposable.success,true,disposable.msg);
    const disposableId = disposable.data.id;
    assert.match(disposableId,/^[a-zA-Z0-9_-]+$/);
    const localDir = path.join(cache,disposableId);
    await fs.mkdir(localDir);
    await assert.rejects(deleteFromHost([disposableId]),/无法确认窗口缓存目录/);
    const detail = id => fetch(new URL('/browser/detail', backend), {
      method:'POST', headers:profileHeaders, body:JSON.stringify({id}),
    }).then(r=>r.json());
    assert.equal((await detail(disposableId)).data.id,disposableId);
    await fs.mkdir(path.join(localDir,'Default'));
    await fs.writeFile(path.join(localDir,'Local State'),'{}');
    await fs.writeFile(path.join(snapshots,disposableId+'.json'),'fixture');
    await fs.writeFile(path.join(snapshots,disposableId+'.backup.json'),'keep');
    await evaluate("document.querySelector('main button[aria-label=刷新]').click(); true");
    const rowMenu = `Array.from(document.querySelectorAll('button')).find(b=>b.title===${JSON.stringify('窗口「'+disposableName+'」的更多操作')})`;
    await waitForElement(rowMenu);
    await evaluate(`${rowMenu}.click(); true`);
    const menuDelete = "Array.from(document.querySelectorAll('[role=menuitem]')).find(b=>b.textContent.trim()==='彻底删除')";
    await waitForElement(menuDelete);
    await evaluate(`${menuDelete}.click(); true`);
    const confirmDelete = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='彻底删除')";
    await waitForElement(confirmDelete);
    await evaluate(`${confirmDelete}.click(); true`);
    await waitForElement("document.body.innerText.includes('已删除 1 个窗口')");
    assert.equal((await detail(disposableId)).success,false);
    assert.equal(existsSync(localDir),false);
    assert.equal(existsSync(path.join(snapshots,disposableId+'.json')),false);
    assert.equal(await fs.readFile(path.join(snapshots,disposableId+'.backup.json'),'utf8'),'keep');
    console.log('PASS: Windows packaged MyGo Cookie cleanup, custom cache, junction rejection and team isolation');
    const inventory = await fetch(new URL('/browser/list', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ page: 0, pageSize: 100, forCacheCleanup: true }),
    }).then(r => r.json());
    assert.equal(inventory.success, true, inventory.msg);
    assert.deepEqual(inventory.data.list, [{ id: profile.data.id, status: 0 }]);
    const visible = [profile.data.id];
    for (let index = 0; index < 100; index++) {
      const created = await fetch(new URL('/browser/update', backend), {
        method: 'POST', headers: profileHeaders, body: JSON.stringify({ name: 'Pagination ' + index, groupId: group.data.id }),
      }).then(r => r.json());
      assert.equal(created.success, true, created.msg);
      visible.push(created.data.id);
    }
    // Only the lifecycle fixture has a nonempty last-open time.
    if (nativeWindows) {
      const opened = visible.shift();
      visible.sort();
      visible.unshift(opened);
    } else {
      visible.sort();
    }
    for (const forCacheCleanup of [false, true]) {
      const pageSize = 100;
      for (let page = 0; page <= Math.ceil(visible.length / pageSize); page++) {
        const result = await fetch(new URL('/browser/list', backend), {
          method: 'POST', headers: profileHeaders,
          body: JSON.stringify({ groupId: group.data.id, page, pageSize, forCacheCleanup, sortBy: 'lastOpenTime' }),
        }).then(r => r.json());
        assert.equal(result.success, true, result.msg);
        assert.equal(result.data.totalNum, visible.length);
        const expected = visible.slice(page * pageSize, (page + 1) * pageSize);
        assert.deepEqual(result.data.list.map(row => row.id), expected);
        for (const row of result.data.list) {
          if (forCacheCleanup) assert.deepEqual(Object.keys(row).sort(), ['id', 'status']);
          else assert.equal(row.groupId, group.data.id);
        }
      }
    }
    console.log('PASS: 101 authorized profiles with tied sort values paginate consistently in full and ID-only listings');
    const clear = await fetch(new URL('/cache/clear', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ ids }),
    }).then(r => r.json());
    assert.equal(clear.success, false, 'mixed-team cache cleanup must fail before touching disk');
    const bulkDelete = opts => fetch(new URL('/browser/delete/ids', backend), {
      method: 'POST', headers: profileHeaders, body: JSON.stringify({ ids, ...opts }),
    }).then(r => r.json());
    await fs.mkdir(path.join(profileDirectory,'Default'), {recursive:true});
    await fs.writeFile(path.join(profileDirectory,'Local State'),'{}');
    const lockedFile = path.join(profileDirectory,'locked-fixture');
    await fs.writeFile(lockedFile,'keep');
    const locker = spawn('powershell',['-NoProfile','-Command',
      '$f=[IO.File]::Open($env:FINGERBOX_QA_LOCK,"Open","Read","None"); try { [Console]::WriteLine("ready"); [Console]::ReadLine() | Out-Null } finally { $f.Dispose() }'],
      {stdio:['pipe','pipe','inherit'],windowsHide:true,env:{...process.env,FINGERBOX_QA_LOCK:lockedFile}});
    const lockerExit = once(locker,'exit');
    try {
      const ready = await Promise.race([once(locker.stdout,'data').then(([data])=>data.toString().trim()),lockerExit.then(()=>'')]);
      assert.equal(ready,'ready');
      const deleted = await deleteFromHost([...ids,ids[0]]);
      assert.deepEqual(deleted.ids,[ids[0]]);
      assert.match(deleted.cacheWarning,/1 个窗口的本机缓存清理未完成/);
      assert.equal((await detail(ids[0])).success,false);
      assert.ok(existsSync(path.join(cache,ids[1],'Default','Bookmarks')));
    } finally { locker.stdin.end('\n'); await lockerExit; }
    assert.equal(await fs.readFile(lockedFile,'utf8'),'keep');
    const replay = await bulkDelete({ includeDeletedIds:true });
    assert.deepEqual(replay.data.ids,[]);
    console.log('PASS: permanent deletion from the window menu, preflight failure, confirmed IDs and partial cleanup reporting');
    const legacyDelete = await bulkDelete({});
    assert.equal(legacyDelete.success, true, legacyDelete.msg);
    assert.equal(legacyDelete.data, null);
    const untouched = await fetch(new URL('/browser/detail', backend), {
      method: 'POST', headers: otherHeaders, body: JSON.stringify({ id: otherProfile.data.id }),
    }).then(r => r.json());
    assert.equal(untouched.data.id, otherProfile.data.id);
    const binIds = [];
    for (const name of ['Selected recycle QA','Clear all recycle QA']) {
      const profile = await fetch(new URL('/browser/update',backend), {
        method:'POST',headers:profileHeaders,body:JSON.stringify({name}),
      }).then(r=>r.json());
      assert.equal(profile.success,true,profile.msg);
      const id = profile.data.id;
      assert.match(id,/^[a-zA-Z0-9_-]+$/);
      binIds.push(id);
      await fs.mkdir(path.join(cache,id,'Default'),{recursive:true});
      await fs.writeFile(path.join(cache,id,'Local State'),'{}');
      await fs.writeFile(path.join(snapshots,id+'.json'),'fixture');
      await fs.writeFile(path.join(snapshots,id+'.backup.json'),'keep');
    }
    for (const [headers,visibleIds] of [[profileHeaders,binIds],[otherHeaders,[ids[1]]]]) {
      const moved = await fetch(new URL('/browser/recycle',backend),{
        method:'POST',headers,body:JSON.stringify({ids:visibleIds}),
      }).then(r=>r.json());
      assert.equal(moved.data.count,visibleIds.length);
    }
    await evaluate("Array.from(document.querySelectorAll('nav button')).find(b=>b.textContent.trim()==='窗口回收站').click(); true");
    const row = name => `Array.from(document.querySelectorAll('tbody tr')).find(r=>r.innerText.includes(${JSON.stringify(name)}))`;
    const confirmBin = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='确认彻底删除')";
    await waitForElement(row('Selected recycle QA'));
    await evaluate(`Array.from((${row('Selected recycle QA')}).querySelectorAll('button')).find(b=>b.textContent.trim()==='彻底删除').click(); true`);
    await waitForElement(confirmBin);
    await evaluate(`${confirmBin}.click(); true`);
    await waitForElement(`!(${row('Selected recycle QA')}) && Boolean(${row('Clear all recycle QA')})`);
    assert.equal(existsSync(path.join(cache,binIds[0])),false);
    assert.ok(existsSync(path.join(cache,binIds[1])));
    await evaluate("Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='清空回收站').click(); true");
    await waitForElement(confirmBin);
    await evaluate(`${confirmBin}.click(); true`);
    await waitForElement("document.body.innerText.includes('回收站是空的')");
    for (const id of binIds) {
      assert.equal(existsSync(path.join(cache,id)),false);
      assert.equal(existsSync(path.join(snapshots,id+'.json')),false);
      assert.equal(await fs.readFile(path.join(snapshots,id+'.backup.json'),'utf8'),'keep');
    }
    assert.equal(await fs.readFile(path.join(snapshots,ids[1]+'.json'),'utf8'),'fixture');
    console.log('PASS: both recycle-bin confirmation dialogs remove only authorized records and local files');
    const failPaused = (event) => {
      const frame = JSON.parse(event.data);
      if (frame.method === 'Fetch.requestPaused') {
        void command('Fetch.failRequest', { requestId:frame.params.requestId, errorReason:'ConnectionFailed' });
      }
    };
    socket.addEventListener('message',failPaused);
    await command('Fetch.enable',{patterns:[{urlPattern:'*LogsPage-*.js'}]});
    await evaluate("Array.from(document.querySelectorAll('nav button')).find(b=>b.textContent.trim()==='操作日志').click(); true");
    await waitForElement("document.querySelector('main [role=alert]')?.textContent.includes('页面加载失败')");
    // The retry reloads the shell. Interrupt only this test account's session lookup.
    await command('Fetch.enable', {patterns:[{urlPattern: embedded.backendUrl + '/auth/me'}]});
    await evaluate("setTimeout(()=>Array.from(document.querySelectorAll('main button')).find(b=>b.textContent.trim()==='重新加载').click(),50); true");
    const recoveryDeadline = Date.now()+15000;
    let recoveryReady=false;
    while(!recoveryReady && Date.now()<recoveryDeadline) {
      recoveryReady = await evaluate("document.body?.innerText.includes('重新连接') && Boolean(localStorage.getItem('fingerbox_production_auth_token'))").catch(()=>false);
      if(!recoveryReady) await delay(100);
    }
    assert.ok(recoveryReady, 'temporary service outage must preserve the login session');
    await command('Fetch.disable', {});
    socket.removeEventListener('message',failPaused);
    await evaluate("Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='重新连接').click(); true");
    let resumed=false;
    const resumeDeadline=Date.now()+15000;
    while(!resumed && Date.now()<resumeDeadline) {
      resumed = await evaluate(`Boolean(document.querySelector('nav')) && document.body.innerText.includes(${JSON.stringify(username)})`);
      if(!resumed) await delay(100);
    }
    assert.ok(resumed, 'retry must restore the signed-in workspace without entering credentials again');
    await evaluate("Array.from(document.querySelectorAll('nav button')).find(b => b.textContent.trim() === '系统设置').click(); true");
    const cleanupButton = "Array.from(document.querySelectorAll('button')).find(b => b.textContent.trim() === '立即检测并删除')";
    await waitForElement(cleanupButton);
    assert.ok((await loadedScripts()).some(name=>name.startsWith('SettingsPage-')));
    await waitForElement(`document.body.innerText.includes(${JSON.stringify(diagnosticUrl)}) && document.body.innerText.includes('已监听')`);
    // Another team member changes zoom after this form loaded. Saving only
    // the launch style must preserve that change, even across a local retry.
    const settingsUrl = new URL('/configs/extended',backend);
    const changedZoom = await fetch(new URL('/configs/extended/save',backend), {
      method:'POST', headers:profileHeaders, body:JSON.stringify({pageZoom:115}),
    }).then(r=>r.json());
    assert.equal(changedZoom.success,true);
    await evaluate("window.mygo.call('Shell.ApplySettings',{closeAction:'exit',softwareLaunch:'normal'})");
    const files = await fs.readdir(appData,{recursive:true});
    const prefsFiles = files.filter(name=>path.basename(name)==='window-behavior.json');
    assert.equal(prefsFiles.length,1);
    const prefs = path.join(appData,prefsFiles[0]);
    await fs.rename(prefs,prefs+'.backup');
    await fs.mkdir(prefs);
    const saveSettings = "Array.from(document.querySelectorAll('button')).find(b=>b.textContent.trim()==='保存设置')";
    try {
      await evaluate(`(() => {
        const select = Array.from(document.querySelectorAll('select')).find(s=>s.querySelector('option[value=maximized]'));
        select.value = 'maximized';
        select.dispatchEvent(new Event('change',{bubbles:true}));
        return true;
      })()`);
      await evaluate(`${saveSettings}.click(); true`);
      await waitForElement("document.body.innerText.includes('服务端设置已保存，本机应用设置失败')");
      const confirmed = await fetch(settingsUrl,{headers:profileHeaders}).then(r=>r.json());
      assert.equal(confirmed.data.pageZoom,115);
      assert.equal(confirmed.data.softwareLaunch,'maximized');
    } finally {
      await fs.rmdir(prefs);
      await fs.rename(prefs+'.backup',prefs);
    }
    await evaluate(`${saveSettings}.click(); true`);
    await waitForElement("document.body.innerText.includes('保存成功')");
    assert.equal(JSON.parse(await fs.readFile(prefs,'utf8')).softwareLaunch,'maximized');
    console.log('PASS: settings form preserves a concurrent edit and retries a failed native save');
    await evaluate(`(() => {
      const button = ${cleanupButton};
      const input = button.parentElement.querySelector('input');
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '1');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      return true;
    })()`);
    await evaluate(`${cleanupButton}.click(); true`);
    // The isolated account has no expired cache left after the earlier cleanup.
    await waitForElement("document.body.innerText.includes('已清理 0 个过期缓存目录')");
    console.log('PASS: real UI login and team group listing against isolated Rust backend and PostgreSQL');
  }
  const kernelStatus = () => evaluate('window.mygo.call("Shell.Invoke", "kernelStatus", {})');
  let state = await kernelStatus();
  if (verifyDownload) {
    assert.equal(state.ready, false, 'new user data already contains a kernel');
    const start = Date.now();
    await evaluate('window.mygo.call("Shell.Invoke", "downloadKernel", {version:"148"})');
    do {
      await delay(1000);
      state = await kernelStatus();
    } while (state.downloading && Date.now() - start < 2 * 60 * 60 * 1000);
    assert.equal(state.ready, true, state.downloadMessage);
    console.log(`PASS: Rust ${resumeArchive ? 'resumed a partial archive' : 'downloaded a fresh archive'}, verified and activated Chromium 148 in ${Math.round((Date.now()-start)/1000)}s`);
  }
  assert.equal(state.ready, true);
  if (registeredInstall) assert.ok(state.installedVersions.includes('148'));
  else assert.deepEqual(state.installedVersions, ['148']);
  if (offline || registeredInstall) {
    assert.equal(state.kernels.find(item => item.major === '148').source, 'bundled');
    const resources = registeredInstall ? path.join(registeredInstall, 'resources') : path.dirname(exe);
    const bundled = await fs.realpath(path.join(resources, 'runtime', 'chrome-bin', '148'));
    const found = await fs.realpath(state.executablePath);
    const relative = path.relative(path.toNamespacedPath(bundled), path.toNamespacedPath(found));
    assert.ok(relative && !path.isAbsolute(relative) && !relative.startsWith('..' + path.sep),
      `expected a bundled kernel in ${bundled}, found ${found}`);
  } else if (verifyDownload) {
    assert.equal(state.kernels.find(item => item.major === '148').source, 'downloaded');
    assert.ok((await fs.stat(state.executablePath)).isFile());
  } else {
    assert.equal(state.executablePath.toLowerCase(), path.join(nested, 'chrome.exe').toLowerCase());
    assert.equal(state.kernels.find(item => item.major === '148').source, legacy ? 'bundled' : 'downloaded');
  }
  async function runNativePicker(method, target, action) {
    const params = target ? ', ' + JSON.stringify(target) : '';
    const result = evaluate(`window.mygo.call("Shell.${method}"${params})`, 25000);
    const helper = spawn('pwsh', ['-NoProfile','-NonInteractive',
      '-File',path.resolve('scripts/verify-mygo-dialog.ps1'),'-ShellPid',String(child.pid),'-Action',action],
      { windowsHide:true, stdio:'inherit' });
    const [selected, [status]] = await Promise.all([result, once(helper,'exit')]);
    assert.equal(status,0);
    assert.equal(selected,action === 'Accept' ? target : '');
    return selected;
  }
  const select = kernelPath => evaluate(`window.mygo.call("Shell.Invoke", "setKernelPath", {kernelPath:${JSON.stringify(kernelPath)}})`);
  if (process.env.FINGERBOX_QA_BACKEND) {
    await assert.rejects(select(state.executablePath),/请在本机文件选择器/);
    const selected = await runNativePicker('OpenFile', state.executablePath, 'Accept');
    assert.equal((await select(selected)).executablePath,state.executablePath);
    const stored = await evaluate(`fetch(${JSON.stringify(embedded.backendUrl + '/configs/all')},{headers:{Authorization:'Bearer '+localStorage.getItem('fingerbox_production_auth_token')}}).then(r=>r.json()).then(r=>r.data.kernelPath)`);
    assert.equal(stored,state.executablePath);
    await assert.rejects(select('missing'),/请在本机文件选择器/);
  } else {
    await assert.rejects(select(state.executablePath),/请先登录/);
  }
  assert.equal((await evaluate('window.mygo.call("Shell.Invoke", "downloadKernel", {version:"148"})')).started, true);
  if (registeredInstall) {
    const direct = JSON.parse(execFileSync(path.join(extracted, 'bin', 'fingerbox-host.exe'), [], {
      env: {
        ...appEnv, FINGERBOX_RESOURCES_DIR: extracted, FINGERBOX_DATA_DIR: path.join(root, 'direct-host'),
        FINGERBOX_LOCAL_API_PORT: '0',
      },
      input: JSON.stringify({ id: 'registry', method: 'kernelStatus' }) + '\n',
      encoding: 'utf8', windowsHide: true, timeout: 10000,
    }));
    assert.equal(direct.result?.executablePath, state.executablePath,
      'The packaged Rust host must discover the registered kernel independently of the shell');
    const reused = await kernelStatus();
    assert.equal(reused.downloading, false);
    assert.equal(reused.executablePath, state.executablePath);
    const cache = path.join(appData, 'FingerBox', 'chrome-bin');
    assert.deepEqual(await fs.readdir(cache).catch(err => {
      if (err.code === 'ENOENT') return [];
      throw err;
    }), []);
    console.log('PASS: packaged shell discovered the registered Electron kernel and reused it with an empty user kernel cache');
  }
  const meta = await evaluate('window.mygo.call("Shell.AppMeta")');
  assert.equal(meta.platform, 'win32');
  assert.equal(meta.arch, 'x64');
  assert.equal(meta.osRelease, os.release());
  await assert.rejects(evaluate('window.mygo.call("Shell.Invoke", "fetchStoreExtension", {url:"not-a-store-link"})'), /扩展 ID 无效/);
  if (process.env.FINGERBOX_VERIFY_STORE_EXTENSION) {
    const storeUrl = JSON.stringify(process.env.FINGERBOX_VERIFY_STORE_EXTENSION);
    const item = await evaluate(`window.mygo.call("Shell.Invoke","fetchStoreExtension",{url:${storeUrl}}).then(({localPath,chromeExtId,sourceType})=>({localPath,chromeExtId,sourceType}))`, 120000);
    assert.equal(item.sourceType,'store');
    assert.match(item.chromeExtId,/^[a-p]{32}$/);
    assert.ok((await fs.stat(path.join(item.localPath,'manifest.json'))).isFile());
    console.log('PASS: imported extension from the Chrome Web Store into isolated test storage');
  }
  function sidecarPid() {
    const filter = `ParentProcessId = ${child.pid} AND Name = 'fingerbox-host.exe'`;
    const output = execFileSync('powershell', ['-NoProfile','-Command',
      `Get-CimInstance Win32_Process -Filter "${filter}" | Select-Object -ExpandProperty ProcessId`],
      { encoding: 'utf8', windowsHide: true }).trim();
    assert.match(output, /^\d+$/, 'expected exactly one Rust sidecar owned by this test shell');
    return Number(output);
  }
  const firstPid = sidecarPid();
  process.kill(firstPid);
  await assert.rejects(kernelStatus(), /后台|pipe|closed/i);
  assert.equal((await kernelStatus()).executablePath, state.executablePath);
  const secondPid = sidecarPid();
  await waitLocalStatus(s => s.listening);
  assert.equal((await localHealth()).loggedIn, Boolean(process.env.FINGERBOX_QA_BACKEND));
  assert.notEqual(secondPid, firstPid, 'sidecar should recover on the next request');
  if (offline || legacy) {
    await assert.rejects(evaluate("window.mygo.call('Shell.Invoke','deleteKernel',{version:'148'})"), /只能删除/);
  }
  // Exercise the Windows file-in-use check using a harmless pipe reader,
  // never a browser process or profile belonging to the logged-in Windows user.
  const testKernelDir = path.join(appData,'FingerBox','chrome-bin','147');
  await fs.mkdir(testKernelDir,{recursive:true});
  const placeholder=path.join(testKernelDir,'chrome.exe');
  await fs.copyFile(path.join(extracted,'bin','fingerbox-host.exe'),placeholder);
  const helperDir = path.join(testKernelDir, 'helpers');
  await fs.mkdir(helperDir);
  const helperImage = path.join(helperDir, 'kernel-helper.exe');
  await fs.copyFile(placeholder, helperImage);
  for (const image of [placeholder, helperImage]) {
    const reader = spawn(image, [], {stdio:['pipe','ignore','ignore'], windowsHide:true,
      env:{...appEnv,FINGERBOX_DATA_DIR:root,FINGERBOX_RESOURCES_DIR:extracted}});
    const readerExit = once(reader,'exit');
    try {
      await once(reader,'spawn');
      await assert.rejects(evaluate("window.mygo.call('Shell.Invoke','deleteKernel',{version:'147'})"), /内核正在使用|内核仍被占用/);
      for (const file of [placeholder, helperImage]) assert.ok((await fs.stat(file)).isFile());
    } finally { reader.stdin.end(); await readerExit; }
  }
  const dll = path.join(helperDir, 'qa-version.dll');
  await fs.copyFile(path.join(process.env.SystemRoot, 'System32', 'version.dll'), dll);
  const holder = spawn('pwsh', ['-NoProfile', '-NonInteractive', '-Command',
    "$ErrorActionPreference='Stop'; $h=[Runtime.InteropServices.NativeLibrary]::Load($env:FINGERBOX_QA_DLL); " +
    "try { [Console]::WriteLine('ready'); [Console]::ReadLine() | Out-Null } finally { [Runtime.InteropServices.NativeLibrary]::Free($h) }"],
    {stdio:['pipe','pipe','inherit'], windowsHide:true, env:{...process.env, FINGERBOX_QA_DLL:dll}});
  const holderExit = once(holder, 'exit');
  try {
    const signal = await Promise.race([once(holder.stdout, 'data').then(([data]) => data.toString().trim()), holderExit.then(() => '')]);
    assert.equal(signal, 'ready');
    await assert.rejects(evaluate("window.mygo.call('Shell.Invoke','deleteKernel',{version:'147'})"), /内核正在使用|内核仍被占用/);
    for (const file of [placeholder, helperImage, dll]) assert.ok((await fs.stat(file)).isFile());
  } finally { holder.stdin.end(); await holderExit; }
  const afterRemoval=await evaluate("window.mygo.call('Shell.Invoke','deleteKernel',{version:'147'})");
  assert.deepEqual(afterRemoval.installedVersions, state.installedVersions);
  assert.equal(existsSync(testKernelDir),false);
  console.log('PASS: active main image, nested helper or loaded DLL preserves the kernel; removal succeeds after release');
  if (process.env.FINGERBOX_VERIFY_DIALOGS === '1') {
    const folder = path.join(root, 'dialog fixture');
    const file = path.join(folder, 'selected.txt');
    await fs.mkdir(folder);
    await fs.writeFile(file, 'dialog fixture');
    for (const [method, target] of [['OpenFile',file], ['OpenDirectory',folder], ['ChooseCacheDirectory',null]]) {
      // The cache picker starts from native history and takes no page-supplied path.
      for (const action of target ? ['Accept','Cancel'] : ['Cancel']) {
        await runNativePicker(method, target, action);
      }
    }
    console.log('PASS: native file and directory dialogs accept and cancel');
  }
  let verifyRestart;
  if (process.env.FINGERBOX_VERIFY_WINDOW_CONTROLS === '1') {
    const reopen = async () => {
      const other = spawn(exe,[],{env:appEnv,stdio:'ignore',windowsHide:true});
      assert.equal((await once(other,'exit'))[0],0);
    };
    await reopen();
    // The WebView window can have a native owner, in which case .NET's
    // MainWindowHandle is zero. Match the native window even at tray startup.
    const lookup=(pid, className) => `Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TestWindow {
  delegate bool Callback(IntPtr handle,IntPtr context);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback fn,IntPtr ctx);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr handle,System.Text.StringBuilder name,int size);
  public static long Find(uint pid) {
    long found=0;
    EnumWindows(delegate(IntPtr h,IntPtr c){uint p;GetWindowThreadProcessId(h,out p);
      if(p==pid){var name=new System.Text.StringBuilder(128);GetClassName(h,name,name.Capacity);
        if(name.ToString()=="${className}"){found=h.ToInt64();return false;}}
      return true;},IntPtr.Zero);
    return found;
  }
}
'@
[TestWindow]::Find(${pid})`;
    function getHandle(pid, className = 'MyGoWindow') {
      const value=execFileSync('powershell',['-NoProfile','-Command',lookup(pid, className)],{encoding:'utf8',windowsHide:true}).trim();
      assert.match(value,/^[1-9]\d*$/);
      return value;
    }
    const firstHandle=getHandle(child.pid);
    function windowState(handle=firstHandle) {
      const script=`Add-Type -Name Window -Namespace QA -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsIconic(System.IntPtr h); [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsZoomed(System.IntPtr h); [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);'
$h=[IntPtr]::new([long]${handle})
@{minimized=[QA.Window]::IsIconic($h);maximized=[QA.Window]::IsZoomed($h);visible=[QA.Window]::IsWindowVisible($h)}|ConvertTo-Json -Compress`;
      return JSON.parse(execFileSync('powershell',['-NoProfile','-Command',script], {encoding:'utf8',windowsHide:true}));
    }
    const initial=windowState();
    const geometry = await evaluate('({width:innerWidth,height:innerHeight,workWidth:screen.availWidth,workHeight:screen.availHeight})');
    const expectedWidth = Math.max(900, Math.min(1360, geometry.workWidth - 80));
    const expectedHeight = Math.max(560, Math.min(840, geometry.workHeight - 40));
    // Native pixels can round by one DIP on a fractionally scaled screen.
    assert.ok(Math.abs(geometry.width - expectedWidth) <= 1 && Math.abs(geometry.height - expectedHeight) <= 1,
      `unexpected initial content dimensions: ${JSON.stringify(geometry)}; expected ${expectedWidth}x${expectedHeight}`);
    console.log(`PASS: normal window content ${geometry.width}x${geometry.height} for work area ${geometry.workWidth}x${geometry.workHeight}`);
    await evaluate("window.mygo.call('Shell.ToggleMaximize')");
    assert.notEqual(windowState().maximized,initial.maximized);
    await evaluate("window.mygo.call('Shell.ToggleMaximize')");
    assert.equal(windowState().maximized,initial.maximized);
    await evaluate("window.mygo.call('Shell.Minimize')");
    assert.equal(windowState().minimized,true);
    await reopen();
    assert.equal(windowState().minimized,false);
    await evaluate("window.mygo.call('Shell.ApplySettings',{closeAction:'tray'})");
    await evaluate("setTimeout(()=>window.mygo.call('Shell.Close'),50); true");
    await delay(300);
    assert.equal(windowState().visible,false);
    // Deliver the notification area's left-button releases only to this
    // fixture's tray (MyGo v0.10.0, WM_APP+3, first tray ID is 1).
    const trayHost = getHandle(child.pid, 'MyGoApp');
    const selectTrayItem = (pid, label) => execFileSync('pwsh', ['-NoProfile', '-NonInteractive',
      '-File', path.resolve('scripts/verify-mygo-tray-menu.ps1'), '-ShellPid', String(pid),
      '-TrayHost', getHandle(pid, 'MyGoApp'), '-MainWindow', getHandle(pid), '-Label', label],
      {stdio:'inherit', windowsHide:true, timeout:20000});
    const invokeTray = count => {
      const script = `Add-Type -Name Tray -Namespace QA -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern System.IntPtr SendMessage(System.IntPtr h, uint msg, System.UIntPtr w, System.IntPtr l); [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetDoubleClickTime();'
if (${count} -eq 2) { Start-Sleep -Milliseconds ([QA.Tray]::GetDoubleClickTime()+50) }
for ($i=0; $i -lt ${count}; $i++) { [void][QA.Tray]::SendMessage([IntPtr]::new([long]${trayHost}), 0x8003, [UIntPtr]::new([uint32]1), [IntPtr]::new(0x0202)) }`;
      execFileSync('powershell',['-NoProfile','-Command',script], {windowsHide:true, timeout:15000});
    };
    invokeTray(1);
    assert.equal(windowState().visible,false);
    invokeTray(2);
    assert.equal(windowState().visible,true);
    console.log('PASS: single tray activation leaves the window hidden; double activation restores it');
    await evaluate("window.mygo.call('Shell.ApplySettings',{closeAction:'exit',softwareLaunch:'tray'})");
    verifyRestart = async () => {
      for (const mode of ['tray','maximized']) {
        const restarted = spawn(exe, [], {env:appEnv,stdio:'inherit'});
        const ended = once(restarted,'exit');
        try {
          await connectPage(restarted);
          const handle = getHandle(restarted.pid);
          const state = windowState(handle);
          assert.equal(state.visible, mode !== 'tray');
          if (mode === 'tray') {
            await reopen();
            assert.equal(windowState(handle).visible,true);
            await evaluate("window.mygo.call('Shell.ApplySettings',{softwareLaunch:'maximized'})");
            await evaluate('setTimeout(() => window.mygo.call("Shell.Close"), 50); true');
          } else {
            assert.equal(state.maximized,true);
            await evaluate("window.mygo.call('Shell.ApplySettings',{closeAction:'tray'})");
            await evaluate("window.mygo.call('Shell.Close')");
            assert.equal(windowState(handle).visible,false);
            selectTrayItem(restarted.pid, '显示主窗口');
            assert.equal(windowState(handle).visible,true);
            selectTrayItem(restarted.pid, '退出');
          }
          const [code] = await Promise.race([ended, delay(10000,null,{ref:false}).then(()=>{throw new Error('restarted shell did not exit');})]);
          assert.equal(code,0);
          if (mode === 'maximized') console.log('PASS: native tray menu labels, show command and quit command with close-to-tray enabled');
        } finally {
          if (restarted.exitCode === null && restarted.signalCode === null) { restarted.kill(); await ended; }
        }
      }
      console.log('PASS: launch to tray and maximized launch survive separate desktop processes');
    };
    console.log('PASS: maximize/restore, minimize/restore, close to tray and reopen');
  }
  const verifyShutdown = openAtShutdown ? await openAtShutdown() : null;
  await evaluate('setTimeout(() => window.mygo.call("Shell.Close"), 50); true');
  const [code] = await Promise.race([exited, delay(10000, null, { ref: false }).then(() => { throw new Error('window close did not exit'); })]);
  assert.equal(code, 0);
  if (verifyShutdown) await verifyShutdown();
  await assert.rejects(localHealth(), /fetch failed/);
  assert.throws(() => process.kill(secondPid,0), { code: 'ESRCH' }, 'sidecar still running after desktop exit');
  if (verifyRestart) await verifyRestart();
  console.log('PASS: packaged login page, native IPC, Rust inventory, cached kernel reuse, sidecar restart and exit');
} finally {
  if (occupied.listening) await new Promise(resolve => occupied.close(resolve));
  socket?.close();
  if (child.exitCode === null && child.signalCode === null) { child.kill(); await exited; }
  await fs.rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 250 });
}
