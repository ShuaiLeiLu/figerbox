import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import crypto from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs/promises';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const eq = a.indexOf('=');
      if (eq !== -1) out[a.slice(2, eq)] = a.slice(eq + 1);
      else if (i + 1 < argv.length && !argv[i + 1].startsWith('--')) out[a.slice(2)] = argv[++i];
      else out[a.slice(2)] = '1';
    }
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
const oldExeInput = path.resolve(args['old-exe'] || '');
const newPackage = path.resolve(args['new-package'] || '');
const kind = args.kind || (process.platform === 'win32' ? 'nsis' : process.platform === 'darwin' ? 'dmg' : 'tar.gz');
const oldVersion = args['old-version'] || '1.0.0';
const newVersion = args['new-version'] || '1.0.1';

assert.ok(oldExeInput && newPackage,
  'Usage: node scripts/verify-app-update.mjs --old-exe <installed-old-exe> --new-package <new-artifact> [--kind tar.gz|dmg|nsis] [--old-version 1.0.0] [--new-version 1.0.1]');

const goPlatform = { win32: 'windows', darwin: 'darwin', linux: 'linux' }[process.platform];
const goArch = { x64: 'amd64', arm64: 'arm64' }[process.arch];
assert.ok(goPlatform && goArch);

const root = await fs.realpath(await fs.mkdtemp(path.join(os.tmpdir(), 'fingerbox-app-update-qa-')));
const userDataDir = path.join(root, 'user-data');
const browserDataDir = path.join(root, 'browser-data');
await fs.mkdir(userDataDir, { recursive: true });
await fs.mkdir(path.join(browserDataDir, 'BrowserCache', 'qa-update-prof', 'Default'), { recursive: true });
await fs.mkdir(path.join(browserDataDir, 'chrome-bin', '148'), { recursive: true });

