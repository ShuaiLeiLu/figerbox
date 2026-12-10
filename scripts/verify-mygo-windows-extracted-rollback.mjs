import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, existsSync } from 'node:fs';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';

assert.equal(process.platform, 'win32');
const [legacyArg, candidateArg, ...extra] = process.argv.slice(2);
assert.ok(legacyArg && candidateArg && extra.length === 0,
  'Usage: node scripts/verify-mygo-windows-extracted-rollback.mjs <Electron full installer> <MyGo online installer>');
const [legacyInstaller, candidateInstaller] = await Promise.all([fs.realpath(legacyArg), fs.realpath(candidateArg)]);
const temp = await fs.realpath(os.tmpdir());
const prefix = 'fingerbox-extracted-rollback-';
const root = await fs.mkdtemp(path.join(temp, prefix));
const legacy = path.join(root, '旧正式安装');
const candidate = path.join(root, '候选在线安装');
const fallback = path.join(root, '回退安装');
const data = path.join(root, 'disposable-user-data');
const oldPayload = path.join(root, 'old-nsis');
const sevenZip = path.join(process.env.ProgramFiles, '7-Zip', '7z.exe');
const legacyKernel = dir => path.join(dir, 'resources', 'runtime', 'chrome-bin', '148');

async function digest(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

async function digests(dir) {
  const files = await fs.readdir(dir, { recursive: true, withFileTypes: true });
  const result = new Map();
  for (const entry of files) {
    assert.ok(entry.isDirectory() || entry.isFile(), `unexpected entry ${entry.name}`);
    if (entry.isFile()) {
      const file = path.join(entry.parentPath, entry.name);
      result.set(path.relative(dir, file), await digest(file));
    }
  }
  assert.ok(result.size > 0);
  return result;
}

function extract(archive, directory, ...files) {
  execFileSync(existsSync(sevenZip) ? sevenZip : '7z',
    ['x', '-y', '-bso0', '-bsp0', `-o${directory}`, archive, ...files],
    { windowsHide: true, timeout: 90000 });
}

async function kernelStatus(legacyInstall) {
  const response = JSON.parse(execFileSync(path.join(candidate, 'bin', 'fingerbox-host.exe'), [], {
    env: {
      ...process.env,
      APPDATA: path.join(root, 'roaming'), LOCALAPPDATA: path.join(root, 'local'), TEMP: root, TMP: root,
      FINGERBOX_RESOURCES_DIR: candidate, FINGERBOX_DATA_DIR: data,
      FINGERBOX_LOCAL_API_PORT: '0', FINGERBOX_BACKEND_URL: '', FINGERBOX_LEGACY_INSTALL_DIR: legacyInstall,
    },
    input: JSON.stringify({ id: 'inventory', method: 'kernelStatus' }) + '\n',
    encoding: 'utf8', windowsHide: true, timeout: 10000,
  }));
  assert.equal(response.id, 'inventory');
  assert.ok(response.result, response.error?.message);
  return response.result;
}

try {
  extract(legacyInstaller, oldPayload, '$PLUGINSDIR/app-64.7z');
  const payload = path.join(oldPayload, '$PLUGINSDIR', 'app-64.7z');
  extract(payload, legacy);
  const originalKernel = await digests(legacyKernel(legacy));
  const originalElectron = await digest(path.join(legacy, 'resources', 'app.asar'));
  assert.ok([...originalKernel.keys()].some(file => path.basename(file) === 'chrome.exe'));
  assert.ok([...originalKernel.keys()].some(file => path.basename(file) === 'chrome.dll'));

  const profile = path.join(data, 'BrowserCache', 'qa-extracted-rollback');
  const bookmark = path.join(profile, 'Default', 'Bookmarks');
  const bookmarkTitle = '隔离演练书签';
  await fs.mkdir(path.dirname(bookmark), { recursive: true });
  await fs.writeFile(bookmark, JSON.stringify({ roots: { bookmark_bar: { children: [
    { id: '7', name: bookmarkTitle, type: 'url', url: 'https://example.invalid/rollback' },
  ] } }, version: 1 }));
  await fs.writeFile(path.join(profile, 'Default', 'Preferences'), JSON.stringify({ profile: { name: 'QA rollback' } }));
  await fs.writeFile(path.join(profile, 'Local State'), JSON.stringify({ profile: { last_used: 'Default' } }));
  const originalProfile = await digests(profile);

  extract(candidateInstaller, candidate);
  const candidateFiles = await fs.readdir(candidate, { recursive: true });
  assert.ok(candidateFiles.some(file => file === 'FingerBox Lite.exe'));
  assert.ok(!candidateFiles.some(file => ['chrome.exe', 'chrome.dll', 'app.asar'].includes(path.basename(file).toLowerCase())));
  assert.equal((await kernelStatus('')).ready, false, 'online package unexpectedly ships or discovers a kernel without the legacy source');
  for (let run = 0; run < 2; run += 1) {
    const status = await kernelStatus(legacy);
    assert.equal(status.ready, true);
    assert.equal(status.kernels.find(kernel => kernel.major === '148')?.source, 'bundled');
    assert.match(status.version, /^148\./);
    assert.ok(originalKernel.has(path.relative(legacyKernel(legacy), status.executablePath)),
      'kernel must be discovered under the extracted old installer');
  }
  assert.ok(!existsSync(path.join(data, 'chrome-bin')), 'discovery unexpectedly creates a user kernel cache');
  assert.deepEqual(await digests(legacyKernel(legacy)), originalKernel);
  assert.deepEqual(await digests(profile), originalProfile);

  // Rollback the isolated layout by removing only the unpacked candidate and
  // extracting the original installer payload into a fresh application tree.
  assert.equal(await fs.realpath(candidate), candidate);
  assert.equal(path.dirname(candidate), root);
  await fs.rm(candidate, { recursive: true, force: true });
  extract(payload, fallback);
  assert.equal(await digest(path.join(fallback, 'resources', 'app.asar')), originalElectron);
  assert.deepEqual(await digests(legacyKernel(fallback)), originalKernel);
  assert.deepEqual(await digests(profile), originalProfile);
  const preservedBookmark = JSON.parse(await fs.readFile(bookmark, 'utf8'));
  assert.equal(preservedBookmark.roots.bookmark_bar.children[0].name, bookmarkTitle);

  console.log(`Electron installer SHA-256 ${await digest(legacyInstaller)}`);
  console.log(`MyGo installer SHA-256 ${await digest(candidateInstaller)}`);
  console.log(`PASS: extracted online host discovered legacy Chromium 148 twice without a cached kernel; ${originalKernel.size} kernel files and ${originalProfile.size} fixture files verified after extracted rollback`);
} finally {
  assert.equal(await fs.realpath(root), root);
  assert.equal(path.dirname(root), temp);
  assert.ok(path.basename(root).startsWith(prefix));
  await fs.rm(root, { recursive: true, force: true });
}
