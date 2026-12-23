import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, cpSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { copyVerifiedKernel, verifyKernelTree } from './verified-kernel-tree.mjs';
import os from 'node:os';
import path from 'node:path';

const offline = process.argv.includes('--offline');
const platform = { win32: 'windows', linux: 'linux', darwin: 'darwin' }[process.platform];
if (process.argv.includes('--windows') && platform !== 'windows') {
  throw new Error('Windows 候选包需要在 Windows 平台构建');
}
const arch = { x64: 'amd64', arm64: 'arm64' }[process.arch];
if (!platform || !arch) {
  throw new Error('支持的原生构建平台为 Windows / Linux / macOS 的 x64 与 ARM64 架构');
}
const offlineEntry = offline
  ? JSON.parse(readFileSync('config/kernel-catalog.json', 'utf8')).find(item => item.major === '148')
  : null;
if (offline && !offlineEntry) throw new Error('内核目录缺少离线版本');
const unixArchiveKey = {
  darwin: arch === 'arm64' ? 'macos-aarch64' : 'macos-x86_64',
  linux: arch === 'arm64' ? 'linux-aarch64' : 'linux-x86_64',
}[platform];
const unixArchive = offlineEntry?.unixArchives?.[unixArchiveKey];
if (offline && platform !== 'windows' && !unixArchive) {
  throw new Error('此平台与架构暂未提供已校验的离线内核');
}
if (offline && platform !== 'windows' && !process.env.FINGERBOX_KERNEL_ARCHIVE) {
  throw new Error('请设置 FINGERBOX_KERNEL_ARCHIVE 指向本机离线内核安装包');
}
const windowsOffline = offline && platform === 'windows';
const webView2Installer = windowsOffline ? process.env.FINGERBOX_WEBVIEW2_X64_INSTALLER : undefined;
const webView2Sha256 = windowsOffline ? process.env.FINGERBOX_WEBVIEW2_X64_SHA256?.trim().toLowerCase() : undefined;
if ((webView2Installer !== undefined || webView2Sha256 !== undefined)
    && (!webView2Installer || !/^[0-9a-f]{64}$/.test(webView2Sha256 ?? ''))) {
  throw new Error('请同时提供 FINGERBOX_WEBVIEW2_X64_INSTALLER 和已固定的 FINGERBOX_WEBVIEW2_X64_SHA256');
}

function buildLinuxAppArmorProfile(slug) {
  return [
    '# Allow FingerBox managed Chromium kernels to use unprivileged user',
    '# namespaces under Ubuntu 23.10+ AppArmor restrictions.',
    '',
    'abi <abi/4.0>,',
    'include <tunables/global>',
    '',
    `profile fingerbox-chrome /{home/*/.config/FingerBox,root/.config/FingerBox,opt/${slug}/runtime}/chrome-bin/**/{chrome,chromium,chrome-wrapper} flags=(unconfined) {`,
    '  userns,',
    '',
    '  include if exists <local/fingerbox-chrome>',
    '}',
    '',
  ].join('\n');
}

function appendDebScript(scriptPath, snippet) {
  const existing = existsSync(scriptPath) ? readFileSync(scriptPath, 'utf8') : '#!/bin/sh\nset -e\n';
  const separator = existing.endsWith('\n') ? '' : '\n';
  writeFileSync(scriptPath, `${existing}${separator}${snippet}`);
  chmodSync(scriptPath, 0o755);
}

function injectDebAppArmorScripts(debPath, slug) {
  const workDir = mkdtempSync(path.join(os.tmpdir(), 'fingerbox-deb-apparmor-'));
  const rebuilt = `${debPath}.repacked`;
  try {
    execFileSync('dpkg-deb', ['-R', debPath, workDir], { stdio: 'inherit' });
    const debianDir = path.join(workDir, 'DEBIAN');
    const profileSrc = `/opt/${slug}/runtime/fingerbox-chrome.apparmor`;
    appendDebScript(
      path.join(debianDir, 'postinst'),
      [
        `if [ "$1" = "configure" ] && [ -e /etc/apparmor.d/abi/4.0 ] && [ -d /etc/apparmor.d ] && [ -f ${profileSrc} ]; then`,
        `  install -m 0644 ${profileSrc} /etc/apparmor.d/fingerbox-chrome`,
        '  if command -v apparmor_parser >/dev/null 2>&1 && [ -d /sys/kernel/security/apparmor ]; then',
        '    apparmor_parser -r -T -W /etc/apparmor.d/fingerbox-chrome || true',
        '  fi',
        'fi',
        '',
      ].join('\n'),
    );
    appendDebScript(
      path.join(debianDir, 'postrm'),
      [
        'if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then',
        '  if [ -f /etc/apparmor.d/fingerbox-chrome ]; then',
        '    if command -v apparmor_parser >/dev/null 2>&1 && [ -d /sys/kernel/security/apparmor ]; then',
        '      apparmor_parser -R /etc/apparmor.d/fingerbox-chrome || true',
        '    fi',
        '    rm -f /etc/apparmor.d/fingerbox-chrome',
        '  fi',
        'fi',
        '',
      ].join('\n'),
    );
    execFileSync('dpkg-deb', ['--root-owner-group', '-b', workDir, rebuilt], { stdio: 'inherit' });
    renameSync(rebuilt, debPath);
  } finally {
    rmSync(rebuilt, { force: true });
    rmSync(workDir, { recursive: true, force: true, maxRetries: 3 });
  }
}