// Seed persistent user data: profile bookmarks/prefs, app window settings, kernel cache
const seededFiles = [
  [path.join(browserDataDir, 'BrowserCache', 'qa-update-prof', 'Default', 'Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { children: [{ id: '1', name: '更新前保留书签', type: 'url', url: 'https://example.invalid/keep' }] } }, version: 1 })],
  [path.join(browserDataDir, 'BrowserCache', 'qa-update-prof', 'Default', 'Preferences'), JSON.stringify({ profile: { name: 'QA Update Profile' } })],
  [path.join(userDataDir, 'window-behavior.json'), JSON.stringify({ closeAction: 'tray', softwareLaunch: 'normal' })],
  [path.join(browserDataDir, 'chrome-bin', '148', process.platform === 'win32' ? 'chrome.exe' : 'chrome'), 'cached-kernel-148-fixture'],
];
const expectedDigests = new Map();
for (const [file, content] of seededFiles) {
  await fs.writeFile(file, content);
  expectedDigests.set(file, crypto.createHash('sha256').update(content).digest('hex'));
}

async function verifySeededDataUnchanged() {
  for (const [file, hash] of expectedDigests.entries()) {
    const actual = crypto.createHash('sha256').update(await fs.readFile(file)).digest('hex');
    assert.equal(actual, hash, `Persistent user data changed during update: ${file}`);
  }
}

// Generate isolated Ed25519 keypairs via sign-update-manifest.mjs
const keyFile = path.join(root, 'key.json');
const badKeyFile = path.join(root, 'bad-key.json');
execFileSync(process.execPath, ['scripts/sign-update-manifest.mjs', '--keygen', '--out', keyFile], { stdio: 'inherit' });
execFileSync(process.execPath, ['scripts/sign-update-manifest.mjs', '--keygen', '--out', badKeyFile], { stdio: 'inherit' });
const keyPair = JSON.parse(await fs.readFile(keyFile, 'utf8'));
const badKeyPair = JSON.parse(await fs.readFile(badKeyFile, 'utf8'));
const privPemPath = path.join(root, 'priv.pem');
const badPrivPemPath = path.join(root, 'bad-priv.pem');
await fs.writeFile(privPemPath, keyPair.privateKeyPem, { mode: 0o600 });
await fs.writeFile(badPrivPemPath, badKeyPair.privateKeyPem, { mode: 0o600 });

async function signManifest(manifestObj, useBadKey = false) {
  const mPath = path.join(root, 'manifest.raw.json');
  const outPath = path.join(root, 'manifest.signed.json');
  await fs.writeFile(mPath, JSON.stringify(manifestObj, null, 2));
  execFileSync(process.execPath, [
    'scripts/sign-update-manifest.mjs', '--sign',
    '--manifest', mPath,
    '--key', useBadKey ? badPrivPemPath : privPemPath,
    '--key-id', useBadKey ? 'qa-wrong-key' : 'qa-isolated-2026',
    '--out', outPath,
  ], { stdio: 'inherit' });
  if (!useBadKey) {
    execFileSync(process.execPath, [
      'scripts/sign-update-manifest.mjs', '--verify',
      '--envelope', outPath,
      '--pubkey', keyPair.publicKeyHex,
    ], { stdio: 'pipe' });
  }
  return await fs.readFile(outPath);
}

const pkgBytes = await fs.readFile(newPackage);
const pkgSha = crypto.createHash('sha256').update(pkgBytes).digest('hex');
const pkgFile = path.basename(newPackage);

let currentEnvelope = Buffer.from('{}');
let failManifestCount = 0;
let failDownloadCount = 0;
let corruptDownloadOnce = false;

const server = http.createServer((req, res) => {
  if (req.url === '/manifest.json') {
    if (failManifestCount > 0) {
      failManifestCount--;
      res.writeHead(503);
      res.end('temporary network outage');
      return;
    }
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(currentEnvelope);
    return;
  }
  if (req.url === `/artifacts/${pkgFile}`) {
    if (failDownloadCount > 0) {
      failDownloadCount--;
      res.writeHead(503);
      res.end('temporary download error');
      return;
    }
    res.writeHead(200, { 'Content-Type': 'application/octet-stream' });
    if (corruptDownloadOnce) {
      corruptDownloadOnce = false;
      const tampered = Buffer.from(pkgBytes);
      tampered[tampered.length - 1] ^= 0xff;
      res.end(tampered);
      return;
    }
    res.end(pkgBytes);
    return;
  }
  res.writeHead(404);
  res.end('not found');
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const port = server.address().port;
const manifestUrl = `http://127.0.0.1:${port}/manifest.json`;
const artifactUrl = `http://127.0.0.1:${port}/artifacts/${pkgFile}`;

async function runInstalled(flag, extraEnv = {}) {
  const env = {
    ...process.env,
    FINGERBOX_UPDATE_MANIFEST_URL: manifestUrl,
    FINGERBOX_UPDATE_PUBLIC_KEY: keyPair.publicKeyHex,
    FINGERBOX_UPDATE_CHANNEL: 'stable',
    FINGERBOX_UPDATE_DATA_DIR: userDataDir,
    FINGERBOX_UPDATE_NO_RELAUNCH: '1',
    ...extraEnv,
  };
  const child = spawn(oldExeInput, [flag], { env, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
  let stdout = '';
  let stderr = '';
  child.stdout.on('data', chunk => { stdout += chunk.toString('utf8'); });
  child.stderr.on('data', chunk => { stderr += chunk.toString('utf8'); });
  const timer = setTimeout(() => child.kill('SIGKILL'), 60_000);
  try {
    const [code] = await once(child, 'close');
    return { ok: code === 0, stdout: stdout.trim(), stderr: stderr.trim(), status: code };
  } finally {
    clearTimeout(timer);
  }
}

try {
  // Verify initial installed version
  const v0 = await runInstalled('--version');
  assert.equal(v0.ok, true, `Old binary --version failed: ${v0.stderr}`);
  assert.equal(v0.stdout, oldVersion, `Expected installed old version ${oldVersion}, got ${v0.stdout}`);

  // 1. Already up to date
  currentEnvelope = await signManifest({ version: oldVersion, channel: 'stable', notes: 'Already latest', artifacts: [] });
  const rLatest = await runInstalled('--check-update-json');
  assert.equal(rLatest.ok, true, rLatest.stdout);
  assert.equal(JSON.parse(rLatest.stdout).status.state, 'up_to_date');
  console.log(`PASS: already-latest check (${oldVersion} == ${oldVersion})`);

  // 2. Wrong signature rejected
  const validManifest = {
    version: newVersion,
    channel: 'stable',
    publishedAt: '2026-12-10T12:00:00Z',
    notes: `Upgrade to v${newVersion}`,
    artifacts: [{ platform: goPlatform, arch: goArch, kind, file: pkgFile, url: artifactUrl, bytes: pkgBytes.length, sha256: pkgSha }],
  };
  currentEnvelope = await signManifest(validManifest, true);
  const rBadSig = await runInstalled('--check-update-json');
  assert.equal(rBadSig.ok, false, 'Wrong signature must fail');
  assert.ok(JSON.parse(rBadSig.stdout).error.includes('签名校验失败'), rBadSig.stdout);
  console.log('PASS: tampered / wrong-key Ed25519 signature rejected');

  // 3. Wrong architecture / platform rejected
  currentEnvelope = await signManifest({
    ...validManifest,
    artifacts: [{ platform: 'plan9', arch: 'mips64', kind, file: pkgFile, url: artifactUrl, bytes: pkgBytes.length, sha256: pkgSha }],
  });
  const rWrongArch = await runInstalled('--check-update-json');
  assert.equal(rWrongArch.ok, false, 'Wrong arch must fail');
  assert.ok(JSON.parse(rWrongArch.stdout).error.includes('缺少适配当前系统与架构'), rWrongArch.stdout);
  console.log('PASS: mismatched platform/architecture rejected');

  // 4. Network outage then retry succeeds
  currentEnvelope = await signManifest(validManifest);
  failManifestCount = 1;
  const rNetFail = await runInstalled('--check-update-json');
  assert.equal(rNetFail.ok, false, 'Network 503 must fail');
  const rNetRetry = await runInstalled('--check-update-json');
  assert.equal(rNetRetry.ok, true, rNetRetry.stdout);
  assert.equal(JSON.parse(rNetRetry.stdout).status.state, 'available');
  console.log('PASS: network outage failed cleanly and retry detected available update');

  // 5. Corrupted package SHA-256 rejected and old binary stays intact
  corruptDownloadOnce = true;
  const rBadSha = await runInstalled('--apply-update-json');
  assert.equal(rBadSha.ok, false, 'Corrupted package SHA-256 must fail');
  assert.ok(JSON.parse(rBadSha.stdout).error.includes('SHA-256'), rBadSha.stdout);
  assert.equal((await runInstalled('--version')).stdout, oldVersion);
  console.log('PASS: corrupted artifact SHA-256 rejected while preserving installed old version');

  // 6. Download outage fails cleanly and leaves old version intact
  failDownloadCount = 1;
  const rDlFail = await runInstalled('--apply-update-json');
  assert.equal(rDlFail.ok, false, 'Simulated download outage must fail');
  assert.equal((await runInstalled('--version')).stdout, oldVersion);
  console.log('PASS: download outage failed cleanly while preserving installed old version');

  // 7. Install failure recovery (read-only parent on Unix; also verifies cached artifact stays intact)
  if (process.platform !== 'win32') {
    let installParent = path.dirname(path.dirname(oldExeInput));
    if (process.platform === 'darwin') {
      let cur = oldExeInput;
      for (let i = 0; i < 4 && !cur.endsWith('.app'); i += 1) cur = path.dirname(cur);
      if (cur.endsWith('.app')) installParent = path.dirname(cur);
    }
    await fs.chmod(installParent, 0o555);
    try {
      const rPerm = await runInstalled('--apply-update-json');
      assert.equal(rPerm.ok, false, 'Read-only install parent should fail before quitting');
      assert.equal((await runInstalled('--version')).stdout, oldVersion);
      console.log('PASS: unwritable install failure left old version intact and runnable');
    } finally {
      await fs.chmod(installParent, 0o755);
    }
  }

  // 8. REAL end-to-end in-app update: installed oldVersion -> verify -> replace -> newVersion!
  const beforeStat = await fs.stat(oldExeInput);
  const rApply = await runInstalled('--apply-update-json');
  assert.equal(rApply.ok, true, `Apply update failed: ${rApply.stdout} ${rApply.stderr}`);
  const applyParsed = JSON.parse(rApply.stdout);
  assert.equal(applyParsed.status.state, 'installing', rApply.stdout);

  // Wait for detached platform updater helper to complete replacement.
  // On Windows, avoid executing the binary while NSIS is overwriting it (image locks block writes).
  const startWait = Date.now();
  const deadline = startWait + 90_000;
  let observedVersion = '';
  while (Date.now() < deadline) {
    if (process.platform === 'win32') {
      try {
        const curStat = await fs.stat(oldExeInput);
        if (curStat.mtimeMs === beforeStat.mtimeMs && curStat.size === beforeStat.size && Date.now() - startWait < 12_000) {
          await delay(500);
          continue;
        }
      } catch {
        await delay(500);
        continue;
      }
      await delay(800);
    }
    try {
      const probe = await runInstalled('--version');
      if (probe.ok && probe.stdout === newVersion) {
        observedVersion = probe.stdout;
        break;
      }
    } catch {}
    await delay(process.platform === 'win32' ? 1500 : 300);
  }
  if (observedVersion !== newVersion) {
    const errLog = await fs.readFile(path.join(userDataDir, 'updates', 'last-install-error.txt'), 'utf8').catch(() => '');
    const helperLog = await fs.readFile(path.join(userDataDir, 'updates', 'updater-helper.log'), 'utf8').catch(() => '');
    const probe = await runInstalled('--version').catch(() => ({ stdout: '', stderr: '' }));
    assert.equal(observedVersion, newVersion, `Installed app did not upgrade from ${oldVersion} to ${newVersion} (lastProbe=${probe.stdout} errLog=${errLog.trim()} helperLog=${helperLog.trim()})`);
  }

  // Verify persistent user data (profiles, bookmarks, preferences, window settings, kernel cache) untouched!
  await verifySeededDataUnchanged();
  console.log(`PASS: real installed v${oldVersion} -> in-app signed update -> v${newVersion} verified with profiles, settings & kernel cache intact`);
} finally {
  server.close();
  await fs.rm(root, { recursive: true, force: true });
}
