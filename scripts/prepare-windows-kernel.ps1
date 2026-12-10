# Prepare the verified 148 runtime in a clean build checkout.
param([string]$ArchivePath, [string]$OutputRoot)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$entry = (Get-Content -LiteralPath (Join-Path $root 'config/kernel-catalog.json') -Raw | ConvertFrom-Json) |
    Where-Object major -eq '148'
$asset = [IO.Path]::GetFileName(([Uri]$entry.url).AbsolutePath)
$destination = if ($OutputRoot) { (Resolve-Path -LiteralPath $OutputRoot).Path } else { $root }
$runtime = Join-Path $destination 'runtime/chrome-bin/148'
if (Test-Path -LiteralPath $runtime) { throw "已有内核目录，请在干净的构建目录运行：$runtime" }
$tempRoot = [IO.Directory]::CreateDirectory((Split-Path $runtime)).FullName
$name = '.prepare-148-' + [guid]::NewGuid().ToString('N')
$scratch = [IO.Directory]::CreateDirectory((Join-Path $tempRoot $name)).FullName
try {
    if ($ArchivePath) {
        $archive = (Resolve-Path -LiteralPath $ArchivePath).Path
    } else {
        gh release download $entry.version --repo adryfish/fingerprint-chromium --pattern $asset --dir $scratch
        if ($LASTEXITCODE) { throw '内核下载失败' }
        $archive = Join-Path $scratch $asset
    }
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $entry.sha256.win32) { throw 'Windows 内核 SHA-256 不匹配' }
    $unpacked = [IO.Directory]::CreateDirectory((Join-Path $scratch 'unpacked')).FullName
    tar.exe -xf $archive -C $unpacked
    if ($LASTEXITCODE -or !(Get-ChildItem -LiteralPath $unpacked -Recurse -File -Filter chrome.exe)) { throw 'Windows 内核解压失败' }
    if ((Resolve-Path -LiteralPath $unpacked).Path -ne (Join-Path $scratch 'unpacked') -or
        $runtime -ne (Join-Path $destination 'runtime/chrome-bin/148')) { throw '构建目录校验失败' }
    [IO.Directory]::Move($unpacked, $runtime)
} finally {
    if ((Resolve-Path -LiteralPath $scratch).Path -eq (Join-Path $tempRoot $name)) {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }
}