async function describe(file, fullPath) {
  const sha256 = createHash('sha256');
  for await (const chunk of createReadStream(fullPath)) sha256.update(chunk);
  return { file, bytes: statSync(fullPath).size, sha256: sha256.digest('hex') };
}

async function stageWebView2Installer(stage, source, expectedSha256) {
  const file = 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe';
  // Keep the companion outside the MyGo resources included in the app installer.
  const staged = path.join(stage, file);
  if (!statSync(source).isFile()) throw new Error('WebView2 独立安装器必须是文件');
  copyFileSync(source, staged);
  const artifact = await describe(file, staged);
  if (artifact.sha256 !== expectedSha256) throw new Error('WebView2 独立安装器 SHA-256 不匹配');
  const powershell = path.join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
  execFileSync(powershell, ['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', `
    $ErrorActionPreference = 'Stop'
    $signature = Get-AuthenticodeSignature -LiteralPath $env:FINGERBOX_WEBVIEW2_STAGED_INSTALLER
    if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode' -or
        !$signature.SignerCertificate -or
        $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -cne 'Microsoft Corporation') {
      throw 'WebView2 standalone installer must have a valid Microsoft Corporation Authenticode signature.'
    }
  `], { stdio: 'inherit', env: { ...process.env, FINGERBOX_WEBVIEW2_STAGED_INSTALLER: staged } });
  return {
    ...artifact,
    architecture: 'x64',
    publisher: 'Microsoft Corporation',
    note: '若离线电脑尚未安装 WebView2 Runtime，请先运行此独立安装器，再安装 FingerBox。',
  };
}

const version = process.env.FINGERBOX_VERSION_OVERRIDE?.trim() || JSON.parse(readFileSync('package.json', 'utf8')).version;
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error(`无效的应用版本号：${version}`);
}
const config = JSON.parse(readFileSync('mygo.json', 'utf8'));
execFileSync(process.execPath, ['node_modules/typescript/bin/tsc', '--noEmit'], { stdio: 'inherit' });
const cargoManifest = ['--manifest-path', 'desktop-host/Cargo.toml'];
const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1', ...cargoManifest], { encoding: 'utf8' }));
const hostTarget = [];
const hostEnv = { ...process.env };
if (platform === 'windows') {
  // Explicit --target keeps crt-static off build scripts and procedural macros.
  hostTarget.push('--target', `${arch === 'arm64' ? 'aarch64' : 'x86_64'}-pc-windows-msvc`);
  const flags = '-Ctarget-feature=+crt-static';
  if (hostEnv.CARGO_ENCODED_RUSTFLAGS !== undefined) {
    hostEnv.CARGO_ENCODED_RUSTFLAGS = [hostEnv.CARGO_ENCODED_RUSTFLAGS, flags].filter(Boolean).join('\x1f');
  } else {
    hostEnv.RUSTFLAGS = [hostEnv.RUSTFLAGS, flags].filter(Boolean).join(' ');
  }
}
const messages = execFileSync('cargo', ['build', '--bin', 'fingerbox-host', '--locked', '--release',
  '--message-format=json-render-diagnostics', ...hostTarget, ...cargoManifest], { env: hostEnv, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 32 * 1024 * 1024 });
const builtHost = messages.trim().split(/\r?\n/).map(line => JSON.parse(line))
  .find(message => message.reason === 'compiler-artifact' && message.target.name === 'fingerbox-host' && message.executable)?.executable;
