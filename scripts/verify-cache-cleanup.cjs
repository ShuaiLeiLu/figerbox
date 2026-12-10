const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { HostBrowserManager } = require('../electron/host-browser.cjs');

function fixture(t) {
  const data = fs.mkdtempSync(path.join(os.tmpdir(), 'fingerbox-cache-clean-'));
  t.after(() => fs.rmSync(data, { recursive: true, force: true }));
  const root = path.join(data, 'shared');
  fs.mkdirSync(root);
  const host = new HostBrowserManager(data, data, 'http://localhost');
  // Exercise the cleanup policy independently of the OS-specific settings resolver.
  host.getCacheRoot = async () => root;
  const profiles = [];
  host._api = async endpoint => {
    if (endpoint === '/auth/me') return { userType: 1 };
    if (endpoint === '/configs/all') return { cacheDir: root };
    return { list: profiles, totalNum: profiles.length };
  };
  function profile(id, status = 0) {
    const dir = path.join(root, id);
    fs.mkdirSync(path.join(dir, 'Default'), { recursive: true });
    fs.writeFileSync(path.join(dir, 'Local State'), '{}');
    profiles.push({ id, status });
    return dir;
  }
  return { host, root, profiles, profile };
}

test('shared directory cleanup requires a closed authorized profile and local profile files', async t => {
  const { host, root, profile, profiles } = fixture(t);
  const eligible = profile('closed');
  const retained = [profile('remote-running', 1), profile('remote-opening', 2)];
  for (const state of ['running', 'opening', 'closing']) {
    retained.push(profile(state));
    host[state].set(state, {});
  }
  retained.push(profile('other-account'));
  profiles.pop();
  const unrelated = path.join(root, 'Documents');
  fs.mkdirSync(unrelated);
  fs.writeFileSync(path.join(unrelated, 'keep.txt'), 'keep');
  profiles.push({ id: 'Documents', status: 0 });
  const link = path.join(root, 'linked');
  fs.symlinkSync(retained[0], link, 'junction');
  profiles.push({ id: 'linked', status: 0 });
  assert.deepEqual(await host.clearAllLocalCache(), { cleared: 1 });
  assert.equal(fs.existsSync(eligible), false);
  for (const dir of [...retained, link]) assert.equal(fs.statSync(dir).isDirectory(), true);
  assert.equal(fs.readFileSync(path.join(unrelated, 'keep.txt'), 'utf8'), 'keep');
});

test('default cache protects other accounts and supports incomplete owned profiles', async t => {
  const { host, root, profile, profiles } = fixture(t);
  host.defaultCacheDir = root;
  const own = profile('own');
  fs.rmSync(path.join(own, 'Local State'));
  const foreign = profile('another-team');
  profiles.pop();
  assert.deepEqual(await host.clearAllLocalCache(), { cleared: 1 });
  assert.equal(fs.existsSync(own), false);
  assert.equal(fs.existsSync(foreign), true);
});

test('switching accounts during enumeration preserves both accounts’ directories', async t => {
  const { host, root, profile } = fixture(t);
  const own = profile('old-team');
  host.defaultCacheDir = root;
  host._api = async endpoint => {
    if (endpoint === '/auth/me') return { userType: 1 };
    if (endpoint === '/configs/all') return {};
    host.setAuthToken('new-session');
    return { list: [{ id: 'old-team', status: 0 }], totalNum: 1 };
  };
  await assert.rejects(host.clearAllLocalCache(), /会话已切换/);
  assert.equal(fs.existsSync(own), true);
});

test('expiry applies only to old directories', async t => {
  const { host, profile } = fixture(t);
  const old = profile('old');
  const fresh = profile('fresh');
  fs.utimesSync(old, new Date(0), new Date(0));
  assert.deepEqual(await host.autoCleanOldCache(0), { cleared: 0 });
  assert.deepEqual(await host.autoCleanOldCache(1), { cleared: 1 });
  assert.equal(fs.existsSync(old), false);
  assert.equal(fs.existsSync(fresh), true);
});

test('failed settings lookup and interrupted profile enumeration preserve local data', async t => {
  const { host, profile } = fixture(t);
  const dir = profile('keep');
  host._api = async () => { throw new Error('offline'); };
  await assert.rejects(host.clearAllLocalCache(), /offline/);
  host._api = async (endpoint, method, body) => {
    if (endpoint === '/auth/me') return { userType: 1 };
    if (endpoint === '/configs/all') return {};
    if (body.page === 0) return { list: Array.from({ length: 100 }, (_, i) => ({
      id: i === 0 ? 'keep' : String(i), status: 0,
    })), totalNum: 101 };
    throw new Error('second page failed');
  };
  await assert.rejects(host.clearAllLocalCache(), /second page failed/);
  assert.equal(fs.existsSync(dir), true);
});

test('a truncated inventory never authorizes a partial cleanup', async t => {
  const { host, profile } = fixture(t);
  const dir = profile('keep');
  host._api = async endpoint => {
    if (endpoint === '/auth/me') return { userType: 1 };
    if (endpoint === '/configs/all') return {};
    return { list: [{ id: 'keep', status: 0 }], totalNum: 2 };
  };
  await assert.rejects(host.clearAllLocalCache(), /窗口清单不完整/);
  assert.equal(fs.existsSync(dir), true);
});

test('list-only permissions do not authorize local deletion on a legacy service', async t => {
  const { host, profile } = fixture(t);
  const dir = profile('keep');
  host._api = async endpoint => {
    assert.equal(endpoint, '/auth/me');
    return { userType: 4, permissions: ['browser:list'] };
  };
  await assert.rejects(host.clearAllLocalCache(), /权限/);
  assert.equal(fs.existsSync(dir), true);
});

test('targeted operations validate the whole selection before deleting anything', async t => {
  const { host, profile, root } = fixture(t);
  const first = profile('first');
  const linked = profile('linked');
  const neighbor = path.join(root, 'documents');
  fs.mkdirSync(neighbor);
  fs.writeFileSync(path.join(neighbor, 'keep'), 'intact');
  fs.symlinkSync(neighbor, path.join(linked, 'Default', 'Network'), 'junction');
  const marker = path.join(first, 'Default', 'Cookies');
  fs.writeFileSync(marker, 'fixture');
  await assert.rejects(host.clearCookies(['first', 'linked']), /目录无效/);
  await assert.rejects(host.clearCache(['first', '../documents']), /窗口 ID/);
  fs.symlinkSync(neighbor, path.join(root, 'alias'), 'junction');
  await assert.rejects(host.clearCache(['first', 'alias'], true), /目录无效/);
  assert.equal(fs.readFileSync(marker, 'utf8'), 'fixture');
  assert.equal(fs.readFileSync(path.join(neighbor, 'keep'), 'utf8'), 'intact');
});

test('manual cleanup skips a starting window; its own prelaunch cleanup retains preferences', async t => {
  const { host, profile } = fixture(t);
  const dir = profile('starting');
  const prefs = path.join(dir, 'Default', 'Preferences');
  const history = path.join(dir, 'Default', 'History');
  fs.writeFileSync(prefs, 'keep');
  fs.writeFileSync(history, 'remove');
  host.opening.set('starting', {});
  assert.deepEqual(await host.clearCache(['starting']), []);
  assert.deepEqual(await host.clearCookies(['starting']), []);
  assert.equal(fs.existsSync(history), true);
  assert.deepEqual(await host.clearCache(['starting'], true, 'starting'), ['starting']);
  assert.equal(fs.existsSync(history), false);
  assert.equal(fs.readFileSync(prefs, 'utf8'), 'keep');
});
