param(
    [Parameter(Mandatory)][string]$LegacyElectronInstaller,
    [Parameter(Mandatory)][string]$MyGoInstaller
)
$ErrorActionPreference = 'Stop'

$legacyExe = (Resolve-Path -LiteralPath $LegacyElectronInstaller).Path
$mygoExe = (Resolve-Path -LiteralPath $MyGoInstaller).Path
$legacyHash = (Get-FileHash -LiteralPath $legacyExe -Algorithm SHA256).Hash.ToLowerInvariant()
$mygoHash = (Get-FileHash -LiteralPath $mygoExe -Algorithm SHA256).Hash.ToLowerInvariant()

$electronRegSubkey = 'Software\ef40c122-5c45-5293-800e-929878d981cf'
$electronReg = "HKCU:\$electronRegSubkey"
if ((Test-Path -LiteralPath $electronReg) -or (Test-Path -LiteralPath "HKLM:\$electronRegSubkey")) {
    throw '此测试使用真实安装器，请在没有 FingerBox 安装记录的独立 Windows 用户或虚拟机中运行。'
}

$id = [Guid]::NewGuid().ToString('N').Substring(0, 12)
$root = [IO.Directory]::CreateDirectory((Join-Path ([IO.Path]::GetTempPath()) "fingerbox-real-upgrade-$id")).FullName
$electronInstall = Join-Path $root 'electron-app'
$mygoInstall = Join-Path $root 'mygo-app'
$defaultProfileId = "qa-default-$id"
$customProfileId = "qa-custom-$id"
$defaultProfileDir = Join-Path $env:APPDATA "FingerBox\BrowserCache\$defaultProfileId"
$customCacheRoot = Join-Path $root 'custom-cache'
$customProfileDir = Join-Path $customCacheRoot $customProfileId
$mygoUserData = Join-Path $env:APPDATA 'FingerBox Lite'
$behaviorFile = Join-Path $mygoUserData 'window-behavior.json'
$hadBehaviorFile = Test-Path -LiteralPath $behaviorFile

function Install-Electron([string]$installerPath, [string]$targetDir) {
    $p = Start-Process -FilePath $installerPath -ArgumentList "/S /currentuser /D=$targetDir" -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode) { throw "Electron installer returned $($p.ExitCode)" }
    $loc = (Get-ItemProperty -LiteralPath $electronReg).InstallLocation
    if ((Resolve-Path -LiteralPath $loc).Path -ne $targetDir) { throw "Unexpected Electron InstallLocation: $loc" }
    if (!(Test-Path -LiteralPath (Join-Path $targetDir 'resources\app.asar') -PathType Leaf)) { throw 'Installed Electron app.asar missing' }
}

function Install-MyGo([string]$installerPath, [string]$targetDir) {
    $p = Start-Process -FilePath $installerPath -ArgumentList "/S /D=$targetDir" -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode) { throw "MyGo installer returned $($p.ExitCode)" }
    if (!(Test-Path -LiteralPath (Join-Path $targetDir 'FingerBox Lite.exe') -PathType Leaf)) {
        throw "Installed FingerBox Lite.exe missing under $targetDir"
    }
    if (!(Test-Path -LiteralPath (Join-Path $targetDir 'bin\fingerbox-host.exe') -PathType Leaf)) {
        throw "Installed bin\fingerbox-host.exe missing under $targetDir"
    }
}

function Get-KernelManifest([string]$installDir) {
    $kernel = Join-Path $installDir 'resources\runtime\chrome-bin\148'
    $files = @(Get-ChildItem -LiteralPath $kernel -File -Recurse | Sort-Object FullName)
    if (!($files | Where-Object Name -eq 'chrome.exe') -or !($files | Where-Object Name -eq 'chrome.dll')) {
        throw "Installed kernel incomplete under $kernel"
    }
    foreach ($file in $files) {
        $rel = [IO.Path]::GetRelativePath($kernel, $file.FullName)
        "$rel $((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash)"
    }
}

function Invoke-HostRpc([string]$hostExe, [string]$resourcesDir, [string]$dataDir, [string]$method) {
    $psi = [Diagnostics.ProcessStartInfo]::new($hostExe)
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.Environment['FINGERBOX_RESOURCES_DIR'] = $resourcesDir
    $psi.Environment['FINGERBOX_DATA_DIR'] = $dataDir
    $psi.Environment['FINGERBOX_LOCAL_API_PORT'] = '0'
    $psi.Environment['FINGERBOX_BACKEND_URL'] = ''
    # Deliberately omit FINGERBOX_LEGACY_INSTALL_DIR so registry discovery is tested.
    [void]$psi.Environment.Remove('FINGERBOX_LEGACY_INSTALL_DIR')
    $proc = [Diagnostics.Process]::Start($psi)
    try {
        $proc.StandardInput.WriteLine((@{ id = '1'; method = $method } | ConvertTo-Json -Compress))
        $proc.StandardInput.Close()
        $line = $proc.StandardOutput.ReadLine()
        if (!$proc.WaitForExit(15000)) { $proc.Kill(); throw "fingerbox-host timed out on $method" }
        if (!$line) { throw "fingerbox-host produced no reply; stderr=$($proc.StandardError.ReadToEnd())" }
        $reply = $line | ConvertFrom-Json
        if ($reply.error) { throw "fingerbox-host error on $method`: $($reply.error.message)" }
        return $reply.result
    } finally {
        $proc.Dispose()
    }
}

