import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtemp, mkdir, writeFile, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, before, beforeEach, test } from 'node:test';
import { build } from 'vite';

// Exercise the public React API with the two deployed response contracts.
let api, setAuthToken, health, onDelete, requests, cleaned;
const originalFetch = globalThis.fetch;
const qaUrl = process.env.FINGERBOX_QA_BACKEND;
const browserGlobals = ['window', 'localStorage', 'sessionStorage'];
const originalGlobals = new Map(browserGlobals.map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));

function memoryStorage() {
  const values = new Map();
  return {
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => { values.set(key, String(value)); },
    removeItem: key => { values.delete(key); },
    clear: () => { values.clear(); },
  };
}

before(async () => {
  globalThis.window = { bitElectron: {
    clearCache: async ids => { cleaned.push(...ids); return ids; },
    setAuthToken: async () => true,
  } };
  for (const key of ['localStorage', 'sessionStorage']) {
    Object.defineProperty(globalThis, key, { value: memoryStorage(), configurable: true });
  }
  const [output] = await build({
    configFile: false,
    define: { __PRODUCTION_BACKEND_URL__: JSON.stringify(qaUrl || 'http://localhost') },
    logLevel: 'error',
    build: { lib: { entry: 'src/api.ts', formats: ['es'] }, write: false, minify: false },
  });
  const source = output.output.find(item => item.type === 'chunk' && item.isEntry).code;
  ({ api, setAuthToken } = await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64')));
});
after(() => {
  globalThis.fetch = originalFetch;
  for (const [key, descriptor] of originalGlobals) {
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else delete globalThis[key];
  }
});
beforeEach(async () => {
  requests = [];
  cleaned = [];
  health = {};
  localStorage.clear();
  sessionStorage.clear();
  await setAuthToken('test-a');
  globalThis.fetch = async (url, init) => {
    const path = new URL(url).pathname;
    if (path.endsWith('/health')) return Response.json({ success: true, data: health });
    const body = JSON.parse(init.body);
    requests.push({ path, body });
    return Response.json(await onDelete(path, body));
  };
});

test('legacy server confirms each selected ID before local cleanup', async () => {
  onDelete = (path, body) => {
    assert.ok(path.endsWith('/browser/delete'));
    return body.id === 'mine' ? { success: true, data: null } : { success: false, msg: '无权删除该窗口' };
  };
  await assert.rejects(api.deleteBrowsers(['mine', 'mine', 'denied']), /无权/);
  assert.deepEqual(requests.map(r => r.body.id), ['mine', 'denied']);
  assert.deepEqual(cleaned, ['mine']);
});

test('batch close reports partial failures and deduplicates the selection', async t => {
  const called = [];
  window.bitElectron.closeBrowser = async id => {
    called.push(id);
    if (id === 'busy') throw new Error('仍在运行');
  };
  t.after(() => { delete window.bitElectron.closeBrowser; });
  const result = await api.closeSelectedBrowsers(['first','busy','first','last']);
  assert.deepEqual(called,['first','busy','last']);
  assert.deepEqual(result,{confirmed:['first','last'],failed:['busy'],firstError:'仍在运行'});
});

test('batch close stops on account change', async t => {
  const called = [];
  window.bitElectron.closeBrowser = async id => {
    called.push(id);
    await setAuthToken('test-b');
  };
  t.after(() => { delete window.bitElectron.closeBrowser; });
  await assert.rejects(api.closeSelectedBrowsers(['first','second']), /会话已切换/);
  assert.deepEqual(called,['first']);
});

test('restart submits only acknowledged closes and surfaces a queue failure', async t => {
  const queues = [];
  window.bitElectron.closeBrowser = async id => { if (id === 'busy') throw new Error('仍在运行'); };
  window.bitElectron.batchOpenBrowsers = async ids => { queues.push(ids); };
  t.after(() => { delete window.bitElectron.closeBrowser; delete window.bitElectron.batchOpenBrowsers; });
  const mixed = await api.restartSelectedBrowsers(['first','busy']);
  assert.deepEqual(mixed.confirmed,['first']);
  assert.deepEqual(mixed.failed,['busy']);
  await api.restartSelectedBrowsers(['busy']);
  assert.deepEqual(queues,[['first']]);
  window.bitElectron.batchOpenBrowsers = async () => { throw new Error('连接中断'); };
  await assert.rejects(api.restartSelectedBrowsers(['first']),/已确认关闭 1 个窗口.*未能确认启动队列.*连接中断/);
});

test('new server performs one bulk delete and only returned IDs are cleaned', async () => {
  health = { capabilities: { deletedProfileIds: true } };
  onDelete = () => ({ success: true, data: { ids: ['mine'] } });
  const ids = ['mine', 'denied'];
  assert.deepEqual(await api.deleteBrowsers(ids), { ids: ['mine'] });
  assert.equal(requests.length, 1);
  assert.ok(requests[0].path.endsWith('/browser/delete/ids'));
  assert.deepEqual(requests[0].body, { ids, includeDeletedIds: true });
  assert.deepEqual(cleaned, ['mine']);
});

test('unexpected bulk receipt preserves all local data', async () => {
  health = { capabilities: { deletedProfileIds: true } };
  onDelete = () => ({ success: true, data: { ids: ['unexpected'] } });
  await assert.rejects(api.deleteBrowsers(['mine']), /未确认/);
  assert.deepEqual(cleaned, []);
});

test('permanent deletion keeps the confirmed IDs when local cleanup fails', async t => {
  health = { capabilities: { deletedProfileIds: true } };
  const original = window.bitElectron.clearCache;
  t.after(() => { window.bitElectron.clearCache = original; });
  window.bitElectron.clearCache = async () => { throw new Error('目录被占用'); };
  onDelete = () => ({ success: true, data: { ids: ['mine'] } });
  const result = await api.deleteBrowsers(['mine','denied']);
  assert.deepEqual(result.ids,['mine']);
  assert.match(result.cacheWarning,/本机缓存清理未完成.*目录被占用/);
  assert.equal(requests.length,1);
});

test('switching accounts during a legacy request stops the batch', async () => {
  onDelete = async () => {
    await setAuthToken('test-b');
    return { success: true, data: null };
  };
  await assert.rejects(api.deleteBrowsers(['first', 'second']), /会话已切换/);
  assert.equal(requests.length, 1);
  assert.deepEqual(cleaned, []);
});

test('recycle deletion distinguishes a committed server change from local cleanup failure', async t => {
  const original = window.bitElectron.clearCache;
  t.after(() => { window.bitElectron.clearCache = original; });
  window.bitElectron.clearCache = async ids => {
    assert.deepEqual(ids, ['mine']);
    throw new Error('目录被占用');
  };
  onDelete = () => ({ success: true, data: { ids: ['mine'], count: 1 } });
  const result = await api.deleteAllRecycleForever();
  assert.deepEqual(result.ids, ['mine']);
  assert.match(result.cacheWarning, /清理未完成.*目录被占用/);
  assert.equal(requests.length, 1);
});

test('an unselected recycle receipt cannot authorize local cleanup', async () => {
  onDelete = () => ({ success: true, data: { ids: ['unexpected'], count: 1 } });
  assert.match((await api.deleteRecycleForever(['mine'])).cacheWarning, /清单异常/);
  assert.deepEqual(cleaned, []);
});

test('local Cookie removal requires an unchanged session and a receipt for selected IDs', async t => {
  window.bitElectron.clearCookies = async ids => { cleaned.push(...ids); return ids; };
  t.after(() => { delete window.bitElectron.clearCookies; });
  onDelete = () => ({ success: true, data: { ids: ['foreign'], count: 1 } });
  await assert.rejects(api.clearBrowsersCookies(['mine']), /清单异常/);
  onDelete = async () => {
    await setAuthToken('another-session');
    return { success: true, data: { ids: ['mine'], count: 1 } };
  };
  await assert.rejects(api.clearBrowsersCookies(['mine']), /会话已切换/);
  assert.deepEqual(cleaned, []);
  onDelete = () => ({ success: true, data: { ids: ['mine'], count: 1 } });
  await api.clearBrowsersCookies(['mine','denied']);
  assert.deepEqual(cleaned, ['mine']);
  window.bitElectron.clearCookies = async () => [];
  await assert.rejects(api.clearBrowsersCookies(['mine']), /窗口状态已变更/);
});

if (qaUrl) test('deletes only the signed-in team profile on an isolated Rust service', async t => {
  assert.equal(new URL(qaUrl).hostname, '127.0.0.1');
  const calls = [];
  globalThis.fetch = (url, options) => {
    calls.push(new URL(url).pathname);
    return originalFetch(url, options);
  };
  const createTeamProfile = async () => {
    const name = 'qa_' + randomUUID().replaceAll('-', '').slice(0, 16);
    const { token } = await api.register(name, randomUUID().slice(0, 24), name);
    await setAuthToken(token);
    const profile = await api.saveBrowser({ name });
    return { token, id: profile.id };
  };
  const own = await createTeamProfile();
  const other = await createTeamProfile();
  await setAuthToken(own.token);
  const { HostBrowserManager } = await import('../electron/host-browser.cjs');
  const data = await mkdtemp(path.join(tmpdir(), 'fingerbox-cache-qa-'));
  t.after(() => rm(data, { recursive: true, force: true }));
  const host = new HostBrowserManager(data, data, qaUrl);
  host.setAuthToken(own.token);
  const root = path.join(data, 'BrowserCache');
  const save = await originalFetch(qaUrl + '/configs/save', { method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + own.token },
    body: JSON.stringify({ cacheDir: root }),
  });
  assert.equal((await save.json()).success, true);
  assert.equal(await host.getCacheRoot(), root);
  for (const { id } of [own, other]) {
    assert.match(id, /^[a-zA-Z0-9_-]+$/);
    await mkdir(path.join(root, id), { recursive: true });
    await writeFile(path.join(root, id, 'fixture'), id);
  }
  assert.deepEqual(await host.clearAllLocalCache(), { cleared: 1 });
  await assert.rejects(readFile(path.join(root, own.id, 'fixture')), { code: 'ENOENT' });
  assert.equal(await readFile(path.join(root, other.id, 'fixture'), 'utf8'), other.id);
  await mkdir(path.join(root, own.id));
  await writeFile(path.join(root, own.id, 'fixture'), own.id);
  window.bitElectron.clearCache = (ids, keepExtensions) => host.clearCache(ids, keepExtensions);
  const bulk = (await api.health()).capabilities?.deletedProfileIds === true;
  const operation = api.deleteBrowsers([own.id, other.id]);
  if (bulk) assert.deepEqual(await operation, { ids: [own.id] });
  else await assert.rejects(operation, /无权删除该窗口/);
  await assert.rejects(readFile(path.join(root, own.id, 'fixture')), { code: 'ENOENT' });
  assert.equal(await readFile(path.join(root, other.id, 'fixture'), 'utf8'), other.id);
  assert.equal(calls.filter(path => path.endsWith('/browser/delete')).length, bulk ? 0 : 2);
  assert.equal(calls.filter(path => path.endsWith('/browser/delete/ids')).length, bulk ? 1 : 0);
  const detail = async team => {
    const response = await originalFetch(qaUrl + '/browser/detail', { method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + team.token },
      body: JSON.stringify({ id: team.id }),
    });
    return response.json();
  };
  assert.equal((await detail(own)).success, false);
  assert.equal((await detail(other)).data.id, other.id);
  console.log(bulk ? 'Verified bulk deletion receipts' : 'Verified legacy single-delete fallback');
});
