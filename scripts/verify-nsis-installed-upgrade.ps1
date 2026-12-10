param(
    [Parameter(Mandatory)][string]$FullInstaller,
    [Parameter(Mandatory)][string]$OnlineInstaller,
    [switch]$VerifyMyGoDiscovery
)
$ErrorActionPreference = 'Stop'
$full = (Resolve-Path -LiteralPath $FullInstaller).Path
$online = (Resolve-Path -LiteralPath $OnlineInstaller).Path
$subkey = 'Software\ef40c122-5c45-5293-800e-929878d981cf'
$registered = "HKCU:\$subkey"
if ((Test-Path -LiteralPath $registered) -or (Test-Path -LiteralPath "HKLM:\$subkey")) {
    throw '此测试使用真实安装器，请在没有 FingerBox 安装记录的独立 Windows 用户或虚拟机中运行。'
}
$id = [Guid]::NewGuid().ToString('N')
$root = [IO.Directory]::CreateDirectory((Join-Path ([IO.Path]::GetTempPath()) "fingerbox-nsis-$id")).FullName
$install = Join-Path $root 'fingerbox-browser'
$fixture = Join-Path $env:APPDATA "FingerBox\BrowserCache\qa-$id"

function Install-Package([string]$file) {
    # NSIS requires /D as the final argument, without quotes even if the path has spaces.
    $process = Start-Process -FilePath $file -ArgumentList "/S /currentuser /D=$install" -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode) { throw "$file returned $($process.ExitCode)" }
    $location = (Get-ItemProperty -LiteralPath $registered).InstallLocation
    if ((Resolve-Path -LiteralPath $location).Path -ne $install) { throw "Unexpected installation directory: $location" }
    if (!(Test-Path -LiteralPath (Join-Path $install 'resources/app.asar') -PathType Leaf)) { throw 'Installed app archive missing' }
}

function Kernel-Manifest {
    $kernel = Join-Path $install 'resources/runtime/chrome-bin/148'
    $files = @(Get-ChildItem -LiteralPath $kernel -File -Recurse | Sort-Object FullName)
    if (!($files | Where-Object Name -eq 'chrome.exe') -or !($files | Where-Object Name -eq 'chrome.dll')) {
        throw 'Installed kernel incomplete'
    }
    foreach ($file in $files) {
        $relative = [IO.Path]::GetRelativePath($kernel, $file.FullName)
        "$relative $((Get-FileHash -LiteralPath $file.FullName).Hash)"
    }
}

try {
    Install-Package $full
    $expected = @(Kernel-Manifest)
    if ($VerifyMyGoDiscovery) {
        node (Join-Path $PSScriptRoot 'verify-mygo-windows.mjs') "--registered-install=$install"
        if ($LASTEXITCODE) { throw 'MyGo failed to reuse the registered Electron kernel' }
        if (Compare-Object $expected @(Kernel-Manifest)) { throw 'MyGo changed the installed kernel' }
    }
    $profile = [IO.Directory]::CreateDirectory((Join-Path $fixture 'Default')).FullName
    $bookmark = Join-Path $profile 'Bookmarks'
    [IO.File]::WriteAllText($bookmark, '{"roots":{"bookmark_bar":{"children":[]}}}')
    $userHash = (Get-FileHash -LiteralPath $bookmark).Hash
    foreach ($file in @($online, $full)) {
        Install-Package $file
        if (Compare-Object $expected @(Kernel-Manifest)) { throw 'Installed kernel differs after upgrade or rollback' }
        if ((Get-FileHash -LiteralPath $bookmark).Hash -ne $userHash) { throw 'Profile data changed during upgrade or rollback' }
    }
    Write-Output "PASS: installed full -> online -> full, $($expected.Count) kernel files and profile fixture verified"
} finally {
    if (Test-Path -LiteralPath $registered) {
        $location = (Get-ItemProperty -LiteralPath $registered).InstallLocation
        if ((Resolve-Path -LiteralPath $location).Path -eq $install) {
            $uninstaller = Get-ChildItem -LiteralPath $install -Filter 'Uninstall*.exe' -File | Select-Object -First 1
            if ($uninstaller) {
                $p = Start-Process -FilePath $uninstaller.FullName -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
                if ($p.ExitCode) { throw "Uninstaller returned $($p.ExitCode)" }
            }
        }
    }
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).Path -eq (Join-Path $env:APPDATA "FingerBox\BrowserCache\qa-$id")) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
    if (!(Test-Path -LiteralPath $registered) -and (Resolve-Path -LiteralPath $root).Path -eq (Join-Path ([IO.Path]::GetTempPath()) "fingerbox-nsis-$id")) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