try {
    Write-Output "Legacy Electron installer: $legacyExe (SHA-256 $legacyHash)"
    Write-Output "MyGo candidate installer:  $mygoExe (SHA-256 $mygoHash)"

    # 1. Install real historical Electron NSIS package
    Install-Electron $legacyExe $electronInstall
    $origAsarHash = (Get-FileHash -LiteralPath (Join-Path $electronInstall 'resources\app.asar') -Algorithm SHA256).Hash
    $origKernelManifest = @(Get-KernelManifest $electronInstall)
    $legacyChrome = (Get-ChildItem -LiteralPath (Join-Path $electronInstall 'resources\runtime\chrome-bin\148') -File -Recurse -Filter 'chrome.exe' | Select-Object -First 1).FullName
    if (!$legacyChrome) { throw 'Legacy chrome.exe not found after Electron install' }

    # 2. Seed and run real legacy Chromium 148 on BOTH default and custom profile paths
    $profileScript = @'
const assert = require('node:assert/strict');
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { setTimeout: delay } = require('node:timers/promises');

const [mode, chromeExe, profileDir, token] = process.argv.slice(2);
(async () => {
  let doneHit = false;
  let observedCookie = null;
  const server = http.createServer((req, res) => {
    if (req.url === '/login') {
      res.writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8',
        'Set-Cookie': `fb_upgrade=${token}; Path=/; Max-Age=86400`,
      });
      res.end('<html><body>login<script>fetch("/ack")</script></body></html>');
    } else if (req.url === '/ack') {
      doneHit = true;
      res.writeHead(200); res.end('ack');
    } else if (req.url === '/check') {
      observedCookie = req.headers.cookie || '';
      res.writeHead(200); res.end('check');
    } else {
      res.writeHead(404); res.end();
    }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const port = server.address().port;
  const url = mode === 'seed' ? `http://127.0.0.1:${port}/login` : `http://127.0.0.1:${port}/check`;
  fs.mkdirSync(path.join(profileDir, 'Default'), { recursive: true });
  const bookmarkPath = path.join(profileDir, 'Default', 'Bookmarks');
  if (mode === 'seed') {
    fs.writeFileSync(bookmarkPath, JSON.stringify({
      roots: { bookmark_bar: { children: [{ id: '1', name: `书签-${token}`, type: 'url', url: `http://127.0.0.1:${port}/check` }], name: 'Bookmarks bar', type: 'folder' }, other: { children: [], name: 'Other', type: 'folder' }, synced: { children: [], name: 'Synced', type: 'folder' } },
      version: 1,
    }));
  }
  const proc = spawn(chromeExe, [
    `--user-data-dir=${profileDir}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-mode',
    url,
  ], { stdio: 'ignore', windowsHide: true });
  const deadline = Date.now() + 25_000;
  while (Date.now() < deadline) {
    if (mode === 'seed' ? doneHit : observedCookie !== null) break;
    await delay(150);
  }
  await delay(1200);
  // Gracefully close Chrome via taskkill (WM_CLOSE) so cookies & preferences flush to disk.
  const killer = spawn('taskkill.exe', ['/PID', String(proc.pid)], { stdio: 'ignore', windowsHide: true });
  await new Promise(r => killer.once('close', r));
  await Promise.race([new Promise(r => proc.once('close', r)), delay(8000).then(() => proc.kill())]);
  server.close();
  if (mode === 'seed') {
    assert.equal(doneHit, true, 'Seed Chrome did not hit /ack');
  } else {
    assert.ok(observedCookie && observedCookie.includes(`fb_upgrade=${token}`), `Cookie lost on ${mode}: ${observedCookie}`);
    assert.ok(fs.readFileSync(bookmarkPath, 'utf8').includes(`书签-${token}`), 'Bookmark lost');
  }
})().catch(err => { console.error(err); process.exit(1); });
'@
    $helperPath = Join-Path $root 'profile-check.cjs'
    [IO.File]::WriteAllText($helperPath, $profileScript)

    node $helperPath 'seed' $legacyChrome $defaultProfileDir "def-$id"
    if ($LASTEXITCODE) { throw 'Failed to seed default profile with legacy Electron Chromium' }
    node $helperPath 'seed' $legacyChrome $customProfileDir "cus-$id"
    if ($LASTEXITCODE) { throw 'Failed to seed custom profile with legacy Electron Chromium' }

    if (!$hadBehaviorFile) {
        New-Item -ItemType Directory -Path $mygoUserData -Force | Out-Null
        [IO.File]::WriteAllText($behaviorFile, '{"closeAction":"tray","softwareLaunch":"normal"}')
    }
    $origBehavior = Get-Content -LiteralPath $behaviorFile -Raw

    # 3. Install real MyGo NSIS candidate installer
    Install-MyGo $mygoExe $mygoInstall
    $installedHost = Join-Path $mygoInstall 'bin\fingerbox-host.exe'
    $freshCacheData = Join-Path $root 'mygo-fresh-data'
    New-Item -ItemType Directory -Path $freshCacheData -Force | Out-Null

    # Verify automatic Windows registry discovery of legacy Electron Chromium 148 + zero redownload
    $status = Invoke-HostRpc $installedHost $mygoInstall $freshCacheData 'kernelStatus'
    if (!$status.ready) { throw "Installed MyGo host failed registry discovery: $($status | ConvertTo-Json -Compress)" }
    if ((Resolve-Path -LiteralPath $status.executablePath).Path -ne (Resolve-Path -LiteralPath $legacyChrome).Path) {
        throw "Registry discovery picked unexpected kernel: $($status.executablePath) vs $legacyChrome"
    }
    if (Test-Path -LiteralPath (Join-Path $freshCacheData 'chrome-bin')) {
        throw 'Registry kernel reuse unexpectedly created a user chrome-bin cache'
    }
    if (Compare-Object $origKernelManifest @(Get-KernelManifest $electronInstall)) {
        throw 'MyGo install modified legacy Electron kernel files'
    }

    # Reopen BOTH default and custom profiles twice using the discovered kernel
    foreach ($pass in 1..2) {
        node $helperPath "mygo-pass-$pass" $status.executablePath $defaultProfileDir "def-$id"
        if ($LASTEXITCODE) { throw "Default profile reopen failed on MyGo pass $pass" }
        node $helperPath "mygo-pass-$pass" $status.executablePath $customProfileDir "cus-$id"
        if ($LASTEXITCODE) { throw "Custom profile reopen failed on MyGo pass $pass" }
    }
    if ((Get-Content -LiteralPath $behaviorFile -Raw) -ne $origBehavior) {
        throw 'App settings changed after MyGo install/reopen'
    }

    # 4. Rollback: uninstall MyGo candidate and reinstall historical Electron NSIS
    $mygoUninstaller = Get-ChildItem -LiteralPath $mygoInstall -Filter 'Uninstall*.exe' -File | Select-Object -First 1
    if ($mygoUninstaller) {
        $u = Start-Process -FilePath $mygoUninstaller.FullName -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
        if ($u.ExitCode) { throw "MyGo uninstaller returned $($u.ExitCode)" }
    }
    Install-Electron $legacyExe $electronInstall
    if ((Get-FileHash -LiteralPath (Join-Path $electronInstall 'resources\app.asar') -Algorithm SHA256).Hash -ne $origAsarHash) {
        throw 'Rolled-back Electron app.asar hash mismatch'
    }
    if (Compare-Object $origKernelManifest @(Get-KernelManifest $electronInstall)) {
        throw 'Rolled-back Electron kernel manifest mismatch'
    }

    # Verify rolled-back Electron Chromium reads back default & custom profiles, cookies, bookmarks, settings
    node $helperPath 'rollback-verify' $legacyChrome $defaultProfileDir "def-$id"
    if ($LASTEXITCODE) { throw 'Default profile readback failed after rollback to Electron' }
    node $helperPath 'rollback-verify' $legacyChrome $customProfileDir "cus-$id"
    if ($LASTEXITCODE) { throw 'Custom profile readback failed after rollback to Electron' }
    if ((Get-Content -LiteralPath $behaviorFile -Raw) -ne $origBehavior) {
        throw 'App settings changed after rollback'
    }

    Write-Output "PASS: real NSIS Electron -> MyGo -> Electron upgrade & rollback verified (default=$defaultProfileId, custom=$customProfileId, $($origKernelManifest.Count) kernel files, registry discovery, cookies, bookmarks & settings preserved)"
} finally {
    if (Test-Path -LiteralPath $mygoInstall) {
        $mygoUninstaller = Get-ChildItem -LiteralPath $mygoInstall -Filter 'Uninstall*.exe' -File -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($mygoUninstaller) {
            Start-Process -FilePath $mygoUninstaller.FullName -ArgumentList '/S' -WindowStyle Hidden -Wait | Out-Null
        }
    }
    if (Test-Path -LiteralPath $electronReg) {
        $loc = (Get-ItemProperty -LiteralPath $electronReg -ErrorAction SilentlyContinue).InstallLocation
        if ($loc -and (Resolve-Path -LiteralPath $loc -ErrorAction SilentlyContinue).Path -eq $electronInstall) {
            $uninstaller = Get-ChildItem -LiteralPath $electronInstall -Filter 'Uninstall*.exe' -File -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($uninstaller) {
                Start-Process -FilePath $uninstaller.FullName -ArgumentList '/S' -WindowStyle Hidden -Wait | Out-Null
            }
        }
    }
    if (!$hadBehaviorFile -and (Test-Path -LiteralPath $behaviorFile)) {
        Remove-Item -LiteralPath $behaviorFile -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $defaultProfileDir) {
        Remove-Item -LiteralPath $defaultProfileDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
    }
}
