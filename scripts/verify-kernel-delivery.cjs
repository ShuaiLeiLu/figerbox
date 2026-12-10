const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');
const { HostBrowserManager } = require('../electron/host-browser.cjs');

test('首次下载、并发请求、失败重试与缓存复用', async (t) => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'fingerbox-delivery-'));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const manager = new HostBrowserManager(root, path.join(root, 'user'), '');
  manager._api = async () => ({});
  const kernelRoot = path.join(root, 'user', 'chrome-bin');
  const binary = process.platform === 'win32' ? 'chrome.exe' : 'chrome';
  const staging = path.join(kernelRoot, '.staging_148_interrupted');
  await fs.mkdir(staging, { recursive: true });
  await fs.writeFile(path.join(staging, binary), 'incomplete');
  assert.equal((await manager.getKernelStatus()).ready, false);

  let requests = 0;
  const server = http.createServer((_req, res) => {
    requests++;
    if (requests === 1) {
      res.writeHead(200, { 'Content-Length': 1000 });
      res.write('partial', () => res.destroy());
    } else {
      res.end('invalid archive');
    }
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  t.after(() => new Promise((resolve) => server.close(resolve)));
  const realDownload = manager._downloadFileToPath.bind(manager);
  manager._downloadFileToPath = (_url, ...args) =>
    realDownload(`http://127.0.0.1:${server.address().port}/kernel`, ...args);
  const first = await Promise.allSettled([manager.ensureKernelVersion('148'), manager.ensureKernelVersion('148')]);
  assert.equal(requests, 1);
  assert.ok(first.every((result) => result.status === 'rejected'));
  assert.equal((await manager.getKernelStatus()).downloading, false);

  await assert.rejects(manager.ensureKernelVersion('148'), /SHA-256/);
  assert.equal(requests, 2);
  assert.deepEqual(await fs.readdir(kernelRoot), [path.basename(staging)]);

  if (process.env.FINGERBOX_VERIFY_REAL_KERNEL === '1') {
    manager._downloadFileToPath = realDownload;
    const executable = await manager.ensureKernelVersion('148');
    assert.ok((await fs.stat(executable)).isFile());
  } else {
    const cachedDir = path.join(kernelRoot, '148');
    await fs.mkdir(cachedDir);
    await fs.writeFile(path.join(cachedDir, binary), 'cached fixture');
  }
  const restarted = new HostBrowserManager(root, path.join(root, 'user'), '');
  restarted._downloadFileToPath = () => assert.fail('unexpected download after restart');
  const cached = await restarted.ensureKernelVersion('148');
  assert.equal(path.relative(kernelRoot, cached).split(path.sep)[0], '148');
});