if (!builtHost) throw new Error('Cargo 未报告本机 Rust 后台的构建产物');
const hostArtifact = path.relative(metadata.target_directory, builtHost).split(path.sep).join('/');
if (hostArtifact.startsWith('../') || path.isAbsolute(hostArtifact)) throw new Error('本机后台不在 Cargo 输出目录中');
// A private staging tree prevents an earlier offline build from leaking its
// browser into an online installer. Both variants use the same Go and Rust code.
const stage = mkdtempSync(path.join(os.tmpdir(), 'fingerbox-package-'));
let packageStage;
try {
  const webView2Runtime = webView2Installer
    ? await stageWebView2Installer(stage, webView2Installer, webView2Sha256)
    : undefined;
  for (const name of ['desktop', 'go.mod', 'go.sum']) cpSync(name, path.join(stage, name), { recursive: true });
  const resources = path.join(stage, 'resources');
  mkdirSync(path.join(resources, 'bin'), { recursive: true });
  const host = platform === 'windows' ? 'fingerbox-host.exe' : 'fingerbox-host';
  copyFileSync(builtHost, path.join(resources, 'bin', host));
  copyFileSync('build/icon.png', path.join(resources, 'icon.png'));
  const manualTabs = path.join(resources, 'runtime', 'manual-tabs');
  mkdirSync(manualTabs, { recursive: true });
  for (const asset of ['manifest.json', 'worker.js']) {
    copyFileSync(path.join('desktop-host', 'tab-extension', asset), path.join(manualTabs, asset));
  }
  if (platform === 'windows') {
    copyFileSync('desktop-host/tab-extension/windows-host.json',
      path.join(resources, 'bin', 'com.fingerbox.manual_tabs.json'));
    execFileSync('go', ['run', './scripts/check-windows-host', arch, resources], { stdio: 'inherit' });
  }
  if (platform === 'linux') {
    mkdirSync(path.join(resources, 'runtime'), { recursive: true });
    writeFileSync(
      path.join(resources, 'runtime', 'fingerbox-chrome.apparmor'),
      buildLinuxAppArmorProfile(config.slug),
    );
  }
  let kernelArchive;
  if (offline) {
    const archive = process.env.FINGERBOX_KERNEL_ARCHIVE;
    if (platform !== 'windows') {
      const file = `runtime/offline-kernels/${offlineEntry.major}.archive`;
      const stagedArchive = path.join(resources, file);
      mkdirSync(path.dirname(stagedArchive), { recursive: true });
      copyFileSync(path.resolve(archive), stagedArchive);
      const validationRoot = mkdtempSync(path.join(stage, 'kernel-validation-'));
      try {
        execFileSync(builtHost, ['--stage-kernel', offlineEntry.major, stagedArchive, validationRoot], { stdio: 'inherit' });
      } finally {
        rmSync(validationRoot, { recursive: true, force: true, maxRetries: 3 });
      }
      kernelArchive = {
        file,
        bytes: unixArchive.bytes,
        sha256: (offlineEntry.sha256[unixArchiveKey] ?? offlineEntry.sha256[process.platform]).toLowerCase(),
      };
    } else {
      const target = path.join(resources, 'runtime', 'chrome-bin', offlineEntry.major);
      if (archive) {
        execFileSync('pwsh',['-NoProfile','-NonInteractive',
          '-File', path.resolve('scripts/prepare-windows-kernel.ps1'), '-ArchivePath', path.resolve(archive),
          '-OutputRoot',resources], {stdio:'inherit'});
        await verifyKernelTree(target,offlineEntry);
      } else {
        await copyVerifiedKernel(path.resolve('runtime/chrome-bin', offlineEntry.major),target,offlineEntry);
      }
    }
  }
  execFileSync(process.execPath, ['node_modules/vite/bin/vite.js', 'build', '--mode', 'release',
    '--outDir', path.join(stage, config.frontendDist)], { stdio: 'inherit' });
  const prodConfig = JSON.parse(readFileSync(path.join(stage, config.frontendDist, 'production.json'), 'utf8'));
  if (process.env.FINGERBOX_UPDATE_MANIFEST_URL) prodConfig.updateManifestUrl = process.env.FINGERBOX_UPDATE_MANIFEST_URL.trim();
  if (process.env.FINGERBOX_UPDATE_PUBLIC_KEY) prodConfig.updatePublicKey = process.env.FINGERBOX_UPDATE_PUBLIC_KEY.trim();
  if (process.env.FINGERBOX_UPDATE_CHANNEL) prodConfig.updateChannel = process.env.FINGERBOX_UPDATE_CHANNEL.trim();
  writeFileSync(path.join(resources, 'production.json'), JSON.stringify(prodConfig, null, 2) + '\n');
  const output = path.resolve(process.env.FINGERBOX_PACKAGE_OUT || (offline ? 'release/mygo-offline' : config.out));
  mkdirSync(output, { recursive: true });
  packageStage = mkdtempSync(path.join(output, '.mygo-build-'));
  writeFileSync(path.join(stage, 'mygo.json'), JSON.stringify({ ...config, version, icon: 'resources/icon.png' }));
  execFileSync('go', ['tool', 'mygo', 'build', '-skip-build-command', '-platform', `${platform}/${arch}`, '-o', packageStage],
    { cwd: stage, stdio: 'inherit' });
  const dir = path.join(packageStage, `${platform}-${arch}`);
  const generated = {
    windows: `${config.slug}-setup-${version}-${arch}.exe`,
    darwin: `${config.slug}-${version}-${arch}.dmg`,
    linux: `${config.slug}-${version}-linux-${arch}.tar.gz`,
  }[platform];
  const filename = offline ? generated.replace(config.slug, `${config.slug}-offline`) : generated;
  if (filename !== generated) renameSync(path.join(dir, generated), path.join(dir, filename));
  const debs = platform === 'linux' ? readdirSync(dir).filter(f => f.endsWith('.deb')) : [];
  if (platform === 'linux' && debs.length !== 1) throw new Error('缺少唯一的 Debian 候选包');
  if (offline && platform === 'linux') {
    const renamed = `${config.slug}-offline-${version}-linux-${arch}.deb`;
    renameSync(path.join(dir, debs[0]), path.join(dir, renamed));
    debs[0] = renamed;
  }
  if (platform === 'linux') {
    injectDebAppArmorScripts(path.join(dir, debs[0]), config.slug);
  }
  let packagedHost = path.join(resources, 'bin', host);
  if (platform === 'darwin') {
    // Bundle signing can change the sidecar bytes after Cargo has finished.
    const apps = readdirSync(dir, {withFileTypes:true}).filter(entry => entry.isDirectory() && entry.name.endsWith('.app'));
    if (apps.length !== 1) throw new Error('缺少唯一的 macOS 应用包');
    packagedHost = path.join(dir, apps[0].name, 'Contents', 'Resources', 'bin', host);
  }
  const manifest = {
    version, platform, architecture: process.arch, hostArtifact, ...await describe(filename, path.join(dir, filename)),
    hostBinary: await describe(host, packagedHost),
    ...(debs.length ? { deb: await describe(debs[0], path.join(dir, debs[0])) } : {}),
    bundledKernel: offlineEntry?.version ?? null,
    ...(kernelArchive ? { kernelArchive } : {}),
    ...(webView2Runtime ? { webView2Runtime } : {}),
    requires: {
      windows: ['Microsoft Edge WebView2 Runtime'],
      darwin: ['WKWebView'],
      linux: ['GTK 3', 'WebKitGTK 4.1', 'OpenSSL 3', 'Ayatana AppIndicator 3 or AppIndicator 3', 'xz-utils', 'NSS 3', 'libgbm', 'ALSA'],
    }[platform],
  };
  // MyGo also leaves its expanded application alongside the installers.
  // Publish only the files described by the manifest.
  const expanded = path.join(packageStage, 'expanded');
  renameSync(dir, expanded);
  mkdirSync(dir);
  for (const file of [filename, ...debs]) {
    renameSync(path.join(expanded, file), path.join(dir, file));
  }
  if (webView2Runtime) {
    const { file } = webView2Runtime;
    copyFileSync(path.join(stage, file), path.join(dir, file));
  }
  writeFileSync(path.join(dir, 'installer.json'), JSON.stringify(manifest, null, 2) + '\n');
  execFileSync('cargo', ['run', '--release', '--locked', ...cargoManifest,
    '--example', 'publish-mygo', '--', output, dir], { stdio: 'inherit' });
  console.log(`${filename}  ${(manifest.bytes / 1048576).toFixed(2)} MiB  SHA-256 ${manifest.sha256}`);
} finally {
  if (packageStage) rmSync(packageStage, { recursive: true, force: true, maxRetries: 3 });
  rmSync(stage, { recursive: true, force: true, maxRetries: 3 });
}
